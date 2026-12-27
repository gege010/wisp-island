//! Files dragged onto the island land on the shelf; things on the shelf and in
//! the clipboard history can be dragged out into any app.

use std::cell::Cell;
use std::path::PathBuf;

use windows::Win32::Foundation::{HGLOBAL, HWND, POINTL};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{BHID_DataObject, Common::ITEMIDLIST, ILFree, SHCreateDataObject, SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHParseDisplayName};
use windows::core::{HSTRING, implement};

const CF_UNICODETEXT: u16 = 13;
const CF_HDROP: u16 = 15;

thread_local! {
    /// Something is being dragged out of Wisp itself.
    static OURS: Cell<bool> = const { Cell::new(false) };
}

pub enum Dropped {
    Files(Vec<PathBuf>),
    Text(String),
}

#[implement(IDropTarget)]
struct Target;

fn wants(data: &IDataObject, fmt: u16) -> Option<STGMEDIUM> {
    let f = FORMATETC { cfFormat: fmt, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    unsafe { data.GetData(&f).ok() }
}

fn read(data: &IDataObject) -> Option<Dropped> {
    unsafe {
        if let Some(mut m) = wants(data, CF_HDROP) {
            let files = super::clipboard::dropped(m.u.hGlobal.0 as _);
            ReleaseStgMedium(&mut m);
            return (!files.is_empty()).then_some(Dropped::Files(files));
        }
        let mut m = wants(data, CF_UNICODETEXT)?;
        let h = m.u.hGlobal;
        let p = GlobalLock(h) as *const u16;
        let text = (!p.is_null()).then(|| {
            let t = super::util::from_wide_buf(std::slice::from_raw_parts(p, (GlobalSize(h) / 2).min(100_000)));
            let _ = GlobalUnlock(h);
            t
        });
        ReleaseStgMedium(&mut m);
        text.filter(|t| !t.trim().is_empty()).map(Dropped::Text)
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Option<&IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let n = match data.filter(|_| !OURS.get()).and_then(read) {
            Some(Dropped::Files(f)) => f.len(),
            Some(Dropped::Text(_)) => 1,
            None => 0,
        };
        super::on_drag((n > 0).then_some(n));
        unsafe { *effect = if n > 0 { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        unsafe { *effect = if super::dragging() { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
        Ok(())
    }
    fn DragLeave(&self) -> windows::core::Result<()> {
        super::on_drag(None);
        Ok(())
    }
    fn Drop(&self, data: Option<&IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let got = data.filter(|_| super::dragging()).and_then(read);
        unsafe { *effect = if got.is_some() { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
        super::on_drag(None);
        if let Some(d) = got {
            super::on_drop(d);
        }
        Ok(())
    }
}

pub fn register(hwnd: usize) {
    unsafe {
        let _ = OleInitialize(None);
        let t: IDropTarget = Target.into();
        let _ = RegisterDragDrop(HWND(hwnd as *mut _), &t);
    }
}

pub fn unregister(hwnd: usize) {
    unsafe {
        let _ = RevokeDragDrop(HWND(hwnd as *mut _));
    }
}

fn files_object(files: &[PathBuf]) -> Option<IDataObject> {
    unsafe {
        let mut ids: Vec<*const ITEMIDLIST> = Vec::new();
        for f in files.iter().filter(|f| f.exists()) {
            let mut id = std::ptr::null_mut();
            if SHParseDisplayName(&HSTRING::from(f.as_os_str()), None, &mut id, 0, None).is_ok() && !id.is_null() {
                ids.push(id);
            }
        }
        let out = if ids.is_empty() { None } else { SHCreateShellItemArrayFromIDLists(&ids).ok().and_then(|a| a.BindToHandler(None, &BHID_DataObject).ok()) };
        for id in ids {
            ILFree(Some(id));
        }
        out
    }
}

fn text_object(text: &str) -> Option<IDataObject> {
    unsafe {
        let data: IDataObject = SHCreateDataObject(None, None, None).ok()?;
        let w = super::util::wide(text);
        let h: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2).ok()?;
        let p = GlobalLock(h) as *mut u16;
        if p.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
        let _ = GlobalUnlock(h);
        let f = FORMATETC { cfFormat: CF_UNICODETEXT, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let m = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: h }, pUnkForRelease: Default::default() };
        // With `true` the data object frees the memory.
        data.SetData(&f, &m, true).ok()?;
        Some(data)
    }
}

/// Runs a drag until the mouse button is let go. Blocks, with its own message
/// loop, so nothing of the app may be borrowed.
pub fn drag_out(hwnd: usize, d: Dropped) {
    let data = match d {
        Dropped::Files(f) => files_object(&f),
        Dropped::Text(t) => text_object(&t),
    };
    let Some(data) = data else { return };
    OURS.set(true);
    unsafe {
        let _ = SHDoDragDrop(HWND(hwnd as *mut _), &data, None, DROPEFFECT_COPY);
    }
    OURS.set(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is dragged out can be read back as what is dropped.
    #[test]
    fn a_drag_carries_files_and_text() {
        unsafe {
            let _ = OleInitialize(None);
        }
        let dir = std::env::temp_dir().join(format!("wisp-drag-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files: Vec<PathBuf> = ["a b.txt", "日本.txt"].iter().map(|n| dir.join(n)).collect();
        files.iter().for_each(|f| std::fs::write(f, "x").unwrap());
        let got = read(&files_object(&files).unwrap());
        assert!(matches!(&got, Some(Dropped::Files(f)) if f.len() == 2 && f[1].ends_with("日本.txt")));
        assert!(matches!(read(&text_object("héllo 日本").unwrap()), Some(Dropped::Text(t)) if t == "héllo 日本"));
        assert!(files_object(&[dir.join("gone")]).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
