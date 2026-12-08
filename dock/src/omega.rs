//! The "Modo Omega" pill (top right, when a game comes to the front), as pixel art like the Claude mascot (the user,
//! 2026-12-07: "com o símbolo do omega, bem divertido"). Omeguinha, a little Ω with eyes (its two feet are the Ω's feet),
//! drops in and lands with a squash, a gamer headset drops onto its head, MODO OMEGA pops up letter by letter; the letters
//! fall away, a RAM stick slides in and Omeguinha hops onto it and stomps it twice: the chips squeeze together (the
//! console mode compressing background apps), "+" bits of freed memory fly out, a check; a wink, and the pill closes.
use crate::pixel::*;

pub const W: i32 = 86;
pub const H: i32 = 22;
pub const SECONDS: f32 = 5.4;
const BG: C = 0xF2141418;
const EDGE: C = 0xFF2C2C34;

/// Omeguinha, normal / squashed (landing) / stretched (take-off); 'e' = eye
/// Omeguinha: the logo's pixel Ω (brand/logo) with eyes on its crown; squashed on landing, stretched on take-off
const OMEGA: [&str; 8] = ["..####..", ".#e##e#.", "##....##", "##....##", "##....##", ".##..##.", "..#..#..", "###..###"];
const SQUASH: [&str; 7] = ["..######..", ".##e##e##.", "###....###", "###....###", ".###..###.", "..##..##..", "####..####"];
const STRETCH: [&str; 9] = ["..###..", ".#e#e#.", "##...##", "##...##", "##...##", "##...##", ".##.##.", "..#.#..", "##...##"];

#[derive(Clone, Copy, PartialEq)]
enum Shape { Normal, Squash, Stretch }

/// Omeguinha with its feet at (cx, ground); `look` shifts the eyes, `blink` closes them, `wink` closes one
fn omega(cv: &mut Canvas, cx: i32, ground: i32, shape: Shape, look: i32, blink: bool, wink: bool, headset: Option<i32>) {
    let rows: &[&str] = match shape { Shape::Normal => &OMEGA, Shape::Squash => &SQUASH, Shape::Stretch => &STRETCH };
    let w = rows[0].len() as i32;
    let (x, y) = (cx - w / 2, ground - rows.len() as i32);
    cv.sprite(x, y, rows, |ch| if ch == 'e' { BLUE } else { BLUE });
    // eyes, drawn over the body
    let mut eyes = vec![];
    for (j, r) in rows.iter().enumerate() { for (i, ch) in r.chars().enumerate() { if ch == 'e' { eyes.push((x + i as i32, y + j as i32)); } } }
    for (n, (ex, ey)) in eyes.iter().enumerate() {
        let shut = blink || (wink && n == 1);
        if shut { cv.rect(ex - 1 + look.max(0), *ey + 1, 2, 1, INK); } else { cv.rect(ex + look, ey - 1, 1, 2, WHITE); cv.set(ex + look, *ey, INK); }
    }
    // the gamer headset, dropped from `dy` above its place
    if let Some(dy) = headset {
        let top = y - 1 + dy;
        cv.rect(x + 1, top, w - 2, 1, SLATE);
        cv.rect(x, top + 1, 1, 1, SLATE);
        cv.rect(x + w - 1, top + 1, 1, 1, SLATE);
        cv.rect(x - 1, top + 2, 2, 3, INK);
        cv.rect(x + w - 1, top + 2, 2, 3, INK);
        cv.set(x - 1, top + 3, GREEN);
        cv.set(x + w, top + 3, GREEN); // the lights
    }
}

/// the RAM stick: green board, black chips (closer together as it gets compressed), gold contacts
fn ram(cv: &mut Canvas, x: i32, y: i32, len: i32) {
    cv.rect(x, y, len, 3, 0xFF2E8B57);
    cv.rect(x, y + 3, len, 1, 0xFF1F6B42);
    for i in 0..len { if i % 2 == 0 { cv.set(x + i, y + 3, 0xFFD4AF37); } }
    let chips = 5;
    for i in 0..chips {
        let cx = x + 1 + ((len - 4) as f32 * i as f32 / (chips - 1) as f32).round() as i32;
        cv.rect(cx, y, 2, 2, INK);
    }
    cv.set(x + len / 2, y + 3, 0xFF2E8B57); // the notch
}

fn pill(cv: &mut Canvas, x0: i32, x1: i32) {
    if x1 - x0 < 2 { return; }
    // stepped rounded ends
    let inset = |row: i32| -> i32 { let r = row.min(H - 1 - row); match r { 0 => 4, 1 => 2, 2 => 1, _ => 0 } };
    for row in 0..H {
        let i = inset(row);
        let (a, b) = (x0 + i, x1 - i);
        if b <= a { continue; }
        cv.rect(a, row, b - a, 1, if row == 0 || row == H - 1 { EDGE } else { BG });
        cv.set(a, row, EDGE);
        cv.set(b - 1, row, EDGE);
    }
}

/// the frame at `t` seconds
pub fn frame(cv: &mut Canvas, t: f32) {
    cv.clear();
    // the pill opens from its middle (stepped), and closes back at the end
    let open = ease_out(prog(t, 0.0, 0.4)) * (1.0 - ease_in(prog(t, 4.95, SECONDS)));
    let half = (W as f32 / 2.0 * open).round() as i32;
    let (x0, x1) = (W / 2 - half, W / 2 + half);
    pill(cv, x0, x1);
    let ground = H - 3;

    // ---- act 1: the drop, the landing, the headset
    let mut ox = 14;
    let mut oy = ground;
    let mut shape = Shape::Normal;
    if t < 0.85 {
        oy = lerp(-4.0, ground as f32, ease_in(prog(t, 0.3, 0.85)));
        shape = if t > 0.6 { Shape::Stretch } else { Shape::Normal };
    } else if t < 0.97 {
        shape = Shape::Squash;
        if t < 0.95 { for (dx, dy) in [(-9, 0), (-8, -1), (8, 0), (9, -1)] { cv.set(ox + dx, ground - 1 + dy, 0xFF8E8E93); } } // dust
    } else if t < 1.05 {
        shape = Shape::Stretch;
        oy = ground - 1;
    }
    let headset = if t < 1.05 { None } else { Some(lerp(-5.0, 0.0, ease_out(prog(t, 1.05, 1.3)))) };
    let mut look = 0;
    let blink = (t > 1.75 && t < 1.85) || (t > 4.0 && t < 4.08);
    let wink = t > 4.55 && t < 4.95;

    // ---- the title, letter by letter, each popping up; then they fall away
    let title = "MODO OMEGA";
    let tx0 = 27;
    let mut tx = tx0;
    for (i, ch) in title.chars().enumerate() {
        let at = 1.3 + i as f32 * 0.09;
        let w = glyph(ch).first().map_or(2, |r| r.len() as i32);
        if t >= at && ch != ' ' {
            let pop = if t < at + 0.06 { 2 } else if t < at + 0.12 { -1 } else { 0 };
            let fall = if t > 2.55 + i as f32 * 0.03 { ((t - 2.55 - i as f32 * 0.03) * 40.0).powi(2) as i32 / 6 } else { 0 };
            let col = if i >= 5 { BLUE } else { WHITE };
            cv.text(tx, 8 + pop + fall, &ch.to_string(), col);
        }
        tx += w + 1;
    }
    if t > 2.25 && t < 2.55 { cv.sprite(tx + 1, 6, &[".#.", "###", ".#."], |_| KRAFT); } // a sparkle after the title

    // ---- act 2: the RAM stick, two stomps
    let ram_y = ground - 4;
    let ram_x_in = lerp(W as f32 + 2.0, 50.0, ease_out(prog(t, 2.75, 3.1)));
    let len = if t < 3.55 { 26 } else if t < 3.95 { 19 } else { 13 };
    if t > 2.75 { ram(cv, ram_x_in, ram_y, len); }
    let ram_mid = 50 + len / 2;
    if t >= 2.6 { look = 1; } // eyes on the RAM
    if t >= 3.15 && t < 3.55 {
        // hop onto it
        let p = prog(t, 3.15, 3.55);
        ox = lerp(14.0, 63.0, p);
        oy = lerp(ground as f32, ram_y as f32, p) + hop(p, 8.0);
        shape = if p < 0.15 { Shape::Squash } else if p < 0.5 { Shape::Stretch } else { Shape::Normal };
    } else if t >= 3.55 {
        ox = ram_mid;
        oy = ram_y;
        // stomp 1 at 3.55, a smaller hop, stomp 2 at 3.95; then a happy little bounce
        let small = prog(t, 3.65, 3.95);
        if t < 3.65 { shape = Shape::Squash; }
        else if t < 3.95 { oy = ram_y + hop(small, 5.0); shape = if small < 0.5 { Shape::Stretch } else { Shape::Normal }; }
        else if t < 4.05 { shape = Shape::Squash; }
        else if t < 4.45 { oy = ram_y + hop(prog(t, 4.05, 4.45), 3.0); }
        // freed memory: "+" bits flying out of each stomp
        for (s, at) in [(0, 3.55f32), (1, 3.95)] {
            let f = prog(t, at, at + 0.6);
            if f > 0.0 && f < 1.0 {
                for (k, dir) in [-1i32, 1].iter().enumerate() {
                    let px = ram_mid + dir * (lerp(4.0, 14.0, f) + s * 2);
                    let py = ram_y - lerp(1.0, 7.0, ease_out(f)) + k as i32;
                    cv.text(px - 1, py - 2, "+", if s == 0 { SKY } else { WHITE });
                }
            }
        }
        if t > 4.1 { cv.text(72, 7, "V", GREEN); }
    }
    if t >= 0.3 { omega(cv, ox, oy, shape, look, blink, wink, headset); }
    cv.keep_cols(x0, x1);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_story_beats_are_on_screen() {
        let mut cv = Canvas::new(W, H);
        let blue_at = |cv: &Canvas| (0..H).flat_map(|y| (0..W).map(move |x| (x, y))).filter(|&(x, y)| cv.get(x, y) == BLUE).count();
        frame(&mut cv, 0.1);
        assert_eq!(blue_at(&cv), 0, "the pill opens first");
        frame(&mut cv, 1.6);
        assert!(blue_at(&cv) > 25, "Omeguinha (the logo Ω) on screen");
        frame(&mut cv, 3.7);
        assert!(cv.get(30, 10) == BG, "the title has fallen away");
        frame(&mut cv, SECONDS);
        assert!(cv.px.iter().all(|&c| c == NONE), "closed at the end");
    }
}

#[cfg(test)]
mod sheets {
    use super::*;
    #[test]
    #[ignore]
    fn sheet_pill() {
        let mut frames = vec![];
        let mut t = 0.0;
        while t <= SECONDS { let mut cv = Canvas::new(W, H); frame(&mut cv, t); frames.push(cv); t += 1.0 / 6.0; }
        sheet("omega", &frames, 4, 3);
    }
}
