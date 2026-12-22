//! Pendências on the dock (2026-12-12): what an app has waiting (pendencias.rs) as a dot on its icon, and, when you rest
//! on the icon, the dock itself stretching upward a little (the Start panel's stretch, low) to show a row of cards:
//! - a download arriving (blue): the file's name, how much has come and how fast; a click shows it in its folder;
//! - a notification still in the Action Center (amber): its title and text; a click brings the app;
//! - a window asking for attention (amber); a click brings it.
//! It is one of the dock's panels (PanelKind::Pend), for the region, the hover and the close-on-leave the sound and tray
//! panels have; draw() grows the dock's material to it as the launcher does. Under an open app's windows (wins_ui.rs)
//! the same cards sit below its window row.
//! 2026-12-18 ("sem personalidade, design genérico"): each card is its app's: the app's own icon with a small status
//! badge, its colour washed into the card, when it came ("5 min"), and the text in two lines; a download runs a light
//! along its bottom while it arrives. Up to six, three a row; they come in one after another.
use super::*;

pub(super) const DL_BLUE: Rgba = Rgba(10, 132, 255, 1.0);
pub(super) const AMBER: Rgba = Rgba(255, 179, 64, 1.0);
const CARD_W: f32 = 292.0;
const CARD_H: f32 = 76.0;
const GAP: f32 = 10.0;
const PAD: f32 = 10.0;
const MAX_CARDS: usize = 6;
const COLS: usize = 3;

#[derive(Clone, Debug)]
pub(super) enum PendAct { Show(String), App(String) }

pub(super) struct PendRow { color: Rgba, icon: &'static str, title: String, sub: String, act: PendAct, at: Option<i64>, download: bool }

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
    fn toasts_of(&self, key: &str, name: &str) -> Vec<(String, String, i64)> {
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
            rows.push(PendRow { color: DL_BLUE, icon: "download", title, sub, act: PendAct::Show(d.path.clone()), at: None, download: true });
        }
        if self.attn.contains(key) {
            rows.push(PendRow { color: AMBER, icon: "attn", title: "Pedindo sua atenção".into(), sub: format!("{} quer que você veja uma janela", a.name), act: PendAct::App(key.to_owned()), at: None, download: false });
        }
        for (t, b, at) in self.toasts_of(key, &a.name) {
            rows.push(PendRow { color: AMBER, icon: "aj-bell", title: t, sub: b, act: PendAct::App(key.to_owned()), at: Some(at), download: false });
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
        if self.panel_is(PanelKind::Wins) { self.panel_rebuild(PanelKind::Wins); return; }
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

    /// The grid of `key`'s cards: its width and height (0 x 0: nothing pending).
    pub(super) fn pend_grid_size(&self, key: &str) -> (f32, f32) {
        if !crate::settings::flag("/dock/pendencias", true) { return (0.0, 0.0); }
        let n = self.pend_rows(key).len().min(MAX_CARDS);
        if n == 0 { return (0.0, 0.0); }
        let (cols, rows) = (n.min(COLS), n.div_ceil(COLS));
        let s = self.s;
        (cols as f32 * CARD_W * s + (cols - 1) as f32 * GAP * s, rows as f32 * CARD_H * s + (rows - 1) as f32 * GAP * s)
    }

    /// The pendências alone (an app with no window open, or previews off): the grid over its icon.
    pub(super) fn pend_build(&mut self, vis: &ContainerVisual, hits: &mut Vec<PanelHits>, cards: &mut Vec<Card>) -> Result<(f32, f32)> {
        let s = self.s;
        let key = self.pend_key.clone().unwrap_or_default();
        let (gw, gh) = self.pend_grid_size(&key);
        let side = 12.0 * s;
        let w = self.lay.pill_w.max(gw + 2.0 * side);
        let h = PAD * s + gh.max(CARD_H * s) + 4.0 * s; // the dock's icons are right under the row
        let x = self.over_icon(&key, w, gw, side);
        self.pend_grid(vis, hits, cards, &key, x, PAD * s, 0)?;
        self.pend_shown = self.pend_rows(&key).len();
        Ok((w, h))
    }

    /// `key`'s cards from (x0, y0) of the panel, three a row; `first` = their place in the cards' entrance order.
    pub(super) fn pend_grid(&mut self, vis: &ContainerVisual, hits: &mut Vec<PanelHits>, cards: &mut Vec<Card>, key: &str, x0: f32, y0: f32, first: usize) -> Result<()> {
        let s = self.s;
        let c = self.c.clone();
        let rows = self.pend_rows(key);
        let more = rows.len().saturating_sub(MAX_CARDS);
        let (cw, ch) = (CARD_W * s, CARD_H * s);
        let icon = self.app_icons.get(key).cloned();
        let tint = self.tints.get(key).copied().unwrap_or(AMBER);
        let now = now_filetime();
        let mut live = vec![];
        for (i, r) in rows.iter().take(MAX_CARDS).enumerate() {
            let (x, y) = (x0 + (i % COLS) as f32 * (cw + GAP * s), y0 + (i / COLS) as f32 * (ch + GAP * s));
            let card = c.CreateContainerVisual()?;
            card.SetSize(v2(cw, ch))?;
            card.SetOffset(v3(x, y))?;
            card.SetCenterPoint(Vector3 { X: cw / 2.0, Y: ch, Z: 0.0 })?;
            vis.Children()?.InsertAtTop(&card)?;
            let kids = card.Children()?;
            let rim = c.CreateSpriteVisual()?;
            solid(&c, &rim, Rgba(255, 255, 255, 0.09), cw, ch, 20.0 * s)?;
            kids.InsertAtTop(&rim)?;
            // the app's colour from the left, under the icon, fading into the glass
            let face = c.CreateSpriteVisual()?;
            face.SetBrush(&wins_ui::wash(&c, if r.download { DL_BLUE } else { tint }, 0.24, Rgba(255, 255, 255, 0.035), true)?)?;
            face.SetSize(v2(cw - 2.0 * s, ch - 2.0 * s))?;
            face.SetClip(&rounded_clip(&c, cw - 2.0 * s, ch - 2.0 * s, 19.0 * s)?)?;
            face.SetOffset(v3(s, s))?;
            kids.InsertAtTop(&face)?;
            let hover = c.CreateSpriteVisual()?;
            solid(&c, &hover, Rgba(255, 255, 255, 0.07), cw, ch, 20.0 * s)?;
            hover.SetOpacity(0.0)?;
            kids.InsertAtTop(&hover)?;
            // the app's own icon, its status as a small badge on its corner
            let (ix, iy, isz) = (15.0 * s, (ch - 36.0 * s) / 2.0, 36.0 * s);
            match &icon {
                Some(b) => {
                    let sp = c.CreateSpriteVisual()?;
                    sp.SetBrush(b)?;
                    sp.SetSize(v2(isz, isz))?;
                    sp.SetOffset(v3(ix, iy))?;
                    kids.InsertAtTop(&sp)?;
                }
                None => {
                    let d = c.CreateSpriteVisual()?;
                    solid(&c, &d, Rgba(r.color.0, r.color.1, r.color.2, 0.2), isz, isz, isz / 2.0)?;
                    d.SetOffset(v3(ix, iy))?;
                    kids.InsertAtTop(&d)?;
                }
            }
            let (bd, ring) = (18.0 * s, 2.5 * s);
            let (bx, by) = (ix + isz - bd + 5.0 * s, iy + isz - bd + 5.0 * s);
            let back = c.CreateSpriteVisual()?;
            solid(&c, &back, Rgba(30, 30, 33, 1.0), bd + 2.0 * ring, bd + 2.0 * ring, bd / 2.0 + ring)?;
            back.SetOffset(v3(bx - ring, by - ring))?;
            kids.InsertAtTop(&back)?;
            let badge = c.CreateSpriteVisual()?;
            solid(&c, &badge, r.color, bd, bd, bd / 2.0)?;
            badge.SetOffset(v3(bx, by))?;
            kids.InsertAtTop(&badge)?;
            if let Some(b) = self.svg(r.icon, 11.0, Rgba(20, 20, 22, 1.0)) {
                let g = c.CreateSpriteVisual()?;
                g.SetBrush(&b)?;
                g.SetSize(v2(11.0 * s, 11.0 * s))?;
                g.SetOffset(v3(bx + (bd - 11.0 * s) / 2.0, by + (bd - 11.0 * s) / 2.0))?;
                kids.InsertAtTop(&g)?;
            }
            // when it came, top right; the title beside it; the text under them, two lines
            let tx = 64.0 * s;
            let when = r.at.map(|at| ago(now, at)).unwrap_or_default();
            let ww = if when.is_empty() { 0.0 } else { 54.0 * s };
            if ww > 0.0 {
                let b = self.gfx.text_brush(&c, ww as u32, (18.0 * s) as u32, s, 1, &[Line { text: &when, size: 11.0, bold: false, color: gfx::TEXT3, top: 1.0 }])?;
                let t = c.CreateSpriteVisual()?;
                t.SetBrush(&b)?;
                t.SetSize(v2(ww, 18.0 * s))?;
                t.SetOffset(v3(cw - 14.0 * s - ww, 13.0 * s))?;
                kids.InsertAtTop(&t)?;
            }
            let tw = cw - tx - 14.0 * s - ww - if ww > 0.0 { 6.0 * s } else { 0.0 };
            let b = self.gfx.text_brush(&c, tw as u32, (20.0 * s) as u32, s, -1, &[Line { text: &r.title, size: 13.0, bold: true, color: TEXT, top: 1.0 }])?;
            let t = c.CreateSpriteVisual()?;
            t.SetBrush(&b)?;
            t.SetSize(v2(tw, 20.0 * s))?;
            t.SetOffset(v3(tx, 12.0 * s))?;
            kids.InsertAtTop(&t)?;
            // the last card says how many more there are
            let sub = if i == MAX_CARDS - 1 && more > 0 { format!("{} · e mais {more}", r.sub) } else { r.sub.clone() };
            let bw = cw - tx - 14.0 * s;
            if !sub.trim().is_empty() {
                let (b, bh) = self.gfx.para(&c, bw, s, &sub, 12.0, TEXT2, 2)?;
                let t = c.CreateSpriteVisual()?;
                t.SetBrush(&b)?;
                t.SetSize(v2(bw, bh))?;
                t.SetOffset(v3(tx, 33.0 * s))?;
                kids.InsertAtTop(&t)?;
            }
            // a download arriving: a light running along the bottom (the compositor animates it: no frames from here)
            if r.download {
                let (lx, lw, ly) = (tx, bw, ch - 11.0 * s);
                let track = c.CreateSpriteVisual()?;
                solid(&c, &track, Rgba(255, 255, 255, 0.08), lw, 3.0 * s, 1.5 * s)?;
                track.SetOffset(v3(lx, ly))?;
                kids.InsertAtTop(&track)?;
                // the same light from one rebuild to the next (the size changes every second): it keeps running, not restarting
                let path = match &r.act { PendAct::Show(p) => p.clone(), _ => String::new() };
                let run = match self.dl_runs.get(&path) {
                    Some(run) => { if let Ok(par) = run.Parent() { let _ = par.Children().and_then(|ch| ch.Remove(run)); } run.clone() }
                    None => {
                        let run = c.CreateSpriteVisual()?;
                        let band = lw * 0.35;
                        run.SetBrush(&glow_band(&c)?)?;
                        run.SetSize(v2(band, 3.0 * s))?;
                        let a = c.CreateVector3KeyFrameAnimation()?;
                        a.InsertKeyFrame(0.0, v3(-band, 0.0))?;
                        a.InsertKeyFrameWithEasingFunction(1.0, v3(lw, 0.0), &c.CreateCubicBezierEasingFunction(v2(0.45, 0.0), v2(0.55, 1.0))?)?;
                        a.SetDuration(ms(1400))?;
                        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                        run.StartAnimation(h!("Offset"), &a)?;
                        self.dl_runs.insert(path.clone(), run.clone());
                        run
                    }
                };
                live.push(path);
                track.Children()?.InsertAtTop(&run)?;
                track.SetClip(&rounded_clip(&c, lw, 3.0 * s, 1.5 * s)?)?;
            }
            hits.push(((x, y, cw, ch), PanelHit::Pend(r.act.clone()), Some(hover)));
            cards.push(Card { vis: card, i: first + i, rect: (x, y, cw, ch) });
        }
        self.dl_runs.retain(|p, _| live.contains(p));
        Ok(())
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

/// a light band: blue in the middle, clear at both ends
fn glow_band(c: &Compositor) -> Result<CompositionBrush> {
    let g = c.CreateLinearGradientBrush()?;
    g.SetStartPoint(v2(0.0, 0.0))?;
    g.SetEndPoint(v2(1.0, 0.0))?;
    for (o, col) in [(0.0, Rgba(DL_BLUE.0, DL_BLUE.1, DL_BLUE.2, 0.0)), (0.5, DL_BLUE), (1.0, Rgba(DL_BLUE.0, DL_BLUE.1, DL_BLUE.2, 0.0))] {
        g.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(o, col.ui())?)?;
    }
    g.cast()
}

/// "agora", "5 min", "2 h", "ontem" (FILETIMEs: 100 ns)
pub(super) fn ago(now: i64, at: i64) -> String {
    let m = (now - at).max(0) / 600_000_000;
    match m {
        0 => "agora".into(),
        1..=59 => format!("{m} min"),
        60..=1439 => format!("{} h", m / 60),
        _ => "ontem".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ages() {
        let min = 600_000_000;
        assert_eq!(ago(100 * min, 100 * min), "agora");
        assert_eq!(ago(100 * min, 95 * min), "5 min");
        assert_eq!(ago(500 * min, 300 * min), "3 h");
        assert_eq!(ago(3000 * min, 0), "ontem");
        assert_eq!(ago(0, 5 * min), "agora", "a clock behind the toast's");
    }
}
