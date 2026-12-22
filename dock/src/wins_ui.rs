//! An open app's windows (2026-12-18, replacing a separate GDI window): resting on its icon, a card of the dock's own
//! glass (the same blur and tint) floats up over it ("o preview pode surgir fora" do deck) with one card per window: the
//! app's icon, the window's title, a close button on hover, and the window live (a DWM thumbnail, the taskbar's own
//! technique, drawn into the dock's window). The glass pops in, the cards follow one after another; the thumbnails follow
//! their cards (DWM draws them above the dock's visuals, so draw() moves them with every frame). The app's pendências
//! sit under the row.
use super::*;
use windows::Win32::Graphics::Dwm::{DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES};

const CARD_W: f32 = 236.0;
const HEAD: f32 = 34.0; // the icon and title row
const SCREEN_H: f32 = 128.0;
const INSET: f32 = 8.0;
const GAP: f32 = 10.0;
const PAD: f32 = 10.0;
const MAX_WINS: usize = 5;
/// window cards, panel-local px
pub(super) fn card_h(s: f32) -> f32 { (HEAD + SCREEN_H + INSET) * s }

/// One live window: its DWM thumbnail, the card it sits in, and where in that card (panel-local px).
pub(super) struct Thumb { pub id: isize, pub card: usize, pub dst: (f32, f32, f32, f32) }
impl Thumb {
    pub fn unregister(&self) { unsafe { let _ = DwmUnregisterThumbnail(self.id); } }
}

fn title(h: i64) -> String {
    let mut b = [0u16; 256];
    // another process's window: its caption is read without a message (no wait on a busy app)
    let n = unsafe { GetWindowTextW(HWND(h as _), &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

impl Dock {
    /// Resting on an open app: its windows (and pendências) rise out of the dock. True when it opened.
    pub(super) fn wins_open(&mut self, key: &str) -> bool {
        if !crate::settings::flag("/dock/previews", true) || self.app(key).is_none_or(|a| a.wins.is_empty()) { return false; }
        self.wins_key = Some(key.to_owned());
        self.pend_key = Some(key.to_owned());
        if self.panel_is(PanelKind::Wins) { self.cards_born = Instant::now(); self.panel_rebuild(PanelKind::Wins); return true; }
        self.toggle_panel(PanelKind::Wins);
        self.panel.is_some()
    }

    /// The windows (or the pendências) under an open card row changed: laid out again in place.
    pub(super) fn wins_refresh(&mut self) {
        if !self.panel_is(PanelKind::Wins) { return; }
        let Some(key) = self.wins_key.clone() else { return };
        let wins = self.app(&key).map(|a| a.wins.clone()).unwrap_or_default();
        if wins.is_empty() { self.close_panel(); return; }
        if wins.iter().take(MAX_WINS).copied().collect::<Vec<_>>() != self.wins_shown || self.pend_rows(&key).len() != self.pend_shown {
            self.panel_rebuild(PanelKind::Wins);
        }
    }

    /// The cards into `vis`; `old` are the thumbnails of the row this one replaces (kept for the windows still there:
    /// no blink). Returns the grown part's size.
    pub(super) fn wins_build(&mut self, vis: &ContainerVisual, hits: &mut Vec<PanelHits>, cards: &mut Vec<Card>, thumbs: &mut Vec<Thumb>, mut old: Vec<Thumb>, old_wins: &[i64]) -> Result<(f32, f32)> {
        let s = self.s;
        let c = self.c.clone();
        let key = self.wins_key.clone().unwrap_or_default();
        let wins: Vec<i64> = self.app(&key).map(|a| a.wins.iter().take(MAX_WINS).copied().collect()).unwrap_or_default();
        let n = wins.len().max(1);
        let (cw, ch) = (CARD_W * s, card_h(s));
        let row_w = n as f32 * cw + (n - 1) as f32 * GAP * s;
        // the app's pendências, under the windows
        let (pend_w, pend_h) = self.pend_grid_size(&key);
        let side = PAD * s;
        let w = row_w.max(pend_w) + 2.0 * side;
        let h = PAD * s + ch + if pend_h > 0.0 { GAP * s + pend_h } else { 0.0 } + PAD * s;
        let ox = (w - row_w) / 2.0;
        let icon = self.app_icons.get(&key).cloned();
        let tint = self.tints.get(&key).copied().unwrap_or(BLUE);
        for (i, &hw) in wins.iter().enumerate() {
            let (x, y) = (ox + i as f32 * (cw + GAP * s), PAD * s);
            let card = c.CreateContainerVisual()?;
            card.SetSize(v2(cw, ch))?;
            card.SetOffset(v3(x, y))?;
            card.SetCenterPoint(Vector3 { X: cw / 2.0, Y: ch, Z: 0.0 })?;
            vis.Children()?.InsertAtTop(&card)?;
            let kids = card.Children()?;
            // the card: a faint rim, then its face washed with the app's colour from the top
            let rim = c.CreateSpriteVisual()?;
            solid(&c, &rim, Rgba(255, 255, 255, 0.09), cw, ch, 18.0 * s)?;
            kids.InsertAtTop(&rim)?;
            let face = c.CreateSpriteVisual()?;
            face.SetBrush(&wash(&c, tint, 0.16, Rgba(255, 255, 255, 0.035), false)?)?;
            face.SetSize(v2(cw - 2.0 * s, ch - 2.0 * s))?;
            face.SetClip(&rounded_clip(&c, cw - 2.0 * s, ch - 2.0 * s, 17.0 * s)?)?;
            face.SetOffset(v3(s, s))?;
            kids.InsertAtTop(&face)?;
            let hover = c.CreateSpriteVisual()?;
            solid(&c, &hover, Rgba(255, 255, 255, 0.07), cw, ch, 18.0 * s)?;
            hover.SetOpacity(0.0)?;
            kids.InsertAtTop(&hover)?;
            // the screen: the window's place (dark), its app's icon faint in the middle for a window DWM shows nothing of
            let (sx, sy, sw, sh) = (INSET * s, HEAD * s, cw - 2.0 * INSET * s, SCREEN_H * s);
            let screen = c.CreateSpriteVisual()?;
            solid(&c, &screen, Rgba(0, 0, 0, 0.28), sw, sh, 11.0 * s)?;
            screen.SetOffset(v3(sx, sy))?;
            kids.InsertAtTop(&screen)?;
            if let Some(b) = &icon {
                let big = c.CreateSpriteVisual()?;
                big.SetBrush(b)?;
                big.SetSize(v2(44.0 * s, 44.0 * s))?;
                big.SetOffset(v3(sx + (sw - 44.0 * s) / 2.0, sy + (sh - 44.0 * s) / 2.0))?;
                big.SetOpacity(0.35)?;
                kids.InsertAtTop(&big)?;
                let small = c.CreateSpriteVisual()?;
                small.SetBrush(b)?;
                small.SetSize(v2(18.0 * s, 18.0 * s))?;
                small.SetOffset(v3(12.0 * s, 8.0 * s))?;
                kids.InsertAtTop(&small)?;
            }
            // the title, room left for the close button
            let tw = cw - 40.0 * s - 34.0 * s;
            let name = title(hw);
            let name = if name.is_empty() { self.app(&key).map(|a| a.name.clone()).unwrap_or_default() } else { name };
            let tb = self.gfx.text_brush(&c, tw as u32, (20.0 * s) as u32, s, -1, &[Line { text: &name, size: 12.5, bold: true, color: TEXT, top: 1.0 }])?;
            let t = c.CreateSpriteVisual()?;
            t.SetBrush(&tb)?;
            t.SetSize(v2(tw, 20.0 * s))?;
            t.SetOffset(v3(38.0 * s, 8.0 * s))?;
            kids.InsertAtTop(&t)?;
            // the close button: shown with the card's hover, red under the cursor
            let (bx, by, bd) = (cw - 30.0 * s, 6.0 * s, 22.0 * s);
            let close_hot = c.CreateSpriteVisual()?;
            solid(&c, &close_hot, Rgba(0xE8, 0x3B, 0x2E, 1.0), bd, bd, bd / 2.0)?;
            close_hot.SetOffset(v3(bx, by))?;
            close_hot.SetOpacity(0.0)?;
            kids.InsertAtTop(&close_hot)?;
            if let Some(b) = self.svg("close", 10.0, TEXT) {
                let x = c.CreateSpriteVisual()?;
                x.SetBrush(&b)?;
                x.SetSize(v2(10.0 * s, 10.0 * s))?;
                x.SetOffset(v3(bx + (bd - 10.0 * s) / 2.0, by + (bd - 10.0 * s) / 2.0))?;
                // inside the hover: it shows with the card
                hover.Children()?.InsertAtTop(&x)?;
            }
            hits.push(((x + bx - 4.0 * s, y + by - 4.0 * s, bd + 8.0 * s, bd + 8.0 * s), PanelHit::WinClose(hw), Some(close_hot)));
            hits.push(((x, y, cw, ch), PanelHit::Win(hw), Some(hover)));
            // the window itself, fitted in the screen
            let src = HWND(hw as _);
            let id = match old.iter().position(|t| old_wins.get(t.card) == Some(&hw)) {
                Some(j) => old.swap_remove(j).id,
                None => match unsafe { DwmRegisterThumbnail(self.hwnd, src) } { Ok(id) => id, Err(_) => { cards.push(Card { vis: card, i, rect: (x, y, cw, ch) }); continue; } },
            };
            let sz = unsafe { DwmQueryThumbnailSourceSize(id) }.unwrap_or(SIZE { cx: 16, cy: 9 });
            let f = ((sw - 4.0 * s) / sz.cx.max(1) as f32).min((sh - 4.0 * s) / sz.cy.max(1) as f32);
            let (dw, dh) = (sz.cx as f32 * f, sz.cy as f32 * f);
            thumbs.push(Thumb { id, card: i, dst: (x + sx + (sw - dw) / 2.0, y + sy + (sh - dh) / 2.0, dw, dh) });
            cards.push(Card { vis: card, i, rect: (x, y, cw, ch) });
        }
        for t in old { t.unregister(); } // windows gone since
        if pend_h > 0.0 {
            let (px, py) = ((w - pend_w) / 2.0, PAD * s + ch + GAP * s);
            self.pend_grid(vis, hits, cards, &key, px, py, n)?;
        }
        self.wins_shown = wins;
        self.pend_shown = self.pend_rows(&key).len();
        Ok((w, h))
    }

    /// The thumbnails follow their cards' entrance (draw() moves the cards): `e` per card (0..1), `dy` the dock's own
    /// offset (it rises from under the edge).
    /// `kp` / `rise`: the glass's own scale (about its centre point) and rise as it pops in.
    pub(super) fn wins_frame(&self, p: &Panel, e: &[f32], dy: f32, kp: f32, rise: f32) {
        let s = self.s;
        let cp = p.vis.CenterPoint().unwrap_or_default();
        for t in &p.thumbs {
            let k = e.get(t.card).copied().unwrap_or(0.0);
            let Some(c) = p.cards.iter().find(|c| c.i == t.card) else { continue };
            // the same transform as the card: scaled about its bottom centre, risen into place
            let (cx, cy) = (c.rect.0 + c.rect.2 / 2.0, c.rect.1 + c.rect.3);
            let sc = 0.92 + 0.08 * k;
            let (x, y, w, h) = t.dst;
            // the card's transform, then the glass's
            let (x1, y1) = (cx + (x - cx) * sc, cy + (y - cy) * sc + (1.0 - k) * 16.0 * s);
            let (x0, y0) = (cp.X + (x1 - cp.X) * kp + p.rect.0, cp.Y + (y1 - cp.Y) * kp + p.rect.1 + rise + dy);
            let (w, h) = (w * sc * kp, h * sc * kp);
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: 0x1 | 0x4 | 0x8 | 0x10,
                rcDestination: RECT { left: x0.round() as i32, top: y0.round() as i32, right: (x0 + w).round() as i32, bottom: (y0 + h).round() as i32 },
                opacity: (k * k * 255.0) as u8,
                fVisible: (k > 0.01).into(),
                fSourceClientAreaOnly: TRUE,
                ..Default::default()
            };
            unsafe { let _ = DwmUpdateThumbnailProperties(t.id, &props); }
        }
    }

    /// A click on a card brings its window; on its X, the window is asked to close (it may still ask to save).
    pub(super) fn wins_click(&mut self, hit: PanelHit) {
        match hit {
            PanelHit::Win(h) => { self.close_panel(); self.send(&format!("activate {h}")); }
            PanelHit::WinClose(h) => unsafe { let _ = PostMessageW(HWND(h as _), WM_CLOSE, WPARAM(0), LPARAM(0)); },
            _ => {}
        }
    }

    /// x of a row `row_w` wide inside a panel `w` wide, centred over `key`'s icon as far as the panel allows
    pub(super) fn over_icon(&self, key: &str, w: f32, row_w: f32, side: f32) -> f32 {
        let deck_x = self.lay.pill_x + self.lay.pill_w / 2.0 - w / 2.0;
        (self.icon_x(&Kind::App(key.to_owned())) - deck_x - row_w / 2.0).clamp(side, (w - row_w - side).max(side))
    }
    /// the centre of `key`'s icon, window px (the dock's middle if it has none)
    pub(super) fn icon_x(&self, kind: &Kind) -> f32 {
        let i = self.items.iter().position(|it| it.kind == *kind);
        i.and_then(|i| self.hit.get(i)).map_or(self.lay.pill_x + self.lay.pill_w / 2.0, |h| h.0)
    }

    /// A floating card's glass: the dock's own (the desktop blurred, the same dark tint), rounded `r`, light along its top
    /// edge. The windows' card, the sound panel, the notes.
    pub(super) fn glass(&self, vis: &ContainerVisual, w: f32, h: f32, r: f32) -> Result<()> {
        let c = &self.c;
        let glass = c.CreateContainerVisual()?;
        glass.SetSize(v2(w, h))?;
        glass.SetClip(&rounded_clip(c, w, h, r)?)?;
        for brush in [c.CreateHostBackdropBrush()?.cast::<CompositionBrush>()?, c.CreateColorBrushWithColor(PILL_TINT.ui())?.cast()?] {
            let v = c.CreateSpriteVisual()?;
            v.SetSize(v2(w, h))?;
            v.SetBrush(&brush)?;
            glass.Children()?.InsertAtTop(&v)?;
        }
        // a hairline of light along the top edge, as glass catches it
        let edge = c.CreateSpriteVisual()?;
        let g = c.CreateLinearGradientBrush()?;
        g.SetEndPoint(v2(0.0, 1.0))?;
        for (o, col) in [(0.0, Rgba(255, 255, 255, 0.10)), (0.12, Rgba(255, 255, 255, 0.0)), (1.0, Rgba(255, 255, 255, 0.0))] {
            g.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(o, col.ui())?)?;
        }
        edge.SetBrush(&g)?;
        edge.SetSize(v2(w, h))?;
        glass.Children()?.InsertAtTop(&edge)?;
        vis.Children()?.InsertAtBottom(&glass)
    }
}

/// A card's face: `tint` at `a` from the top-left fading into `base` (the app's colour: each app's cards its own).
pub(super) fn wash(c: &Compositor, tint: Rgba, a: f32, base: Rgba, sideways: bool) -> Result<CompositionBrush> {
    let g = c.CreateLinearGradientBrush()?;
    g.SetStartPoint(v2(0.0, 0.0))?;
    g.SetEndPoint(if sideways { v2(1.0, 0.0) } else { v2(0.35, 1.0) })?;
    let mix = Rgba(tint.0, tint.1, tint.2, a);
    for (o, col) in [(0.0, mix), (0.65, base), (1.0, base)] { g.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(o, col.ui())?)?; }
    g.cast()
}

/// An app's colour from its icon: the average of its vivid pixels (grey and transparent ones left out), brightened.
pub(super) fn icon_tint(px: &[u8]) -> Option<Rgba> {
    let (mut r, mut g, mut b, mut n) = (0f32, 0f32, 0f32, 0f32);
    for p in px.chunks_exact(4) {
        let a = p[3] as f32 / 255.0;
        if a < 0.5 { continue; }
        let (pb, pg, pr) = (p[0] as f32 / a, p[1] as f32 / a, p[2] as f32 / a); // premultiplied
        let (mx, mn) = (pr.max(pg).max(pb), pr.min(pg).min(pb));
        let sat = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
        if sat < 0.25 || mx < 60.0 { continue; }
        let wgt = sat * sat;
        (r, g, b, n) = (r + pr * wgt, g + pg * wgt, b + pb * wgt, n + wgt);
    }
    if n < 1.0 { return None; }
    let (r, g, b) = (r / n, g / n, b / n);
    let k = 235.0 / r.max(g).max(b).max(1.0);
    Some(Rgba((r * k).min(255.0) as u8, (g * k).min(255.0) as u8, (b * k).min(255.0) as u8, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tint_is_the_vivid_colour() {
        // a Claude-orange icon with a white glyph and a transparent corner: orange, not washed out by the white
        let mut px = vec![];
        for i in 0..100 { px.extend_from_slice(&if i < 60 { [0x57, 0x77, 0xD9, 255] } else if i < 90 { [255, 255, 255, 255] } else { [0, 0, 0, 0] }); }
        let t = icon_tint(&px).unwrap();
        assert!(t.0 > t.1 && t.1 > t.2 && t.0 >= 230, "{t:?}");
        assert_eq!(icon_tint(&[200, 200, 200, 255].repeat(50)), None, "grey: no tint");
    }
}
