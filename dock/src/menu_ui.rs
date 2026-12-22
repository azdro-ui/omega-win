//! The dock's right-click menus, in its own glass instead of Windows' grey ones (2026-12-22): they rise out of what was
//! clicked, the highlight glides from row to row, and the arrows, Enter and Esc work. Each row carries what it does, so
//! nothing waits inside a menu loop. A click elsewhere, or another window coming to the front, closes it.
use super::*;

const PAD: f32 = 7.0;
const ROW: f32 = 32.0;
const SEP: f32 = 11.0;
const TEXT_X: f32 = 43.0;
const WIDE: (f32, f32) = (196.0, 340.0);
const OPEN: (f32, f32) = (0.3, 0.76); // one small overshoot, like the panels, but quicker
const SHUT: (f32, f32) = (0.15, 1.0);

pub(super) struct Row { icon: &'static str, text: String, act: Box<dyn FnOnce(&mut Dock)> }
/// A menu's row (None is a separator): an icon, its text, what it does.
pub(super) fn row(icon: &'static str, text: impl Into<String>, act: impl FnOnce(&mut Dock) + 'static) -> Option<Row> {
    Some(Row { icon, text: text.into(), act: Box::new(act) })
}

pub(super) struct Menu {
    vis: ContainerVisual,
    /// the highlight, one for all the rows
    glow: SpriteVisual,
    /// window px
    rect: (f32, f32, f32, f32),
    /// each row and its top, menu px
    rows: Vec<(f32, Row)>,
    sel: Option<usize>,
    /// where the mouse was last: Windows repeats WM_MOUSEMOVE for a still one, which must not undo the arrows' choice
    mouse: (f32, f32),
    t: Spring,
    /// it opened downwards (no room above the cursor)
    down: bool,
    /// the window that had the keyboard: it gets it back
    from: HWND,
}

/// Each row's top (None: a separator's) and the whole height, DIP.
fn tops(rows: &[bool]) -> (Vec<f32>, f32) {
    let mut y = PAD;
    let v = rows.iter().map(|&row| { let at = y; y += if row { ROW } else { SEP }; at }).collect();
    (v, y + PAD)
}
/// Top-left of a `w` x `h` menu whose bottom sits at `bottom`, centred on `x`: inside the window, and under the cursor
/// when there is no room above it.
fn place(x: f32, bottom: f32, (w, h): (f32, f32), (win_w, win_h): (f32, f32), s: f32) -> (f32, f32, bool) {
    let left = (x - w / 2.0).clamp(4.0 * s, (win_w - w - 4.0 * s).max(4.0 * s));
    let down = bottom - h < 4.0 * s && bottom + 16.0 * s + h <= win_h;
    (left.round(), if down { bottom + 16.0 * s } else { (bottom - h).max(4.0 * s) }.round(), down)
}
/// The arrows' next row, round and round.
fn step(sel: Option<usize>, n: usize, down: bool) -> usize {
    match sel { None => if down { 0 } else { n - 1 }, Some(i) => if down { (i + 1) % n } else { (i + n - 1) % n } }
}

impl Dock {
    pub(super) fn menu_open(&self) -> bool { self.menu.as_ref().is_some_and(|m| m.t.to == 1.0) }
    pub(super) fn menu_rect(&self) -> Option<(f32, f32, f32, f32)> { self.menu.as_ref().map(|m| m.rect) }
    fn menu_has(&self, x: f32, y: f32) -> bool { self.menu_rect().is_some_and(|(rx, ry, w, h)| x >= rx && x <= rx + w && y >= ry && y <= ry + h) }

    /// Opens over the pill's item `over`, or at the cursor.
    pub(super) fn menu_show(&mut self, over: Option<&Kind>, mut rows: Vec<Option<Row>>) {
        while rows.last().is_some_and(Option::is_none) { rows.pop(); }
        if rows.is_empty() { return; }
        // one still closing: the keyboard is owed to the window that one took it from
        let from = self.menu_drop().unwrap_or_else(|| unsafe { GetForegroundWindow() });
        let s = self.s;
        let mut p = POINT::default();
        unsafe { let _ = GetCursorPos(&mut p); let _ = ScreenToClient(self.hwnd, &mut p); }
        let mouse = (p.x as f32, p.y as f32);
        let (x, bottom) = over.map_or((mouse.0, mouse.1 - 8.0 * s), |k| (self.icon_x(k), self.lay.pill_y - 8.0 * s));
        self.hover(None);
        // the live windows are drawn over everything: they go at once
        if self.panel_is(PanelKind::Wins) { self.close_panel_now(); } else if self.panel.is_some() { self.close_panel(); }
        match self.menu_build(x, bottom, rows, from) {
            Ok(m) => self.menu = Some(Menu { mouse, ..m }),
            Err(e) => { log(&format!("menu: {e}")); return; }
        }
        let _ = self.menu_draw(); // closed, before the compositor shows it
        unsafe { let _ = SetForegroundWindow(self.hwnd); } // the arrows and Esc; a click on another window closes it
        self.set_region();
        self.sync_reveal();
        self.kick();
        self.last = Instant::now();
    }

    fn menu_build(&mut self, x: f32, bottom: f32, rows: Vec<Option<Row>>, from: HWND) -> Result<Menu> {
        let (s, c) = (self.s, self.c.clone());
        let (ys, h) = tops(&rows.iter().map(Option::is_some).collect::<Vec<_>>());
        let widest = rows.iter().flatten().map(|r| self.gfx.measure(&r.text, 13.0 * s, false)).fold(0.0, f32::max);
        let (w, h) = ((widest + (TEXT_X + 20.0) * s).clamp(WIDE.0 * s, WIDE.1 * s).ceil(), (h * s).ceil());
        let (left, top, down) = place(x, bottom, (w, h), (self.lay.win_w as f32, self.lay.win_h as f32), s);
        let vis = c.CreateContainerVisual()?;
        vis.SetSize(v2(w, h))?;
        vis.SetCenterPoint(Vector3 { X: (x - left).clamp(0.0, w), Y: if down { 0.0 } else { h }, Z: 0.0 })?;
        self.glass(&vis, w, h, 16.0 * s)?;
        let add = ajustes::Put(&vis);
        let glow = c.CreateSpriteVisual()?;
        solid(&c, &glow, Rgba(255, 255, 255, 0.11), w - 2.0 * PAD * s, ROW * s, 10.0 * s)?;
        glow.SetOpacity(0.0)?;
        add.at(&glow, PAD * s, ys[0] * s)?;
        let mut kept = Vec::new();
        for (r, y) in rows.into_iter().zip(ys) {
            let Some(r) = r else {
                let line = c.CreateSpriteVisual()?;
                line.SetBrush(&c.CreateColorBrushWithColor(Rgba(255, 255, 255, 0.1).ui())?)?;
                line.SetSize(v2(w - 28.0 * s, s.max(1.0).round()))?;
                add.at(&line, 14.0 * s, (y + SEP / 2.0) * s)?;
                continue;
            };
            let tw = w - (TEXT_X + 14.0) * s;
            let text = self.gfx.text_brush(&c, tw as u32, (20.0 * s) as u32, s, -1, &[Line { text: &r.text, size: 13.0, bold: false, color: TEXT, top: 1.0 }])?.cast().ok();
            for (b, bx, by, bw, bh) in [(self.svg(r.icon, 16.0, TEXT2), 17.0, 8.0, 16.0 * s, 16.0), (text, TEXT_X, 6.0, tw, 20.0)] {
                let Some(b) = b else { continue };
                let sp = c.CreateSpriteVisual()?;
                sp.SetBrush(&b)?;
                sp.SetSize(v2(bw, bh * s))?;
                add.at(&sp, bx * s, (y + by) * s)?;
            }
            kept.push((y * s, r));
        }
        self.root.Children()?.InsertAtTop(&vis)?;
        let mut t = Spring::new(OPEN, 0.002);
        t.set(1.0, false);
        Ok(Menu { vis, glow, rect: (left, top, w, h), rows: kept, sel: None, mouse: (0.0, 0.0), t, down, from })
    }

    pub(super) fn menu_draw(&self) -> Result<()> {
        let Some(m) = &self.menu else { return Ok(()) };
        let (t, k) = (m.t.x, 0.9 + 0.1 * m.t.x);
        m.vis.SetOpacity((t * 1.5).clamp(0.0, 1.0))?;
        m.vis.SetScale(Vector3 { X: k, Y: k, Z: 1.0 })?;
        m.vis.SetOffset(v3(m.rect.0, m.rect.1 + (1.0 - t) * if m.down { -10.0 } else { 10.0 } * self.s))
    }
    pub(super) fn menu_tick(&mut self, dt: f32) -> bool {
        let Some(m) = &mut self.menu else { return false };
        let moving = m.t.step(dt);
        if m.t.to == 0.0 && m.t.resting() {
            self.menu_drop();
            self.set_region();
            self.sync_reveal();
            return false;
        }
        moving
    }
    pub(super) fn menu_snap(&mut self) { if let Some(m) = &mut self.menu { m.t.set(m.t.to, true); } }

    /// Gone at once; whose keyboard it had taken.
    pub(super) fn menu_drop(&mut self) -> Option<HWND> {
        let m = self.menu.take()?;
        let _ = self.root.Children().map(|ch| ch.Remove(&m.vis));
        Some(m.from)
    }
    /// Starts closing, leaving the keyboard where it is; None when nothing was open.
    pub(super) fn menu_fold(&mut self) -> Option<HWND> {
        let m = self.menu.as_mut().filter(|m| m.t.to == 1.0)?;
        m.t.tune(SHUT);
        m.t.set(0.0, false);
        let from = m.from;
        self.kick();
        Some(from)
    }
    /// The keyboard back to whoever had it, unless something of the dock wants it now (Start, a question, another menu).
    fn give_back(&self, from: HWND) {
        if self.menu_open() || self.launcher.is_some() || self.alerta.is_some() { return; }
        unsafe { if from != self.hwnd && !from.is_invalid() && GetForegroundWindow() == self.hwnd { let _ = SetForegroundWindow(from); } }
    }
    pub(super) fn menu_close(&mut self) { if let Some(from) = self.menu_fold() { self.give_back(from); } }
    /// It never got the keyboard (Windows refused): no click elsewhere would close it, so the cursor leaving does.
    pub(super) fn menu_orphan(&mut self) { if unsafe { GetForegroundWindow() } != self.hwnd { self.menu_close(); } }

    /// Lights a row: the highlight glides there from the last one, or appears in place.
    fn menu_select(&mut self, to: Option<usize>) {
        let (c, dur) = (self.c.clone(), if self.perf { 1 } else { 110 });
        let Some(m) = &mut self.menu else { return };
        if m.sel == to { return; }
        if let Some((y, _)) = to.and_then(|i| m.rows.get(i)) { let _ = fade(&c, &m.glow, h!("Offset.Y"), *y, if m.sel.is_some() { dur } else { 1 }); }
        if m.sel.is_some() != to.is_some() { let _ = fade(&c, &m.glow, h!("Opacity"), if to.is_some() { 1.0 } else { 0.0 }, dur); }
        m.sel = to;
    }
    fn menu_row_at(&self, x: f32, y: f32) -> Option<usize> {
        let m = self.menu.as_ref().filter(|_| self.menu_has(x, y))?;
        m.rows.iter().position(|(top, _)| (*top..*top + ROW * self.s).contains(&(y - m.rect.1)))
    }
    fn menu_pick(&mut self, i: usize) {
        let Some(m) = self.menu.as_mut().filter(|m| i < m.rows.len()) else { return };
        let (_, r) = m.rows.swap_remove(i);
        let from = self.menu_fold();
        (r.act)(self);
        if let Some(from) = from { self.give_back(from); }
    }

    /// The mouse while a menu is open is the menu's: false = none open.
    pub(super) fn menu_move(&mut self, x: f32, y: f32) -> bool {
        if !self.menu_open() { return false; }
        if !self.hovering { self.enter(); }
        self.hover(None);
        self.a.set(0.0, false); // the icons settle back
        self.kick();
        if self.menu.as_mut().is_some_and(|m| std::mem::replace(&mut m.mouse, (x, y)) == (x, y)) { return true; }
        let at = self.menu_row_at(x, y);
        self.menu_select(at);
        true
    }
    pub(super) fn menu_leave(&mut self) { self.menu_select(None); }
    pub(super) fn menu_click(&mut self, x: f32, y: f32) -> bool {
        if !self.menu_open() { return false; }
        match self.menu_row_at(x, y) {
            Some(i) => self.menu_pick(i),
            None if !self.menu_has(x, y) => self.menu_close(),
            None => {}
        }
        true
    }
    /// A right-click on a row is a click; elsewhere it closes this menu and opens that place's own. false = none open.
    pub(super) fn menu_right_click(&mut self, x: f32, y: f32) -> bool {
        if self.menu_has(x, y) { return self.menu_click(x, y); }
        let Some(from) = self.menu_fold() else { return false };
        self.right_click(x, y);
        self.give_back(from);
        true
    }
    pub(super) fn menu_key(&mut self, vk: u32) -> bool {
        if !self.menu_open() { return false; }
        let (sel, n) = self.menu.as_ref().map_or((None, 0), |m| (m.sel, m.rows.len()));
        match vk {
            0x1B => self.menu_close(),
            0x0D => { if let Some(i) = sel { self.menu_pick(i); } }
            0x26 | 0x28 => self.menu_select(Some(step(sel, n, vk == 0x28))),
            _ => {}
        }
        true
    }

    /// The stress test's view of the menu, and its hand (dock.rs probe): row `i` lit, without the mouse.
    pub(super) fn menu_probe(&self) -> Option<String> {
        let m = self.menu.as_ref()?;
        Some(format!("menu t {} rect {:?} sel {:?} rows {:?}", m.t.x, m.rect, m.sel, m.rows.iter().map(|(_, r)| r.text.as_str()).collect::<Vec<_>>()))
    }
    pub(super) fn menu_probe_over(&mut self, i: usize) { if self.menu.as_ref().is_some_and(|m| i < m.rows.len()) { self.menu_select(Some(i)); } }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menus_stay_in_the_window_and_the_arrows_go_round() {
        let (ys, h) = tops(&[true, false, true]);
        assert_eq!((ys, h), (vec![PAD, PAD + ROW, PAD + ROW + SEP], 2.0 * PAD + 2.0 * ROW + SEP));
        let win = (900.0, 566.0);
        assert_eq!(place(450.0, 504.0, (200.0, 120.0), win, 1.0), (350.0, 384.0, false), "centred over its icon");
        assert_eq!(place(20.0, 504.0, (200.0, 120.0), win, 1.0).0, 4.0, "the left edge");
        assert_eq!(place(890.0, 504.0, (200.0, 120.0), win, 1.0).0, 696.0, "the right edge");
        assert_eq!(place(450.0, 60.0, (200.0, 120.0), win, 1.0), (350.0, 76.0, true), "no room above: under the cursor");
        assert_eq!(place(450.0, 504.0, (200.0, 510.0), win, 1.0).1, 4.0, "too tall: from the top");
        assert_eq!((step(None, 3, true), step(None, 3, false), step(Some(2), 3, true), step(Some(0), 3, false)), (0, 2, 0, 2));
    }
}
