//! Installing for the current user without admin rights. The setup file is
//! wisp.exe itself under the name wisp-setup.exe (or run with --install), so
//! the installer adds nothing to the download.

use std::path::{Path, PathBuf};

use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Shell::{FOLDERID_Programs, FOLDERID_UserProgramFiles};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::util::{known_folder, wide};

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Wisp";
const REPO_URL: &str = "https://github.com/gege010/wisp-island";

/// True when this file is the setup download.
pub fn is_setup_exe() -> bool {
    super::util::exe_path()
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase().starts_with("wisp-setup"))
        .unwrap_or(false)
}

pub fn install_dir() -> Option<PathBuf> {
    // The per-user programs folder may not exist yet on a fresh account, and
    // then the known-folder lookup fails; fall back to its usual place.
    known_folder(&FOLDERID_UserProgramFiles)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("Programs")))
        .map(|p| p.join("Wisp"))
}

fn shortcut_path() -> Option<PathBuf> {
    known_folder(&FOLDERID_Programs).map(|p| p.join("Wisp.lnk"))
}

fn indonesian() -> bool {
    // Primary language id 0x21 is Indonesian.
    unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() & 0x3ff == 0x21 }
}

fn t(en: &'static str, id: &'static str) -> &'static str {
    if indonesian() { id } else { en }
}

/// Asks the running island to quit and waits until it has.
fn stop_running() {
    if !super::signal_running(super::Signal::Quit) {
        return;
    }
    for _ in 0..80 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if super::running_window().is_null() {
            break;
        }
    }
    // Give the process a moment to release its files and lock.
    std::thread::sleep(std::time::Duration::from_millis(400));
}

/// Shows the install question. Returns None if cancelled, or the autostart choice.
fn ask_install(dir: &Path, upgrade: bool, autostart: bool) -> Option<bool> {
    let title = wide("Wisp");
    let main = wide(&if upgrade {
        format!("{} {}", t("Update Wisp to", "Perbarui Wisp ke"), env!("CARGO_PKG_VERSION"))
    } else {
        format!("{} {}", t("Install Wisp", "Pasang Wisp"), env!("CARGO_PKG_VERSION"))
    });
    let content = wide(&format!(
        "{}\n{}",
        t("Installs for your account only. No admin rights needed.", "Dipasang untuk akunmu saja, tanpa izin admin."),
        dir.display()
    ));
    let verify = wide(t("Start with Windows", "Mulai bersama Windows"));
    let go = wide(if upgrade { t("Update", "Perbarui") } else { t("Install", "Pasang") });
    let buttons = [TASKDIALOG_BUTTON { nButtonID: 100, pszButtonText: go.as_ptr() }];
    let mut cfg = TASKDIALOGCONFIG {
        cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
        hInstance: unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) },
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | if autostart { TDF_VERIFICATION_FLAG_CHECKED } else { 0 },
        dwCommonButtons: TDCBF_CANCEL_BUTTON,
        pszWindowTitle: title.as_ptr(),
        pszMainInstruction: main.as_ptr(),
        pszContent: content.as_ptr(),
        cButtons: 1,
        pButtons: buttons.as_ptr(),
        nDefaultButton: 100,
        pszVerificationText: verify.as_ptr(),
        ..Default::default()
    };
    cfg.Anonymous1.pszMainIcon = 1 as _;
    let (mut pressed, mut checked) = (0i32, 0);
    let hr = unsafe { TaskDialogIndirect(&cfg, &mut pressed, std::ptr::null_mut(), &mut checked) };
    if hr < 0 {
        // No themed dialog available: fall back to a plain question.
        let text = wide(&format!("{}?", String::from_utf16_lossy(&main[..main.len() - 1])));
        let r = unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OKCANCEL | MB_ICONQUESTION) };
        return (r == IDOK).then_some(autostart);
    }
    (pressed == 100).then_some(checked != 0)
}

fn message(text: &str, error: bool) {
    let (t, title) = (wide(text), wide("Wisp"));
    unsafe {
        MessageBoxW(std::ptr::null_mut(), t.as_ptr(), title.as_ptr(), MB_OK | if error { MB_ICONERROR } else { MB_ICONINFORMATION });
    }
}

fn set_string(key: HKEY, name: &str, value: &str) {
    let (n, v) = (wide(name), wide(value));
    unsafe {
        RegSetValueExW(key, n.as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32);
    }
}

fn set_dword(key: HKEY, name: &str, value: u32) {
    let n = wide(name);
    unsafe {
        RegSetValueExW(key, n.as_ptr(), 0, REG_DWORD, &value as *const u32 as *const u8, 4);
    }
}

/// The entry that makes Wisp show in Settings > Apps with an Uninstall button.
fn register_uninstall(exe: &Path, dir: &Path) -> bool {
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        let path = wide(UNINSTALL_KEY);
        if RegCreateKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, std::ptr::null(), 0, KEY_SET_VALUE, std::ptr::null(), &mut key, std::ptr::null_mut()) != 0 {
            return false;
        }
        let e = exe.display().to_string();
        set_string(key, "DisplayName", "Wisp");
        set_string(key, "DisplayVersion", env!("CARGO_PKG_VERSION"));
        set_string(key, "Publisher", "gege010");
        set_string(key, "DisplayIcon", &e);
        set_string(key, "InstallLocation", &dir.display().to_string());
        set_string(key, "UninstallString", &format!("\"{e}\" --uninstall"));
        set_string(key, "QuietUninstallString", &format!("\"{e}\" --uninstall --quiet"));
        set_string(key, "URLInfoAbout", REPO_URL);
        let kb = std::fs::metadata(exe).map(|m| (m.len() / 1024) as u32).unwrap_or(0);
        set_dword(key, "EstimatedSize", kb);
        set_dword(key, "NoModify", 1);
        set_dword(key, "NoRepair", 1);
        RegCloseKey(key);
        true
    }
}

fn create_shortcut(lnk: &Path, exe: &Path) -> Result<(), String> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface, PCWSTR};
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let target = HSTRING::from(exe.as_os_str());
        link.SetPath(PCWSTR(target.as_ptr())).map_err(|e| e.to_string())?;
        if let Some(d) = exe.parent() {
            let wd = HSTRING::from(d.as_os_str());
            let _ = link.SetWorkingDirectory(PCWSTR(wd.as_ptr()));
        }
        let desc = HSTRING::from("Wisp");
        let _ = link.SetDescription(PCWSTR(desc.as_ptr()));
        let file: IPersistFile = link.cast().map_err(|e| e.to_string())?;
        let out = HSTRING::from(lnk.as_os_str());
        file.Save(PCWSTR(out.as_ptr()), true).map_err(|e| e.to_string())
    }
}

fn com_init() {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
    }
}

/// Keeps the Apps entry's version right after the Update button replaced an
/// installed copy. Does nothing for a portable copy.
pub fn refresh_entry() {
    let Some(dir) = install_dir() else { return };
    let exe = dir.join("wisp.exe");
    let me = super::util::exe_path();
    if std::fs::canonicalize(&me).ok().is_some_and(|m| std::fs::canonicalize(&exe).ok() == Some(m)) {
        register_uninstall(&exe, &dir);
    }
}

/// The names for replaced copies. An agent keeps the version it started with
/// open for as long as its session lasts, so there can be several.
fn old_copies(dir: &Path) -> impl Iterator<Item = PathBuf> {
    let dir = dir.to_path_buf();
    (1..=20).map(move |n| dir.join(if n == 1 { "wisp.old.exe".into() } else { format!("wisp.old{n}.exe") }))
}

/// Removes the replaced copies that nothing uses any more.
pub fn clean_old(dir: &Path) {
    old_copies(dir).for_each(|f| {
        let _ = std::fs::remove_file(f);
    });
}

/// Moves a program that may be running to a free name beside it; Windows
/// allows renaming it. Returns the new name.
pub fn set_aside(exe: &Path) -> std::io::Result<PathBuf> {
    let dir = exe.parent().unwrap_or(Path::new("."));
    clean_old(dir);
    let mut last = std::io::Error::from(std::io::ErrorKind::AlreadyExists);
    for old in old_copies(dir).filter(|f| !f.exists()) {
        match std::fs::rename(exe, &old) {
            Ok(()) => return Ok(old),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Copies this exe into the per-user programs folder and registers it.
/// `autostart` None keeps the current choice (or asks, without --quiet).
pub fn install(quiet: bool, autostart: Option<bool>, launch: bool) -> Result<(), String> {
    com_init();
    let dir = install_dir().ok_or("Could not find the per-user programs folder")?;
    let exe = dir.join("wisp.exe");
    let upgrade = exe.is_file();
    let current = super::shell::autostart_enabled() || !upgrade;
    let start = match (quiet, autostart) {
        (true, Some(a)) => a,
        (true, None) => current,
        (false, a) => match ask_install(&dir, upgrade, a.unwrap_or(current)) {
            Some(a) => a,
            None => return Ok(()),
        },
    };
    let result = (|| -> Result<(), String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        stop_running();
        let me = super::util::exe_path();
        let same = std::fs::canonicalize(&me).ok() == std::fs::canonicalize(&exe).ok();
        if !same {
            // A copy that is still locked is moved aside first.
            let mut copied = std::fs::copy(&me, &exe).is_ok();
            if !copied {
                if let Ok(old) = set_aside(&exe) {
                    copied = std::fs::copy(&me, &exe).is_ok();
                    if !copied {
                        let _ = std::fs::remove_file(&exe);
                        let _ = std::fs::rename(&old, &exe);
                    }
                }
            }
            if !copied {
                return Err(format!("{} {}", t("Could not write", "Tidak bisa menulis"), exe.display()));
            }
        }
        if let Some(lnk) = shortcut_path() {
            create_shortcut(&lnk, &exe)?;
        }
        if !register_uninstall(&exe, &dir) {
            return Err(t("Could not add Wisp to Settings > Apps", "Tidak bisa menambahkan Wisp ke Pengaturan > Aplikasi").into());
        }
        super::shell::set_autostart(start, &exe);
        Ok(())
    })();
    match result {
        Ok(()) => {
            if launch || !quiet {
                let _ = std::process::Command::new(&exe).arg("--relaunch").spawn();
            }
            Ok(())
        }
        Err(e) => {
            if !quiet {
                message(&e, true);
            }
            Err(e)
        }
    }
}

/// Removes the installed copy, its shortcut and registry entries. Settings and
/// received files in %LOCALAPPDATA%\Wisp are kept.
pub fn uninstall(quiet: bool) -> Result<(), String> {
    com_init();
    if !quiet {
        let q = wide(t(
            "Remove Wisp from this computer?\n\nYour settings and received files stay in %LOCALAPPDATA%\\Wisp.",
            "Hapus Wisp dari komputer ini?\n\nPengaturan dan file yang diterima tetap ada di %LOCALAPPDATA%\\Wisp.",
        ));
        let title = wide("Wisp");
        if unsafe { MessageBoxW(std::ptr::null_mut(), q.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONQUESTION) } != IDYES {
            return Ok(());
        }
    }
    stop_running();
    let dir = install_dir().ok_or("Could not find the per-user programs folder")?;
    let exe = dir.join("wisp.exe");
    let _ = super::shell::set_autostart(false, &exe);
    if let Some(lnk) = shortcut_path() {
        let _ = std::fs::remove_file(lnk);
    }
    unsafe {
        let k = wide(UNINSTALL_KEY);
        RegDeleteTreeW(HKEY_CURRENT_USER, k.as_ptr());
        let parent = wide(r"Software\Microsoft\Windows\CurrentVersion\Uninstall");
        let mut key: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, parent.as_ptr(), 0, KEY_WRITE, &mut key) == 0 {
            let name = wide("Wisp");
            RegDeleteKeyW(key, name.as_ptr());
            RegCloseKey(key);
        }
    }
    // This exe may be the installed one, which cannot delete itself while it
    // runs, so a hidden shell removes the known files after we exit.
    let files: Vec<String> = ["wisp.exe", "wisp.old*.exe", "wisp.new.exe"].iter().map(|f| format!("\"{}\"", dir.join(f).display())).collect();
    let script = format!("ping 127.0.0.1 -n 3 > nul & del /f /q {} & rmdir \"{}\"", files.join(" "), dir.display());
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd.exe").args(["/d", "/c"]).raw_arg(&script).creation_flags(0x0800_0000).spawn();
    }
    if !quiet {
        message(t("Wisp has been removed.", "Wisp sudah dihapus."), false);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    /// Copies that are still open, as a running program is, do not stop the
    /// next update.
    #[test]
    fn several_old_copies_may_be_in_use() {
        let dir = std::env::temp_dir().join(format!("wisp-aside-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("wisp.exe");
        let mut held = Vec::new();
        for n in 0..4 {
            std::fs::write(&exe, [n]).unwrap();
            let old = set_aside(&exe).unwrap();
            assert!(!exe.exists());
            // Shares reading only, so it cannot be deleted or renamed.
            held.push(std::fs::OpenOptions::new().read(true).share_mode(1).open(old).unwrap());
        }
        clean_old(&dir);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 4);
        drop(held);
        clean_old(&dir);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir(&dir);
    }
}
