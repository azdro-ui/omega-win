//! Background apps' tray icons through Zebar's tray code (systray/, vendored): a thread blocks on its events and reports
//! icon changes; clicks go straight to the icon's app from the UI thread (the icon snapshot carries its window, uid and
//! callback message).

use crate::systray::{Systray, SystrayEvent, SystrayIcon, SystrayIconAction};

#[derive(Clone, Debug)]
pub struct TrayIcon {
    pub id: String,
    pub tip: String,
    /// premultiplied BGRA
    pub px: Vec<u8>,
    pub w: u32,
    pub h: u32,
    target: SystrayIcon,
}

#[derive(Debug)]
pub enum TrayMsg {
    Upsert(TrayIcon),
    Remove(String),
}

#[derive(Clone, Copy, Debug)]
pub enum Click {
    Left,
    Right,
}

pub struct Tray;

impl Tray {
    /// `report` gets every icon change, on the tray thread.
    pub fn start(report: impl Fn(TrayMsg) + Send + 'static) -> Tray {
        crate::agent::spawn("tray", move || {
            let Ok(mut tray) = Systray::new() else { crate::log("tray: no tray spy"); return };
            while let Some(e) = tray.events_blocking() {
                match e {
                    SystrayEvent::IconAdd(i) | SystrayEvent::IconUpdate(i) => {
                        let id = i.stable_id.to_string();
                        report(match snapshot(i) { Some(t) => TrayMsg::Upsert(t), None => TrayMsg::Remove(id) }); // hidden by its app now
                    }
                    SystrayEvent::IconRemove(id) => report(TrayMsg::Remove(id.to_string())),
                }
            }
        });
        Tray
    }

    /// The same messages Explorer sends an icon's app when it is clicked (its menu or window opens).
    pub fn click(&self, icon: &TrayIcon, click: Click) {
        let action = match click { Click::Left => SystrayIconAction::LeftClick, Click::Right => SystrayIconAction::RightClick };
        if let Err(e) = Systray::send_action(&icon.target, &action) { crate::log(&format!("tray click {}: {e}", icon.id)); }
    }
}

/// Icons shown: visible ones with an image, not Zebar's own (tray.js: its menu can quit the widgets).
fn snapshot(i: SystrayIcon) -> Option<TrayIcon> {
    if !i.is_visible || i.tooltip.to_ascii_lowercase().starts_with("zebar") { return None; }
    let img = i.icon_image.as_ref()?;
    Some(TrayIcon { id: i.stable_id.to_string(), tip: i.tooltip.clone(), px: premultiplied_bgra(&img.rgba), w: img.w, h: img.h, target: i.clone() })
}

/// Straight RGBA -> premultiplied BGRA (what Direct2D's bitmaps take).
pub fn premultiplied_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for p in rgba.chunks_exact(4) {
        let a = p[3] as u16;
        let m = |c: u8| ((c as u16 * a + 127) / 255) as u8;
        out.extend_from_slice(&[m(p[2]), m(p[1]), m(p[0]), p[3]]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pixels_become_premultiplied_bgra() {
        assert_eq!(premultiplied_bgra(&[255, 0, 0, 255, 0, 255, 0, 128, 10, 20, 30, 0]), vec![0, 0, 255, 255, 0, 128, 0, 128, 0, 0, 0, 0]);
    }
}
