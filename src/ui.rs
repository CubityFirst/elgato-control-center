//! The popover: its state, view, placement beside the tray icon, and the writes it sends.

use crate::backend::Backend;
use crate::lights::{Light, Patch, TEMP_MAX, TEMP_MIN};
use rune::tok::TextStyle;
use rune::{
    Align, Color, Cx, DisplayTarget, El, GridTrack, Icon, Key, KeyEvent, KeyPolicy, LoopSpec, OverlayHandle,
    OverlayInput, OverlayOptions, OverlayPlacement, OverlaySpec, RendererKind, ScreenEdge, ScrollSpec, TextEdit, Tx,
    col, el, icon, row, text, text_input,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Logical width of the popover window, including the card's shadow margin.
pub const WIDTH: f32 = 320.0;
/// Room around the card for its shadow.
const MARGIN: f32 = 12.0;
/// The card never grows past this; the light list scrolls instead.
const CARD_MAX_H: f32 = 616.0;
/// Logical height of the popover window: the tallest card and its margin.
const HEIGHT: f32 = CARD_MAX_H + 2.0 * MARGIN;
/// A tray click this soon after the popover hid (by losing focus to that very click) closes it.
const REOPEN_GUARD: Duration = Duration::from_millis(300);

// ---------- colour temperature ----------

const KELVIN_MIN: f32 = 2900.0;
const KELVIN_MAX: f32 = 7000.0;

fn mired_to_kelvin(m: u16) -> f32 {
    ((1e6 / f32::from(m.max(1)) / 50.0).round() * 50.0).clamp(KELVIN_MIN, KELVIN_MAX)
}

fn kelvin_to_mired(k: f32) -> u16 {
    ((1e6 / k.max(1.0)).round() as u16).clamp(TEMP_MIN, TEMP_MAX)
}

// ---------- state ----------

#[derive(Default)]
struct Pending {
    /// Changes not yet sent.
    patch: Patch,
    /// A request for this light is on the wire; at most one is.
    inflight: bool,
}

fn patch_is_empty(p: &Patch) -> bool {
    p.on.is_none() && p.brightness.is_none() && p.temperature.is_none()
}

pub struct Ui {
    backend: Arc<Backend>,
    me: OverlayHandle<Ui>,
    lights: Vec<Light>,
    scanning: bool,
    status: Option<(String, bool)>,
    adding: bool,
    add_ip: TextEdit,
    pending: HashMap<String, Pending>,
    /// The light whose slider is being dragged; network answers must not move it.
    dragging: Option<String>,
    visible: bool,
    hidden_at: Option<Instant>,
    /// First-run choices, while the welcome panel is up.
    pub setup: Option<Setup>,
    /// While the settings panel is open: the settings as Windows has them.
    settings: Option<Setup>,
    /// The window edge the card hangs from: the one by the tray icon.
    edge: ScreenEdge,
}

/// What the first-run panel will set up when it's confirmed, or (in the settings panel) what
/// is set up now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setup {
    pub autostart: bool,
    pub start_menu: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Setup { autostart: true, start_menu: true }
    }
}

impl Setup {
    /// Read back from Windows: Settings > Apps > Startup or the tray menu may change either.
    fn current() -> Self {
        Setup { autostart: crate::autostart::is_enabled(), start_menu: crate::install::start_menu_enabled() }
    }
}

impl Ui {
    pub fn new(backend: Arc<Backend>, me: OverlayHandle<Ui>) -> Self {
        let lights = backend.snapshot();
        Ui {
            backend,
            me,
            lights,
            scanning: false,
            status: None,
            adding: false,
            add_ip: TextEdit::new(""),
            pending: HashMap::new(),
            dragging: None,
            visible: false,
            hidden_at: None,
            setup: None,
            settings: None,
            edge: ScreenEdge::Bottom,
        }
    }

    /// Applies the first-run choices and puts the panel away.
    pub fn finish_setup(&mut self) {
        let Some(choice) = self.setup else { return };
        match crate::install::set_up(choice.autostart, choice.start_menu) {
            Ok(()) => self.setup = None,
            Err(e) => self.set_status(format!("Couldn't finish setting up: {e}"), true),
        }
    }

    fn holds_local_values(&self, id: &str) -> bool {
        self.pending.contains_key(id) || self.dragging.as_deref() == Some(id)
    }

    /// Takes a fresh list from the backend, keeping values the user is still changing.
    pub fn set_lights(&mut self, list: Vec<Light>) {
        let mut next = list;
        for l in &mut next {
            if self.holds_local_values(&l.id) {
                if let Some(cur) = self.lights.iter().find(|c| c.id == l.id) {
                    l.on = cur.on;
                    l.brightness = cur.brightness;
                    l.temperature = cur.temperature;
                }
            }
        }
        self.lights = next;
    }

    pub fn set_scanning(&mut self, on: bool) {
        self.scanning = on;
    }

    fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = Some((text.into(), error));
    }

    // ---------- showing and hiding ----------

    /// The tray icon was clicked.
    pub fn toggle(&mut self, tray: Option<[i32; 4]>) {
        if self.visible {
            self.hide();
        } else if !self.hidden_at.is_some_and(|t| t.elapsed() < REOPEN_GUARD) {
            self.show(tray);
        }
    }

    pub fn show(&mut self, tray: Option<[i32; 4]>) {
        self.place(tray);
        self.visible = true;
        self.me.show();
        self.me.request_keys();
        self.refresh();
    }

    /// Puts the window beside the tray icon, no taller than the display has room for.
    fn place(&mut self, tray: Option<[i32; 4]>) {
        if let Some((display, room, edge, place)) = placement(tray) {
            self.edge = edge;
            self.me.set_display(display);
            self.me.set_placement(Some(place));
            self.me.resize((WIDTH, HEIGHT.min(room)));
        }
    }

    fn hide(&mut self) {
        if self.visible {
            self.visible = false;
            self.settings = None; // the panel is a detour: the next open shows the lights
            self.hidden_at = Some(Instant::now());
            self.me.hide();
        }
    }

    // ---------- network actions ----------

    fn refresh(&self) {
        let b = self.backend.clone();
        std::thread::spawn(move || b.refresh());
    }

    fn rescan(&mut self) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let b = self.backend.clone();
        std::thread::spawn(move || b.rescan());
    }

    fn submit_add(&mut self) {
        let ip = self.add_ip.text.trim().to_string();
        if ip.is_empty() {
            return;
        }
        self.set_status(format!("Checking {ip}…"), false);
        let (b, me) = (self.backend.clone(), self.me.clone());
        std::thread::spawn(move || {
            let result = b.add(&ip);
            me.update(move |s, _| match result {
                Ok(()) => {
                    s.add_ip = TextEdit::new("");
                    s.adding = false;
                    s.status = None;
                }
                Err(e) => s.set_status(e, true),
            });
        });
    }

    fn remove(&mut self, id: &str) {
        self.lights.retain(|l| l.id != id);
        self.pending.remove(id);
        let (b, id) = (self.backend.clone(), id.to_string());
        std::thread::spawn(move || b.remove(&id));
    }

    /// Applies a change on screen at once and queues it for the light: one request in
    /// flight per light, later changes merged into the next one.
    fn change(&mut self, id: &str, f: impl Fn(&mut Patch, &mut Light)) {
        let Some(light) = self.lights.iter_mut().find(|l| l.id == id) else {
            return;
        };
        let p = self.pending.entry(id.to_string()).or_default();
        f(&mut p.patch, light);
        if !p.inflight {
            self.flush(id);
        }
    }

    fn flush(&mut self, id: &str) {
        let Some(p) = self.pending.get_mut(id) else {
            return;
        };
        if patch_is_empty(&p.patch) {
            self.pending.remove(id);
            return;
        }
        let patch = std::mem::take(&mut p.patch);
        p.inflight = true;
        let (b, me, id) = (self.backend.clone(), self.me.clone(), id.to_string());
        std::thread::spawn(move || {
            let result = b.set(&id, &patch);
            me.update(move |s, _| s.sent(&id, result));
        });
    }

    fn sent(&mut self, id: &str, result: Result<Light, String>) {
        let more = self
            .pending
            .get_mut(id)
            .map(|p| {
                p.inflight = false;
                !patch_is_empty(&p.patch)
            })
            .unwrap_or(false);
        match result {
            Ok(updated) => {
                self.status = None;
                if !more && self.dragging.as_deref() != Some(id) {
                    if let Some(l) = self.lights.iter_mut().find(|l| l.id == id) {
                        *l = updated;
                    }
                }
            }
            Err(e) => {
                if let Some(l) = self.lights.iter_mut().find(|l| l.id == id) {
                    l.reachable = false;
                    let who = if l.name.is_empty() { l.ip.clone() } else { l.name.clone() };
                    self.set_status(format!("Could not reach {who}: {e}"), true);
                }
            }
        }
        self.flush(id);
    }

    /// Writes one setting, then shows what Windows has now whether or not that worked.
    fn apply_setting(&mut self, what: &str, result: std::io::Result<()>) {
        match result {
            Ok(()) => self.status = None,
            Err(e) => self.set_status(format!("Couldn't change {what}: {e}"), true),
        }
        if self.settings.is_some() {
            self.settings = Some(Setup::current());
        }
    }

    fn drag(&mut self, id: &str, done: bool) {
        if done {
            if self.dragging.as_deref() == Some(id) {
                self.dragging = None;
            }
        } else {
            self.dragging = Some(id.to_string());
        }
    }
}

// ---------- the overlay ----------

/// The popover's window: an overlay painted on the CPU into a Win32 layered window. It is always
/// as tall as the card can get, so a card that grows or shrinks changes only pixels. (When the
/// window itself changes size, Rune draws the first frame into a buffer of the old size, and the
/// popover flickers.) Windows sends clicks on fully transparent pixels to whatever is behind.
pub fn overlay() -> OverlaySpec<Ui> {
    OverlaySpec::new("popover", (WIDTH, HEIGHT), view)
        .options(OverlayOptions {
            keys: KeyPolicy::OnDemand,
            input: OverlayInput::All,
            ..OverlayOptions::default()
        })
        .renderer(RendererKind::Cpu)
        .on_key(on_key)
        .on_focus(on_focus)
        .scenes(SCENES)
}

/// Where to put the popover for a tray icon at `tray` (physical `[x, y, w, h]`): above it,
/// growing upwards, or below it when the taskbar is at the top of the screen. Also the height of
/// the display's work area, and the edge of it the popover hangs from.
fn placement(tray: Option<[i32; 4]>) -> Option<(DisplayTarget, f32, ScreenEdge, OverlayPlacement)> {
    let displays = rune::displays();
    let display = tray
        .and_then(|[x, y, w, h]| {
            let (cx, cy) = (x + w / 2, y + h / 2);
            displays.iter().find(|d| {
                cx >= d.position.0
                    && cy >= d.position.1
                    && cx < d.position.0 + d.size.0 as i32
                    && cy < d.position.1 + d.size.1 as i32
            })
        })
        .or_else(|| displays.iter().find(|d| d.primary))
        .or(displays.first())?;
    let target = display.id.clone().map_or(DisplayTarget::Primary, DisplayTarget::Id);
    let work = display.work_area();
    let (edge, place) = place_in(work, display.scale, tray);
    Some((target, (f64::from(work.1.1) / display.scale) as f32, edge, place))
}

fn place_in(
    ((wa_x, wa_y), (wa_w, wa_h)): ((i32, i32), (u32, u32)),
    scale: f64,
    tray: Option<[i32; 4]>,
) -> (ScreenEdge, OverlayPlacement) {
    let (wa_w, wa_h) = (wa_w as i32, wa_h as i32);
    let w = (f64::from(WIDTH) * scale).round() as i32;
    let gap = (6.0 * scale).round() as i32 - (f64::from(MARGIN) * scale).round() as i32;
    let (edge, x, margin) = match tray {
        // Taskbar at the top: hang the popover below the icon.
        Some([tx, ty, tw, th]) if ty < wa_y + wa_h / 2 => {
            (ScreenEdge::Top, tx + tw / 2 - w / 2, (ty + th + gap - wa_y).clamp(0, wa_h))
        }
        Some([tx, ty, tw, _]) => {
            (ScreenEdge::Bottom, tx + tw / 2 - w / 2, (wa_y + wa_h - (ty - gap)).clamp(0, wa_h))
        }
        None => (ScreenEdge::Bottom, wa_x + wa_w - w, 0),
    };
    let x = x.clamp(wa_x, (wa_x + wa_w - w).max(wa_x));
    let points = |px: i32| (f64::from(px) / scale) as f32;
    (edge, OverlayPlacement::Edge { edge, margin: points(margin), align: Align::Start, inset: points(x - wa_x) })
}

// ---------- window hooks ----------

pub fn on_focus(s: &mut Ui, focused: bool, _: &mut Tx) {
    if !focused {
        s.hide();
    }
}

pub fn on_key(s: &mut Ui, ev: &KeyEvent, _: &mut Tx) -> bool {
    if ev.key == Key::Escape {
        // First Escape leaves the add row or settings, the next closes the popover.
        if s.adding {
            toggle_add_row(s);
        } else if s.settings.is_some() {
            toggle_settings(s);
        } else {
            s.hide();
        }
        return true;
    }
    false
}

// ---------- view ----------

pub const SCENES: &[(&str, fn(&mut Ui))] = &[
    ("demo", demo),
    ("empty", |s| s.lights.clear()),
    ("scanning", |s| {
        demo(s);
        s.scanning = true;
    }),
    ("adding", |s| {
        demo(s);
        s.adding = true;
        s.set_status("No Elgato light answered at 10.0.0.9:9123", true);
    }),
    ("settings", |s| {
        demo(s);
        s.settings = Some(Setup { autostart: true, start_menu: false });
    }),
    ("welcome", |s| {
        s.lights.clear();
        s.scanning = true;
        s.setup = Some(Setup::default());
    }),
];

/// Sample lights for headless snapshots (`--scene demo`).
fn demo(s: &mut Ui) {
    let mk = |id: &str, name: &str, ip: &str, on: bool, reachable: bool, b: u8, t: u16| {
        let mut l = Light::new(ip.into(), 9123, name.into(), false);
        l.id = id.into();
        l.product = "Elgato Key Light".into();
        l.on = on;
        l.reachable = reachable;
        l.brightness = b;
        l.temperature = t;
        l
    };
    s.lights = vec![
        mk("A", "Desk left", "10.16.250.21", true, true, 64, 213),
        mk("B", "Desk right", "10.16.250.22", false, true, 30, 300),
        mk("C", "Shelf", "10.16.250.40", false, false, 50, 160),
    ];
}

// ---------- view helpers ----------

mod view;
pub use view::view;

// Element keys the tests (and screen-reader automation ids) rely on:
// `add-toggle`, `rescan`, `add-ip`, `add-submit`, `status`, `empty`, `light-{id}`,
// `power-{id}`, `remove-{id}`, `bri-{id}`, `temp-{id}`, `settings-toggle`, `settings`,
// `settings-autostart`, `settings-start-menu`.

/// The light's name, or a stand-in while it has none.
fn display_name(l: &Light) -> String {
    if l.name.trim().is_empty() { format!("Key Light ({})", l.ip) } else { l.name.clone() }
}

fn product_name(l: &Light) -> &str {
    if l.product.trim().is_empty() { "Elgato light" } else { &l.product }
}

/// The product without the maker's name, which every light here shares: "Key Light".
fn model_name(l: &Light) -> &str {
    let p = product_name(l);
    p.strip_prefix("Elgato ").unwrap_or(p)
}

/// The line under a light's name: its model and address, or that it isn't answering.
fn detail_line(l: &Light) -> String {
    if l.reachable { format!("{} · {}", model_name(l), l.ip) } else { format!("Offline · {}", l.ip) }
}

fn kelvin_of(l: &Light) -> f32 {
    mired_to_kelvin(l.temperature)
}

/// Where brightness sits along its 3..=100 range, 0..=1.
fn brightness_frac(l: &Light) -> f32 {
    (f32::from(l.brightness) - 3.0) / 97.0
}

/// Where temperature sits along 2900..=7000 K, 0..=1 (warm at 0).
fn kelvin_frac(l: &Light) -> f32 {
    (kelvin_of(l) - KELVIN_MIN) / (KELVIN_MAX - KELVIN_MIN)
}

/// How many reachable lights are on, of how many reachable.
fn on_count(s: &Ui) -> (usize, usize) {
    let reachable = s.lights.iter().filter(|l| l.reachable);
    let total = reachable.clone().count();
    (reachable.filter(|l| l.on).count(), total)
}

/// Press handler for a light's power switch.
fn toggle_power(id: &str) -> impl Fn(&mut Ui) + 'static {
    let id = id.to_string();
    move |s: &mut Ui| {
        s.change(&id, |p, l| {
            l.on = !l.on;
            p.on = Some(l.on);
        })
    }
}

/// Press handler for a light's forget button.
fn forget(id: &str) -> impl Fn(&mut Ui) + 'static {
    let id = id.to_string();
    move |s: &mut Ui| s.remove(&id)
}

fn toggle_add_row(s: &mut Ui) {
    s.adding = !s.adding;
    s.add_ip.focused = s.adding;
}

/// Swaps the lights for the settings panel, or back.
fn toggle_settings(s: &mut Ui) {
    s.settings = if s.settings.is_some() { None } else { Some(Setup::current()) };
    s.adding = false;
    s.add_ip.focused = false;
}

fn flip_autostart(s: &mut Ui) {
    let result = crate::autostart::set_enabled(!crate::autostart::is_enabled());
    s.apply_setting("Start with Windows", result);
}

fn flip_start_menu(s: &mut Ui) {
    let result = crate::install::set_start_menu(!crate::install::start_menu_enabled());
    s.apply_setting("the Start menu shortcut", result);
}

fn press_rescan(s: &mut Ui) {
    s.rescan();
}

fn press_add(s: &mut Ui) {
    s.submit_add();
}

/// The IP field with its editing and submit wiring; the view styles the box around it.
fn ip_field(s: &Ui, style: TextStyle, color: Color, placeholder: Color) -> El {
    text_input(&s.add_ip, style)
        .key("add-ip")
        .label("Light IP address")
        .single_line()
        .w_full()
        .color(color)
        .placeholder("192.168.1.50", placeholder)
        .on_edit(|s: &mut Ui| &mut s.add_ip)
        .on_submit(|s: &mut Ui, _: &mut Tx| s.submit_add())
}

/// The brightness slider's behaviour (drag, keys, screen reader) around the view's own visual.
/// `knob` is the knob's diameter in `content`, which must fill the slider's width.
fn brightness_slider(l: &Light, knob: f32, content: El) -> El {
    let id = l.id.clone();
    rune_kit::headless::Slider::new(format!("bri-{}", l.id), f32::from(l.brightness))
        .range(3.0..=100.0)
        .step(1.0)
        .knob_size(knob)
        .label("Brightness")
        .value_text(format!("{}%", l.brightness))
        .disabled(!l.reachable)
        .content(content)
        .on_change(move |s: &mut Ui, v: f32, done: bool| {
            s.drag(&id, done);
            let v = v.round().clamp(3.0, 100.0) as u8;
            s.change(&id, |p, l| {
                l.brightness = v;
                p.brightness = Some(v);
            });
        })
        .build()
}

/// The colour-temperature slider's behaviour, in Kelvin, around the view's own visual.
fn temperature_slider(l: &Light, knob: f32, content: El) -> El {
    let id = l.id.clone();
    let kelvin = kelvin_of(l);
    rune_kit::headless::Slider::new(format!("temp-{}", l.id), kelvin)
        .range(KELVIN_MIN..=KELVIN_MAX)
        .step(50.0)
        .knob_size(knob)
        .label("Colour temperature")
        .value_text(format!("{kelvin} K"))
        .disabled(!l.reachable)
        .content(content)
        .on_change(move |s: &mut Ui, v: f32, done: bool| {
            s.drag(&id, done);
            let m = kelvin_to_mired(v);
            s.change(&id, |p, l| {
                l.temperature = m;
                p.temperature = Some(m);
            });
        })
        .build()
}

/// A knob at `frac` (0..=1) along a track `knob` wide at each end: three grid columns whose
/// outer two share the travel, so the knob's centre lands where the headless slider maps the
/// pointer. Put the track itself in column span 0..3 and the knob in column 1.
fn knob_grid(frac: f32, knob: f32) -> El {
    let frac = frac.clamp(0.0, 1.0);
    el().grow(1.0).shrink().min_w(knob).grid_columns(&[
        GridTrack::new(0.0, frac * 2.0),
        GridTrack::fixed(knob),
        GridTrack::new(0.0, (1.0 - frac).max(0.0) * 2.0),
    ])
}

/// `c` faded towards `bg` by `alpha`, opaque: for dimmed controls whose overlapping parts
/// (a knob over its track) must not show through each other.
fn faded(c: Color, bg: Color, alpha: f32) -> Color {
    let a = alpha.clamp(0.0, 1.0);
    Color { r: bg.r + (c.r - bg.r) * a, g: bg.g + (c.g - bg.g) * a, b: bg.b + (c.b - bg.b) * a, a: c.a }
}

/// `a` to `b` by `t` (0..=1), alpha included.
fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: a.a + (b.a - a.a) * t }
}

/// Warm (2900 K) to cool (7000 K), as fractions along the temperature range.
const TEMP_STOPS: [(f32, u32); 5] =
    [(0.0, 0xffb35c), (0.35, 0xffdcae), (0.55, 0xffffff), (0.80, 0xcfdfff), (1.0, 0x9fbfff)];

/// The temperature gradient, each stop faded towards `bg` by `alpha`.
fn temp_stops(bg: Color, alpha: f32) -> Vec<(f32, Color)> {
    TEMP_STOPS.iter().map(|&(t, c)| (t, faded(Color::srgb(c), bg, alpha))).collect()
}

/// Roughly the colour of the light at `frac` along the temperature range.
fn temp_color(frac: f32) -> Color {
    let f = frac.clamp(0.0, 1.0);
    let i = TEMP_STOPS.iter().rposition(|&(t, _)| t <= f).unwrap_or(0).min(TEMP_STOPS.len() - 2);
    let ((t0, c0), (t1, c1)) = (TEMP_STOPS[i], TEMP_STOPS[i + 1]);
    mix(Color::srgb(c0), Color::srgb(c1), (f - t0) / (t1 - t0))
}

static PLUS: Icon = Icon {
    name: "plus",
    view: 16.0,
    body: r#"<path d="M8 2.5v11M2.5 8h11" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" fill="none"/>"#,
};
static REFRESH: Icon = Icon {
    name: "refresh",
    view: 16.0,
    body: r#"<path d="M13.5 8a5.5 5.5 0 1 1-1.6-3.9M13.5 2v3h-3" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};
static CLOSE: Icon = Icon {
    name: "close",
    view: 16.0,
    body: r#"<path d="M4 4l8 8M12 4l-8 8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" fill="none"/>"#,
};
static GEAR: Icon = Icon {
    name: "gear",
    view: 16.0,
    body: r#"<path d="M6.45 3.24L6.74 1.52H9.26L9.55 3.24L10.27 3.54L11.69 2.53L13.47 4.31L12.46 5.73L12.76 6.45L14.48 6.74V9.26L12.76 9.55L12.46 10.27L13.47 11.69L11.69 13.47L10.27 12.46L9.55 12.76L9.26 14.48H6.74L6.45 12.76L5.73 12.46L4.31 13.47L2.53 11.69L3.54 10.27L3.24 9.55L1.52 9.26V6.74L3.24 6.45L3.54 5.73L2.53 4.31L4.31 2.53L5.73 3.54Z" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round" fill="none"/><circle cx="8" cy="8" r="2" stroke="currentColor" stroke-width="1.3" fill="none"/>"#,
};

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{App, AppSpec, Env, Runtime};

    /// A popover over an empty backend whose config lives in its own temp directory.
    fn runtime(name: &str) -> Runtime<Ui> {
        let dir = std::env::temp_dir().join(format!("ecc-ui-test-{name}-{}", std::process::id()));
        let backend = Arc::new(Backend::new(dir.join("lights.json")));
        let handle = App::new(AppSpec::new("t", (WIDTH, 520.0), || (), |_: &(), _| el()))
            .handle()
            .overlay(|| -> (OverlaySpec<Ui>, Ui) { unreachable!() });
        let mut rt = Runtime::new(Ui::new(backend, handle), view, (WIDTH, 520.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    /// The card's top and bottom once everything has come to rest. (`content_height` won't do:
    /// the root fills the window whatever is in it.)
    fn card(rt: &mut Runtime<Ui>) -> (f32, f32) {
        for _ in 0..90 {
            rt.frame(1.0 / 60.0);
        }
        let (_, middle) = rt.find("card").expect("a card");
        if rt.state.edge == ScreenEdge::Top {
            (MARGIN, 2.0 * middle - MARGIN)
        } else {
            (2.0 * middle - (520.0 - MARGIN), 520.0 - MARGIN)
        }
    }

    fn click(rt: &mut Runtime<Ui>, key: &str) {
        // Let anything the last change moved (a footer pushed down by a new row) come to rest.
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key}"));
        // As a mouse would: hovering fades in the row's remove button, which can't be
        // pressed while it is still invisible.
        rt.pointer_move(x, y);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn welcome_switches_change_the_choices_without_applying_them() {
        let mut rt = runtime("welcome");
        assert!(rt.find("setup").is_none());
        rt.update(|s, _| s.setup = Some(Setup::default()));
        rt.frame(1.0 / 60.0);
        click(&mut rt, "setup-start-menu");
        assert_eq!(rt.state.setup, Some(Setup { autostart: true, start_menu: false }));
        click(&mut rt, "setup-autostart");
        assert_eq!(rt.state.setup, Some(Setup { autostart: false, start_menu: false }));
        assert!(rt.find("setup-done").is_some());
        assert!(rt.find("settings-toggle").is_none(), "the welcome holds the settings itself");
    }

    #[test]
    fn gear_swaps_the_lights_for_the_settings_and_back() {
        let mut rt = runtime("settings");
        rt.update(|s, _| demo(s));
        rt.frame(1.0 / 60.0);
        click(&mut rt, "settings-toggle");
        let now = Setup::current();
        assert_eq!(rt.state.settings, Some(now), "shows what Windows has");
        assert!(rt.find("light-A").is_none() && rt.find("add-toggle").is_none());
        assert!(rt.find("settings-autostart").is_some() && rt.find("settings-start-menu").is_some());
        click(&mut rt, "settings-toggle");
        assert!(rt.state.settings.is_none() && rt.find("settings").is_none());
        assert!(rt.find("light-A").is_some());
    }

    #[test]
    fn escape_and_hiding_leave_the_settings() {
        let mut rt = runtime("settings-escape");
        rt.update(|s, tx| {
            s.visible = true;
            toggle_settings(s);
            on_key(s, &KeyEvent::from(Key::Escape), tx);
        });
        assert!(rt.state.settings.is_none() && rt.state.visible, "first Escape leaves settings");
        rt.update(|s, _| {
            toggle_settings(s);
            s.hide();
        });
        assert!(rt.state.settings.is_none(), "the next open shows the lights");
    }

    #[test]
    fn plus_button_opens_the_add_row_focused_and_takes_typing() {
        let mut rt = runtime("add");
        assert!(rt.find("add-ip").is_none());
        click(&mut rt, "add-toggle");
        assert!(rt.state.adding && rt.state.add_ip.focused);
        assert!(rt.find("add-ip").is_some());
        rt.key(KeyEvent::from(Key::Text("10.0.0.5".into())));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.add_ip.text, "10.0.0.5");
        click(&mut rt, "add-toggle");
        assert!(!rt.state.adding && rt.find("add-ip").is_none());
    }

    #[test]
    fn opening_the_add_row_keeps_the_popover_height() {
        // The window fits its content; a height change on Windows flickers as it resizes.
        let mut rt = runtime("add-height");
        rt.update(|s, _| demo(s));
        rt.frame(1.0 / 60.0);
        let before = card(&mut rt);
        rt.update(|s, _| toggle_add_row(s));
        rt.frame(1.0 / 60.0);
        assert!(rt.find("add-ip").is_some());
        assert_eq!(card(&mut rt), before);
    }

    #[test]
    fn scanning_keeps_the_popover_height() {
        for with_lights in [true, false] {
            let mut rt = runtime(if with_lights { "scan-height" } else { "scan-height-empty" });
            if with_lights {
                rt.update(|s, _| demo(s));
            }
            rt.frame(1.0 / 60.0);
            let before = card(&mut rt);
            rt.update(|s, _| s.set_scanning(true));
            rt.frame(1.0 / 60.0);
            assert_eq!(card(&mut rt), before, "started, with_lights: {with_lights}");
            rt.update(|s, _| s.set_scanning(false));
            rt.frame(1.0 / 60.0);
            assert_eq!(card(&mut rt), before, "finished, with_lights: {with_lights}");
        }
    }

    #[test]
    fn escape_leaves_the_add_row_before_closing() {
        let mut rt = runtime("add-escape");
        rt.update(|s, _| {
            s.visible = true;
            toggle_add_row(s);
        });
        rt.frame(1.0 / 60.0);
        rt.update(|s, tx| {
            on_key(s, &KeyEvent::from(Key::Escape), tx);
        });
        assert!(!rt.state.adding && rt.state.visible);
    }

    #[test]
    fn empty_list_shows_the_hint_and_lights_replace_it() {
        let mut rt = runtime("empty");
        assert!(rt.find("empty").is_some());
        rt.update(|s, _| demo(s));
        rt.frame(1.0 / 60.0);
        assert!(rt.find("empty").is_none());
        assert!(rt.find("light-A").is_some() && rt.find("light-C").is_some());
    }

    #[test]
    fn forgetting_a_light_removes_its_card() {
        let mut rt = runtime("remove");
        rt.update(|s, _| demo(s));
        rt.frame(1.0 / 60.0);
        click(&mut rt, "remove-B");
        assert!(rt.state.lights.iter().all(|l| l.id != "B"));
        assert!(rt.find("light-B").is_none() && rt.find("light-A").is_some());
    }

    #[test]
    fn answers_from_the_network_do_not_move_a_value_being_changed() {
        let mut rt = runtime("hold");
        rt.update(|s, _| demo(s));
        rt.frame(0.0);
        let s = &mut rt.state;
        s.dragging = Some("A".into());
        s.lights[0].brightness = 90;
        let mut stale = s.lights.clone();
        stale[0].brightness = 10;
        stale[1].brightness = 77;
        s.set_lights(stale);
        assert_eq!(s.lights[0].brightness, 90, "the dragged light keeps its value");
        assert_eq!(s.lights[1].brightness, 77, "the others take the new one");
    }

    #[test]
    fn a_tray_click_right_after_a_blur_hide_does_not_reopen() {
        let mut rt = runtime("guard");
        let s = &mut rt.state;
        s.visible = true;
        s.hide();
        assert!(!s.visible && s.hidden_at.is_some());
        rt.update(|s, _| s.toggle(None));
        rt.frame(0.0);
        assert!(!rt.state.visible, "the click that blurred the popover only closes it");
    }

    #[test]
    fn popover_sits_above_the_tray_icon_or_below_it() {
        let work = ((0, 0), (2560, 1392));
        let edge = |scale, tray| match place_in(work, scale, tray).1 {
            OverlayPlacement::Edge { edge, margin, align: Align::Start, inset } => (edge, margin, inset),
            other => panic!("{other:?}"),
        };
        // Bottom taskbar: against it, centred on the icon, and kept on the screen.
        assert_eq!(edge(1.0, Some([2000, 1400, 24, 24])), (ScreenEdge::Bottom, 0.0, 1852.0));
        assert_eq!(edge(1.0, Some([2540, 1400, 24, 24])), (ScreenEdge::Bottom, 0.0, 2240.0));
        assert_eq!(edge(2.0, Some([2000, 1400, 48, 48])), (ScreenEdge::Bottom, 0.0, 852.0));
        assert_eq!(edge(1.0, None), (ScreenEdge::Bottom, 0.0, 2240.0));
        let top = place_in(((0, 48), (2560, 1392)), 1.0, Some([2000, 12, 24, 24]));
        assert!(matches!(top, (ScreenEdge::Top, OverlayPlacement::Edge { margin: 0.0, .. })), "{top:?}");
    }

    #[test]
    fn the_card_hangs_from_the_edge_by_the_tray_icon_as_its_height_changes() {
        for edge in [ScreenEdge::Bottom, ScreenEdge::Top] {
            let mut rt = runtime(&format!("hang-{edge:?}"));
            rt.update(|s, _| {
                demo(s);
                s.edge = edge;
            });
            let tall = card(&mut rt);
            let header = |rt: &Runtime<Ui>| rt.find("header").unwrap().1;
            let before = header(&rt);
            rt.update(|s, _| s.lights.truncate(1));
            let short = card(&mut rt);
            assert!(short.1 - short.0 < tall.1 - tall.0 - 100.0, "{edge:?}: {tall:?} {short:?}");
            // The header keeps its place under a top taskbar and comes down over a bottom one.
            let moved = header(&rt) - before;
            let shrunk = (tall.1 - tall.0) - (short.1 - short.0);
            assert!((moved - if edge == ScreenEdge::Top { 0.0 } else { shrunk }).abs() < 1.0, "{edge:?}: {moved} {shrunk}");
        }
    }

    #[test]
    fn a_long_list_scrolls_inside_the_window() {
        let mut rt = runtime("long");
        rt.update(|s, _| {
            demo(s);
            let one = s.lights[0].clone();
            s.lights = (0..12).map(|i| Light { id: format!("L{i}"), ..one.clone() }).collect();
        });
        let (top, _) = card(&mut rt);
        assert!((top - MARGIN).abs() < 1.0, "fills the window and no more: {top}");
    }

    #[test]
    fn kelvin_and_mireds_round_trip_on_every_slider_step() {
        let mut k = KELVIN_MIN;
        while k <= KELVIN_MAX {
            assert_eq!(mired_to_kelvin(kelvin_to_mired(k)), k, "at {k} K");
            k += 50.0;
        }
    }

    #[test]
    fn mireds_clamp_to_the_light_range() {
        assert_eq!(kelvin_to_mired(10_000.0), TEMP_MIN);
        assert_eq!(kelvin_to_mired(1_000.0), TEMP_MAX);
        assert_eq!(mired_to_kelvin(TEMP_MIN), 7000.0);
        assert_eq!(mired_to_kelvin(TEMP_MAX), 2900.0);
    }

    #[test]
    fn state_dot_brightens_with_the_light() {
        let light = |b: u8| {
            let mut l = Light::new("10.0.0.1".into(), 9123, "L".into(), false);
            l.on = true;
            l.reachable = true;
            l.brightness = b;
            l.temperature = 213;
            l
        };
        let sum = |c: Color| c.r + c.g + c.b;
        let [dim, mid, full] = [3, 50, 100].map(|b| view::dot_color(&light(b)));
        assert!(sum(dim) < sum(mid) && sum(mid) < sum(full), "{dim:?} {mid:?} {full:?}");
        // Full brightness is the light's own colour; the dimmest still stands off the card.
        assert_eq!(full, temp_color(kelvin_frac(&light(100))));
        assert!(sum(dim) > sum(Color::srgb(0x1c1c1e)) + 0.1, "{dim:?}");
    }
}
