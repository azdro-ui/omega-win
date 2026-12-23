//! Numbers that roll: only the digits that change move, the old one out and the new one in, by the compositor (no frames
//! from here). The dock's clock, the clock panel's, the timer.
use super::*;

pub(super) struct Digits {
    pub vis: ContainerVisual,
    size: f32,
    color: Rgba,
    glyphs: HashMap<char, (CompositionSurfaceBrush, f32)>,
    cells: Vec<ContainerVisual>,
    text: String,
    /// px
    pub w: f32,
    h: f32,
}

impl Digits {
    /// `size` DIP
    pub fn new(c: &Compositor, size: f32, color: Rgba) -> Result<Digits> {
        Ok(Digits { vis: c.CreateContainerVisual()?, size, color, glyphs: HashMap::new(), cells: vec![], text: String::new(), w: 0.0, h: 0.0 })
    }

    fn glyph(&mut self, gfx: &Gfx, c: &Compositor, s: f32, ch: char) -> Result<(CompositionSurfaceBrush, f32)> {
        if let Some(g) = self.glyphs.get(&ch) { return Ok(g.clone()); }
        let text = ch.to_string();
        let w = (gfx.measure(&text, self.size, true) * s).max(1.0);
        let b = gfx.text_brush(c, w.ceil() as u32, self.h as u32, s, -1, &[Line { text: &text, size: self.size, bold: true, color: self.color, top: 0.0 }])?;
        self.glyphs.insert(ch, (b.clone(), w));
        Ok((b, w))
    }

    /// `up`: a rising number (a clock) or a falling one (a timer); `still`: no roll
    pub fn set(&mut self, gfx: &Gfx, c: &Compositor, s: f32, text: &str, up: bool, still: bool) -> Result<()> {
        if text == self.text { return Ok(()); }
        self.h = (self.size * 1.4 * s).ceil();
        let (old, new): (Vec<char>, Vec<char>) = (self.text.chars().collect(), text.chars().collect());
        let fresh = old.len() != new.len();
        if fresh {
            self.vis.Children()?.RemoveAll()?;
            self.cells.clear();
        }
        let mut x: f32 = 0.0;
        for (i, &ch) in new.iter().enumerate() {
            let (brush, w) = self.glyph(gfx, c, s, ch)?;
            if fresh {
                let cell = c.CreateContainerVisual()?;
                cell.SetClip(&c.CreateInsetClip()?)?;
                self.vis.Children()?.InsertAtTop(&cell)?;
                self.cells.push(cell);
            }
            let cell = &self.cells[i];
            // a pixel more: the surface is a whole number of pixels wide, and nothing of the glyph is cut
            cell.SetSize(v2(w.ceil() + 1.0, self.h))?;
            cell.SetOffset(v3(x.round(), 0.0))?;
            x += w;
            if !fresh && old[i] == ch { continue; }
            let kids = cell.Children()?;
            while kids.Count()? > 1 { let Some(v) = kids.clone().into_iter().next() else { break }; kids.Remove(&v)?; }
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(&brush)?;
            v.SetSize(v2(w.ceil(), self.h))?;
            if fresh || still { kids.RemoveAll()?; }
            let gone = kids.clone().into_iter().next();
            kids.InsertAtTop(&v)?;
            if fresh || still { continue; }
            let far = self.h * if up { 0.6 } else { -0.6 };
            let ease = c.CreateCubicBezierEasingFunction(v2(0.3, 0.0), v2(0.1, 1.0))?;
            let go = |v: &Visual, from: f32, to: f32, o0: f32, o1: f32| -> Result<()> {
                for (prop, a, b) in [(h!("Offset.Y"), from, to), (h!("Opacity"), o0, o1)] {
                    let k = c.CreateScalarKeyFrameAnimation()?;
                    k.InsertKeyFrame(0.0, a)?;
                    k.InsertKeyFrameWithEasingFunction(1.0, b, &ease)?;
                    k.SetDuration(ms(460))?;
                    v.StartAnimation(prop, &k)?;
                }
                Ok(())
            };
            go(&v.cast()?, far, 0.0, 0.0, 1.0)?;
            if let Some(g) = gone { go(&g, 0.0, -far, 1.0, 0.0)?; }
        }
        self.w = x;
        self.text = text.to_owned();
        Ok(())
    }
}
