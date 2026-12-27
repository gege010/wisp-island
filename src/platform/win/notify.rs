//! Banners of other apps, read from Windows' own list of notifications. Only
//! runs while the person has turned it on, and needs their consent in Windows.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use windows::Foundation::Size;
use windows::Storage::Streams::DataReader;
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus as Access};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

pub struct Banner {
    pub app: String,
    pub title: String,
    pub body: String,
    pub icon: Option<(u32, u32, Vec<u8>)>,
}

#[derive(Default)]
pub struct Out {
    pub banners: Vec<Banner>,
    /// Windows does not let Wisp read them.
    pub refused: bool,
}

pub struct Listener {
    on: Arc<AtomicBool>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.on.store(false, Ordering::Relaxed);
    }
}

impl Listener {
    pub fn start(hwnd: usize, msg: u32, out: Arc<Mutex<Out>>) -> Self {
        let on = Arc::new(AtomicBool::new(true));
        let run = on.clone();
        let _ = std::thread::Builder::new().name("wisp-banners".into()).stack_size(256 * 1024).spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            if watch(hwnd, msg, &out, &run).is_err() && run.load(Ordering::Relaxed) {
                if let Ok(mut o) = out.lock() {
                    o.refused = true;
                }
                super::util::post(hwnd as _, msg, 0, 0);
            }
        });
        Self { on }
    }
}

fn watch(hwnd: usize, msg: u32, out: &Mutex<Out>, on: &AtomicBool) -> windows::core::Result<()> {
    let refused = || windows::core::Error::from(windows::Win32::Foundation::E_ACCESSDENIED);
    let l = UserNotificationListener::Current()?;
    if l.GetAccessStatus()? != Access::Allowed && l.RequestAccessAsync()?.get()? != Access::Allowed {
        return Err(refused());
    }
    let list = || -> windows::core::Result<Vec<UserNotification>> {
        let v = l.GetNotificationsAsync(NotificationKinds::Toast)?.get()?;
        (0..v.Size()?).map(|i| v.GetAt(i)).collect()
    };
    let ids = |v: &[UserNotification]| v.iter().filter_map(|n| n.Id().ok()).collect::<Vec<u32>>();
    let mut seen = ids(&list()?);
    while on.load(Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        // Windows sometimes fails for a moment, for example while it locks.
        let Ok(now) = list() else { continue };
        let fresh: Vec<Banner> = now.iter().filter(|n| n.Id().is_ok_and(|i| !seen.contains(&i))).filter_map(read).take(4).collect();
        seen = ids(&now);
        if !fresh.is_empty() && on.load(Ordering::Relaxed) {
            if let Ok(mut o) = out.lock() {
                o.banners.extend(fresh);
            }
            super::util::post(hwnd as _, msg, 0, 0);
        }
    }
    Ok(())
}

fn read(n: &UserNotification) -> Option<Banner> {
    let info = n.AppInfo().and_then(|a| a.DisplayInfo()).ok();
    let app = info.as_ref().and_then(|i| i.DisplayName().ok()).map(|s| s.to_string_lossy()).unwrap_or_default();
    let texts = n.Notification().ok()?.Visual().ok()?.GetBinding(&KnownNotificationBindings::ToastGeneric().ok()?).ok()?.GetTextElements().ok()?;
    let mut lines = (0..texts.Size().ok()?).filter_map(|i| texts.GetAt(i).ok()?.Text().ok()).map(|t| t.to_string_lossy()).filter(|t| !t.trim().is_empty());
    let title = lines.next()?;
    let body = lines.collect::<Vec<_>>().join(" ").chars().take(400).collect();
    let icon = info.and_then(|i| {
        let s = i.GetLogo(Size { Width: 48.0, Height: 48.0 }).ok()?.OpenReadAsync().ok()?.get().ok()?;
        let len = s.Size().ok()?.min(512 * 1024) as u32;
        let r = DataReader::CreateDataReader(&s).ok()?;
        r.LoadAsync(len).ok()?.get().ok()?;
        let mut b = vec![0u8; r.UnconsumedBufferLength().ok()? as usize];
        r.ReadBytes(&mut b).ok()?;
        super::wic::decode_square(&b, 56)
    });
    Some(Banner { app, title: title.chars().take(120).collect(), body, icon })
}
