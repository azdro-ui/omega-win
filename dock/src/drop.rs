//! Files dropped on the dock (tray.js onDragDropEvent): on an app they open with it, on the Recycle Bin they go there.
//! An OLE drop target on the dock window; it asks the dock what lies under the cursor.

use windows::{
    core::*,
    Win32::Foundation::*,
    Win32::System::Com::*,
    Win32::System::Ole::*,
    Win32::System::SystemServices::MODIFIERKEYS_FLAGS,
    Win32::UI::Shell::{DragQueryFileW, HDROP},
};

/// What the dock does with a drag at screen point (x, y): `over` says whether a drop there would be taken (and lights
/// the target), `take` takes the files, `leave` clears the light.
pub trait DropSink {
    fn over(&self, x: i32, y: i32) -> bool;
    fn take(&self, x: i32, y: i32, files: Vec<String>);
    fn leave(&self);
}

#[implement(IDropTarget)]
pub struct Target(pub Box<dyn DropSink>);

impl Target {
    fn effect(&self, pt: &POINTL, out: *mut DROPEFFECT) {
        let take = self.0.over(pt.x, pt.y);
        if !out.is_null() { unsafe { *out = if take { DROPEFFECT_COPY } else { DROPEFFECT_NONE }; } }
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, _: Option<&IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> { self.effect(pt, effect); Ok(()) }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> { self.effect(pt, effect); Ok(()) }
    fn DragLeave(&self) -> Result<()> { self.0.leave(); Ok(()) }
    fn Drop(&self, data: Option<&IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let files = data.map(files).unwrap_or_default();
        self.0.leave();
        if !files.is_empty() && self.0.over(pt.x, pt.y) {
            self.0.take(pt.x, pt.y, files);
            if !effect.is_null() { unsafe { *effect = DROPEFFECT_COPY; } }
        } else if !effect.is_null() {
            unsafe { *effect = DROPEFFECT_NONE; }
        }
        Ok(())
    }
}

/// Paths in a CF_HDROP payload (Explorer's file drags).
pub(crate) fn files(data: &IDataObject) -> Vec<String> {
    const CF_HDROP: u16 = 15;
    let fmt = FORMATETC { cfFormat: CF_HDROP, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    let mut out = Vec::new();
    unsafe {
        let Ok(mut medium) = data.GetData(&fmt) else { return out };
        let drop = HDROP(medium.u.hGlobal.0);
        let n = DragQueryFileW(drop, u32::MAX, None);
        for i in 0..n {
            let len = DragQueryFileW(drop, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            let got = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
            if got > 0 { out.push(String::from_utf16_lossy(&buf[..got])); }
        }
        ReleaseStgMedium(&mut medium);
    }
    out
}
