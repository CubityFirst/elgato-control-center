//! The popover: a dark card of quiet greys, colour only where it says something about the light
//! (its temperature, and the dot that shows it is on and how bright).

use super::*;

mod c {
    use rune::Color;

    pub fn bg2() -> Color {
        Color::srgb(0x2a2a2d)
    }
    pub fn bg() -> Color {
        Color::srgb(0x1c1c1e)
    }
    pub fn line() -> Color {
        Color::srgb(0x333336)
    }
    pub fn text() -> Color {
        Color::srgb(0xf2f2f4)
    }
    pub fn muted() -> Color {
        Color::srgb(0x98989f)
    }
    pub fn track() -> Color {
        Color::srgb(0x3d3d40)
    }
    pub fn thumb() -> Color {
        Color::srgb(0xf5f5f7)
    }
    pub fn error() -> Color {
        Color::srgb(0xff8a80)
    }
}

fn font(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

fn icon_button(key: &str, label: &str, glyph: &'static Icon, spin: bool) -> El {
    let mut g = icon(glyph, 14.0).color(c::muted());
    if spin {
        g = g.looping(LoopSpec::rotation(0.9));
    }
    el().key(key)
        .role("button")
        .label(label)
        .help(label)
        .size(HEADER_ROW_H, HEADER_ROW_H)
        .radius(8.0)
        .center()
        .hover_fill(c::bg2())
        .press_fill(c::line())
        .focus_ring(1.0, 1.0, c::muted())
        .child(g)
}

/// Height of every row the header holds (its buttons, the IP field), so swapping between the
/// title and the add row never moves the rest of the card.
const HEADER_ROW_H: f32 = 28.0;

/// The header row, holding either the title and its buttons or, while adding, the IP field.
fn header(s: &Ui) -> El {
    // Swapping title for IP field is instant: by default what leaves fades out over what came,
    // and the old title and buttons show through the field for a moment.
    let shell = row()
        .key("header")
        .items_center()
        .gap(8.0)
        .pt(12.0)
        .pr(10.0)
        .pb(8.0)
        .child_exit_motion(rune::Anim::INSTANT)
        .child_exit_opacity_motion(rune::Anim::INSTANT);
    if s.adding {
        return shell.pl(12.0).gap(6.0).child(add_row(s));
    }
    if s.settings.is_some() {
        return shell
            .pl(16.0)
            .child(text("Settings").font(font(12.0, 600.0)).color(c::muted()).grow(1.0))
            .child(
                icon_button("settings-toggle", "Close settings", &CLOSE, false).on_press(toggle_settings),
            );
    }
    let (on, total) = on_count(s);
    // A scan is announced in place of the count, not on a line of its own: see HEADER_ROW_H.
    // With no lights the empty state says it instead.
    let count = if s.scanning && !s.lights.is_empty() {
        "Searching…".into()
    } else if total == 0 {
        String::new()
    } else {
        format!("{on} of {total} on")
    };
    let mut buttons = row()
        .gap(2.0)
        .child(icon_button("add-toggle", "Add a light by IP address", &PLUS, false).on_press(toggle_add_row))
        .child(icon_button("rescan", "Rescan network", &REFRESH, s.scanning).on_press(press_rescan));
    // The welcome panel holds the same two switches, and finishing it applies its own choices.
    if s.setup.is_none() {
        buttons = buttons.child(icon_button("settings-toggle", "Settings", &GEAR, false).on_press(toggle_settings));
    }
    shell
        .pl(16.0)
        .child(text("Key Lights").font(font(12.0, 600.0)).color(c::muted()))
        .child(
            text(count)
                .font(font(12.0, 400.0).features("'tnum' 1"))
                .color(c::muted())
                .grow(1.0),
        )
        .child(buttons)
}

fn add_row(s: &Ui) -> El {
    let field = el()
        .key("add-field")
        .grow(1.0)
        .shrink()
        .h(HEADER_ROW_H)
        .px(10.0)
        .radius(8.0)
        .fill(c::bg2())
        .border(1.0, if s.add_ip.focused { c::muted() } else { c::line() })
        .items_center()
        .child(ip_field(s, font(13.0, 400.0), c::text(), c::muted()));
    let button = el()
        .key("add-submit")
        .role("button")
        .label("Add")
        .h(HEADER_ROW_H)
        .px(12.0)
        .radius(8.0)
        .center()
        .fill(c::bg2())
        .border(1.0, c::line())
        .hover_border(c::muted())
        .focus_ring(1.0, 1.0, c::muted())
        .on_press(press_add)
        .child(text("Add").font(font(13.0, 500.0)).color(c::text()));
    let cancel = icon_button("add-toggle", "Cancel adding a light", &CLOSE, false).on_press(toggle_add_row);
    row().key("add-row").grow(1.0).shrink().min_w(0.0).items_center().gap(6.0).child(field).child(button).child(cancel)
}

/// The on/off switch: a light's power, and the first-run choices.
fn switch(key: String, label: &str, on: bool) -> El {
    let knob = el()
        .size(16.0, 16.0)
        .radius(8.0)
        .fill(if on { c::bg() } else { c::thumb() })
        .absolute(if on { 18.0 } else { 2.0 }, 2.0);
    el().key(key)
        .role("switch")
        .label(label)
        .help(label)
        .checked(on)
        .focusable(true)
        .size(36.0, 20.0)
        .radius(10.0)
        .fill(if on { c::thumb() } else { c::track() })
        .focus_ring(1.0, 2.0, c::muted())
        .motion(rune::tok::motion::SNAPPY)
        .child(knob)
}

fn power_switch(l: &Light) -> El {
    switch(format!("power-{}", l.id), "Power", l.on).on_press(toggle_power(&l.id))
}

/// A setting or first-run choice: its name, and a switch for it.
fn choice(key: &str, label: &str, on: bool, press: impl Fn(&mut Ui) + 'static) -> El {
    row()
        .items_center()
        .gap(10.0)
        .child(text(label).font(font(13.0, 400.0)).color(c::text()).grow(1.0))
        .child(switch(key.into(), label, on).on_press(press))
}

/// Changes a first-run choice, without applying it yet.
fn flip_setup(flip: fn(&mut Setup)) -> impl Fn(&mut Ui) + 'static {
    move |s: &mut Ui| {
        if let Some(setup) = s.setup.as_mut() {
            flip(setup);
        }
    }
}

/// Stands in for the lights while open: each switch applies at once.
fn settings_panel(now: Setup) -> El {
    col()
        .key("settings")
        .pt(12.0)
        .px(16.0)
        .pb(16.0)
        .gap(8.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], c::line())
        .child(choice("settings-autostart", "Start with Windows", now.autostart, flip_autostart))
        .child(choice("settings-start-menu", "Show in Start menu", now.start_menu, flip_start_menu))
}

/// Shown until the first launch is set up: what the app is, where it lives, and the two
/// things a real installer would have done.
fn welcome(setup: Setup) -> El {
    let done = el()
        .key("setup-done")
        .role("button")
        .label("Done")
        .h(30.0)
        .px(16.0)
        .radius(8.0)
        .center()
        .fill(c::thumb())
        .hover_fill(Color::srgb(0xdcdce0))
        .focus_ring(1.0, 2.0, c::muted())
        .on_press(|s: &mut Ui| s.finish_setup())
        .child(text("Done").font(font(13.0, 600.0)).color(c::bg()));
    col()
        .key("setup")
        .pt(12.0)
        .px(16.0)
        .pb(16.0)
        .gap(12.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], c::line())
        .child(
            col()
                .gap(4.0)
                .child(text("Welcome").font(font(14.0, 600.0)).color(c::text()))
                .child(
                    text("This lives in the tray. Click its icon whenever you want your lights.")
                        .font(font(12.0, 400.0))
                        .color(c::muted())
                        .wrap(),
                ),
        )
        .child(
            col()
                .gap(8.0)
                .child(choice(
                    "setup-autostart",
                    "Start with Windows",
                    setup.autostart,
                    flip_setup(|s| s.autostart = !s.autostart),
                ))
                .child(choice(
                    "setup-start-menu",
                    "Add to Start menu",
                    setup.start_menu,
                    flip_setup(|s| s.start_menu = !s.start_menu),
                )),
        )
        .child(
            row()
                .items_center()
                .gap(12.0)
                .child(
                    text("Windows hides new tray icons: drag this one onto the taskbar.")
                        .font(font(11.0, 400.0))
                        .color(c::muted())
                        .wrap()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .child(done),
        )
}

const KNOB: f32 = 16.0;
const HIT_H: f32 = 20.0;
const BAR_H: f32 = 4.0;

/// A gradient track with a ringed knob, everything faded towards the card by `fade` but opaque,
/// so a dimmed knob still hides the track under it.
fn track(frac: f32, stops: &[(f32, Color)], fade: f32) -> El {
    let f = |col: Color| faded(col, c::bg(), fade);
    let knob = el()
        .grid_place(1, 1, 0, 1)
        .size(KNOB, KNOB)
        .mt((HIT_H - KNOB) * 0.5)
        .radius(KNOB * 0.5)
        .fill(f(c::muted()))
        .center()
        .child(
            el().size(KNOB - 2.0, KNOB - 2.0)
                .radius((KNOB - 2.0) * 0.5)
                .fill(c::bg())
                .center()
                .child(el().size(KNOB - 6.0, KNOB - 6.0).radius((KNOB - 6.0) * 0.5).fill(f(c::thumb()))),
        );
    knob_grid(frac, KNOB)
        .h(HIT_H)
        .child(
            el().grid_place(0, 3, 0, 1)
                .h(BAR_H)
                .mt((HIT_H - BAR_H) * 0.5)
                .radius(BAR_H * 0.5)
                .linear_gradient(std::f32::consts::FRAC_PI_2, stops),
        )
        .child(knob)
        .focus_ring(1.0, 2.0, c::muted())
}

fn control_row(label: &str, slider: El, value: String, fade: f32) -> El {
    let muted = faded(c::muted(), c::bg(), fade.max(0.6));
    row()
        .items_center()
        .gap(10.0)
        .mt(4.0)
        .child(text(label).font(font(11.0, 400.0)).color(muted).w(76.0))
        .child(slider)
        .child(
            text(value)
                .font(font(11.0, 400.0).features("'tnum' 1"))
                .color(muted)
                .w(48.0)
                .align(rune::Align::End),
        )
}

/// How strongly the dot shows at the lowest brightness, so a dim light still reads as on.
const DOT_MIN_ALPHA: f32 = 0.35;

/// The dot of a light that is on: the light's own colour, as bright as the light is.
pub(super) fn dot_color(l: &Light) -> Color {
    let glow = DOT_MIN_ALPHA + (1.0 - DOT_MIN_ALPHA) * brightness_frac(l).clamp(0.0, 1.0);
    faded(temp_color(kelvin_frac(l)), c::bg(), glow)
}

/// On: a dot in the light's own colour, as bright as the light is. Off: an empty ring.
/// Offline: nothing.
fn state_dot(l: &Light) -> El {
    let dot = el().size(8.0, 8.0).radius(4.0);
    if !l.reachable {
        dot
    } else if l.on {
        dot.fill(dot_color(l))
    } else {
        dot.border(1.5, c::muted())
    }
}

fn light_card(l: &Light) -> El {
    let sub = detail_line(l);
    let remove = el()
        .key(format!("remove-{}", l.id))
        .role("button")
        .label("Forget this light")
        .help("Forget this light")
        .size(18.0, 18.0)
        .radius(4.0)
        .center()
        .hover_fill(c::bg2())
        .focus_ring(1.0, 1.0, c::muted())
        .group_opacity(0.0, 1.0)
        .on_press(forget(&l.id))
        .child(icon(&CLOSE, 10.0).color(c::muted()));
    let title = row()
        .items_center()
        .gap(8.0)
        .child(state_dot(l))
        .child(text(display_name(l)).font(font(14.0, 600.0)).color(c::text()).truncate());
    let meta = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(title)
        .child(
            row()
                .items_center()
                .gap(4.0)
                .pl(16.0)
                .child(text(sub).font(font(11.0, 400.0)).color(c::muted()).truncate())
                .child(remove),
        );

    let fade = if !l.reachable {
        0.3
    } else if !l.on {
        0.5
    } else {
        1.0
    };
    let grey = [(0.0, faded(Color::srgb(0x4a4a4e), c::bg(), fade)), (1.0, faded(Color::srgb(0xe8e8ec), c::bg(), fade))];
    let bri = brightness_slider(l, KNOB, track(brightness_frac(l), &grey, fade));
    let temp = temperature_slider(l, KNOB, track(kelvin_frac(l), &temp_stops(c::bg(), fade), fade));
    let controls = col()
        .child(control_row("Brightness", bri, format!("{}%", l.brightness), fade))
        .child(control_row("Temperature", temp, format!("{} K", kelvin_of(l)), fade));

    col()
        .key(format!("light-{}", l.id))
        .hover_group()
        .pt(12.0)
        .px(16.0)
        .pb(12.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], c::line())
        .child(row().items_center().gap(10.0).mb(8.0).child(meta).child(power_switch(l)))
        .child(controls)
}

static BULB: Icon = Icon {
    name: "bulb",
    view: 16.0,
    body: r#"<path d="M5.5 11.2C4.3 10.3 3.5 8.9 3.5 7.3a4.5 4.5 0 0 1 9 0c0 1.6-.8 3-2 3.9v1.3H5.5z" stroke="currentColor" stroke-width="1.1" stroke-linejoin="round" fill="none"/><path d="M6 14.5h4" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" fill="none"/>"#,
};

/// Stands in for the lights while there are none. A scan changes only its title, so starting
/// or finishing one never changes the height of the card.
fn empty_state(scanning: bool) -> El {
    let title = if scanning { "Searching the network…" } else { "No lights found" };
    col()
        .key("empty")
        .items_center()
        .gap(4.0)
        .pt(24.0)
        .px(24.0)
        .pb(28.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], c::line())
        .child(icon(&BULB, 32.0).color(c::muted()).mb(8.0))
        .child(text(title).font(font(14.0, 600.0)).color(c::text()))
        .child(
            text("Make sure the light is on the same network, then rescan or add it by IP.")
                .font(font(12.0, 400.0))
                .color(c::muted())
                .wrap()
                .align(rune::Align::Center),
        )
}

fn status(t: &str, err: bool) -> El {
    text(t)
        .key("status")
        .font(font(12.0, 400.0))
        .color(if err { c::error() } else { c::muted() })
        .wrap()
        .px(16.0)
        .pb(8.0)
}

pub fn view(s: &Ui, _: &mut Cx<Ui>) -> El {
    let mut card = col()
        .key("card")
        .w_full()
        .max_h(CARD_MAX_H)
        .min_h(0.0)
        .fill(c::bg())
        .border(1.0, c::line())
        .radius(12.0)
        .clip_rounded(12.0)
        .shadow(1.0, 3.0, Color::BLACK.alpha(0.4))
        .shadow(8.0, 24.0, Color::BLACK.alpha(0.45))
        // Swapping the lights for the settings is instant, as in the header: a fading light card
        // would show through the settings for a moment.
        .child_exit_motion(rune::Anim::INSTANT)
        .child_exit_opacity_motion(rune::Anim::INSTANT)
        .child(header(s));
    if let Some(now) = s.settings {
        if let Some((t, err)) = &s.status {
            card = card.child(status(t, *err));
        }
        return root(s, card.child(settings_panel(now)));
    }
    if let Some(setup) = s.setup {
        card = card.child(welcome(setup));
    }
    if let Some((t, err)) = &s.status {
        card = card.child(status(t, *err));
    }
    if !s.lights.is_empty() {
        let list = s.lights.iter().fold(col().key("lights"), |c, l| c.child(light_card(l)));
        card = card.child(list.scroll(ScrollSpec::default()).shrink().min_h(0.0));
    } else {
        card = card.child(empty_state(s.scanning));
    }
    root(s, card)
}

/// The whole window: transparent around the card, which hangs from the edge by the tray icon.
fn root(s: &Ui, card: El) -> El {
    let window = col().key("root").w_full().h_full().padding(MARGIN);
    if s.edge == ScreenEdge::Top { window } else { window.justify_end() }.child(card.shrink())
}
