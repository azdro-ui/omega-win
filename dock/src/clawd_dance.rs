//! The easter egg (2026-12-12): a new song on Spotify and the mascot says the artist is great, puts on headphones and
//! dances, on the music's own beat (the output's level meter, audio.rs: a peak well over the recent average is a beat).
//! Two layers, apart:
//! - the dance: 20 steps, 8 beats each, every pose snapping on the beat;
//! - the notes: 8-bit eighth and beamed notes that come out from behind him and pop, softly, on the next beat.
//! With no beat to hear (a quiet intro), a beat is kept at the last tempo, so he never freezes mid-step.
use super::*;
use std::collections::VecDeque;

const HP: C = 0xFF2B2B33; // headphones
const HP_PAD: C = 0xFFE5484D;
const PINK: C = 0xFFFF7AB6;
const NOTE_COLORS: [C; 4] = [GOLD, SKY, PINK, GREEN];

struct Note { born: Instant, x: f32, y: f32, vx: f32, vy: f32, kind: u8, c: C }
struct Pop { at: Instant, x: i32, y: i32, c: C }

pub(super) struct Music {
    start: Instant,
    last: Instant,
    /// seconds between beats (the tempo), learnt from the beats heard
    period: f32,
    avg: f32,
    prev: f32,
    n: u32,
    heard: VecDeque<Instant>,
    notes: Vec<Note>,
    pops: Vec<Pop>,
    seed: u32,
}

impl Music {
    pub(super) fn new(now: Instant) -> Music {
        Music { start: now, last: now, period: 0.52, avg: 0.0, prev: 0.0, n: 0, heard: VecDeque::new(), notes: vec![], pops: vec![], seed: 0x9E37 }
    }
    fn rnd(&mut self) -> f32 { self.seed = self.seed.wrapping_mul(1_103_515_245).wrapping_add(12_345); ((self.seed >> 16) & 0x7FFF) as f32 / 32768.0 }

    /// one level sample (30 a second while dancing); true on a beat
    pub(super) fn feed(&mut self, peak: f32, now: Instant) -> bool {
        let since = now.duration_since(self.last).as_secs_f32();
        let heard = peak > self.avg * 1.3 + 0.02 && peak > self.prev && since > (0.6 * self.period).max(0.25);
        self.avg = self.avg * 0.92 + peak * 0.08;
        self.prev = peak;
        // nothing heard for a while: keep the last tempo
        let kept = since > 1.6 * self.period;
        if !(heard || kept) { return false; }
        if heard {
            if (0.3..1.2).contains(&since) { self.period = self.period * 0.8 + since * 0.2; }
            self.heard.push_back(now);
            if self.heard.len() > 16 { self.heard.pop_front(); }
        }
        self.beat(now);
        true
    }

    fn beat(&mut self, now: Instant) {
        self.last = now;
        self.n += 1;
        // the notes out there pop on this beat; one or two new ones come out from behind him
        for n in self.notes.drain(..) {
            if now.duration_since(n.born).as_secs_f32() > 0.2 { self.pops.push(Pop { at: now, x: n.x.round() as i32, y: n.y.round() as i32, c: n.c }); }
        }
        let count = if self.n % 2 == 0 { 2 } else { 1 };
        for _ in 0..count {
            let (r1, r2, r3) = (self.rnd(), self.rnd(), self.rnd());
            let right = r1 > 0.35; // most go right, where there is room
            self.notes.push(Note {
                born: now, x: 8.0, y: 7.0,
                // out from behind him, rising gently: by the next beat it is beside him (the canvas is 15 px tall)
                vx: if right { 16.0 + 10.0 * r2 } else { -(7.0 + 5.0 * r2) },
                vy: -(3.0 + 5.0 * r3),
                kind: (r2 * 3.0) as u8,
                c: NOTE_COLORS[(r3 * 4.0) as usize % 4],
            });
        }
        self.pops.retain(|p| now.duration_since(p.at).as_secs_f32() < 0.3);
    }

    pub(super) fn draw(&mut self, cv: &mut Canvas, now: Instant) {
        let b = (now.duration_since(self.last).as_secs_f32() / self.period).clamp(0.0, 1.0);
        let t_in = now.duration_since(self.start).as_secs_f32();
        // notes first: they come out from behind him
        for n in &mut self.notes {
            let age = now.duration_since(n.born).as_secs_f32();
            let x = 8.0 + n.vx * age + (age * 9.0).sin() * 0.8;
            let y = 7.0 + n.vy * age;
            n.x = x;
            n.y = y;
            note(cv, x.round() as i32, y.round() as i32, n.kind, n.c);
        }
        let mut p = Pose { look: Look::Happy, ..Default::default() };
        let step = (self.n / 8) % STEPS as u32;
        dance(&mut p, step as usize, self.n, b);
        // the headphones come down onto his head first
        let drop = lerp(-6.0, 0.0, ease_out(prog(t_in, 0.0, 0.45)));
        body(cv, &p);
        headphones(cv, p.x, p.y + drop);
        arms(cv, &p);
        // the pops, in front: a small burst that opens and fades
        for q in &self.pops {
            let a = now.duration_since(q.at).as_secs_f32();
            pop(cv, q.x, q.y, a, q.c);
        }
    }
}

fn headphones(cv: &mut Canvas, dx: i32, dy: i32) {
    cv.rect(3 + dx, 3 + dy, 12, 1, HP);
    cv.rect(2 + dx, 4 + dy, 1, 2, HP);
    cv.rect(15 + dx, 4 + dy, 1, 2, HP);
    for x in [1, 15] {
        cv.rect(x + dx, 6 + dy, 2, 3, HP);
        cv.set(x + dx + if x == 1 { 1 } else { 0 }, 7 + dy, HP_PAD);
    }
}

/// 8-bit notes: an eighth (♪), a beamed pair (♫), a tall eighth
fn note(cv: &mut Canvas, x: i32, y: i32, kind: u8, c: C) {
    let rows: &[&str] = match kind {
        0 => &[".##", ".#.", "##.", "##."],
        1 => &[".####", ".#..#", "##.##", "##.##"],
        _ => &[".##", ".#.", ".#.", "##.", "##."],
    };
    cv.sprite(x, y, rows, |_| c);
}

/// a soft pop: a plus, then four sparks opening outward, then gone
fn pop(cv: &mut Canvas, x: i32, y: i32, a: f32, c: C) {
    if a < 0.08 { cv.sprite(x, y, &[".#.", "###", ".#."], |_| c); }
    else if a < 0.18 { for (dx, dy) in [(-2, 0), (2, 0), (0, -2), (0, 2), (1, 1), (-1, -1)] { cv.set(x + 1 + dx, y + 1 + dy, c); } }
    else if a < 0.3 { for (dx, dy) in [(-3, 0), (3, 0), (0, -3), (0, 3)] { cv.set(x + 1 + dx, y + 1 + dy, c & 0x99FF_FFFF); } }
}

pub(super) const STEPS: usize = 20;

/// The 20 steps. `n` is the beat count (its parity swaps the two halves of a step), `b` how far into the beat (0 = on
/// it): poses snap on the beat and ease out until the next.
fn dance(p: &mut Pose, step: usize, n: u32, b: f32) {
    let odd = n % 2 == 1;
    let s = if odd { 1 } else { -1 };
    let on = b < 0.35; // just hit the beat
    let q = (n % 4) as i32;
    match step {
        // bounce: knees on the beat, arms loose
        0 => { p.y = if on { 1 } else { 0 }; p.arm_l = (-1, 1); p.arm_r = (1, 1); }
        // side step, feet alternating
        1 => { p.x = s; p.legs = if odd { 1 } else { 2 }; p.arm_l = (-1, 0); p.arm_r = (1, 0); }
        // raise the roof
        2 => { let up = if on { -5 } else { -3 }; p.arm_l = (0, up); p.arm_r = (0, up); p.y = if on { -1 } else { 0 }; }
        // disco: point up and out, then down across
        3 => { if odd { p.arm_r = (2, -5); p.arm_l = (0, 1); } else { p.arm_r = (-1, 1); p.arm_l = (0, 0); } p.x = s; }
        // robot: stiff right angles, eyes sliding
        4 => { p.arm_l = if odd { (1, -2) } else { (0, 0) }; p.arm_r = if odd { (0, 0) } else { (-1, -2) }; p.ex = s; p.look = Look::Open; }
        // running man
        5 => { p.legs = if odd { 1 } else { 2 }; p.y = if on { -1 } else { 0 }; p.arm_l = (if odd { -1 } else { 1 }, 0); p.arm_r = (if odd { -1 } else { 1 }, 0); }
        // twist: hips one way, arms the other
        6 => { p.x = s; p.arm_l = (-s.max(0) - 1, 0); p.arm_r = (1 - s.min(0), -1); }
        // shuffle along, and back
        7 => { p.x = [0, 1, 2, 1][q as usize]; p.legs = 1 + (n % 2) as i32; p.arm_l = (-1, 0); p.arm_r = (1, 0); }
        // cabbage patch: the arms circling
        8 => { let c = [(0, -2), (1, -1), (0, 0), (-1, -1)][q as usize]; p.arm_l = (-c.0, c.1); p.arm_r = (c.0, c.1); p.y = if on { 1 } else { 0 }; }
        // floss: both arms swinging to one side, the body to the other
        9 => { p.x = -s; p.arm_l = (s * 2, 1); p.arm_r = (s * 2, 1); }
        // dab
        10 => { if odd { p.arm_l = (-2, -4); p.arm_r = (-2, -2); p.look = Look::Shut; p.ey = 1; } else { p.arm_l = (-1, 0); p.arm_r = (1, 0); } }
        // moonwalk: gliding back, then a snap to the start
        11 => { p.x = -q; p.legs = 1 + (n % 2) as i32; p.arm_r = (1, -1); }
        // spin: eyes left, gone (his back), right, front
        12 => { match q { 0 => p.ex = -1, 1 => p.look = Look::Shut, 2 => p.ex = 1, _ => {} } p.arm_l = (-2, -1); p.arm_r = (2, -1); }
        // jump and clap
        13 => { p.y = if on { -2 } else { 0 }; if on { p.arm_l = (1, -1); p.arm_r = (-1, -1); } }
        // head nod, arms out wide
        14 => { p.ey = if on { 1 } else { 0 }; p.y = if on { 1 } else { 0 }; p.arm_l = (-2, 0); p.arm_r = (2, 0); }
        // sprinkler: one hand on the head, the other ticking round
        15 => { p.arm_l = (1, -4); p.arm_r = (2, [-2, -1, 0, -1][q as usize]); p.x = if q < 2 { 0 } else { 1 }; }
        // swim
        16 => { p.arm_l = (-1, if odd { -4 } else { 1 }); p.arm_r = (1, if odd { 1 } else { -4 }); p.y = if on { 1 } else { 0 }; }
        // hip sway, smooth
        17 => { p.x = ((n as f32 + b) * std::f32::consts::PI).sin().round() as i32; p.arm_l = (-1, -1); p.arm_r = (1, -1); }
        // kicks
        18 => { p.legs = if odd { 2 } else { 1 }; p.x = if on { s } else { 0 }; p.arm_l = (-1, -1); p.arm_r = (1, -1); }
        // airplane: arms out, banking
        _ => { p.arm_l = (-3, if odd { -1 } else { 1 }); p.arm_r = (3, if odd { 1 } else { -1 }); p.ey = if odd { -1 } else { 1 }; p.x = s; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_step_dances_inside_the_canvas_and_notes_pop_on_the_beat() {
        let t0 = Instant::now();
        let mut m = Music::new(t0);
        let mut cv = Canvas::new(W, H);
        for i in 0..(STEPS as u32 * 8 * 3) {
            let now = t0 + Duration::from_millis(500 * i as u64 + 10);
            m.beat(now);
            for k in 0..3 {
                cv.clear();
                m.draw(&mut cv, now + Duration::from_millis(150 * k));
                assert!(cv.px.iter().any(|&c| c == CLAY), "step {} lost the creature", (m.n / 8) % STEPS as u32);
            }
        }
        assert!(!m.pops.is_empty() || !m.notes.is_empty());
        // a quiet stretch keeps the beat at the tempo learnt
        let n = m.n;
        let later = t0 + Duration::from_secs(1000);
        assert!(m.feed(0.0, later) && m.n == n + 1);
    }
    #[test]
    fn hears_a_beat_over_the_average() {
        let t0 = Instant::now();
        let mut m = Music::new(t0);
        let mut beats = 0;
        // 120 bpm: a loud sample every 0.5 s over a quiet bed, at 30 samples a second
        for i in 0..300 {
            let now = t0 + Duration::from_millis(33 * i);
            let loud = (i * 33) % 500 < 33;
            if m.feed(if loud { 0.8 } else { 0.15 }, now) { beats += 1; }
        }
        assert!((18..=22).contains(&beats), "{beats} beats in 10 s at 120 bpm");
        assert!((m.period - 0.5).abs() < 0.08, "tempo {}", m.period);
    }
    /// cargo test -- --ignored dance_sheet: every step's two poses with its notes, and a pop, to look at
    #[test]
    #[ignore]
    fn dance_sheet() {
        let t0 = Instant::now();
        let mut m = Music::new(t0);
        let mut frames = vec![];
        for i in 0..(STEPS as u32 * 8) {
            let now = t0 + Duration::from_millis(500 * i as u64);
            m.beat(now);
            if i % 8 < 2 {
                let mut cv = Canvas::new(W, H);
                m.draw(&mut cv, now + Duration::from_millis(if i % 8 == 0 { 600 } else { 60 }));
                frames.push(cv);
            }
        }
        crate::pixel::sheet("dance", &frames, 8, 6);
    }
}
