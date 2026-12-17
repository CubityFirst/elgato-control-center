//! Installing without an installer: the exe stays wherever it was put, and registers itself
//! with Windows from there, as Snapr does. Setting it up (the first-run panel) writes an entry
//! in Settings > Apps whose uninstall command is this exe with `--uninstall`, and optionally a
//! Start menu shortcut. Nothing needs admin rights; everything lives under the current user.
//!
//! That Settings entry doubles as the record that setup is done, and names the copy that owns
//! the registrations. Another copy (a dev build, a second download) leaves them alone unless
//! the owner has gone missing, in which case it takes over: that is how a moved exe keeps
//! working.

/// What uninstalling tells a running copy, through Rune's single-instance link forwarding.
pub const QUIT_LINK: &str = "elgato-control-center://quit";

#[cfg(windows)]
mod imp {
    use std::path::{Path, PathBuf};
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\local.elgato-control-center";
    const NAME: &str = "Elgato Control Center";

    fn exe() -> Option<PathBuf> {
        std::env::current_exe().ok()
    }

    fn shortcut() -> Option<PathBuf> {
        let appdata = std::env::var_os("APPDATA")?;
        Some(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs").join(format!("{NAME}.lnk")))
    }

    /// The exe that owns the registrations, if setup has been done.
    fn owner() -> Option<PathBuf> {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(UNINSTALL)
            .and_then(|k| k.get_value::<String, _>("Exe"))
            .ok()
            .map(PathBuf::from)
    }

    fn is_this(p: &Path) -> bool {
        exe().is_some_and(|e| e.as_os_str().eq_ignore_ascii_case(p.as_os_str()))
    }

    /// Whether this launch should show the first-run setup: nothing has been set up yet.
    pub fn needs_setup() -> bool {
        owner().is_none()
    }

    /// Whether this copy may change the registrations: it owns them, or nobody does.
    fn may_register() -> bool {
        owner().is_none_or(|p| is_this(&p))
    }

    pub fn start_menu_enabled() -> bool {
        shortcut().is_some_and(|p| p.exists())
    }

    pub fn set_start_menu(on: bool) -> std::io::Result<()> {
        let path = shortcut().ok_or(std::io::ErrorKind::NotFound)?;
        if !on {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let exe = exe().ok_or(std::io::ErrorKind::NotFound)?;
        let mut link = mslnk::ShellLink::new(&exe).map_err(std::io::Error::other)?;
        link.set_name(Some("Control your Elgato Key Lights from the tray".into()));
        link.set_working_dir(exe.parent().map(|d| d.display().to_string()));
        link.set_icon_location(Some(exe.display().to_string()));
        link.create_lnk(&path).map_err(std::io::Error::other)
    }

    /// Records this exe in Settings > Apps, and as the copy that owns the registrations.
    pub fn register() -> std::io::Result<()> {
        let exe = exe().ok_or(std::io::ErrorKind::NotFound)?;
        let dir = exe.parent().map(|d| d.display().to_string()).unwrap_or_default();
        let size_kb = std::fs::metadata(&exe).map(|m| (m.len() / 1024) as u32).unwrap_or(0);
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(UNINSTALL)?;
        k.set_value("DisplayName", &NAME)?;
        k.set_value("DisplayVersion", &env!("CARGO_PKG_VERSION"))?;
        k.set_value("Publisher", &"CubityFirst")?;
        k.set_value("DisplayIcon", &format!("\"{}\",0", exe.display()))?;
        k.set_value("InstallLocation", &dir)?;
        k.set_value("UninstallString", &format!("\"{}\" --uninstall", exe.display()))?;
        k.set_value("QuietUninstallString", &format!("\"{}\" --uninstall --quiet", exe.display()))?;
        k.set_value("EstimatedSize", &size_kb)?;
        k.set_value("NoModify", &1u32)?;
        k.set_value("NoRepair", &1u32)?;
        k.set_value("Exe", &exe.display().to_string())?;
        Ok(())
    }

    /// At launch: when the registered copy has been moved or deleted, this one takes over.
    /// A different copy that still exists keeps them: running a second build changes nothing.
    pub fn repair() {
        let Some(owner) = owner() else { return };
        if is_this(&owner) || owner.exists() {
            return;
        }
        let _ = register();
        if start_menu_enabled() {
            let _ = set_start_menu(true);
        }
        // The startup entry repairs itself the same way: `autostart::sync_path`.
    }

    /// Applies the first-run choices.
    pub fn set_up(autostart: bool, start_menu: bool) -> std::io::Result<()> {
        if !may_register() {
            return Ok(());
        }
        register()?;
        crate::autostart::set_enabled(autostart)?;
        set_start_menu(start_menu)
    }

    /// Removes every trace but the exe itself (a running program can't delete its own file):
    /// startup entry, shortcut, Settings entry and the saved lights.
    pub fn uninstall() {
        let _ = crate::autostart::set_enabled(false);
        let _ = set_start_menu(false);
        if let Ok(k) = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Uninstall", KEY_SET_VALUE)
        {
            let _ = k.delete_subkey_all("local.elgato-control-center");
        }
        // Only the file this app writes, and its folder if that leaves it empty.
        let saved = crate::backend::default_config_path();
        let _ = std::fs::remove_file(&saved);
        if let Some(dir) = saved.parent() {
            let _ = std::fs::remove_dir(dir);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn needs_setup() -> bool {
        false
    }
    pub fn start_menu_enabled() -> bool {
        false
    }
    pub fn set_start_menu(_on: bool) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    pub fn repair() {}
    pub fn set_up(_autostart: bool, _start_menu: bool) -> std::io::Result<()> {
        Ok(())
    }
    pub fn uninstall() {}
}

pub use imp::*;
