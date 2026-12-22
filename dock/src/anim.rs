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
/// Pixel art on screen: one small surface the size of the canvas, scaled up with no smoothing (2026-12-18: it was one
/// compositor cell per pixel; a dancing mascot changed hundreds of them a frame, 14 % of a core on the dock's UI thread).
pub struct PixelGrid { pub root: ContainerVisual, surface: CompositionDrawingSurface, last: Vec<u32>, w: u32, h: u32 }
impl PixelGrid {
    /// `w` x `h` cells of `u` px
    pub fn new(c: &Compositor, gfx: &crate::gfx::Gfx, w: i32, h: i32, u: f32) -> Result<PixelGrid> {
        let root = c.CreateContainerVisual()?;
        root.SetSize(Vector2 { X: w as f32 * u, Y: h as f32 * u })?;
        let (surface, brush) = gfx.pixel_surface(c, w as u32, h as u32)?;
        let v = c.CreateSpriteVisual()?;
        v.SetBrush(&brush)?;
        v.SetSize(Vector2 { X: w as f32 * u, Y: h as f32 * u })?;
        root.Children()?.InsertAtTop(&v)?;
        Ok(PixelGrid { root, surface, last: Vec::new(), w: w as u32, h: h as u32 })
    }
    /// shows `px` (ARGB per cell, 0 = empty): one repaint, only when something changed
    pub fn show(&mut self, gfx: &crate::gfx::Gfx, px: &[u32]) -> Result<()> {
        if self.last == px { return Ok(()); }
        gfx.paint_pixels(&self.surface, px, self.w, self.h)?;
        self.last.clear();
        self.last.extend_from_slice(px);
        Ok(())
    }
}
