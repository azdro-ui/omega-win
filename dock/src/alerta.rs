//! The deck's own questions (2026-12-11), in place of Windows' "Are you sure? Yes / No" boxes: a capsule of the dock's
//! material grows out of the dock, says what is about to happen, and asks you to hold, not to click. Holding fills the
//! button; let go early and it all flows back, nothing done. For the Recycle Bin the basket is there, big, with the
//! bin's real liquid in it, and it drains under your finger as you hold: let go and it fills back up. Esc, Cancelar or
//! a click elsewhere: nothing happens.
use super::*;

const AW: f32 = 640.0;
const AH: f32 = 96.0;
const GROW: (f32, f32) = (0.44, 0.7); // out of the dock: one soft overshoot
const SHRINK_A: (f32, f32) = (0.24, 1.0);
const HOLD_S: f32 = 0.9; // how long to hold
const LETGO: (f32, f32) = (0.32, 0.8); // let go early: flows back
const BTN_W: f32 = 168.0;
const BTN_H: f32 = 40.0;
const RED_A: Rgba = Rgba(255, 69, 58, 1.0);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Ask { Trash, Power(&'static str), Defaults, Uninstall }

pub(super) struct Alerta {
    ask: Ask,
    root: ContainerVisual,
    fill: SpriteVisual,
    label: SpriteVisual,
    /// window px
    rect: (f32, f32, f32, f32),
    /// button and Cancelar, alert px
    btn: (f32, f32, f32, f32),
    cancel: (f32, f32, f32, f32),
    t: Spring,
    /// 0..1 held (a spring only for flowing back)
    hold: Spring,
    holding: bool,
    done: Option<Instant>,
    wave: Option<(super::bin::Wave, f32)>,
    amp: Spring,
    /// a demonstration (the stress test, WM_PROBE 5): example numbers, and holding to the end does nothing
    demo: bool,
}

impl Ask {
    fn words(self, trash: (i64, i64)) -> (&'static str, String, &'static str) {
        match self {
            Ask::Trash => {
                let (n, b) = trash;
                let size = if b >= 1 << 30 { format!("{:.1} GB", b as f64 / (1u64 << 30) as f64).replace('.', ",") } else { format!("{} MB", (b >> 20).max(1)) };
                ("Esvaziar a Lixeira?", format!("{n} {} · {size} · não dá para desfazer", if n == 1 { "item" } else { "itens" }), "Segure para esvaziar")
            }
            Ask::Power("restart") => ("Reiniciar o PC?", "Salve o que estiver aberto antes.".into(), "Segure para reiniciar"),
            Ask::Power("shutdown") => ("Desligar o PC?", "Salve o que estiver aberto antes.".into(), "Segure para desligar"),
            Ask::Power(_) => ("Sair da conta?", "Os programas abertos vão fechar.".into(), "Segure para sair"),
            Ask::Defaults => ("Restaurar os padrões?", "Dock, baterias e jogos voltam ao padrão.".into(), "Segure para restaurar"),
            Ask::Uninstall => ("Abrir o desinstalador?", "Ele ainda pergunta antes de remover qualquer coisa.".into(), "Segure para abrir"),
        }
    }
    fn icon(self) -> &'static str { match self { Ask::Trash => "basket", Ask::Power(_) => "power", Ask::Defaults => "aj-adv", Ask::Uninstall => "omega" } }
}

impl Dock {
    pub(super) fn alert_open(&mut self, ask: Ask) {
        if ask == Ask::Trash && self.trash.0 <= 0 { return; } // nothing to empty
        self.alert_show(ask, false);
    }
    /// The bin's question with example numbers (3 items, 4.4 GB) that does nothing when held through: to see it.
    pub(super) fn alert_demo(&mut self) { self.alert_show(Ask::Trash, true); }

    fn alert_show(&mut self, ask: Ask, demo: bool) {
        self.alert_drop();
        match self.alert_build(ask, demo) {
            Ok(a) => self.alerta = Some(a),
            Err(e) => { log(&format!("alerta: {e}")); return; }
        }
        unsafe { let _ = SetForegroundWindow(self.hwnd); } // Esc is its own; a click on another window says no (on_activate)
        self.set_region();
        self.sync_reveal();
        self.kick();
        self.last = Instant::now();
    }

    /// The dock lost the keyboard: another window was chosen, the question is dropped.
    pub(super) fn alert_lost_focus(&mut self) { if self.alerta.as_ref().is_some_and(|a| a.done.is_none() && !a.holding) { self.alert_close(); } }

    fn alert_drop(&mut self) {
        if let Some(a) = self.alerta.take() { let _ = self.root.Children().map(|ch| ch.Remove(&a.root)); }
    }


    fn alert_build(&mut self, ask: Ask, demo: bool) -> Result<Alerta> {
        let trash = if demo { (3, 4_700_000_000) } else { self.trash };
        let (s, c) = (self.s, self.c.clone());
        let l = &self.lay;
        let (w, h) = ((AW * s).min(l.win_w as f32 - 16.0 * s), AH * s);
        let (x, y) = ((l.pill_x + l.pill_w / 2.0 - w / 2.0).round(), (l.pill_y - h - 12.0 * s).round());
        let root = c.CreateContainerVisual()?;
        root.SetSize(v2(w, h))?;
        root.SetOffset(v3(x, y))?;
        let clip = c.CreateRoundedRectangleGeometry()?;
        clip.SetSize(v2(w, h))?;
        clip.SetCornerRadius(v2(28.0 * s, 28.0 * s))?;
        root.SetClip(&c.CreateGeometricClipWithGeometry(&clip)?)?;
        // the dock's own material: the blurred desktop, its tint, and a faint edge of light
        for brush in [c.CreateHostBackdropBrush()?.cast::<CompositionBrush>()?, c.CreateColorBrushWithColor(Rgba(0, 0, 0, 0.62).ui())?.cast()?] {
            let v = c.CreateSpriteVisual()?;
            v.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
            v.SetBrush(&brush)?;
            root.Children()?.InsertAtTop(&v)?;
        }
        let add = super::ajustes::Put(&root);
        // the icon: for the bin, the basket with its liquid, big
        let isz = 58.0 * s;
        let (ix, iy) = (20.0 * s, (h - isz) / 2.0);
        let mut wave = None;
        if ask == Ask::Trash {
            let holder = c.CreateContainerVisual()?;
            holder.SetSize(v2(isz, isz))?;
            add.at(&holder, ix, iy)?;
            let wv = self.bin_build(&holder, isz / 24.0, None)?;
            let lv = super::bin::fill(trash.0, trash.1);
            if let Some(b) = self.svg("basket", 58.0, Rgba(255, 255, 255, 0.9)) {
                let sp = c.CreateSpriteVisual()?;
                sp.SetBrush(&b)?;
                sp.SetSize(v2(isz, isz))?;
                holder.Children()?.InsertAtTop(&sp)?;
            }
            super::bin::wave_draw(&wv, lv, 1.0, true)?;
            wave = Some((wv, lv));
        } else {
            let disc = c.CreateSpriteVisual()?;
            solid(&c, &disc, Rgba(255, 255, 255, 0.1), isz, isz, isz / 2.0)?;
            add.at(&disc, ix, iy)?;
            if let Some(b) = self.svg(ask.icon(), 26.0, if matches!(ask, Ask::Power(_)) { RED_A } else { TEXT }) {
                let sp = c.CreateSpriteVisual()?;
                sp.SetBrush(&b)?;
                sp.SetSize(v2(26.0 * s, 26.0 * s))?;
                add.at(&sp, ix + (isz - 26.0 * s) / 2.0, iy + (isz - 26.0 * s) / 2.0)?;
            }
        }
        let (title, sub, hold_label) = ask.words(trash);
        let (bw, bh) = (BTN_W * s, BTN_H * s);
        let cw = self.gfx.measure("Cancelar", 13.5 * s, true) + 20.0 * s;
        let tx = ix + isz + 16.0 * s;
        let tw = w - tx - bw - cw - 34.0 * s;
        let t1 = c.CreateSpriteVisual()?;
        t1.SetBrush(&self.gfx.text_brush(&c, tw.max(1.0) as u32, (24.0 * s) as u32, s, -1, &[Line { text: title, size: 16.0, bold: true, color: TEXT, top: 0.0 }])?)?;
        t1.SetSize(v2(tw.max(1.0), 24.0 * s))?;
        add.at(&t1, tx, h / 2.0 - 23.0 * s)?;
        let t2 = c.CreateSpriteVisual()?;
        t2.SetBrush(&self.gfx.text_brush(&c, tw.max(1.0) as u32, (20.0 * s) as u32, s, -1, &[Line { text: &sub, size: 12.5, bold: false, color: TEXT2, top: 0.0 }])?)?;
        t2.SetSize(v2(tw.max(1.0), 20.0 * s))?;
        add.at(&t2, tx, h / 2.0 + 2.0 * s)?;
        // Cancelar, then the hold button (its fill grows as you hold)
        let cancel = (w - 16.0 * s - bw - 8.0 * s - cw, (h - bh) / 2.0, cw, bh);
        let cl = c.CreateSpriteVisual()?;
        cl.SetBrush(&self.gfx.text_brush(&c, cw as u32, bh as u32, s, 0, &[Line { text: "Cancelar", size: 13.5, bold: true, color: TEXT2, top: 11.0 }])?)?;
        cl.SetSize(v2(cw, bh))?;
        add.at(&cl, cancel.0, cancel.1)?;
        let btn = (w - 16.0 * s - bw, (h - bh) / 2.0, bw, bh);
        let bc = c.CreateContainerVisual()?;
        bc.SetSize(v2(bw, bh))?;
        let bclip = c.CreateRoundedRectangleGeometry()?;
        bclip.SetSize(v2(bw, bh))?;
        bclip.SetCornerRadius(v2(bh / 2.0, bh / 2.0))?;
        bc.SetClip(&c.CreateGeometricClipWithGeometry(&bclip)?)?;
        add.at(&bc, btn.0, btn.1)?;
        let back = c.CreateSpriteVisual()?;
        back.SetBrush(&c.CreateColorBrushWithColor(Rgba(255, 69, 58, 0.22).ui())?)?;
        back.SetSize(v2(bw, bh))?;
        bc.Children()?.InsertAtTop(&back)?;
        let fill = c.CreateSpriteVisual()?;
        fill.SetBrush(&c.CreateColorBrushWithColor(RED_A.ui())?)?;
        fill.SetSize(v2(0.0, bh))?;
        bc.Children()?.InsertAtTop(&fill)?;
        let label = c.CreateSpriteVisual()?;
        label.SetBrush(&self.gfx.text_brush(&c, bw as u32, bh as u32, s, 0, &[Line { text: hold_label, size: 13.5, bold: true, color: TEXT, top: 11.0 }])?)?;
        label.SetSize(v2(bw, bh))?;
        bc.Children()?.InsertAtTop(&label)?;
        root.SetCenterPoint(Vector3 { X: w / 2.0, Y: h + 12.0 * s, Z: 0.0 })?; // it grows out of the dock under it
        self.root.Children()?.InsertAtTop(&root)?;
        let mut amp = Spring::new((0.6, 0.35), 0.002);
        amp.set(1.0, true);
        Ok(Alerta { ask, root, fill, label, rect: (x, y, w, h), btn, cancel, t: Spring::new(GROW, 0.001).with(1.0), hold: Spring::new(LETGO, 0.001), holding: false, done: None, wave, amp, demo })
    }

    pub(super) fn alert_close(&mut self) {
        if let Some(a) = &mut self.alerta { a.t.tune(SHRINK_A); a.t.set(0.0, false); a.holding = false; }
        unsafe { let _ = ReleaseCapture(); }
        self.kick();
    }

    pub(super) fn alert_at(&self, x: f32, y: f32) -> bool {
        self.alerta.as_ref().is_some_and(|a| { let (rx, ry, rw, rh) = a.rect; x >= rx && x <= rx + rw && y >= ry && y <= ry + rh })
    }
    pub(super) fn alert_rect(&self) -> Option<(f32, f32, f32, f32)> { self.alerta.as_ref().map(|a| a.rect) }

    /// A press: on the button it starts holding; anywhere else (outside the capsule, or Cancelar) it is a no.
    pub(super) fn alert_down(&mut self, x: f32, y: f32) {
        let Some(a) = &mut self.alerta else { return };
        if a.done.is_some() { return; }
        let (lx, ly) = (x - a.rect.0, y - a.rect.1);
        let inb = |r: (f32, f32, f32, f32)| lx >= r.0 && lx <= r.0 + r.2 && ly >= r.1 && ly <= r.1 + r.3;
        if inb(a.btn) {
            a.holding = true;
            unsafe { SetCapture(self.hwnd); }
            self.kick();
        } else if inb(a.cancel) || !self.alert_at(x, y) {
            self.alert_close();
        }
    }
    /// Let go: early, everything flows back.
    pub(super) fn alert_up(&mut self) {
        let Some(a) = &mut self.alerta else { return };
        if a.holding && a.done.is_none() {
            a.holding = false;
            a.hold.set(0.0, false); // from where the hand left it
            a.amp.v += 4.0;
            unsafe { let _ = ReleaseCapture(); }
            self.kick();
        }
    }
    pub(super) fn alert_key(&mut self, vk: u32) -> bool {
        if self.alerta.is_none() { return false; }
        if vk == 0x1B { self.alert_close(); }
        true // while it asks, the keys are its own (no Enter: it is held, not clicked)
    }

    pub(super) fn alert_tick(&mut self, dt: f32) -> bool {
        let Some(a) = &mut self.alerta else { return false };
        let mut moving = a.t.step(dt) | a.amp.step(dt);
        if a.holding {
            a.hold.x = (a.hold.x + dt / HOLD_S).min(1.0);
            a.hold.v = 1.0 / HOLD_S;
            a.hold.to = a.hold.x;
            moving = true;
            if a.hold.x >= 1.0 && a.done.is_none() {
                a.holding = false;
                a.done = Some(Instant::now());
                a.amp.v += 7.0;
                let (ask, demo) = (a.ask, a.demo);
                unsafe { let _ = ReleaseCapture(); }
                if !demo { self.alert_do(ask); }
            }
        } else {
            moving |= self.alerta.as_mut().is_some_and(|a| a.hold.step(dt));
        }
        let Some(a) = &mut self.alerta else { return moving };
        // done: a breath with the button full, then back into the dock
        if a.done.is_some_and(|d| d.elapsed().as_millis() > 260) && a.t.to == 1.0 { a.t.tune(SHRINK_A); a.t.set(0.0, false); }
        if a.done.is_some() { moving = true; }
        if a.t.to == 0.0 && a.t.resting() {
            self.alert_drop();
            self.set_region();
            self.sync_reveal();
            return false;
        }
        moving
    }

    pub(super) fn alert_draw(&self) -> Result<()> {
        let Some(a) = &self.alerta else { return Ok(()) };
        let s = self.s;
        let t = a.t.x;
        let k = 0.55 + 0.45 * t;
        a.root.SetScale(Vector3 { X: k, Y: 0.4 + 0.6 * t, Z: 1.0 })?;
        a.root.SetOpacity((t * 1.6).clamp(0.0, 1.0))?;
        a.root.SetOffset(v3(a.rect.0, a.rect.1 + (1.0 - t) * 18.0 * s))?;
        // the hold, eased: slow to start, quick to finish (a press that means it)
        let p = a.hold.x.clamp(0.0, 1.0);
        let e = p * p * (3.0 - 2.0 * p);
        a.fill.SetSize(v2(a.btn.2 * e, a.btn.3))?;
        a.label.SetOpacity(if a.done.is_some() { 1.0 } else { 1.0 })?;
        if let Some((w, lv)) = &a.wave { super::bin::wave_draw(w, lv * (1.0 - e), a.amp.x + 1.4 * e, true)?; }
        Ok(())
    }

    pub(super) fn alert_snap(&mut self) {
        if let Some(a) = &mut self.alerta { a.t.set(a.t.to, true); a.hold.set(a.hold.to, true); }
    }

    /// Held all the way: it happens.
    fn alert_do(&mut self, ask: Ask) {
        match ask {
            Ask::Trash => {
                self.send("trashempty!");
                let _ = self.bin_set_target(0.0); // the dock's basket drains too, the real count follows
            }
            Ask::Power(what) => { self.close_launcher(); self.send(&format!("power {what}")); }
            Ask::Defaults => self.ajustes_confirmed("defaults"),
            Ask::Uninstall => self.ajustes_confirmed("uninstall"),
        }
    }
}

trait With { fn with(self, to: f32) -> Self; }
impl With for Spring { fn with(mut self, to: f32) -> Self { self.set(to, false); self } }
