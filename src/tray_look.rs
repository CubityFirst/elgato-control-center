//! What the tray icon shows: a filled disc when any light is on, a ring when all are off,
//! dimmed when no light is reachable, drawn dark or light to suit the taskbar.

use crate::lights::Light;

/// Everything the icon and tooltip depend on, so unchanged updates can be skipped.
#[derive(Clone, Debug, PartialEq)]
pub struct TrayLook {
    pub any_on: bool,
    pub dim: bool,
    pub light_taskbar: bool,
    pub tooltip: String,
}

impl TrayLook {
    pub fn of(list: &[Light]) -> Self {
        let reachable: Vec<&Light> = list.iter().filter(|l| l.reachable).collect();
        let on = reachable.iter().filter(|l| l.on).count();
        TrayLook {
            any_on: on > 0,
            dim: reachable.is_empty(),
            light_taskbar: taskbar_is_light(),
            tooltip: if reachable.is_empty() {
                "Elgato Lights - no lights found".to_string()
            } else {
                format!("Elgato Lights - {on} of {} on", reachable.len())
            },
        }
    }

    /// Before anything is known: a dimmed ring.
    pub fn initial() -> Self {
        TrayLook {
            any_on: false,
            dim: true,
            light_taskbar: taskbar_is_light(),
            tooltip: "Elgato Lights".to_string(),
        }
    }

    /// Straight-alpha RGBA at `n`x`n`. Windows picks the bitmap matching its small-icon size
    /// (16 px at 100 % scaling, 24 px at 150 %, ...), so callers render several.
    pub fn rgba(&self, n: u32) -> Vec<u8> {
        let alpha = if self.dim { 0.45 } else { 1.0 };
        disc_or_ring(n as usize, self.any_on, alpha, self.light_taskbar)
    }
}

#[cfg(windows)]
pub fn taskbar_is_light() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_value::<u32, _>("SystemUsesLightTheme"))
        .is_ok_and(|v| v == 1)
}

#[cfg(not(windows))]
pub fn taskbar_is_light() -> bool {
    false
}

/// `n`x`n` anti-aliased disc (on) or ring (off). `alpha` dims the whole glyph.
fn disc_or_ring(n: usize, on: bool, alpha: f32, dark_glyph: bool) -> Vec<u8> {
    const SS: usize = 4;
    let c = n as f32 / 2.0;
    let outer = n as f32 * 11.0 / 32.0;
    let inner = n as f32 * 7.5 / 32.0;
    let shade: u8 = if dark_glyph { 20 } else { 245 };
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let mut hit = 0usize;
            for sy in 0..SS {
                for sx in 0..SS {
                    let px = x as f32 + (sx as f32 + 0.5) / SS as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / SS as f32;
                    let d = ((px - c).powi(2) + (py - c).powi(2)).sqrt();
                    if d <= outer && (on || d >= inner) {
                        hit += 1;
                    }
                }
            }
            let cov = hit as f32 / (SS * SS) as f32 * alpha;
            let i = (y * n + x) * 4;
            rgba[i] = shade;
            rgba[i + 1] = shade;
            rgba[i + 2] = shade;
            rgba[i + 3] = (cov * 255.0).round() as u8;
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(reachable: bool, on: bool) -> Light {
        let mut l = Light::new("10.0.0.1".into(), 9123, "L".into(), false);
        l.reachable = reachable;
        l.on = on;
        l
    }

    #[test]
    fn counts_only_reachable_lights() {
        let look = TrayLook::of(&[light(true, true), light(true, false), light(false, true)]);
        assert!(look.any_on && !look.dim);
        assert_eq!(look.tooltip, "Elgato Lights - 1 of 2 on");
        let none = TrayLook::of(&[light(false, true)]);
        assert!(!none.any_on && none.dim);
        assert_eq!(none.tooltip, "Elgato Lights - no lights found");
    }

    #[test]
    fn ring_has_a_hole_and_disc_does_not() {
        let at = |px: &[u8], x: usize, y: usize| px[(y * 32 + x) * 4 + 3];
        let ring = disc_or_ring(32, false, 1.0, false);
        let disc = disc_or_ring(32, true, 1.0, false);
        assert_eq!(at(&ring, 16, 16), 0);
        assert_eq!(at(&disc, 16, 16), 255);
        assert_eq!(at(&ring, 16, 6), 255); // on the ring
        assert_eq!(at(&ring, 0, 0), 0);
    }
}
