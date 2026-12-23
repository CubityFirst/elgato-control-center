// Always a windowed (GUI) program: never show a console, even in debug builds.
#![windows_subsystem = "windows"]

mod autostart;
mod backend;
mod install;
mod lights;
mod store;
mod tray_look;
mod ui;

use backend::{Backend, Event};
use rune::{App, AppSpec, OverlayHandle, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx, el};
use std::sync::{Arc, Mutex};
use tray_look::TrayLook;
use ui::Ui;

/// The app itself has no window of its own, only the tray icon and the popover's overlay.
struct Shell {
    popover: OverlayHandle<Ui>,
}

/// Uninstalling asks a running copy to quit through a link (see `install::QUIT_LINK`).
fn on_open_url(_: &mut Shell, url: &str, tx: &mut Tx) {
    if url.eq_ignore_ascii_case(install::QUIT_LINK) {
        tx.quit();
    }
}

/// A second launch of the app shows the popover.
fn on_reopen(s: &mut Shell, _: bool, _: &mut Tx) -> bool {
    s.popover.update(|s, _| s.show(None));
    true
}

/// Adds the popover to `app`. Its state holds its own handle, which exists only once added.
fn add_popover(app: &rune::AppHandle<Shell>, backend: Arc<Backend>, first_run: bool) -> OverlayHandle<Ui> {
    let me = Arc::new(std::sync::OnceLock::new());
    let slot = me.clone();
    let handle = app.overlay(move || {
        let mut ui = Ui::new(backend, me.get().cloned().expect("set below, before the app runs"));
        if first_run {
            ui.setup = Some(ui::Setup::default());
        }
        (ui::overlay(), ui)
    });
    let _ = slot.set(handle.clone());
    handle
}

/// Names this app for single-instance hand-off; a second launch opens the popover instead.
const APP_ID: &str = "local.elgato-control-center";

type TraySlot = Arc<Mutex<Option<Tray>>>;

fn tray_menu() -> Vec<TrayItem> {
    let autostart = autostart::is_enabled();
    vec![
        TrayItem::action("open", "Open"),
        TrayItem::Separator,
        TrayItem::action("all_on", "All lights on"),
        TrayItem::action("all_off", "All lights off"),
        TrayItem::action("rescan", "Rescan network"),
        TrayItem::Separator,
        TrayItem::check("autostart", "Start with Windows", autostart),
        TrayItem::check("start_menu", "Show in Start menu", install::start_menu_enabled()),
        TrayItem::action("quit", "Quit"),
    ]
}

/// Small-icon sizes for 100 % to 300 % display scaling; Rune hands Windows the closest.
const ICON_SIZES: [u32; 7] = [16, 20, 24, 32, 40, 48, 64];

fn tray_icon(look: &TrayLook) -> TrayIcon {
    ICON_SIZES[1..]
        .iter()
        .fold(TrayIcon::rgba(16, 16, look.rgba(16)), |icon, &n| icon.with_rgba(n, n, look.rgba(n)))
}

/// Runs `f` on a new thread; every network operation blocks.
fn background(f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(f);
}

/// `--uninstall`, from Settings > Apps: stop a running copy, remove what setup added, and say
/// so (unless `--quiet`). The exe itself stays; a running program can't delete its own file.
fn uninstall(quiet: bool) {
    let exe = std::env::current_exe().ok();
    if let Some(exe) = &exe {
        let _ = std::process::Command::new(exe).arg(install::QUIT_LINK).status();
    }
    install::uninstall();
    if !quiet {
        let place = exe.map(|p| p.display().to_string()).unwrap_or_else(|| "where you saved it".into());
        let _ = rune::MessageDialog::info("Elgato Control Center has been removed")
            .title("Elgato Control Center")
            .detail(format!(
                "Its Start menu shortcut, startup entry and saved lights are gone. \
                 The program file is still at {place}; delete it whenever you like."
            ))
            .show();
    }
}

fn main() {
    // Headless runs (`--snap`, `--tree`, ...) render the popover only: no tray, no network.
    let headless = rune::is_headless();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--uninstall") {
        uninstall(args.iter().any(|a| a == "--quiet"));
        return;
    }
    if args.iter().any(|a| a.eq_ignore_ascii_case(install::QUIT_LINK)) {
        // Only carries the link to a running copy; never starts the app itself.
        if !headless {
            let _ = rune::single_instance(APP_ID);
        }
        return;
    }
    if !headless && !rune::single_instance(APP_ID) {
        return; // the running copy opens its popover
    }
    install::repair();
    autostart::sync_path();
    let first_run = !headless && install::needs_setup();

    let backend = Arc::new(Backend::new(backend::default_config_path()));

    let spec = AppSpec::<Shell> {
        families: ("Segoe UI", "ui-monospace"),
        ..AppSpec::new("Elgato Lights", (ui::WIDTH, 240.0), || unreachable!(), |_, _| el())
    };
    let app = App::new(spec).windowless().on_reopen(on_reopen).on_open_url(on_open_url);
    let shell = app.handle();
    let handle = add_popover(&shell, backend.clone(), first_run);
    let popover = handle.clone();
    let app = app.init(move || Shell { popover });

    let tray_slot: TraySlot = Arc::new(Mutex::new(None));

    // Model changes reach the tray icon directly and the popover through its handle.
    {
        let ui = handle.clone();
        let tray = tray_slot.clone();
        let shown: Mutex<Option<TrayLook>> = Mutex::new(None);
        backend.listen(move |event| {
            let list = match &event {
                Event::Lights(list) | Event::Wrote(list) => Some(list),
                Event::Scanning(_) => None,
            };
            if let Some(list) = list {
                let look = TrayLook::of(list);
                let mut shown = shown.lock().unwrap();
                if shown.as_ref() != Some(&look) {
                    if let Some(tray) = tray.lock().unwrap().as_ref() {
                        let _ = tray.set_icon(tray_icon(&look));
                        tray.set_tooltip(look.tooltip.clone());
                    }
                    *shown = Some(look);
                }
            }
            match event {
                Event::Lights(list) => ui.update(move |s, _| s.set_lights(list)),
                Event::Scanning(on) => ui.update(move |s, _| s.set_scanning(on)),
                Event::Wrote(_) => {}
            }
        });
    }

    if !headless {
        let ui = handle.clone();
        let b = backend.clone();
        let slot = tray_slot.clone();
        let look = TrayLook::initial();
        let spec = TraySpec::new(APP_ID, "Elgato Lights", tray_icon(&look))
            .tooltip(look.tooltip)
            .menu(tray_menu());
        let tray = Tray::new(spec, move |event| match event {
            TrayEvent::Activate { .. } => {
                let rect = slot.lock().unwrap().as_ref().and_then(Tray::rect);
                ui.update(move |s, _| s.toggle(rect));
            }
            // Settings > Apps > Startup may have changed it since the menu was built.
            TrayEvent::MenuOpened => {
                if let Some(tray) = slot.lock().unwrap().as_ref() {
                    tray.set_menu(tray_menu());
                }
            }
            TrayEvent::Menu(id) => match id.as_str() {
                "open" => {
                    let rect = slot.lock().unwrap().as_ref().and_then(Tray::rect);
                    ui.update(move |s, _| s.show(rect));
                }
                "all_on" => {
                    let b = b.clone();
                    background(move || b.set_all(true));
                }
                "all_off" => {
                    let b = b.clone();
                    background(move || b.set_all(false));
                }
                "rescan" => {
                    let b = b.clone();
                    background(move || b.rescan());
                }
                "start_menu" => {
                    let _ = install::set_start_menu(!install::start_menu_enabled());
                    if let Some(tray) = slot.lock().unwrap().as_ref() {
                        tray.set_menu(tray_menu());
                    }
                }
                "autostart" => {
                    // Read back from the registry rather than trusting the menu's own toggle.
                    let _ = autostart::set_enabled(!autostart::is_enabled());
                    if let Some(tray) = slot.lock().unwrap().as_ref() {
                        tray.set_menu(tray_menu());
                    }
                }
                "quit" => shell.quit(),
                _ => {}
            },
            _ => {}
        });
        match tray {
            Ok(tray) => {
                // First launch: open straight away with the welcome panel, by the new icon.
                if first_run {
                    let rect = tray.rect();
                    handle.update(move |s, _| s.show(rect));
                }
                *tray_slot.lock().unwrap() = Some(tray);
            }
            Err(_) => handle.update(|s, _| s.show(None)), // no notification area: fall back to the popover alone
        }

        // Initial discovery in the background so the tray appears immediately.
        let b = backend.clone();
        background(move || b.rescan());
    }

    app.run();
    drop(tray_slot.lock().unwrap().take());
}
