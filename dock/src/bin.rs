//! The Recycle Bin as a basket of liquid (2026-12-10): the more there is in the bin, the higher a wave rises inside a
//! plain basket, and emptying it drains the wave away. The waves roll on the compositor (DWM), so rolling costs this
//! process nothing; with the bin empty or the dock hidden there is nothing to roll at all.
//!
//! Frame by frame. Filling: the level rises on a slow liquid spring (one soft overshoot) and the waves swell, then calm
//! in a few wobbles. Emptying: the waves swell first (a plug pulled), the level starts slowly and speeds up, the waves
//! settle as it nears the bottom, and the last film fades out instead of popping.
use super::*;

/// the inside of the basket's walls in its 24-unit icon box (the liquid's clip): the rim, down to a rounded bottom
const INSIDE: [(f32, f32); 10] = [(6.15, 7.35), (17.85, 7.35), (16.75, 18.9), (16.55, 19.6), (16.0, 20.05), (15.3, 20.2), (8.7, 20.2), (8.0, 20.05), (7.45, 19.6), (7.25, 18.9)];
const FLOOR: f32 = 20.2; // the level of an empty bin
const BRIM: f32 = 8.6; // and of a full one
const PERIOD: f32 = 9.0; // one wave, in units
const FRONT: (f32, f32) = (0.55, 2600.0); // amplitude (units), ms per wave: the near wave
const BACK: (f32, f32) = (0.8, 3900.0); // the far one, slower and the other way
const LEVEL: (f32, f32) = (0.9, 0.7); // filling: a slow liquid settling, one soft overshoot
const DRAIN: (f32, f32) = (1.15, 0.92); // emptying: starts slowly, speeds up, eases into the bottom
const SLOSH: (f32, f32) = (0.7, 0.32); // the waves' height after a change: a few wobbles dying down
const FADE: f32 = 0.05; // the last film of liquid fades out over this much of the level

/// How full the basket looks for `items` taking `bytes`: half the count, half the size, each on a log scale (a few
/// files already show, 300 files or 20 GB fill it), never empty-looking with something inside, never over the brim.
pub(super) fn fill(items: i64, bytes: i64) -> f32 {
    if items <= 0 { return 0.0; }
    let n = ((1.0 + items as f32).ln() / 301f32.ln()).min(1.0);
    let b = ((1.0 + bytes.max(0) as f32 / 1_048_576.0).ln() / 20_481f32.ln()).min(1.0);
    (0.14 + 0.78 * (n + b) / 2.0).min(0.92)
}

pub(super) struct Wave {
    parent: ContainerVisual,
    root: ContainerVisual,
    depth: ContainerVisual,
    waves: ContainerVisual,
    k: f32,
    level: Spring,
    amp: Spring,
    fresh: bool,
}

impl Dock {
    /// The liquid under the trash item's basket (from paint): made once per item visual, placed where its icon is.
    pub(super) fn bin_place(&mut self, i: usize, x: f32, y: f32, size: f32) {
        let parent = self.items[i].vis.clone();
        if self.bin.as_ref().is_none_or(|b| b.parent != parent || (b.k - size / 24.0).abs() > 0.01) {
            let below = self.items[i].content.cast::<Visual>().ok();
            match self.bin_build(&parent, size / 24.0, below.as_ref()) {
                Ok(b) => self.bin = Some(b),
                Err(e) => { log(&format!("bin: {e}")); return; }
            }
            if self.trash.0 >= 0 { let _ = self.bin_set_target(fill(self.trash.0, self.trash.1)); } // else: the agent's first look sets it
        }
        if let Some(b) = &self.bin { let _ = b.root.SetOffset(v3(x, y)); }
    }

    /// A basket's liquid in `parent` (k px per icon unit), under `below` if given (the basket's outline), else on top.
    pub(super) fn bin_build(&self, parent: &ContainerVisual, k: f32, below: Option<&Visual>) -> Result<Wave> {
        let c = &self.c;
        let root = c.CreateContainerVisual()?;
        root.SetSize(v2(24.0 * k, 24.0 * k))?;
        let inside: Vec<(f32, f32)> = INSIDE.iter().map(|&(x, y)| (x * k, y * k)).collect();
        root.SetClip(&c.CreateGeometricClipWithGeometry(&c.CreatePathGeometryWithPath(&self.gfx.path(&inside)?)?)?)?;
        let depth = c.CreateContainerVisual()?; // its y: the level
        let waves = c.CreateContainerVisual()?; // its y scale: the waves' height
        root.Children()?.InsertAtTop(&depth)?;
        depth.Children()?.InsertAtTop(&waves)?;
        let (w, p) = ((24.0 + 2.0 * PERIOD) * k, PERIOD * k);
        // the far wave, fainter, then the near one over it: white, a touch greyer at the bottom for depth
        for (j, (amp, period_ms)) in [BACK, FRONT].into_iter().enumerate() {
            let (a, top) = (amp * k, 2.0 * k); // the shape's own box starts 2 units above the mean line (crests fit)
            let mut pts: Vec<(f32, f32)> = (0..=(w / (0.5 * k)).ceil() as i32)
                .map(|n| { let x = n as f32 * 0.5 * k; (x, top - a * (std::f32::consts::TAU * x / p + j as f32 * 1.9).sin()) })
                .collect();
            pts.push((w, 30.0 * k));
            pts.push((0.0, 30.0 * k));
            let shape = c.CreateSpriteShapeWithGeometry(&c.CreatePathGeometryWithPath(&self.gfx.path(&pts)?)?)?;
            if j == 0 {
                shape.SetFillBrush(&c.CreateColorBrushWithColor(Rgba(255, 255, 255, 0.32).ui())?)?;
            } else {
                let g = c.CreateLinearGradientBrush()?;
                g.SetMappingMode(CompositionMappingMode::Absolute)?;
                g.SetStartPoint(v2(0.0, top - a))?;
                g.SetEndPoint(v2(0.0, top + 12.0 * k))?;
                for (o, col) in [(0.0, Rgba(255, 255, 255, 0.95)), (1.0, Rgba(214, 214, 222, 0.92))] { g.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(o, col.ui())?)?; }
                shape.SetFillBrush(&g)?;
            }
            let sv = c.CreateShapeVisual()?;
            sv.SetSize(v2(w, 30.0 * k))?;
            sv.Shapes()?.Append(&shape.cast::<CompositionShape>()?)?;
            sv.SetOffset(v3(0.0, -top))?;
            // rolling forever, one wave per period, the two in opposite directions: the compositor's work, not ours
            let roll = c.CreateScalarKeyFrameAnimation()?;
            let (from, to) = if j == 0 { (-p, 0.0) } else { (0.0, -p) };
            roll.InsertKeyFrame(0.0, from)?;
            roll.InsertKeyFrameWithEasingFunction(1.0, to, &c.CreateLinearEasingFunction()?)?;
            roll.SetDuration(ms(period_ms as u32))?;
            roll.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            sv.StartAnimation(h!("Offset.X"), &roll)?;
            waves.Children()?.InsertAtTop(&sv)?;
        }
        match below { Some(b) => parent.Children()?.InsertBelow(&root, b)?, None => parent.Children()?.InsertAtTop(&root)? }
        root.SetIsVisible(false)?;
        let mut amp = Spring::new(SLOSH, 0.002);
        amp.set(1.0, true);
        Ok(Wave { parent: parent.clone(), root, depth, waves, k, level: Spring::new(LEVEL, 0.001), amp, fresh: true })
    }

    /// A new amount in the bin: the level goes there (draining away when emptied), the waves slosh. The first one after
    /// the basket is made is just shown: no filling-up show every time the dock starts.
    pub(super) fn bin_set_target(&mut self, f: f32) -> Result<()> {
        let Some(b) = &mut self.bin else { return Ok(()) };
        if b.fresh {
            b.fresh = false;
            b.level.set(f, true);
        } else if (f - b.level.to).abs() > 0.004 {
            let draining = f < b.level.to;
            b.level.tune(if draining && f == 0.0 { DRAIN } else { LEVEL });
            b.level.set(f, false);
            b.amp.v += if draining { 9.0 } else { 6.0 }; // a kick: the waves swell, then wobble back to calm
        } else {
            return Ok(());
        }
        self.bin_draw()?;
        self.kick();
        Ok(())
    }

    /// One frame of the liquid (tick); returns whether it still moves.
    pub(super) fn bin_tick(&mut self, dt: f32) -> bool {
        let Some(b) = &mut self.bin else { return false };
        let moving = b.level.step(dt) | b.amp.step(dt);
        let _ = self.bin_draw();
        moving
    }

    /// level, its target, the waves' height: the stress test reads them
    pub(super) fn bin_probe(&self) -> String { self.bin.as_ref().map_or("-".into(), |b| format!("level {:.3} to {:.3} amp {:.3}", b.level.x, b.level.to, b.amp.x)) }

    pub(super) fn bin_snap(&mut self) {
        if let Some(b) = &mut self.bin { b.level.set(b.level.to, true); b.amp.set(1.0, true); }
        let _ = self.bin_draw();
    }

    pub(super) fn bin_draw(&self) -> Result<()> {
        let Some(b) = &self.bin else { return Ok(()) };
        // nothing to roll with the bin empty or the dock away: hidden, the compositor has nothing to animate either
        wave_draw(b, b.level.x, b.amp.x, self.hide.to == 0.0)
    }
}

/// A liquid at level `lv` (0..1), its waves `amp` times their height; `shown` false hides it (and its rolling).
pub(super) fn wave_draw(b: &Wave, lv: f32, amp: f32, shown: bool) -> Result<()> {
    let lv = lv.max(0.0);
    let on = lv > 0.0005 && shown;
    b.root.SetIsVisible(on)?;
    if !on { return Ok(()); }
    b.depth.SetOffset(v3(0.0, (FLOOR - (FLOOR - BRIM) * lv.min(1.0)) * b.k))?;
    b.waves.SetScale(Vector3 { X: 1.0, Y: amp.max(0.15), Z: 1.0 })?;
    b.root.SetOpacity((lv / FADE).min(1.0))?;
    Ok(())
}

impl Dock {
}

#[cfg(test)]
mod tests {
    use super::fill;

    #[test]
    fn fuller_bins_look_fuller_but_never_overflow() {
        assert_eq!(fill(0, 0), 0.0);
        assert_eq!(fill(0, 5_000_000_000), 0.0, "nothing counted: empty, whatever the size says");
        let one = fill(1, 10_000);
        assert!(one >= 0.14 && one < 0.25, "one small file still shows a little liquid: {one}");
        assert!(fill(3, 4_700_000_000) > fill(3, 10_000_000));
        assert!(fill(50, 10_000_000) > fill(5, 10_000_000));
        assert!(fill(1_000_000, i64::MAX / 2) <= 0.92, "never over the brim");
    }
}
