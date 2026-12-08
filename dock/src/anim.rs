//! The shimmer on the Claude status label (Claude Code's own "✻ Thinking…" sweep), run by the compositor (DWM): once set
//! up it costs this process nothing. The mascot and the "Modo Omega" pill are pixel-art frames (clawd.rs, omega.rs).
use crate::gfx::Rgba;
use windows::core::*;
use windows::Foundation::Numerics::Vector2;
use windows::Foundation::TimeSpan;
use windows::UI::Composition::*;

pub const CLAY: Rgba = Rgba(0xD9, 0x77, 0x57, 1.0);

/// Text that shimmers: `mask` (the text, drawn opaque) shows `base` with a `glow` band sweeping across every `period` ms.
/// `w` px wide.
pub fn shimmer(c: &Compositor, mask: &CompositionSurfaceBrush, w: f32, base: Rgba, glow: Rgba, period: f32) -> Result<CompositionBrush> {
    let v2 = |x: f32, y: f32| Vector2 { X: x, Y: y };
    let g = c.CreateLinearGradientBrush()?;
    g.SetMappingMode(CompositionMappingMode::Absolute)?;
    let band = 46.0f32.max(w * 0.35);
    g.SetEndPoint(v2(band, 0.0))?;
    for (o, col) in [(0.0, base), (0.5, glow), (1.0, base)] { g.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(o, col.ui())?)?; }
    // the band crosses, then rests off to the right for a moment (the CLI pauses between sweeps too)
    let a = c.CreateVector2KeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v2(-band, 0.0))?;
    a.InsertKeyFrameWithEasingFunction(0.7, v2(w + band, 0.0), &c.CreateCubicBezierEasingFunction(v2(0.45, 0.0), v2(0.55, 1.0))?)?;
    a.InsertKeyFrame(1.0, v2(w + band, 0.0))?;
    a.SetDuration(TimeSpan { Duration: (period * 10_000.0) as i64 })?;
    a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
    g.StartAnimation(&HSTRING::from("Offset"), &a)?;
    let m = c.CreateMaskBrush()?;
    m.SetSource(&g)?;
    m.SetMask(mask)?;
    m.cast()
}

/// Pixel art on the compositor: one tiny solid sprite per art pixel. A frame only changes the colour of the cells that
/// differ from the last one (a few dozen per frame), so nothing is drawn or uploaded (painting a surface through the
/// software D2D device cost ~8 ms a frame: 10 % of a core at 12 fps).
pub struct PixelGrid { pub root: ContainerVisual, cells: Vec<SpriteVisual>, last: Vec<u32>, brushes: std::collections::HashMap<u32, CompositionColorBrush>, c: Compositor }
impl PixelGrid {
    /// `w` x `h` cells of `u` px
    pub fn new(c: &Compositor, w: i32, h: i32, u: f32) -> Result<PixelGrid> {
        let root = c.CreateContainerVisual()?;
        root.SetSize(Vector2 { X: w as f32 * u, Y: h as f32 * u })?;
        let mut cells = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let v = c.CreateSpriteVisual()?;
                v.SetSize(Vector2 { X: u, Y: u })?;
                v.SetOffset(windows::Foundation::Numerics::Vector3 { X: x as f32 * u, Y: y as f32 * u, Z: 0.0 })?;
                v.SetIsVisible(false)?;
                root.Children()?.InsertAtTop(&v)?;
                cells.push(v);
            }
        }
        Ok(PixelGrid { root, last: vec![0; cells.len()], cells, brushes: Default::default(), c: c.clone() })
    }
    /// shows `px` (ARGB per cell, 0 = empty)
    pub fn show(&mut self, px: &[u32]) -> Result<()> {
        for (i, &col) in px.iter().enumerate().take(self.cells.len()) {
            if self.last[i] == col { continue; }
            let cell = &self.cells[i];
            if col >> 24 == 0 {
                cell.SetIsVisible(false)?;
            } else {
                if !self.brushes.contains_key(&col) {
                    let ui = windows::UI::Color { A: (col >> 24) as u8, R: (col >> 16) as u8, G: (col >> 8) as u8, B: col as u8 };
                    self.brushes.insert(col, self.c.CreateColorBrushWithColor(ui)?);
                }
                cell.SetBrush(&self.brushes[&col])?;
                cell.SetIsVisible(true)?;
            }
            self.last[i] = col;
        }
        Ok(())
    }
}
