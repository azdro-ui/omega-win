//! An app's progress around its icon (taskband.rs): a track and an arc, moved by the compositor (no frames from here).
use super::*;
use crate::taskband::{Progress, State};

pub(super) const SIDE: f32 = 34.0;
const LINE: f32 = 2.5;
const R: f32 = 10.5;
/// the shape starts where its top edge does: this far along it is the middle of the top
const TOP: f32 = ((SIDE - LINE) / 2.0 - R) / (4.0 * (SIDE - LINE - 2.0 * R) + std::f32::consts::TAU * R);

pub(super) struct Ring { pub vis: ShapeVisual, arc: CompositionRoundedRectangleGeometry, line: CompositionSpriteShape, busy: bool, /** it was going well, and past the start */ pub done: bool }

impl Ring {
    pub fn new(c: &Compositor, s: f32) -> Result<Ring> {
        let vis = c.CreateShapeVisual()?;
        vis.SetSize(v2(SIDE * s, SIDE * s))?;
        let shape = |col: Rgba| -> Result<_> {
            let g = c.CreateRoundedRectangleGeometry()?;
            g.SetOffset(v2(LINE * s / 2.0, LINE * s / 2.0))?;
            g.SetSize(v2((SIDE - LINE) * s, (SIDE - LINE) * s))?;
            g.SetCornerRadius(v2(R * s, R * s))?;
            let l = c.CreateSpriteShapeWithGeometry(&g)?;
            l.SetStrokeThickness(LINE * s)?;
            l.SetStrokeStartCap(CompositionStrokeCap::Round)?;
            l.SetStrokeEndCap(CompositionStrokeCap::Round)?;
            l.SetStrokeBrush(&c.CreateColorBrushWithColor(col.ui())?)?;
            vis.Shapes()?.Append(&l)?;
            Ok((g, l))
        };
        shape(Rgba(255, 255, 255, 0.16))?;
        let (arc, line) = shape(BLUE)?;
        arc.SetTrimEnd(0.0)?;
        arc.SetTrimOffset(TOP)?;
        Ok(Ring { vis, arc, line, busy: false, done: false })
    }

    /// The app took its progress away with the work done: the ring closes, green, and lets go outwards.
    pub fn finish(&self, c: &Compositor, s: f32) -> Result<()> {
        self.line.SetStrokeBrush(&c.CreateColorBrushWithColor(gfx::GREEN.ui())?)?;
        fade(c, &self.arc, h!("TrimEnd"), 1.0, 220)?;
        self.vis.SetCenterPoint(v3(SIDE * s / 2.0, SIDE * s / 2.0))?;
        for (prop, from, to) in [(h!("Opacity"), 1.0, 0.0), (h!("Scale.X"), 1.0, 1.35), (h!("Scale.Y"), 1.0, 1.35)] {
            let a = c.CreateScalarKeyFrameAnimation()?;
            for (at, v) in [(0.0, from), (0.45, from), (1.0, to)] { a.InsertKeyFrame(at, v)?; }
            a.SetDuration(ms(760))?;
            self.vis.StartAnimation(prop, &a)?;
        }
        Ok(())
    }

    /// `dur` ms to the new length
    pub fn show(&mut self, c: &Compositor, p: Progress, dur: u32) -> Result<()> {
        let col = match p.state { State::Error => gfx::RED, State::Paused => gfx::AMBER, _ => BLUE };
        self.line.SetStrokeBrush(&c.CreateColorBrushWithColor(col.ui())?)?;
        let busy = p.state == State::Busy;
        // shortcut: Windows never says "finished": taken away while going well, from 60% on, counts as it (one cancelled
        // there would too)
        self.done = p.state == State::Normal && p.pct >= 60;
        if busy != self.busy {
            self.busy = busy;
            let trim = h!("TrimOffset");
            if busy {
                let a = c.CreateScalarKeyFrameAnimation()?;
                a.InsertKeyFrameWithEasingFunction(0.0, 0.0, &c.CreateLinearEasingFunction()?)?;
                a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &c.CreateLinearEasingFunction()?)?;
                a.SetDuration(ms(1300))?;
                a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                self.arc.StartAnimation(trim, &a)?;
            } else {
                self.arc.StopAnimation(trim)?;
                self.arc.SetTrimOffset(TOP)?;
            }
        }
        // an error with nothing done yet still shows: the whole ring in red
        let to = if busy { 0.28 } else if p.state == State::Error && p.pct == 0 { 1.0 } else { (p.pct as f32 / 100.0).max(0.02) };
        fade(c, &self.arc, h!("TrimEnd"), to, dur)
    }
}

/// what the label says after the app's name
pub(super) fn words(p: Progress) -> String {
    match p.state {
        State::Off => String::new(),
        State::Busy => " · trabalhando".into(),
        State::Normal => format!(" · {}%", p.pct),
        State::Paused => format!(" · pausado em {}%", p.pct),
        State::Error => " · com erro".into(),
    }
}
