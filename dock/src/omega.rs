//! "Modo Omega": when a game comes to the front, Omeguinha (the logo's pixel Ω with eyes) shows up small in the top-right
//! corner, no text and no background (the user, 2026-12-08), acting out what the Omega does for the game:
//! 1. it drops in and lands with a squash;
//! 2. frame generation: it dashes across leaving one see-through copy of itself halfway (2x: a frame made between two
//!    real ones), then dashes back leaving three (4x);
//! 3. memory compression: a RAM stick slides in, it hops on and stomps it twice; the stick shrinks and bits of freed
//!    memory fly out; a green check;
//! 4. a wink, and it jumps out of the top.
use crate::pixel::*;

pub const W: i32 = 40;
pub const H: i32 = 20;
pub const SECONDS: f32 = 4.6;
const FLOOR: i32 = H - 1;
const LEFT: i32 = 6;
const RIGHT: i32 = W - 6;

/// Omeguinha: normal / squashed (landing) / stretched (take-off); 'e' = eye
const OMEGA: [&str; 8] = ["..####..", ".#e##e#.", "##....##", "##....##", "##....##", ".##..##.", "..#..#..", "###..###"];
const SQUASH: [&str; 7] = ["..######..", ".##e##e##.", "###....###", "###....###", ".###..###.", "..##..##..", "####..####"];
const STRETCH: [&str; 9] = ["..###..", ".#e#e#.", "##...##", "##...##", "##...##", "##...##", ".##.##.", "..#.#..", "##...##"];
const CHECK: [&str; 4] = ["....#", "...#.", "#.#..", ".#..."];

#[derive(Clone, Copy, PartialEq)]
enum Shape { Normal, Squash, Stretch }
fn rows(s: Shape) -> &'static [&'static str] { match s { Shape::Normal => &OMEGA, Shape::Squash => &SQUASH, Shape::Stretch => &STRETCH } }

/// Omeguinha with its feet at (cx, ground); `look` shifts the eyes, `blink` closes them, `wink` closes one
fn omega(cv: &mut Canvas, cx: i32, ground: i32, shape: Shape, look: i32, blink: bool, wink: bool) {
    let r = rows(shape);
    let w = r[0].len() as i32;
    let (x, y) = (cx - w / 2, ground - r.len() as i32 + 1);
    cv.sprite(x, y, r, |_| BLUE);
    let mut eyes = vec![];
    for (j, row) in r.iter().enumerate() { for (i, ch) in row.chars().enumerate() { if ch == 'e' { eyes.push((x + i as i32, y + j as i32)); } } }
    for (n, (ex, ey)) in eyes.iter().enumerate() {
        if blink || (wink && n == 1) { cv.rect(ex - 1 + look.max(0), *ey + 1, 2, 1, INK); } else { cv.rect(ex + look, ey - 1, 1, 2, WHITE); cv.set(ex + look, *ey, INK); }
    }
}
/// a see-through copy of Omeguinha: a generated frame
fn ghost(cv: &mut Canvas, cx: i32, ground: i32, alpha: f32) {
    let a = (alpha.clamp(0.0, 1.0) * 200.0) as u32;
    if a < 8 { return; }
    cv.sprite(cx - 4, ground - 7, &OMEGA, |ch| if ch == 'e' { (a << 24) | 0xF5F5F7 } else { (a << 24) | 0x5AA9FF });
}
/// the RAM stick: green board, black chips (closer together as it gets compressed), gold contacts
fn ram(cv: &mut Canvas, x: i32, y: i32, len: i32) {
    cv.rect(x, y, len, 3, 0xFF2E8B57);
    cv.rect(x, y + 3, len, 1, 0xFF1F6B42);
    for i in 0..len { if i % 2 == 0 { cv.set(x + i, y + 3, 0xFFD4AF37); } }
    for i in 0..4 { let cx = x + 1 + ((len - 4) as f32 * i as f32 / 3.0).round() as i32; cv.rect(cx, y, 2, 2, INK); }
}
/// a dash from a to b over [t0, t1], leaving `n` copies at even steps behind it that fade out by `fade`
fn dash(cv: &mut Canvas, t: f32, t0: f32, t1: f32, fade: f32, a: i32, b: i32, n: i32) -> i32 {
    let p = ease_io(prog(t, t0, t1));
    let x = lerp(a as f32, b as f32, p);
    if t >= t0 {
        for k in 1..=n {
            let at = k as f32 / (n + 1) as f32;
            if p < at { continue; }   // a copy appears once the dash has passed its place
            ghost(cv, lerp(a as f32, b as f32, at), FLOOR, 0.85 * (1.0 - prog(t, t1, fade)));
        }
    }
    x
}

/// the frame at `t` seconds
pub fn frame(cv: &mut Canvas, t: f32) {
    cv.clear();
    let (mut x, mut ground, mut shape, mut look) = (LEFT, FLOOR, Shape::Normal, 0);
    let blink = (t > 0.85 && t < 0.93) || (t > 3.55 && t < 3.63);
    let wink = t > 3.9 && t < 4.2;

    // 1. the drop and the landing
    if t < 0.45 { ground = lerp(-3.0, FLOOR as f32, ease_in(prog(t, 0.0, 0.45))); shape = if t > 0.25 { Shape::Stretch } else { Shape::Normal }; }
    else if t < 0.57 {
        shape = Shape::Squash;
        for (dx, dy) in [(-6, 0), (-5, -1), (5, 0), (6, -1)] { cv.set(LEFT + dx, FLOOR + dy, DECK); }
    }
    if t > 0.6 && t < 0.95 { look = 1; }

    // 2. frame generation: across with 1 copy in between (2x), back with 3 (4x)
    if t >= 0.95 && t < 1.95 {
        x = dash(cv, t, 0.95, 1.3, 1.6, LEFT, RIGHT, 1);
        shape = if t < 1.0 { Shape::Squash } else if t < 1.3 { Shape::Stretch } else if t < 1.38 { Shape::Squash } else { Shape::Normal };
        look = if t < 1.3 { 1 } else { -1 };
    }
    if t >= 1.55 && t < 2.3 {
        x = dash(cv, t, 1.6, 1.95, 2.3, RIGHT, LEFT, 3);
        shape = if t < 1.65 { Shape::Squash } else if t < 1.95 { Shape::Stretch } else if t < 2.03 { Shape::Squash } else { Shape::Normal };
        look = -1;
    }

    // 3. memory compression: the stick slides in, two stomps, it shrinks, freed bits fly out
    let ram_y = FLOOR - 3;
    let len = if t < 2.95 { 16 } else if t < 3.35 { 12 } else { 8 };
    let ram_mid = W / 2 + 2;
    if t >= 2.2 && t < 4.25 {
        let rx = lerp(W as f32 + 1.0, (ram_mid - len / 2) as f32, ease_out(prog(t, 2.2, 2.5)));
        ram(cv, if t < 2.95 { rx } else { ram_mid - len / 2 }, ram_y, len);
        if t >= 2.3 && t < 2.6 { look = 1; }
    }
    if t >= 2.6 && t < 2.95 {
        let p = prog(t, 2.6, 2.95);
        x = lerp(LEFT as f32, ram_mid as f32, p);
        ground = lerp(FLOOR as f32, (ram_y - 1) as f32, p) + hop(p, 7.0);
        shape = if p < 0.15 { Shape::Squash } else if p < 0.5 { Shape::Stretch } else { Shape::Normal };
    } else if t >= 2.95 && t < 4.25 {
        x = ram_mid; ground = ram_y - 1;
        let small = prog(t, 3.05, 3.35);
        if t < 3.05 || (t >= 3.35 && t < 3.45) { shape = Shape::Squash; }
        else if t < 3.35 { ground += hop(small, 5.0); shape = if small < 0.5 { Shape::Stretch } else { Shape::Normal }; }
        for (s, at) in [(0, 2.95f32), (1, 3.35)] {
            let f = prog(t, at, at + 0.55);
            if f > 0.0 && f < 1.0 {
                for dir in [-1i32, 1] {
                    let px = ram_mid + dir * (lerp(5.0, 12.0, f) + s);
                    let py = ram_y - lerp(1.0, 8.0, ease_out(f));
                    cv.rect(px, py, 1, 1, if s == 0 { SKY } else { WHITE });
                    cv.set(px, py - 1, if s == 0 { SKY } else { WHITE });
                }
            }
        }
        if t > 3.5 { cv.sprite(W - 6, 1, &CHECK, |_| GREEN); }
    }

    // 4. the wink, then up and out of the top
    if t >= 4.25 {
        let p = prog(t, 4.25, SECONDS);
        x = ram_mid; ground = lerp((ram_y - 1) as f32, -10.0, ease_in(p));
        shape = if p < 0.1 { Shape::Squash } else { Shape::Stretch };
    }
    omega(cv, x, ground, shape, look, blink, wink);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn count(cv: &Canvas, f: impl Fn(C) -> bool) -> usize { cv.px.iter().filter(|&&c| f(c)).count() }
    #[test]
    fn the_story_beats_are_on_screen() {
        let mut cv = Canvas::new(W, H);
        frame(&mut cv, 0.7);
        assert!(count(&cv, |c| c == BLUE) > 25, "Omeguinha has landed");
        assert_eq!(count(&cv, |c| c != NONE && c >> 24 != 0xFF), 0, "no copies yet");
        frame(&mut cv, 1.9);
        assert!(count(&cv, |c| c != NONE && c >> 24 != 0xFF) > 30, "see-through copies left by the dash back");
        frame(&mut cv, 3.7);
        assert!(count(&cv, |c| c == 0xFF2E8B57) > 0 && count(&cv, |c| c == GREEN) > 0, "the squeezed stick and the check");
        frame(&mut cv, SECONDS);
        assert_eq!(count(&cv, |c| c == BLUE), 0, "gone out of the top at the end");
        // no text anywhere: nothing but Omeguinha, its copies, the stick, the bits and the check
    }
}

#[cfg(test)]
mod sheets {
    use super::*;
    #[test]
    #[ignore]
    fn sheet_omega() {
        let mut frames = vec![];
        let mut t = 0.0;
        while t <= SECONDS { let mut cv = Canvas::new(W, H); frame(&mut cv, t); frames.push(cv); t += 1.0 / 6.0; }
        sheet("omega", &frames, 6, 4);
    }
}
