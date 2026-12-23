//! Pixels and paths for the compositor, drawn once per change with Direct2D on a WARP device: SVG icons (icons.rs),
//! text (DirectWrite), images (WIC: PNG/JPEG), battery rings; plus path geometries handed over as CompositionPaths.

use windows::{
    core::*,
    Foundation::Numerics::Matrix3x2,
    Foundation::Size,
    Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    Graphics::IGeometrySource2D,
    UI::Composition::*,
    Win32::Foundation::*,
    Win32::Graphics::Direct2D::Common::*,
    Win32::Graphics::Direct2D::*,
    Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP,
    Win32::Graphics::Direct3D11::*,
    Win32::Graphics::DirectWrite::*,
    Win32::Graphics::Dxgi::Common::*,
    Win32::Graphics::Dxgi::IDXGIDevice,
    Win32::Graphics::Imaging::*,
    Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
    Win32::System::WinRT::Composition::{ICompositionDrawingSurfaceInterop, ICompositorInterop},
    Win32::System::WinRT::Graphics::Direct2D::{IGeometrySource2DInterop, IGeometrySource2DInterop_Impl},
    Win32::UI::Shell::SHCreateMemStream,
};

/// tokens.css colours.
pub const TEXT: Rgba = Rgba(0xF5, 0xF5, 0xF7, 1.0);
pub const TEXT2: Rgba = Rgba(235, 235, 245, 0.58);
pub const TEXT3: Rgba = Rgba(235, 235, 245, 0.3);
/// the Omega brand blue (brand/logo/GUIA.md)
pub const BLUE: Rgba = Rgba(0x38, 0x84, 0xFC, 1.0);
pub const AMBER: Rgba = Rgba(0xFF, 0x9F, 0x0A, 1.0);
pub const GREEN: Rgba = Rgba(0x30, 0xD1, 0x58, 1.0);
pub const RED: Rgba = Rgba(0xFF, 0x45, 0x3A, 1.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub f32);

impl Rgba {
    pub fn d2d(self) -> D2D1_COLOR_F { D2D1_COLOR_F { r: self.0 as f32 / 255.0, g: self.1 as f32 / 255.0, b: self.2 as f32 / 255.0, a: self.3 } }
    /// Colour for SVG: Direct2D's SVG renderer rejects rgba() in strokes (measured: nothing painted), so the colour goes
    /// as rgb() and the alpha as an opacity attribute.
    pub fn rgb(self) -> String { format!("rgb({},{},{})", self.0, self.1, self.2) }
    pub fn ui(self) -> windows::UI::Color { windows::UI::Color { A: (self.3 * 255.0).round() as u8, R: self.0, G: self.1, B: self.2 } }
}

/// One line of text in a drawn surface.
pub struct Line<'a> {
    pub text: &'a str,
    pub size: f32, // DIPs
    pub bold: bool,
    pub color: Rgba,
    pub top: f32, // DIPs from the top
}

pub struct Gfx {
    device: CompositionGraphicsDevice,
    pub factory: ID2D1Factory1,
    wic: IWICImagingFactory,
    dw: IDWriteFactory,
}

impl Gfx {
    /// WARP (software) device: everything here is drawn once per change, and a hardware device loads the GPU driver into
    /// this process (measured: 1.8 -> 60 MB private). Composition itself still runs on the GPU, in DWM.
    pub fn new(c: &Compositor) -> Result<Gfx> {
        unsafe {
            let mut d3d = None;
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None)?;
            let dxgi: IDXGIDevice = d3d.ok_or_else(|| Error::from(E_FAIL))?.cast()?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = factory.CreateDevice(&dxgi)?;
            let device = c.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&d2d)?;
            let wic = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let dw = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Gfx { device, factory, wic, dw })
        }
    }

    /// An icon from icons.rs, `px` square, in `color`.
    pub fn svg_brush(&self, c: &Compositor, name: &str, px: u32, color: Rgba) -> Result<CompositionSurfaceBrush> {
        let svg = tint(&crate::icons::svg(name).ok_or_else(|| Error::from(E_INVALIDARG))?, color);
        self.draw(c, px, px, |ctx, at| unsafe { draw_svg(ctx, &svg, at, 0.0, 0.0, px as f32) })
    }

    /// A PNG/JPEG. `cover`: a square of that many px filled like CSS `background-size: cover` (album art); else as is.
    pub fn image_brush(&self, c: &Compositor, bytes: &[u8], cover: Option<u32>) -> Result<CompositionSurfaceBrush> {
        let (px, w, h) = self.decode(bytes)?;
        let (sw, sh) = cover.map_or((w, h), |side| (side, side));
        self.draw(c, sw, sh, |ctx, at| unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: pbgra(), dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let bmp = ctx.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr() as _), w * 4, &props)?;
            let side = w.min(h) as f32; // cover: the centred square of the source
            let src = if cover.is_some() {
                D2D_RECT_F { left: (w as f32 - side) / 2.0, top: (h as f32 - side) / 2.0, right: (w as f32 + side) / 2.0, bottom: (h as f32 + side) / 2.0 }
            } else {
                D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 }
            };
            let dst = D2D_RECT_F { left: at.0, top: at.1, right: at.0 + sw as f32, bottom: at.1 + sh as f32 };
            ctx.DrawBitmap(&bmp, Some(&dst), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, Some(&src), None);
            Ok(())
        })
    }

    /// Premultiplied BGRA pixels (the tray icons) as a brush.
    pub fn pixels_brush(&self, c: &Compositor, px: &[u8], w: u32, h: u32) -> Result<CompositionSurfaceBrush> {
        if w == 0 || h == 0 || px.len() < (w * h * 4) as usize { return Err(E_INVALIDARG.into()); }
        self.draw(c, w, h, |ctx, at| unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: pbgra(), dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let bmp = ctx.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr() as _), w * 4, &props)?;
            let dst = D2D_RECT_F { left: at.0, top: at.1, right: at.0 + w as f32, bottom: at.1 + h as f32 };
            ctx.DrawBitmap(&bmp, Some(&dst), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
            Ok(())
        })
    }

    /// A `w` x `h` px surface for pixel art (the mascots), shown scaled up with no smoothing: crisp pixels. Repainted
    /// whole with `paint_pixels`, one upload per frame.
    pub fn pixel_surface(&self, c: &Compositor, w: u32, h: u32) -> Result<(CompositionDrawingSurface, CompositionSurfaceBrush)> {
        let surface = self.device.CreateDrawingSurface(Size { Width: w as f32, Height: h as f32 }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
        let b = c.CreateSurfaceBrushWithSurface(&surface)?;
        b.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::NearestNeighbor)?;
        b.SetStretch(CompositionStretch::Fill)?;
        Ok((surface, b))
    }
    /// `argb` (one 0xAARRGGBB per pixel, row by row) into a surface from `pixel_surface`
    pub fn paint_pixels(&self, surface: &CompositionDrawingSurface, argb: &[u32], w: u32, h: u32) -> Result<()> {
        let mut px = Vec::with_capacity(argb.len() * 4);
        for &c in argb {
            let a = c >> 24;
            let pm = |v: u32| ((v & 0xFF) * a / 255) as u8; // premultiplied
            px.extend_from_slice(&[pm(c), pm(c >> 8), pm(c >> 16), a as u8]);
        }
        self.repaint(surface, w, h, |ctx, at| unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: pbgra(), dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let bmp = ctx.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr() as _), w * 4, &props)?;
            let dst = D2D_RECT_F { left: at.0, top: at.1, right: at.0 + w as f32, bottom: at.1 + h as f32 };
            ctx.DrawBitmap(&bmp, Some(&dst), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None);
            Ok(())
        })
    }

    fn decode(&self, bytes: &[u8]) -> Result<(Vec<u8>, u32, u32)> {
        unsafe {
            let stream = self.wic.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let dec = self.wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            let conv = self.wic.CreateFormatConverter()?;
            conv.Initialize(&dec.GetFrame(0)?, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            let (mut w, mut h) = (0, 0);
            conv.GetSize(&mut w, &mut h)?;
            if w == 0 || h == 0 || w > 2048 || h > 2048 { return Err(E_INVALIDARG.into()); } // icons and thumbnails only
            let mut px = vec![0u8; (w * h * 4) as usize];
            conv.CopyPixels(std::ptr::null(), w * 4, &mut px)?;
            Ok((px, w, h))
        }
    }

    /// Width in px of `text` at `size` px (one line).
    pub fn measure(&self, text: &str, size: f32, bold: bool) -> f32 {
        let run = || -> Result<f32> {
            let t: Vec<u16> = text.encode_utf16().collect();
            let layout = unsafe { self.dw.CreateTextLayout(&t, &self.format(size, bold, DWRITE_TEXT_ALIGNMENT_LEADING)?, 4096.0, 256.0)? };
            let mut m = DWRITE_TEXT_METRICS::default();
            unsafe { layout.GetMetrics(&mut m)? };
            Ok(m.widthIncludingTrailingWhitespace)
        };
        run().unwrap_or(text.chars().count() as f32 * size * 0.55)
    }

    fn format(&self, size: f32, bold: bool, align: DWRITE_TEXT_ALIGNMENT) -> Result<IDWriteTextFormat> {
        unsafe {
            let weight = if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
            let f = self.dw.CreateTextFormat(w!("Segoe UI Variable Text"), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("pt-BR"))?;
            f.SetTextAlignment(align)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
            let sign = self.dw.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(&trim, &sign)?;
            Ok(f)
        }
    }

    /// Lines of text in a w x h px surface, aligned left / centre / right (`align` -1, 0, 1). `s` = DPI scale.
    pub fn text_brush(&self, c: &Compositor, w: u32, h: u32, s: f32, align: i8, lines: &[Line]) -> Result<CompositionSurfaceBrush> {
        let a = match align { -1 => DWRITE_TEXT_ALIGNMENT_LEADING, 0 => DWRITE_TEXT_ALIGNMENT_CENTER, _ => DWRITE_TEXT_ALIGNMENT_TRAILING };
        self.draw(c, w, h, |ctx, at| unsafe {
            for l in lines {
                let f = self.format(l.size * s, l.bold, a)?;
                let b = ctx.CreateSolidColorBrush(&l.color.d2d(), None)?;
                let t: Vec<u16> = l.text.encode_utf16().collect();
                let r = D2D_RECT_F { left: at.0, top: at.1 + l.top * s, right: at.0 + w as f32, bottom: at.1 + h as f32 };
                ctx.DrawText(&t, &f, &r, &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            }
            Ok(())
        })
    }

    /// One line of a command's output, its columns lined up.
    pub fn console(&self, c: &Compositor, w: u32, h: u32, s: f32, text: &str, color: Rgba) -> Result<CompositionSurfaceBrush> {
        self.draw(c, w, h, |ctx, at| unsafe {
            let f = self.dw.CreateTextFormat(w!("Consolas"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 12.0 * s, w!("pt-BR"))?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let b = ctx.CreateSolidColorBrush(&color.d2d(), None)?;
            let r = D2D_RECT_F { left: at.0, top: at.1 + 1.0 * s, right: at.0 + w as f32, bottom: at.1 + h as f32 };
            ctx.DrawText(&text.encode_utf16().collect::<Vec<u16>>(), &f, &r, &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            Ok(())
        })
    }

    /// `text` wrapped to `w` px (paragraphs: the Ajustes' explanations): the brush and its height in px.
    pub fn wrapped(&self, c: &Compositor, w: f32, s: f32, text: &str, size: f32, bold: bool, color: Rgba) -> Result<(CompositionSurfaceBrush, f32)> {
        let t: Vec<u16> = text.encode_utf16().collect();
        let f = self.format(size * s, bold, DWRITE_TEXT_ALIGNMENT_LEADING)?;
        let layout = unsafe {
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            self.dw.CreateTextLayout(&t, &f, w.max(1.0), 4096.0)?
        };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut m)? };
        let h = (m.height + 2.0 * s).ceil();
        let b = self.draw(c, w.ceil() as u32, h as u32, |ctx, at| unsafe {
            let br = ctx.CreateSolidColorBrush(&color.d2d(), None)?;
            ctx.DrawTextLayout(D2D_POINT_2F { x: at.0, y: at.1 + 1.0 * s }, &layout, &br, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            Ok(())
        })?;
        Ok((b, h))
    }

    /// `text` wrapped to `w` px in at most `lines` lines, the last one ending in "…" when it doesn't fit (a notification's
    /// text on a card): the brush and its height in px.
    pub fn para(&self, c: &Compositor, w: f32, s: f32, text: &str, size: f32, color: Rgba, lines: u32) -> Result<(CompositionSurfaceBrush, f32)> {
        let t: Vec<u16> = text.split_whitespace().collect::<Vec<_>>().join(" ").encode_utf16().collect();
        let f = self.format(size * s, false, DWRITE_TEXT_ALIGNMENT_LEADING)?;
        let max_h = (size * s * 1.33 * lines as f32).ceil();
        let layout = unsafe {
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            self.dw.CreateTextLayout(&t, &f, w.max(1.0), max_h)?
        };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut m)? };
        let h = (m.height.min(max_h) + 2.0 * s).ceil();
        let b = self.draw(c, w.ceil() as u32, h as u32, |ctx, at| unsafe {
            let br = ctx.CreateSolidColorBrush(&color.d2d(), None)?;
            ctx.DrawTextLayout(D2D_POINT_2F { x: at.0, y: at.1 + 1.0 * s }, &layout, &br, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            Ok(())
        })?;
        Ok((b, h))
    }

    /// A note's text laid out `w` px wide (notes.rs): wrapped, its lines' metrics and hit tests come from it.
    pub fn note_layout(&self, text: &[u16], w: f32, size: f32) -> Result<IDWriteTextLayout> {
        let f = self.format(size, false, DWRITE_TEXT_ALIGNMENT_LEADING)?;
        unsafe {
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            f.SetTrimming(&DWRITE_TRIMMING::default(), None)?;
            self.dw.CreateTextLayout(text, &f, w.max(1.0), 1.0e6)
        }
    }
    /// A surface to repaint in place (a note's text), drawn smooth.
    pub fn surface(&self, c: &Compositor, w: u32, h: u32) -> Result<(CompositionDrawingSurface, CompositionSurfaceBrush)> {
        let surface = self.device.CreateDrawingSurface(Size { Width: w.max(1) as f32, Height: h.max(1) as f32 }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
        let b = c.CreateSurfaceBrushWithSurface(&surface)?;
        b.SetStretch(CompositionStretch::None)?;
        b.SetHorizontalAlignmentRatio(0.0)?;
        b.SetVerticalAlignmentRatio(0.0)?;
        Ok((surface, b))
    }
    /// `layout` into `surface`; `fx`: stretches in a colour of their own (start, length, colour; clear: not drawn).
    pub fn paint_layout(&self, surface: &CompositionDrawingSurface, w: u32, h: u32, layout: &IDWriteTextLayout, fx: &[(u32, u32, Rgba)]) -> Result<()> {
        self.repaint(surface, w.max(1), h.max(1), |ctx, at| unsafe {
            let text = ctx.CreateSolidColorBrush(&TEXT.d2d(), None)?;
            for &(start, length, color) in fx {
                layout.SetDrawingEffect(&ctx.CreateSolidColorBrush(&color.d2d(), None)?, DWRITE_TEXT_RANGE { startPosition: start, length })?;
            }
            ctx.DrawTextLayout(D2D_POINT_2F { x: at.0, y: at.1 }, layout, &text, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            Ok(())
        })
    }

    /// A battery chip: a 30 px ring filled to `level` in `color`, the device icon inside; no number (the user, 2026-12-07:
    /// "só o círculo, mais grosso"; the level stays in the hover label). 30 x 30 DIPs.
    pub fn chip_brush(&self, c: &Compositor, s: f32, level: Option<u8>, color: Rgba, icon: &str) -> Result<CompositionSurfaceBrush> {
        let px = (30.0 * s).ceil() as u32;
        let (size, stroke) = (30.0f32, 4.0f32);
        let (cx, r) = (size / 2.0, size / 2.0 - stroke / 2.0 - 0.5);
        let circ = std::f32::consts::TAU * r;
        let fill = circ * level.unwrap_or(0).min(100) as f32 / 100.0;
        // the dash is the arc's real length (Direct2D's SVG doesn't take pathLength); round caps, like the WebView2 rings
        let track = format!(r#"<circle cx="{cx}" cy="{cx}" r="{r}" fill="none" stroke="rgb(255,255,255)" stroke-opacity="0.13" stroke-width="{stroke}"/>"#);
        let value = if fill > 0.0 {
            let cap = if fill < circ - 0.1 { r#" stroke-linecap="round""# } else { "" };
            format!(r#"<circle cx="{cx}" cy="{cx}" r="{r}" fill="none" stroke="{}" stroke-opacity="{}" stroke-width="{stroke}"{cap} stroke-dasharray="{fill} {circ}" transform="rotate(-90 {cx} {cx})"/>"#, color.rgb(), color.3)
        } else {
            String::new()
        };
        let ring = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}">{track}{value}</svg>"#);
        let glyph = crate::icons::svg(icon).map(|g| tint(&g, TEXT)).unwrap_or_default();
        self.draw(c, px, px, |ctx, at| unsafe {
            draw_svg(ctx, &ring, at, 0.0, 0.0, size * s)?;
            if !glyph.is_empty() { draw_svg(ctx, &glyph, at, 8.5 * s, 8.5 * s, 13.0 * s)?; }
            Ok(())
        })
    }

    /// A w x h premultiplied surface, cleared, then painted by `paint(ctx, origin)` (the surface's spot in its atlas).
    fn draw(&self, c: &Compositor, w: u32, h: u32, paint: impl FnOnce(&ID2D1DeviceContext, (f32, f32)) -> Result<()>) -> Result<CompositionSurfaceBrush> {
        let (w, h) = (w.max(1), h.max(1));
        let surface = self.device.CreateDrawingSurface(Size { Width: w as f32, Height: h as f32 }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
        self.repaint(&surface, w, h, paint)?;
        let b = c.CreateSurfaceBrushWithSurface(&surface)?;
        b.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
        b.SetStretch(CompositionStretch::Fill)?;
        Ok(b)
    }

    fn repaint(&self, surface: &CompositionDrawingSurface, w: u32, h: u32, paint: impl FnOnce(&ID2D1DeviceContext, (f32, f32)) -> Result<()>) -> Result<()> {
        unsafe {
            let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
            let mut at = POINT::default();
            let ctx: ID2D1DeviceContext = interop.BeginDraw(None, &mut at)?;
            ctx.SetTransform(&Matrix3x2::identity());
            ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); // transparent surface: no ClearType fringes
            let clip = D2D_RECT_F { left: at.x as f32, top: at.y as f32, right: (at.x + w as i32) as f32, bottom: (at.y + h as i32) as f32 };
            ctx.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
            ctx.Clear(None);
            let painted = paint(&ctx, (at.x as f32, at.y as f32));
            ctx.PopAxisAlignedClip();
            interop.EndDraw()?; // always pair BeginDraw, even if painting failed
            painted
        }
    }

    /// A closed polygon as a CompositionPath.
    pub fn path(&self, pts: &[(f32, f32)]) -> Result<CompositionPath> {
        unsafe {
            let g = self.factory.CreatePathGeometry()?;
            let sink = g.Open()?;
            let p = |&(x, y): &(f32, f32)| D2D_POINT_2F { x, y };
            sink.BeginFigure(p(pts.first().ok_or_else(|| Error::from(E_INVALIDARG))?), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&pts[1..].iter().map(p).collect::<Vec<_>>());
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            let src: IGeometrySource2D = Geometry(g.cast()?).into();
            CompositionPath::Create(&src)
        }
    }
}

/// An icon in `color`: currentColor as rgb(), the alpha as the whole icon's opacity (one colour per icon, so the same).
pub fn tint(svg: &str, color: Rgba) -> String {
    let s = svg.replace("currentColor", &color.rgb());
    if color.3 < 1.0 { s.replacen("<svg ", &format!(r#"<svg opacity="{}" "#, color.3), 1) } else { s }
}

/// Draws SVG markup into a `size` px square at (x, y) relative to the surface origin `at`.
unsafe fn draw_svg(ctx: &ID2D1DeviceContext, svg: &str, at: (f32, f32), x: f32, y: f32, size: f32) -> Result<()> {
    let ctx5: ID2D1DeviceContext5 = ctx.cast()?;
    let stream = unsafe { SHCreateMemStream(Some(svg.as_bytes())) }.ok_or_else(|| Error::from(E_OUTOFMEMORY))?;
    let doc = unsafe { ctx5.CreateSvgDocument(&stream, D2D_SIZE_F { width: size, height: size })? };
    unsafe {
        ctx.SetTransform(&Matrix3x2::translation(at.0 + x, at.1 + y));
        ctx5.DrawSvgDocument(&doc);
        ctx.SetTransform(&Matrix3x2::identity());
    }
    Ok(())
}

fn pbgra() -> D2D1_PIXEL_FORMAT { D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED } }

/// Battery ring colour (the user, 2026-12-07): full = blue #3884fc, half = orange, little = red (at or below LOW), dim unknown.
pub const BATT_BLUE: Rgba = BLUE;
pub fn level_color(level: Option<u8>, low: u8) -> Rgba {
    match level {
        None => TEXT3,
        Some(l) if l > 50 => BATT_BLUE,
        Some(l) if l > low => AMBER,
        _ => RED,
    }
}

/// Hands a Direct2D geometry to the compositor (CompositionPath takes an IGeometrySource2D).
#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct Geometry(ID2D1Geometry);
impl windows::Graphics::IGeometrySource2D_Impl for Geometry_Impl {}
impl IGeometrySource2DInterop_Impl for Geometry_Impl {
    fn GetGeometry(&self) -> Result<ID2D1Geometry> { Ok(self.0.clone()) }
    fn TryGetGeometryUsingFactory(&self, _: Option<&ID2D1Factory>) -> Result<ID2D1Geometry> { Err(E_NOTIMPL.into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn battery_colours_follow_shared_js() {
        assert_eq!(level_color(None, 20), TEXT3);
        assert_eq!(level_color(Some(51), 20), BATT_BLUE);
        assert_eq!(level_color(Some(50), 20), AMBER);
        assert_eq!(level_color(Some(21), 20), AMBER);
        assert_eq!(level_color(Some(20), 20), RED);
        assert_eq!(level_color(Some(30), 35), RED, "the low level comes from the panel");
    }
}

#[cfg(test)]
mod svg_tests {
    use super::*;

    /// Renders SVG markup offscreen (WARP) and counts the pixels it painted.
    fn painted(svg: &str, px: u32) -> usize {
        unsafe {
            let mut d3d = None;
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None).unwrap();
            let dxgi: IDXGIDevice = d3d.unwrap().cast().unwrap();
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
            let ctx = factory.CreateDevice(&dxgi).unwrap().CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).unwrap();
            let size = D2D_SIZE_U { width: px, height: px };
            let target = ctx.CreateBitmap(size, None, 0, &D2D1_BITMAP_PROPERTIES1 { pixelFormat: pbgra(), dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() }).unwrap();
            let read = ctx.CreateBitmap(size, None, 0, &D2D1_BITMAP_PROPERTIES1 { pixelFormat: pbgra(), dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, ..Default::default() }).unwrap();
            ctx.SetTarget(&target);
            ctx.BeginDraw();
            ctx.Clear(None);
            draw_svg(&ctx, svg, (0.0, 0.0), 0.0, 0.0, px as f32).unwrap();
            ctx.EndDraw(None, None).unwrap();
            read.CopyFromBitmap(None, &target, None).unwrap();
            let map = read.Map(D2D1_MAP_OPTIONS_READ).unwrap();
            let mut n = 0;
            for y in 0..px as usize {
                let row = std::slice::from_raw_parts(map.bits.add(y * map.pitch as usize), px as usize * 4);
                n += row.chunks(4).filter(|p| p[3] > 0).count();
            }
            read.Unmap().unwrap();
            n
        }
    }

    #[test]
    fn battery_ring_paints_track_and_value() {
        let ring = |fill: f32| format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 26 26"><circle cx="13" cy="13" r="11.25" fill="none" stroke="rgb(255,255,255)" stroke-opacity="0.12" stroke-width="2.5"/><circle cx="13" cy="13" r="11.25" fill="none" stroke="{}" stroke-opacity="1" stroke-width="2.5" stroke-dasharray="{fill} 70.7" transform="rotate(-90 13 13)"/></svg>"#, BATT_BLUE.rgb());
        assert!(painted(&ring(0.0), 26) > 50, "track");
        assert!(painted(&ring(35.0), 26) > painted(&ring(0.0), 26) / 2, "value arc");
    }

    #[test]
    fn every_icon_paints_something() {
        for name in ["omega", "start", "trash", "more", "volume", "capture", "net-off", "wifi3", "ethernet", "drive", "sun", "music", "play", "pause", "bluetooth", "headphones", "mouse", "check"] {
            for color in [TEXT, TEXT2, Rgba(255, 255, 255, 0.82)] {
                let n = painted(&tint(&crate::icons::svg(name).unwrap(), color), 34);
                assert!(n > 20, "{name} in {color:?} painted {n} px");
            }
        }
    }
}


