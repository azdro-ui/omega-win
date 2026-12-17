//! Pendências on the dock (2026-12-12): what an app has waiting (pendencias.rs) as a dot on its icon, and, when you rest
//! on the icon, the dock itself stretching upward a little (the Start panel's stretch, low) to show a row of cards:
//! - a download arriving (blue): the file's name, how much has come and how fast; a click shows it in its folder;
//! - a notification still in the Action Center (amber): its title and text; a click brings the app;
//! - a window asking for attention (amber); a click brings it.
//! It is one of the dock's panels (PanelKind::Pend), for the region, the hover and the close-on-leave the sound and tray
//! panels have; draw() grows the dock's material to it as the launcher does. An open app's window previews sit above.
use super::*;

pub(super) const DL_BLUE: Rgba = Rgba(10, 132, 255, 1.0);
pub(super) const AMBER: Rgba = Rgba(255, 179, 64, 1.0);
const CARD_W: f32 = 236.0;
const CARD_H: f32 = 58.0;
const GAP: f32 = 8.0;
const PAD: f32 = 9.0;
const MAX_CARDS: usize = 4;

#[derive(Clone, Debug)]
pub(super) enum PendAct { Show(String), App(String) }

pub(super) struct PendRow { color: Rgba, icon: &'static str, title: String, sub: String, act: PendAct }

/// "12,3 MB" / "1,4 GB"
fn size(b: f64) -> String {
    let s = if b >= 1e9 { format!("{:.2} GB", b / 1e9) } else if b >= 1e6 { format!("{:.1} MB", b / 1e6) } else { format!("{:.0} KB", (b / 1e3).max(1.0)) };
    s.replace('.', ",")
}

/// the browser families a download belongs to, by the app's name
fn browser(name: &str, firefox: bool) -> bool {
    let n = name.to_lowercase();
    if firefox { n.contains("firefox") } else { ["chrome", "edge", "brave", "opera", "vivaldi", "chromium"].iter().any(|b| n.contains(b)) }
}

impl Dock {
    /// The app a download shows on: the first open browser of its family, in the dock's order.
    /// shortcut: with two Chromium browsers open at once, the downloads all show on the first.
    fn dl_owner(&self, firefox: bool) -> Option<String> {
        self.items.iter().find_map(|it| match &it.kind {
            Kind::App(k) => self.app(k).filter(|a| !a.wins.is_empty() && browser(&a.name, firefox)).map(|_| k.clone()),
            _ => None,
        })
    }

    /// An app's notifications: by its AUMID (packaged apps, and desktop apps that set one), else by its name inside an
    /// AUMID ("com.squirrel.Discord.Discord", "Adobe.CreativeCloud").
    fn toasts_of(&self, key: &str, name: &str) -> Vec<(String, String)> {
        if let Some(t) = self.toasts.get(&key.to_lowercase()) { return t.clone(); }
        let n: String = name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
        if n.chars().count() < 4 { return vec![]; }
        self.toasts.iter().find(|(aumid, _)| aumid.replace(['.', '_', '-', ' '], "").contains(&n)).map(|(_, t)| t.clone()).unwrap_or_default()
    }

    pub(super) fn pend_rows(&self, key: &str) -> Vec<PendRow> {
        let Some(a) = self.app(key) else { return vec![] };
        let mut rows = vec![];
        for d in &self.downloads {
            if self.dl_owner(d.firefox).as_deref() != Some(key) { continue; }
            let rate = self.dl_rate.get(&d.path).map_or(0.0, |r| r.2);
            let sub = if rate > 20e3 { format!("{} · {}/s", size(d.bytes as f64), size(rate)) } else { format!("{} · aguardando", size(d.bytes as f64)) };
            let title = if d.name.is_empty() { "Novo download".to_owned() } else { d.name.clone() };
            rows.push(PendRow { color: DL_BLUE, icon: "download", title, sub, act: PendAct::Show(d.path.clone()) });
        }
        if self.attn.contains(key) {
            rows.push(PendRow { color: AMBER, icon: "attn", title: "Pedindo sua atenção".into(), sub: format!("{} quer que você veja uma janela", a.name), act: PendAct::App(key.to_owned()) });
        }
        for (t, b) in self.toasts_of(key, &a.name) {
            rows.push(PendRow { color: AMBER, icon: "aj-bell", title: t, sub: b, act: PendAct::App(key.to_owned()) });
        }
        rows
    }

    /// The dot on the icon: blue while a download arrives, amber when something waits for you (and no red count is
    /// already saying it).
    pub(super) fn pend_dot(&self, key: &str) -> Option<Rgba> {
        if !crate::settings::flag("/dock/pendencias", true) { return None; }
        let rows = self.pend_rows(key);
        if rows.iter().any(|r| r.color == DL_BLUE) { return Some(DL_BLUE); }
        (!rows.is_empty() && !self.badges.contains_key(&key.to_lowercase())).then_some(AMBER)
    }

    /// Downloads changed: how fast each one is arriving (smoothed over a few seconds).
    pub(super) fn pend_downloads(&mut self, v: Vec<crate::pendencias::Dl>) {
        let now = Instant::now();
        let mut rates = HashMap::new();
        for d in &v {
            let r = match self.dl_rate.get(&d.path) {
                Some(&(b0, t0, r0)) => {
                    let dt = now.duration_since(t0).as_secs_f64().max(0.2);
                    let inst = d.bytes.saturating_sub(b0) as f64 / dt;
                    (d.bytes, now, if r0 == 0.0 { inst } else { r0 * 0.6 + inst * 0.4 })
                }
                None => (d.bytes, now, 0.0),
            };
            rates.insert(d.path.clone(), r);
        }
        self.dl_rate = rates;
        self.downloads = v;
    }

    /// Resting on an app with something pending: its capsule, in place of the window previews. True when it opened.
    pub(super) fn pend_open(&mut self, key: &str) -> bool {
        if !crate::settings::flag("/dock/pendencias", true) || self.pend_rows(key).is_empty() { return false; }
        self.pend_key = Some(key.to_owned());
        self.toggle_panel(PanelKind::Pend);
        self.panel.is_some()
    }

    /// The data under an open capsule changed: it is laid out again (its spring keeps going), or goes when nothing is left.
    pub(super) fn pend_refresh(&mut self) {
        if !self.panel_is(PanelKind::Pend) { return; }
        let Some(key) = self.pend_key.clone() else { return };
        if self.pend_rows(&key).is_empty() { self.close_panel(); return; }
        self.panel_rebuild(PanelKind::Pend);
    }

    /// An open stretch's data changed: laid out again in place (its spring keeps going), the card under the cursor
    /// still lit, and the glass following a new size at once.
    pub(super) fn panel_rebuild(&mut self, k: PanelKind) {
        if self.build_panel(k).is_ok() {
            self.set_region();
            self.last = Instant::now();
            let mut p = POINT::default();
            unsafe { let _ = GetCursorPos(&mut p); let _ = ScreenToClient(self.hwnd, &mut p); }
            self.panel_hover(p.x as f32, p.y as f32);
            self.kick();
        }
    }

    /// Builds the cards into `vis` (no background: the dock's own material grows behind them); returns the grown part's
    /// size: the dock's width (wider when the cards need it) and the row's height.
    pub(super) fn pend_build(&mut self, vis: &ContainerVisual, hits: &mut Vec<((f32, f32, f32, f32), PanelHit, Option<SpriteVisual>)>) -> Result<(f32, f32)> {
        let s = self.s;
        let c = self.c.clone();
        let rows = self.pend_key.clone().map(|k| self.pend_rows(&k)).unwrap_or_default();
        let more = rows.len().saturating_sub(MAX_CARDS);
        let n = rows.len().min(MAX_CARDS).max(1);
        let (cw, ch) = (CARD_W * s, CARD_H * s);
        let row_w = n as f32 * cw + (n - 1) as f32 * GAP * s;
        let side = 12.0 * s;
        let w = self.lay.pill_w.max(row_w + 2.0 * side);
        let h = PAD * s + ch + 4.0 * s; // the dock's icons are right under the row
        // the row centred over its icon, inside the grown dock
        let deck_x = self.lay.pill_x + self.lay.pill_w / 2.0 - w / 2.0;
        let i = self.pend_key.as_ref().and_then(|k| self.items.iter().position(|it| matches!(&it.kind, Kind::App(a) if a == k)));
        let icon = i.and_then(|i| self.hit.get(i)).map_or(deck_x + w / 2.0, |h| h.0);
        let ox = (icon - deck_x - row_w / 2.0).clamp(side, (w - row_w - side).max(side));
        for (i, r) in rows.iter().take(MAX_CARDS).enumerate() {
            let (x, y) = (ox + i as f32 * (cw + GAP * s), PAD * s);
            let card = c.CreateSpriteVisual()?;
            solid(&c, &card, Rgba(255, 255, 255, 0.06), cw, ch, 15.0 * s)?;
            card.SetOffset(v3(x, y))?;
            vis.Children()?.InsertAtTop(&card)?;
            let hover = c.CreateSpriteVisual()?;
            solid(&c, &hover, Rgba(255, 255, 255, 0.08), cw, ch, 15.0 * s)?;
            hover.SetOffset(v3(x, y))?;
            hover.SetOpacity(0.0)?;
            vis.Children()?.InsertAtTop(&hover)?;
            // the kind's colour as a soft disc with its icon
            let d = 34.0 * s;
            let disc = c.CreateSpriteVisual()?;
            solid(&c, &disc, Rgba(r.color.0, r.color.1, r.color.2, 0.18), d, d, d / 2.0)?;
            disc.SetOffset(v3(x + 11.0 * s, y + (ch - d) / 2.0))?;
            vis.Children()?.InsertAtTop(&disc)?;
            if let Some(b) = self.svg(r.icon, 17.0, r.color) {
                let sp = c.CreateSpriteVisual()?;
                sp.SetBrush(&b)?;
                sp.SetSize(v2(17.0 * s, 17.0 * s))?;
                sp.SetOffset(v3(x + 11.0 * s + (d - 17.0 * s) / 2.0, y + (ch - 17.0 * s) / 2.0))?;
                vis.Children()?.InsertAtTop(&sp)?;
            }
            let (tx, tw) = (x + 55.0 * s, cw - 64.0 * s);
            // the last card says how many more there are
            let sub = if i == MAX_CARDS - 1 && more > 0 { format!("{} · e mais {more}", r.sub) } else { r.sub.clone() };
            let tb = self.gfx.text_brush(&c, tw as u32, (40.0 * s) as u32, s, -1, &[
                Line { text: &r.title, size: 13.0, bold: true, color: TEXT, top: 2.0 },
                Line { text: &sub, size: 11.5, bold: false, color: TEXT2, top: 21.0 },
            ])?;
            let t = c.CreateSpriteVisual()?;
            t.SetBrush(&tb)?;
            t.SetSize(v2(tw, 40.0 * s))?;
            t.SetOffset(v3(tx, y + (ch - 40.0 * s) / 2.0))?;
            vis.Children()?.InsertAtTop(&t)?;
            hits.push(((x, y, cw, ch), PanelHit::Pend(r.act.clone()), Some(hover)));
        }
        Ok((w, h))
    }

    /// what a click on the icon does: its window to the front, or it starts
    fn open_app(&mut self, key: &str) {
        let Some(a) = self.app(key).cloned() else { return };
        if let Some(h) = a.wins.first() { self.send(&format!("activate {h}")); } else if let Some(p) = a.pin { self.send(&format!("launch {p}")); } else { self.send(&format!("open {key}")); }
    }

    pub(super) fn pend_click(&mut self, act: PendAct) {
        self.close_panel();
        match act {
            // the file in its folder (Explorer selects it; the browser renames it when it finishes)
            PendAct::Show(path) => unsafe {
                let args = HSTRING::from(format!("/select,\"{path}\""));
                let _ = ShellExecuteW(None, w!("open"), w!("explorer.exe"), &args, None, SW_SHOWNORMAL);
            },
            PendAct::App(key) => { self.attn.remove(&key); self.open_app(&key); }
        }
    }
}
