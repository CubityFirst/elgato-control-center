//! The light model shared by the tray, the popover and background threads: the known lights,
//! persistence, and the network operations on them. All network calls block, so callers run
//! them off the UI thread.

use crate::lights::{self, Light, Patch};
use crate::store::{self, Lights};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const SCAN_TIME: Duration = Duration::from_millis(2500);

/// What changed, for whoever displays it.
pub enum Event {
    /// The whole list changed (scan, refresh, add, remove, all on/off).
    Lights(Vec<Light>),
    /// One light was written from the popover; the popover already shows it.
    Wrote(Vec<Light>),
    Scanning(bool),
}

type Listener = Box<dyn Fn(Event) + Send + Sync>;

pub struct Backend {
    lights: Mutex<Lights>,
    /// Bumped by every write to a light; reads that began before a write must not undo it.
    writes: AtomicU64,
    config_path: PathBuf,
    listener: OnceLock<Listener>,
}

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    lights: Vec<Light>,
}

/// `%APPDATA%\local.elgato-control-center\lights.json`, where the Tauri build kept it.
pub fn default_config_path() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("local.elgato-control-center")
        .join("lights.json")
}

impl Backend {
    pub fn new(config_path: PathBuf) -> Self {
        let mut map = Lights::new();
        if let Ok(text) = std::fs::read_to_string(&config_path) {
            if let Ok(saved) = serde_json::from_str::<Saved>(&text) {
                for l in saved.lights {
                    store::load(&mut map, l);
                }
            }
        }
        Backend {
            lights: Mutex::new(map),
            writes: AtomicU64::new(0),
            config_path,
            listener: OnceLock::new(),
        }
    }

    /// Sets the one listener; later calls are ignored.
    pub fn listen(&self, f: impl Fn(Event) + Send + Sync + 'static) {
        let _ = self.listener.set(Box::new(f));
    }

    fn emit(&self, e: Event) {
        if let Some(f) = self.listener.get() {
            f(e);
        }
    }

    fn write_count(&self) -> u64 {
        self.writes.load(Ordering::SeqCst)
    }

    fn next_write(&self) -> u64 {
        self.writes.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Every known light, sorted by name then address.
    pub fn snapshot(&self) -> Vec<Light> {
        let map = self.lights.lock().unwrap();
        let mut v: Vec<Light> = map.values().cloned().collect();
        v.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then(a.ip.cmp(&b.ip))
        });
        v
    }

    fn save(&self) {
        let saved = Saved {
            lights: self.snapshot(),
        };
        if let Some(dir) = self.config_path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(&saved) {
            let _ = std::fs::write(&self.config_path, json);
        }
    }

    /// Saves and tells the listener.
    fn finish(&self) {
        self.save();
        self.emit(Event::Lights(self.snapshot()));
    }

    /// Re-reads state from every known light in parallel.
    pub fn refresh(&self) {
        let since = self.write_count();
        let mut list: Vec<Light> = self.lights.lock().unwrap().values().cloned().collect();
        probe_all(&mut list, false);
        {
            let mut map = self.lights.lock().unwrap();
            for l in list {
                store::merge_known(&mut map, l, since);
            }
        }
        self.finish();
    }

    /// Browses mDNS, then probes every light found plus every known light that wasn't.
    pub fn rescan(&self) {
        self.emit(Event::Scanning(true));
        let found = lights::discover(SCAN_TIME);
        let since = self.write_count();
        let mut known: Vec<Light> = self
            .lights
            .lock()
            .unwrap()
            .values()
            .filter(|l| !found.iter().any(|d| d.ip == l.ip))
            .cloned()
            .collect();
        let mut seen: Vec<Light> = found
            .into_iter()
            .map(|d| {
                let mut l = Light::new(d.ip, d.port, d.name, false);
                l.product = d.product;
                l
            })
            .collect();
        std::thread::scope(|s| {
            s.spawn(|| probe_all(&mut known, true));
            s.spawn(|| probe_all(&mut seen, true));
        });
        {
            let mut map = self.lights.lock().unwrap();
            for l in known {
                store::merge_known(&mut map, l, since);
            }
            for l in seen {
                store::upsert(&mut map, l, since);
            }
        }
        self.finish();
        self.emit(Event::Scanning(false));
    }

    /// Adds a light by `host` or `host:port`, if an Elgato light answers there.
    pub fn add(&self, input: &str) -> Result<(), String> {
        let (host, port) = parse_address(input)?;
        let since = self.write_count();
        let mut light = Light::new(host.clone(), port, String::new(), true);
        refresh_one(&mut light, true);
        if !light.reachable {
            return Err(format!("No Elgato light answered at {host}:{port}"));
        }
        store::upsert(&mut self.lights.lock().unwrap(), light, since);
        self.finish();
        Ok(())
    }

    pub fn remove(&self, id: &str) {
        self.lights.lock().unwrap().remove(id);
        self.finish();
    }

    /// Sends `patch` to one light and returns its state as the light reports it.
    pub fn set(&self, id: &str, patch: &Patch) -> Result<Light, String> {
        let (ip, port) = self
            .lights
            .lock()
            .unwrap()
            .get(id)
            .map(|l| (l.ip.clone(), l.port))
            .ok_or("Unknown light")?;
        let result = lights::put_state(&ip, port, patch);
        let light = {
            let mut map = self.lights.lock().unwrap();
            let l = map.get_mut(id).ok_or("Unknown light")?;
            match &result {
                Ok(s) => {
                    l.reachable = true;
                    l.on = s.on;
                    l.brightness = s.brightness;
                    l.temperature = s.temperature;
                }
                Err(_) => l.reachable = false,
            }
            l.rev = self.next_write();
            l.clone()
        };
        self.emit(Event::Wrote(self.snapshot()));
        result.map(|_| light)
    }

    /// Switches every known light on or off in parallel.
    pub fn set_all(&self, on: bool) {
        let mut list: Vec<Light> = self.lights.lock().unwrap().values().cloned().collect();
        let patch = Patch {
            on: Some(on),
            ..Default::default()
        };
        std::thread::scope(|s| {
            for l in list.iter_mut() {
                let patch = patch.clone();
                s.spawn(move || match lights::put_state(&l.ip, l.port, &patch) {
                    Ok(st) => {
                        l.reachable = true;
                        l.on = st.on;
                        l.brightness = st.brightness;
                        l.temperature = st.temperature;
                    }
                    Err(_) => l.reachable = false,
                });
            }
        });
        {
            let mut map = self.lights.lock().unwrap();
            for l in list {
                // Skip lights forgotten, or moved to another address, while the requests ran.
                if let Some(cur) = map.get_mut(&l.id).filter(|cur| cur.ip == l.ip) {
                    cur.reachable = l.reachable;
                    cur.on = l.on;
                    cur.brightness = l.brightness;
                    cur.temperature = l.temperature;
                    cur.rev = self.next_write();
                }
            }
        }
        self.emit(Event::Lights(self.snapshot()));
    }
}

/// Splits `host[:port]`, defaulting the port to the Key Light API's.
pub fn parse_address(input: &str) -> Result<(String, u16), String> {
    let input = input.trim();
    let (host, port) = match input.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => {
            (h.to_string(), p.parse::<u16>().map_err(|e| e.to_string())?)
        }
        _ => (input.to_string(), lights::DEFAULT_PORT),
    };
    if host.is_empty() {
        return Err("Enter an IP address".into());
    }
    Ok((host, port))
}

/// Reads a light's state. Accessory info (serial, name, product) is fetched only when
/// `with_info` is set, something is missing, or the light was offline, since that is when
/// its address may have changed hands. If a different light answers there, `l` is offline.
fn refresh_one(l: &mut Light, with_info: bool) {
    if with_info || !l.reachable || l.serial.is_empty() || l.name.trim().is_empty() {
        let info = match lights::fetch_info(&l.ip, l.port) {
            Ok(info) => info,
            Err(_) => {
                l.reachable = false;
                return;
            }
        };
        if !l.serial.is_empty() && !info.serial.is_empty() && info.serial != l.serial {
            l.reachable = false;
            return;
        }
        if !info.serial.is_empty() {
            l.serial = info.serial;
        }
        if !info.name.trim().is_empty() {
            l.name = info.name;
        }
        if !info.product.trim().is_empty() {
            l.product = info.product;
        }
    }
    match lights::fetch_state(&l.ip, l.port) {
        Ok(s) => {
            l.reachable = true;
            l.on = s.on;
            l.brightness = s.brightness;
            l.temperature = s.temperature;
        }
        Err(_) => l.reachable = false,
    }
}

fn probe_all(list: &mut [Light], with_info: bool) {
    std::thread::scope(|s| {
        for l in list.iter_mut() {
            s.spawn(move || refresh_one(l, with_info));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_addresses() {
        assert_eq!(parse_address(" 10.0.0.5 ").unwrap(), ("10.0.0.5".into(), 9123));
        assert_eq!(parse_address("10.0.0.5:80").unwrap(), ("10.0.0.5".into(), 80));
        assert!(parse_address("").is_err());
        assert!(parse_address(":9123").is_err());
        assert!(parse_address("10.0.0.5:99999").is_err());
    }

    #[test]
    fn missing_config_starts_empty() {
        let b = Backend::new(std::env::temp_dir().join("ecc-test-missing").join("lights.json"));
        assert!(b.snapshot().is_empty());
    }
}
