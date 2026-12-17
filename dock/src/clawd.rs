//! The Claude mascot in the dock (Claude Code's block creature, clay) acting out what Claude is doing, with a transition
//! between every two activities (the user, 2026-12-07: "se ele ta lendo, bota um óculos de leitura, pega um papel e começa
//! a ler; se começar a codar depois, dobra o papel, bota no bolso, tira o óculos e puxa o laptop").
//!   think: looks up, a thought bubble with ✻   · read: reading glasses + a sheet of paper, eyes scanning, page turns
//!   search: a magnifying glass sweeping, "!"   · code / run / web: the laptop (typing / terminal + progress / globe)
//!   plan: a clipboard, items ticked off        · delegate: little helpers trot off   · wait: "?", waving at you
//! and around the work (2026-12-07: "algumas coisas ele simplesmente não mostra"):
//!   hello: pops up and waves                   · done: a hop and a green check       · sleep: dozes off, Zzz
//!   bye: waves and walks off (Claude closed)   · broke: an empty wallet, a moth flies out (no credits)
//!   limit: an hourglass, flipped over and over (rate limit) · error: struck by a bolt, dizzy stars
//!   hot: steaming, fanning itself (overloaded) · oops: a red X, scratches its head (a tool failed)
//!   compact: squeezes a stack of papers into a cube · locked: a padlock the key won't open (login)
//!   stopped: a stop sign pops up (interrupted)
//! Each activity has an entrance, a loop and an exit; switching plays exit(old) then entrance(new). The three laptop
//! activities share the laptop: switching among them only wipes the screen. A short "thinking" between two tool calls
//! isn't acted out (it must last 2 s), so the scene doesn't flicker on every call.
//! And an easter egg: a new song on Spotify, he puts on headphones and dances to its beat (clawd_dance.rs).
use crate::pixel::*;
use std::time::{Duration, Instant};
#[path = "clawd_dance.rs"]
mod dance;

pub const W: i32 = 34;
pub const H: i32 = 15;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act { Think, Read, Search, Code, Run, Web, Plan, Delegate, Wait, Hello, Done, Sleep, Bye, Broke, Limit, Error, Hot, Oops, Compact, Locked, Stopped }
#[cfg(test)]
const ALL: [Act; 21] = [Act::Think, Act::Read, Act::Search, Act::Code, Act::Run, Act::Web, Act::Plan, Act::Delegate, Act::Wait, Act::Hello, Act::Done, Act::Sleep, Act::Bye, Act::Broke, Act::Limit, Act::Error, Act::Hot, Act::Oops, Act::Compact, Act::Locked, Act::Stopped];

/// the dock's status label -> activity
pub fn act_for(label: &str, waiting: bool) -> Act {
    match label {
        "Olá" => Act::Hello,
        "Pronto" => Act::Done,
        "Descansando" => Act::Sleep,
        "Até logo" => Act::Bye,
        "Sem créditos" => Act::Broke,
        "Limite atingido" => Act::Limit,
        "Erro" => Act::Error,
        "Sobrecarregado" => Act::Hot,
        "Ops" => Act::Oops,
        "Compactando" => Act::Compact,
        "Sem login" => Act::Locked,
        "Interrompido" => Act::Stopped,
        _ if waiting => Act::Wait,
        "Lendo" => Act::Read,
        "Procurando" => Act::Search,
        "Editando" | "Trabalhando…" => Act::Code,
        "Executando" | "Usando ferramentas" => Act::Run,
        "Pesquisando" => Act::Web,
        "Planejando" => Act::Plan,
        "Delegando" => Act::Delegate,
        _ => Act::Think,
    }
}
fn laptop(a: Act) -> bool { matches!(a, Act::Code | Act::Run | Act::Web) }
/// (entrance, exit) seconds
fn durs(a: Act) -> (f32, f32) {
    match a {
        Act::Read => (1.4, 1.4),
        Act::Code | Act::Run | Act::Web => (1.0, 0.9),
        Act::Think => (0.9, 0.6),
        Act::Plan => (0.8, 0.7),
        Act::Delegate => (0.8, 0.9),
        Act::Search | Act::Wait => (0.8, 0.6),
        Act::Hello => (1.0, 0.5),
        Act::Done => (0.9, 0.5),
        Act::Sleep => (1.2, 0.9),
        Act::Bye => (1.0, 0.2),
        Act::Broke => (1.3, 1.0),
        Act::Limit => (0.8, 0.6),
        Act::Error => (0.9, 0.8),
        Act::Hot => (0.8, 0.7),
        Act::Oops => (0.6, 0.5),
        Act::Compact => (0.6, 0.6),
        Act::Locked => (0.7, 0.6),
        Act::Stopped => (0.6, 0.5),
    }
}
fn enter_s(a: Act) -> f32 { durs(a).0 }
fn exit_s(a: Act) -> f32 { durs(a).1 }
const SWAP_S: f32 = 0.5;
/// a new activity must hold this long before the scene changes
fn hold(a: Act) -> Duration { Duration::from_millis(if a == Act::Think { 2000 } else { 350 }) }
const MIN_LOOP: Duration = Duration::from_millis(900);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase { In, Loop, Out(Act), Swap(Act) }

pub struct Clawd { act: Act, phase: Phase, t0: Instant, target: Act, since: Instant, music: Option<dance::Music> }

impl Clawd {
    pub fn new(a: Act, now: Instant) -> Clawd { Clawd { act: a, phase: Phase::In, t0: now, target: a, since: now, music: None } }
    /// headphones on, dancing (until `stop_dance`)
    pub fn dance(&mut self, now: Instant) { if self.music.is_none() { self.music = Some(dance::Music::new(now)); } }
    /// back to work: whatever he should be doing comes in with its entrance
    pub fn stop_dance(&mut self, now: Instant) {
        if self.music.take().is_some() { self.act = self.target; self.phase = Phase::In; self.t0 = now; }
    }
    pub fn dancing(&self) -> bool { self.music.is_some() }
    /// the music's level now (0..1), while dancing: true on a beat
    pub fn hear(&mut self, peak: f32, now: Instant) -> bool { self.music.as_mut().is_some_and(|m| m.feed(peak, now)) }
    pub fn set(&mut self, a: Act, now: Instant) { if a != self.target { self.target = a; self.since = now; } }
    fn advance(&mut self, now: Instant) {
        let t = now.duration_since(self.t0).as_secs_f32();
        match self.phase {
            Phase::In if t >= enter_s(self.act) => { self.phase = Phase::Loop; self.t0 = now; }
            Phase::Loop => {
                let want = self.target;
                if want != self.act && now.duration_since(self.since) >= hold(want) && now.duration_since(self.t0) >= MIN_LOOP {
                    self.phase = if laptop(self.act) && laptop(want) { Phase::Swap(self.act) } else { Phase::Out(want) };
                    if laptop(self.act) && laptop(want) { self.act = want; }
                    self.t0 = now;
                }
            }
            Phase::Out(_) if t >= exit_s(self.act) => {
                // whatever is wanted now (it may have changed during the exit)
                self.act = self.target;
                self.phase = Phase::In;
                self.t0 = now;
            }
            Phase::Swap(_) if t >= SWAP_S => { self.phase = Phase::Loop; self.t0 = now; }
            _ => {}
        }
    }
    /// draws the frame for `now`
    pub fn frame(&mut self, now: Instant, cv: &mut Canvas) {
        cv.clear();
        if let Some(m) = &mut self.music { m.draw(cv, now); return; }
        self.advance(now);
        let t = now.duration_since(self.t0).as_secs_f32();
        let k = match self.phase { Phase::In => K::In(t), Phase::Loop => K::Loop(t), Phase::Out(_) => K::Out(t), Phase::Swap(from) => K::Swap(from, t) };
        draw(cv, self.act, k);
    }
}

fn draw(cv: &mut Canvas, a: Act, k: K) {
    match a {
        Act::Think => think(cv, k),
        Act::Read => read(cv, k),
        Act::Search => search(cv, k),
        Act::Code | Act::Run | Act::Web => desk(cv, a, k),
        Act::Plan => plan(cv, k),
        Act::Delegate => delegate(cv, k),
        Act::Wait => wait(cv, k),
        Act::Hello => hello(cv, k),
        Act::Done => done(cv, k),
        Act::Sleep => sleep(cv, k),
        Act::Bye => bye(cv, k),
        Act::Broke => broke(cv, k),
        Act::Limit => limit(cv, k),
        Act::Error => error(cv, k),
        Act::Hot => hot(cv, k),
        Act::Oops => oops(cv, k),
        Act::Compact => compact(cv, k),
        Act::Locked => locked(cv, k),
        Act::Stopped => stopped(cv, k),
    }
}

#[derive(Clone, Copy)]
enum K { In(f32), Loop(f32), Out(f32), Swap(Act, f32) }

// ---------- the creature ----------
// body 12 x 8 at (3,5); four legs; arms on row 9 (2 x 2); eyes 1 x 2 on row 7. Pixels are twice as tall as wide like the
// CLI's half-block banner (▐▛███▜▌ / ▝▜█████▛▘ / ▘▘ ▝▝): one CLI row = two rows here.
#[derive(Clone, Copy, Default, PartialEq)]
enum Look { #[default] Open, Shut, Happy, Dizzy }
/// x, y move the whole creature; legs 1 / 2 lift one pair (walking, tapping); hot = flushed red
#[derive(Clone, Copy, Default)]
struct Pose { ex: i32, ey: i32, blink: bool, arm_l: (i32, i32), arm_r: (i32, i32), x: i32, y: i32, legs: i32, look: Look, hot: bool }

fn skin(p: &Pose) -> C { if p.hot { HOT } else { CLAY } }
fn body(cv: &mut Canvas, p: &Pose) {
    let (ox, oy) = (p.x, p.y);
    cv.rect(3 + ox, 5 + oy, 12, 8, skin(p));
    for (i, x) in [4, 6, 11, 13].into_iter().enumerate() {
        let up = p.legs > 0 && i as i32 % 2 == p.legs - 1;
        cv.rect(x + ox, 13 + oy, 1, if up { 1 } else { 2 }, skin(p));
    }
    for x in [5, 12] {
        let (ex, ey) = (x + p.ex + ox, 7 + p.ey + oy);
        match if p.blink { Look::Shut } else { p.look } {
            Look::Open => cv.rect(ex, ey, 1, 2, INK),
            Look::Shut => cv.rect(ex, ey + 1, 1, 1, INK),
            Look::Happy => cv.sprite(ex - 1, ey, &[".#.", "#.#"], |_| INK),
            Look::Dizzy => cv.sprite(ex - 1, ey - 1, &["#.#", ".#.", "#.#"], |_| INK),
        }
    }
}
/// arms last (in front of what they hold). Reaching out the arm stretches from the shoulder (it never floats off the
/// body); across the body it is drawn darker. Rows stay on the body's side (4..11).
fn arms(cv: &mut Canvas, p: &Pose) {
    for (side, (dx, dy)) in [(-1, p.arm_l), (1, p.arm_r)] {
        let y = (9 + dy).clamp(4, 11);
        let out = dx * side; // > 0: reaching away from the body
        let (x, w) = match (side, out > 0) {
            (1, true) => (15, 2 + out),
            (-1, true) => (1 - out, 2 + out),
            (1, false) => (15 + dx, 2),
            _ => (1 + dx, 2),
        };
        let over = x + w > 3 && x <= 14 && y + 1 >= 5 && y <= 12;
        cv.rect(x + p.x, y + p.y, w, 2, if over && out <= 0 { CLAY_DARK } else { skin(p) });
    }
}
fn glasses(cv: &mut Canvas, dx: i32, dy: i32) {
    cv.outline(4 + dx, 6 + dy, 4, 4, INK);
    cv.outline(11 + dx, 6 + dy, 4, 4, INK);
    cv.rect(8 + dx, 7 + dy, 3, 1, INK);
}
fn paper(cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32) {
    cv.rect(x, y, w, h, IVORY);
    if w >= 5 && h >= 7 { for (i, row) in [2, 4, 6].iter().enumerate() { cv.rect(x + 1, y + row, w - 2 - (i as i32 % 2), 1, PAPER_LINE); } }
}
/// the sheet between the pocket (folded, 1 x 1) and the hand (open, 7 x 9), unfolding in two steps as it travels
fn sheet_at(p: f32) -> (i32, i32, i32, i32) {
    let (w, h) = if p < 0.34 { (1, 1) } else if p < 0.67 { (3, 4) } else { (7, 9) };
    let cx = lerp(11.0, 20.0, p);
    let cy = lerp(11.0, 7.0, p);
    (cx - w / 2, cy - h / 2, w, h)
}

fn think(cv: &mut Canvas, k: K) {
    let mut p = Pose { ex: 1, ey: -1, arm_r: (0, -2), ..Default::default() };
    // bubble size: 0 = none, 1 = small, 2 = full; dots shown
    let (mut dots, mut size, mut spark, mut burst) = (2, 2, true, -1.0f32);
    match k {
        K::In(t) => {
            dots = (t > 0.12) as i32 + (t > 0.3) as i32;
            size = if t < 0.45 { 0 } else if t < 0.62 { 1 } else { 2 };
            spark = t > 0.75;
            p.arm_r = (0, lerp(0.0, -2.0, prog(t, 0.0, 0.4)));
        }
        K::Loop(t) => {
            p.ex = if (t % 3.2) < 1.6 { 1 } else { 0 }; // the gaze drifts
            p.blink = (t % 3.7) > 3.55;
        }
        K::Out(t) => {
            size = if t < 0.12 { 2 } else if t < 0.22 { 1 } else { 0 };
            spark = t < 0.12;
            burst = prog(t, 0.22, 0.42);
            dots = if t < 0.45 { 2 } else if t < 0.55 { 1 } else { 0 };
            p.arm_r = (0, lerp(-2.0, 0.0, prog(t, 0.3, 0.6)));
        }
        K::Swap(..) => {}
    }
    body(cv, &p);
    if dots >= 1 { cv.rect(16, 5, 1, 1, IVORY); }
    if dots >= 2 { cv.rect(17, 3, 2, 1, IVORY); }
    match size {
        1 => cv.sprite(22, 2, &[".####.", "######", ".####."], |_| IVORY),
        2 => cv.sprite(19, 0, &["..########..", ".##########.", "############", "############", "############", ".##########.", "..########.."], |_| IVORY),
        _ => {}
    }
    if size == 2 && spark {
        let t = match k { K::Loop(t) => t, _ => 0.0 };
        let c = if (t * 3.0) as i32 % 2 == 0 { CLAY } else { KRAFT };
        if (t * 4.0) as i32 % 2 == 0 { cv.sprite(24, 2, &[".#.", "###", ".#."], |_| c); } else { cv.sprite(24, 2, &["#.#", ".#.", "#.#"], |_| c); }
    }
    if (0.0..1.0).contains(&burst) && burst > 0.0 {
        let d = lerp(1.0, 5.0, burst);
        for (dx, dy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] { cv.set(25 + dx * d, 3 + dy * (d / 2 + 1), IVORY); }
    }
    arms(cv, &p);
}

fn read(cv: &mut Canvas, k: K) {
    let mut p = Pose { ex: 1, arm_r: (0, -2), ..Default::default() };
    let (mut gx, mut gy) = (0, 0);
    let mut sheet = Some((17, 3, 7, 9));
    let mut pocket = false;
    match k {
        K::In(t) => {
            // glasses come down onto the face
            gy = lerp(-9.0, 0.0, ease_out(prog(t, 0.0, 0.45)));
            p.ex = 0;
            if t < 0.55 {
                // the hand goes to the pocket
                let r = prog(t, 0.35, 0.55);
                p.arm_r = (lerp(0.0, -4.0, r), lerp(0.0, 2.0, r));
                sheet = None;
                pocket = t > 0.35;
            } else {
                // ...and comes out with the folded sheet, unfolding it on the way up
                let o = ease_io(prog(t, 0.55, 1.05));
                sheet = Some(sheet_at(o));
                p.arm_r = (lerp(-4.0, 0.0, o), lerp(2.0, -2.0, o));
                pocket = o < 0.2;
                p.ex = (t > 1.0) as i32;
            }
        }
        K::Loop(t) => {
            let c = t % 2.6;
            p.ex = if (c % 0.8) < 0.4 { 0 } else { 1 }; // along a line, back to the start of the next
            p.blink = (t % 4.3) > 4.15;
            if c > 2.3 {
                // turning the page: the sheet narrows to its spine and opens again
                let f = prog(c, 2.3, 2.6);
                let w = if f < 0.33 { 4 } else if f < 0.66 { 1 } else { 4 };
                sheet = Some((20 - w / 2, 3, w, 9));
                p.arm_r = (1, -3);
            }
        }
        K::Out(t) => {
            p.ex = 0;
            if t < 0.45 {
                // fold it twice on the way down to the pocket
                let f = ease_io(prog(t, 0.0, 0.45));
                sheet = Some(sheet_at(1.0 - f));
                p.arm_r = (lerp(0.0, -4.0, f), lerp(-2.0, 2.0, f));
                pocket = f > 0.8;
            } else if t < 0.62 {
                // in the pocket; a little pat
                sheet = None;
                pocket = true;
                p.arm_r = (-4, if t < 0.53 { 3 } else { 2 });
            } else {
                // the hand goes up to the face and lifts the glasses off; then back down
                sheet = None;
                let up = prog(t, 0.62, 0.8);
                let off = ease_in(prog(t, 0.8, 1.15));
                let down = prog(t, 1.15, 1.4);
                p.arm_r = if t < 1.15 { (lerp(-4.0, -1.0, up), lerp(2.0, -4.0, up)) } else { (lerp(-1.0, 0.0, down), lerp(-4.0, 0.0, down)) };
                gx = lerp(0.0, 3.0, off);
                gy = -lerp(0.0, 10.0, off);
            }
        }
        K::Swap(..) => {}
    }
    body(cv, &p);
    if pocket { cv.rect(9, 11, 4, 1, CLAY_DARK); }
    if let Some((x, y, w, h)) = sheet { paper(cv, x, y, w, h); }
    arms(cv, &p);
    glasses(cv, gx, gy);
}

fn search(cv: &mut Canvas, k: K) {
    let mut p = Pose { ex: 1, ey: -1, arm_r: (0, -1), ..Default::default() };
    // lens top-left (sx, sy) and size (0 none, 1 small, 2 full)
    let (mut sx, mut sy, mut size, mut bang) = (18, 3, 2, false);
    match k {
        K::In(t) | K::Out(t) => {
            let out = matches!(k, K::Out(_));
            let g = if out { 1.0 - prog(t, 0.0, 0.5) } else { prog(t, 0.2, 0.7) };
            size = if g < 0.3 { 0 } else if g < 0.7 { 1 } else { 2 };
            p.arm_r = (0, lerp(0.0, -1.0, g));
            p.ex = (g > 0.5) as i32;
        }
        K::Loop(t) => {
            sx = 18 + (3.0 * (t * 2.1).sin()).round() as i32;
            sy = 3 + (1.2 * (t * 4.2).sin()).round() as i32;
            p.arm_r = (sx - 18, sy - 4);
            p.ex = 1 + (sx > 19) as i32;
            p.blink = (t % 3.9) > 3.75;
            bang = (t % 3.0) > 2.3;
        }
        K::Swap(..) => {}
    }
    body(cv, &p);
    match size {
        2 => {
            cv.rect(sx + 1, sy + 1, 3, 3, 0x6658A9FF); // glass
            cv.sprite(sx, sy, &[".###.", "#...#", "#...#", "#...#", ".###."], |_| SLATE);
            cv.set(sx + 1, sy + 1, WHITE); // glint
            cv.rect(sx - 1, sy + 4, 1, 1, DECK);
            cv.rect(sx - 2, sy + 5, 1, 1, DECK);
        }
        1 => cv.sprite(sx + 1, sy + 1, &["###", "#.#", "###"], |_| SLATE),
        _ => {}
    }
    if bang { cv.text(9, 0, "!", AMBER); }
    arms(cv, &p);
}

/// the laptop: slides in from the right, its screen showing code being typed, a terminal running, or a globe
fn desk(cv: &mut Canvas, act: Act, k: K) {
    let mut p = Pose { ex: 1, ..Default::default() };
    let (mut dx, mut screen_on, mut t_screen) = (0, 1.0f32, 0.0f32);
    let mut wipe: Option<(Act, f32)> = None;
    match k {
        K::In(t) => {
            // the hand reaches out right, grabs it and pulls it in; then the screen lights up
            let pull = ease_out(prog(t, 0.15, 0.65));
            dx = lerp(16.0, 0.0, pull);
            p.arm_r = (lerp(0.0, 3.0, prog(t, 0.0, 0.15)) - lerp(0.0, 3.0, pull), 0);
            screen_on = prog(t, 0.65, 0.95);
            p.ex = (t > 0.3) as i32;
        }
        K::Loop(t) => t_screen = t,
        K::Out(t) => {
            // screen off, then pushed away to the right
            screen_on = 1.0 - prog(t, 0.0, 0.25);
            let push = ease_in(prog(t, 0.25, 0.8));
            dx = lerp(0.0, 16.0, push);
            p.arm_r = (lerp(0.0, 3.0, push) * (t < 0.8) as i32, 0);
            p.ex = (t < 0.5) as i32;
        }
        K::Swap(from, t) => wipe = Some((from, t)),
    }
    // the machine
    cv.rect(20 + dx, 3, 12, 10, SLATE);
    cv.rect(21 + dx, 4, 10, 8, SCREEN);
    cv.rect(17 + dx, 13, 15, 1, DECK);
    cv.rect(18 + dx, 12, 1, 1, DECK);
    // the screen
    let rows_lit = (8.0 * screen_on).round() as i32;
    match wipe {
        Some((from, t)) => {
            // the old screen is covered top-down, the new one uncovered top-down
            let f = prog(t, 0.0, SWAP_S);
            if f < 0.5 { screen(cv, from, dx, 10.0); cv.rect(21 + dx, 4, 10, (f * 2.0 * 8.0).round() as i32, SCREEN); }
            else { screen(cv, act, dx, 0.0); let c = ((f - 0.5) * 2.0 * 8.0).round() as i32; cv.rect(21 + dx, 4 + c, 10, 8 - c, SCREEN); }
        }
        None if rows_lit > 0 => {
            screen(cv, act, dx, t_screen);
            cv.rect(21 + dx, 4 + rows_lit, 10, 8 - rows_lit, SCREEN);
        }
        None => {}
    }
    // hands: typing while lines appear (code), Enter then waiting (run), scrolling (web)
    if let K::Loop(t) = k {
        match act {
            Act::Code => {
                let c = t % 3.2;
                let typing = LINES.iter().any(|l| c >= l.0 && c <= l.1);
                let tap = (t / 0.12) as i32 % 2 == 1;
                p.arm_r = (0, if typing && tap { 1 } else { 0 });
                p.arm_l = (0, if typing && !tap { 1 } else { 0 });
                p.blink = c > 3.0 && c < 3.1;
                p.ex = if c > 2.6 && c < 3.0 { 0 } else { 1 }; // a look at you when the screen is full
            }
            Act::Run => {
                let c = t % 2.4;
                p.arm_r = (0, (c < 0.2) as i32); // Enter
                p.blink = c > 2.2;
            }
            _ => {
                p.arm_r = (0, ((t * 2.0) as i32 % 2) * if (t % 2.0) < 1.0 { 1 } else { 0 });
                p.blink = (t % 3.3) > 3.15;
            }
        }
    }
    body(cv, &p);
    arms(cv, &p);
}
// code lines: (start, end, x, y, chars, colour) within a 3.2 s loop
const LINES: [(f32, f32, i32, i32, i32, C); 3] = [(0.1, 0.7, 22, 5, 5, CLAY), (0.85, 1.55, 23, 7, 6, KRAFT), (1.7, 2.2, 23, 9, 4, IVORY)];
fn screen(cv: &mut Canvas, act: Act, dx: i32, t: f32) {
    match act {
        Act::Code => {
            let c = t % 3.2;
            let mut cur = (22, 5);
            for (a, b, x, y, n, col) in LINES {
                let shown = ((prog(c, a, b)) * n as f32).floor() as i32;
                if c > 2.9 { continue; } // the screen clears before the next round
                cv.rect(x + dx, y, shown, 1, col);
                if c >= a { cur = (x + shown, y); }
            }
            if c <= 2.9 && (t * 2.5) as i32 % 2 == 0 { cv.set(cur.0 + dx, cur.1, WHITE); }
        }
        Act::Run => {
            let c = t % 2.4;
            cv.text(22 + dx, 5, ">", GREEN);
            if (t * 3.0) as i32 % 2 == 0 { cv.rect(26 + dx, 9, 2, 1, GREEN); }
            cv.rect(22 + dx, 11, 8, 1, 0xFF2C2C33);
            cv.rect(22 + dx, 11, (8.0 * prog(c, 0.2, 2.2)).round() as i32, 1, GREEN);
        }
        _ => {
            // a turning globe: land bands slide across a round mask
            let mask = [".####.", "######", "######", "######", "######", ".####."];
            let shift = (t * 4.0) as i32;
            for (j, row) in mask.iter().enumerate() {
                for (i, ch) in row.chars().enumerate() {
                    if ch != '#' { continue; }
                    let land = ((i as i32 + shift + j as i32 / 2) % 6) < 2 && j > 0 && j < 5;
                    cv.set(23 + dx + i as i32, 5 + j as i32, if land { GREEN } else { SKY });
                }
            }
        }
    }
}

fn plan(cv: &mut Canvas, k: K) {
    let mut p = Pose { ex: 1, arm_r: (0, -2), ..Default::default() };
    let (mut y, mut ticks, mut t_loop) = (3, 0, -1.0f32);
    match k {
        K::In(t) => { y = lerp(16.0, 3.0, ease_out(prog(t, 0.0, 0.6))); p.arm_r = (0, lerp(1.0, -2.0, prog(t, 0.0, 0.6))); }
        K::Loop(t) => {
            t_loop = t % 3.0;
            ticks = (t_loop > 0.6) as i32 + (t_loop > 1.3) as i32 + (t_loop > 2.0) as i32;
            if t_loop > 2.7 { ticks = 0; }
            p.blink = (t % 3.6) > 3.45;
        }
        K::Out(t) => { y = lerp(3.0, 16.0, ease_in(prog(t, 0.0, 0.6))); p.arm_r = (0, lerp(-2.0, 1.0, prog(t, 0.0, 0.6))); p.ex = 0; ticks = 3; }
        K::Swap(..) => {}
    }
    body(cv, &p);
    cv.rect(17, y, 8, 10, 0xFF9C6B3E); // board
    cv.rect(18, y + 2, 6, 7, IVORY);
    cv.rect(19, y - 1, 4, 2, SLATE); // clip
    for i in 0..3 {
        let ry = y + 3 + i * 2;
        cv.rect(19, ry, 1, 1, if i < ticks { GREEN } else { PAPER_LINE });
        cv.rect(21, ry, 2 - (i % 2), 1, PAPER_LINE);
    }
    // the pen hand taps the item being ticked
    if t_loop >= 0.0 && ticks < 3 && (t_loop * 8.0) as i32 % 2 == 0 { p.arm_r = (1, -2 + ticks * 2 - 1); }
    arms(cv, &p);
}

/// little helpers (half-size creatures) trot off to the right
fn delegate(cv: &mut Canvas, k: K) {
    let mut p = Pose { ex: 1, arm_r: (1, -1), ..Default::default() };
    let mut minis: Vec<f32> = vec![]; // progress of each helper across, 0..1
    match k {
        K::In(t) => { p.arm_r = (lerp(0.0, 1.0, prog(t, 0.0, 0.3)), lerp(0.0, -1.0, prog(t, 0.0, 0.3))); if t > 0.3 { minis.push(prog(t, 0.3, 1.6)); } }
        K::Loop(t) => { for off in [0.0, 0.8] { minis.push(((t + off) % 1.6) / 1.6); } p.blink = (t % 3.4) > 3.25; }
        K::Out(t) => { minis.push(prog(t, 0.0, 0.8) * 0.5 + 0.5); p.arm_r = (lerp(1.0, 0.0, prog(t, 0.4, 0.9)), lerp(-1.0, 0.0, prog(t, 0.4, 0.9))); }
        K::Swap(..) => {}
    }
    body(cv, &p);
    for m in minis {
        let x = lerp(15.0, 35.0, m);
        let step = (m * 20.0) as i32 % 2;
        let y = 11 - step;
        cv.rect(x, y, 6, 2, CLAY);
        cv.set(x + 1, y, INK);
        cv.set(x + 4, y, INK);
        for lx in if step == 0 { [x + 1, x + 4] } else { [x, x + 5] } { cv.set(lx, y + 2, CLAY); }
    }
    arms(cv, &p);
}

/// waiting for you (a permission): "?" over the head, eyes on you, one arm waving
fn wait(cv: &mut Canvas, k: K) {
    let mut p = Pose::default();
    let mut q = 0; // 0 none, 1 rising, 2 there
    match k {
        K::In(t) => q = if t < 0.25 { 0 } else if t < 0.45 { 1 } else { 2 },
        K::Loop(t) => {
            q = 2;
            p.arm_l = (0, if (t * 4.0) as i32 % 2 == 0 { -2 } else { -1 });
            p.blink = (t % 2.9) > 2.75;
        }
        K::Out(t) => q = if t < 0.2 { 2 } else if t < 0.4 { 1 } else { 0 },
        K::Swap(..) => {}
    }
    body(cv, &p);
    match q { 2 => { cv.text(8, 0, "?", AMBER); } 1 => { cv.text(8, 1, "?", 0xAAFFB020); } _ => {} }
    arms(cv, &p);
}

// ---------- around the work: hello, done, sleep, bye, and what goes wrong ----------
const WOOD: C = 0xFF9C6B3E;
const RED: C = 0xFFE5484D;
const HOT: C = 0xFFEA5A3C;
const GOLD: C = 0xFFE8B84A;
const LEATHER: C = 0xFF7A4A2A;
const MOTH: C = 0xFFB8B0A0;
const STEAM: C = 0xCCD0D0D6;
const GLASS: C = 0xAAC8D8E8;

fn tk(k: K) -> f32 { match k { K::In(t) | K::Loop(t) | K::Out(t) | K::Swap(_, t) => t } }
/// a four-point twinkle, alternating + and x
fn spark(cv: &mut Canvas, x: i32, y: i32, plus: bool, c: C) {
    cv.sprite(x, y, if plus { &[".#.", "###", ".#."] } else { &["#.#", ".#.", "#.#"] }, |_| c);
}
/// a sweat drop sliding down column x, `f` 0..1 of the way
fn drop(cv: &mut Canvas, x: i32, f: f32) { cv.set(x, 5 + lerp(0.0, 4.0, f), SKY); }

/// a new session: pops up from below with a hop, then waves now and then
fn hello(cv: &mut Canvas, k: K) {
    let mut p = Pose::default();
    let mut star = false;
    match k {
        K::In(t) => {
            p.y = lerp(11.0, 0.0, ease_out(prog(t, 0.0, 0.45))) + hop(prog(t, 0.5, 0.8), 2.0);
            if t > 0.5 { p.look = Look::Happy; }
            if t > 0.75 { p.arm_r = (1, -5); star = true; }
        }
        K::Loop(t) => {
            let c = t % 4.0;
            if c < 1.6 { p.arm_r = ((t * 5.0) as i32 % 2, -5); p.look = Look::Happy; star = true; }
            p.blink = c > 3.6 && c < 3.75;
        }
        K::Out(t) => p.arm_r = (0, lerp(-5.0, 0.0, prog(t, 0.0, 0.4))),
        K::Swap(..) => {}
    }
    body(cv, &p);
    if star { spark(cv, 19, 1, (tk(k) * 4.0) as i32 % 2 == 0, KRAFT); }
    arms(cv, &p);
}

/// the turn is over: a happy hop, a green check, sparkles
fn done(cv: &mut Canvas, k: K) {
    let mut p = Pose { look: Look::Happy, ..Default::default() };
    let mut check = 2; // 0 none, 1 a dot, 2 the check
    match k {
        K::In(t) => {
            p.y = hop(prog(t, 0.0, 0.5), 3.0);
            if t < 0.3 { p.look = Look::Open; }
            if t < 0.5 { p.arm_l = (0, -3); p.arm_r = (0, -3); }
            check = if t < 0.35 { 0 } else if t < 0.5 { 1 } else { 2 };
        }
        K::Loop(t) => {
            let c = t % 2.5;
            if c < 0.45 { p.y = hop(prog(c, 0.0, 0.45), 2.0); p.arm_l = (0, -3); p.arm_r = (0, -3); }
        }
        K::Out(t) => {
            check = if t < 0.2 { 2 } else if t < 0.35 { 1 } else { 0 };
            if t > 0.2 { p.look = Look::Open; }
        }
        K::Swap(..) => {}
    }
    body(cv, &p);
    match check {
        2 => {
            cv.text(18, 1, "V", GREEN);
            if let K::Loop(t) = k { if (t * 2.0) as i32 % 2 == 0 { spark(cv, 24, 0, true, KRAFT); } else { spark(cv, 15, 0, false, KRAFT); } }
        }
        1 => cv.set(20, 3, GREEN),
        _ => {}
    }
    arms(cv, &p);
}

/// idle for a while: a yawn, eyes close, it settles and breathes; Zzz float up. Wakes with a start and a stretch.
fn sleep(cv: &mut Canvas, k: K) {
    let mut p = Pose { y: 1, look: Look::Shut, ..Default::default() };
    let (mut zs, mut bang) = (None, false);
    match k {
        K::In(t) => {
            p.y = (t > 0.6) as i32;
            if t < 0.25 { p.look = Look::Open; }
            if t > 0.25 && t < 0.6 { p.arm_r = (-3, -2); } // a hand over the yawn
            if t > 0.8 { zs = Some(t - 0.8); }
        }
        K::Loop(t) => {
            zs = Some(t + 0.4);
            let breath = -(((t % 2.4) < 1.2) as i32);
            p.arm_l = (0, breath);
            p.arm_r = (0, breath);
        }
        K::Out(t) => {
            p.look = Look::Open;
            bang = t > 0.05 && t < 0.4;
            p.y = (t < 0.3) as i32;
            if t > 0.35 && t < 0.75 { p.arm_l = (0, -5); p.arm_r = (0, -5); }
        }
        K::Swap(..) => {}
    }
    body(cv, &p);
    arms(cv, &p);
    if let Some(z) = zs {
        for i in 0..3 {
            let start = i as f32 * 0.8;
            if z < start { continue; }
            let f = ((z - start) % 2.4) / 2.4;
            let (x, y) = (16 + lerp(0.0, 8.0, f), 5 - lerp(0.0, 6.0, f));
            let c = if f > 0.8 { 0x88F0EEE6 } else { IVORY };
            if f > 0.5 { cv.sprite(x, y, &["####", "..#.", ".#..", "####"], |_| c); } else { cv.sprite(x, y, &["###", ".#.", "###"], |_| c); }
        }
    }
    if bang { cv.text(9, 0, "!", AMBER); }
}

/// Claude closed: waves goodbye, turns and walks off to the right (and stays gone)
fn bye(cv: &mut Canvas, k: K) {
    let mut p = Pose { look: Look::Happy, ..Default::default() };
    match k {
        K::In(t) => if t > 0.1 && t < 0.9 { p.arm_l = ((t * 6.0) as i32 % 2, -5); },
        K::Loop(t) => {
            if t > 1.9 { return; }
            let w = prog(t, 0.2, 1.8);
            p.x = lerp(0.0, 36.0, w);
            p.ex = 2;
            p.look = Look::Open;
            if w > 0.0 { p.legs = (t * 8.0) as i32 % 2 + 1; p.arm_l = (0, -((t * 8.0) as i32 % 2)); }
        }
        K::Out(_) | K::Swap(..) => return,
    }
    body(cv, &p);
    arms(cv, &p);
}

fn wallet(cv: &mut Canvas, x: i32, y: i32, open: bool) {
    if open { cv.rect(x, y, 7, 3, LEATHER); cv.rect(x + 1, y, 5, 1, 0xFF3A2416); } else { cv.rect(x, y, 4, 3, LEATHER); cv.set(x + 3, y + 1, KRAFT); }
}
fn moth(cv: &mut Canvas, x: i32, y: i32, t: f32) {
    cv.set(x + 1, y + 1, MOTH);
    let down = ((t * 8.0) as i32 % 2) as i32;
    cv.set(x, y + down, MOTH);
    cv.set(x + 2, y + down, MOTH);
}
/// out of credits: takes the wallet from the pocket, opens it, a moth flies out; shakes it, nothing; a sweat drop
fn broke(cv: &mut Canvas, k: K) {
    let mut p = Pose { ex: 1, ey: 1, arm_r: (0, -1), ..Default::default() };
    let (mut w, mut pocket, mut m, mut sweat) = (Some((17, 8, true)), false, None, None);
    match k {
        K::In(t) => {
            p.ey = (t > 1.0) as i32;
            if t < 0.35 {
                let r = prog(t, 0.0, 0.35);
                p.arm_r = (lerp(0.0, -4.0, r), lerp(0.0, 2.0, r));
                w = None;
                pocket = t > 0.2;
            } else if t < 0.8 {
                let o = ease_io(prog(t, 0.35, 0.8));
                w = Some((lerp(10.0, 17.0, o), lerp(10.0, 8.0, o), false));
                p.arm_r = (lerp(-4.0, 0.0, o), lerp(2.0, -1.0, o));
                pocket = o < 0.2;
            } else {
                w = Some((17, 8, t > 0.95));
                if t > 1.0 { let f = prog(t, 1.0, 1.3); m = Some((20 + lerp(0.0, 3.0, f), 6 - lerp(0.0, 4.0, f))); }
            }
        }
        K::Loop(t) => {
            let c = t % 3.0;
            if c < 0.8 { let s = if (c / 0.12) as i32 % 2 == 0 { 1 } else { -1 }; w = Some((17 + s, 8, true)); p.arm_r = (s.max(0), -1); }
            m = Some((23 + (3.0 * (t * 1.7).sin()).round() as i32, 2 + (1.5 * (t * 3.1).sin()).round() as i32));
            if c > 1.5 { sweat = Some(prog(c, 1.5, 2.6)); }
            p.blink = c > 2.75 && c < 2.9;
        }
        K::Out(t) => {
            p.ey = 0;
            if t < 0.5 {
                let f = ease_io(prog(t, 0.0, 0.5));
                w = Some((lerp(17.0, 10.0, f), lerp(8.0, 10.0, f), false));
                p.arm_r = (lerp(0.0, -4.0, f), lerp(-1.0, 2.0, f));
                pocket = f > 0.8;
            } else {
                w = None;
                pocket = t < 0.75;
                let r = prog(t, 0.6, 0.9);
                p.arm_r = (lerp(-4.0, 0.0, r), lerp(2.0, 0.0, r));
            }
        }
        K::Swap(..) => {}
    }
    body(cv, &p);
    if pocket { cv.rect(9, 11, 4, 1, CLAY_DARK); }
    if let Some((x, y, o)) = w { wallet(cv, x, y, o); }
    if let Some((x, y)) = m { moth(cv, x, y, tk(k)); }
    if let Some(f) = sweat { drop(cv, 14, f); }
    arms(cv, &p);
}

/// `f` of the sand has fallen
fn hourglass(cv: &mut Canvas, x: i32, y: i32, f: f32) {
    cv.sprite(x, y, &["wwwwwww", "g.....g", ".g...g.", "..g.g..", "...g...", "..g.g..", ".g...g.", "g.....g", "wwwwwww"], |c| if c == 'w' { WOOD } else { GLASS });
    const TOP: [(i32, i32); 8] = [(1, 1), (2, 1), (3, 1), (4, 1), (5, 1), (2, 2), (3, 2), (4, 2)];
    const BOT: [(i32, i32); 8] = [(1, 7), (2, 7), (3, 7), (4, 7), (5, 7), (2, 6), (3, 6), (4, 6)];
    let n = ((f * 8.0).round() as usize).min(8);
    for &(i, j) in &TOP[n..] { cv.set(x + i, y + j, KRAFT); }
    for &(i, j) in &BOT[..n] { cv.set(x + i, y + j, KRAFT); }
    if n < 8 && f > 0.0 { cv.set(x + 3, y + 4, KRAFT); } // the stream through the neck
}
/// rate limited: an hourglass drops in; the sand runs out, it flips it, again; tapping a foot
fn limit(cv: &mut Canvas, k: K) {
    let mut p = Pose { ex: 1, ..Default::default() };
    let (mut y, mut f) = (3, 0.0f32);
    match k {
        K::In(t) => { y = lerp(-10.0, 3.0, ease_out(prog(t, 0.0, 0.5))) + hop(prog(t, 0.5, 0.75), 1.0); p.ey = -((t < 0.5) as i32); }
        K::Loop(t) => {
            let c = t % 3.0;
            f = prog(c, 0.0, 2.4);
            if c > 2.4 {
                // up, over, down: the sand is on top again
                y = 3 + hop(prog(c, 2.4, 3.0), 3.0);
                if c > 2.7 { f = 0.0; }
                p.arm_r = (1, -2);
            } else {
                p.legs = ((t * 2.0) as i32 % 2 == 0) as i32;
            }
            p.blink = c > 1.9 && c < 2.05;
        }
        K::Out(t) => { y = lerp(3.0, -12.0, ease_in(prog(t, 0.0, 0.6))); f = 0.5; }
        K::Swap(..) => {}
    }
    body(cv, &p);
    hourglass(cv, 19, y, f);
    arms(cv, &p);
}

/// an API error: a bolt strikes, it jolts, a puff of smoke, X eyes, stars circling; shakes it off on the way out
fn error(cv: &mut Canvas, k: K) {
    let mut p = Pose { look: Look::Dizzy, ..Default::default() };
    let t = tk(k);
    let (mut stars, mut bolt, mut smoke) = (false, false, -1.0f32);
    match k {
        K::In(t) => {
            bolt = t < 0.3 && (t * 20.0) as i32 % 2 == 0;
            if t < 0.3 { p.look = Look::Open; }
            if t > 0.25 && t < 0.6 { p.x = if (t * 20.0) as i32 % 2 == 0 { 1 } else { -1 }; }
            smoke = prog(t, 0.3, 0.9);
            stars = t > 0.6;
        }
        K::Loop(t) => { stars = true; p.x = (t * 1.5).sin().round() as i32; }
        K::Out(t) => {
            stars = t < 0.2;
            if t < 0.45 { p.ex = if (t * 12.0) as i32 % 2 == 0 { -1 } else { 1 }; } else { p.look = Look::Open; }
        }
        K::Swap(..) => {}
    }
    body(cv, &p);
    if bolt { cv.sprite(8, 0, &["..#", ".#.", "###", ".#.", "#.."], |_| AMBER); }
    if smoke > 0.0 && smoke < 1.0 {
        let y = 4 - lerp(0.0, 4.0, smoke);
        cv.rect(6 - lerp(0.0, 1.0, smoke), y, 2, 1, 0x99A0A0A6);
        cv.rect(11 + lerp(0.0, 1.0, smoke), y + 1, 2, 1, 0x99A0A0A6);
    }
    if stars {
        for i in 0..3 {
            let a = t * 4.0 + i as f32 * 2.094;
            let (x, y) = ((9.0 + p.x as f32 + 5.0 * a.cos()).round() as i32, (2.0 + 1.5 * a.sin()).round() as i32);
            if a.sin() > 0.0 { spark(cv, x - 1, y - 1, true, AMBER); } else { cv.set(x, y, AMBER); }
        }
    }
    arms(cv, &p);
}

/// overloaded: flushed, steam puffing off its head, sweating, fanning itself; wipes its brow on the way out
fn hot(cv: &mut Canvas, k: K) {
    let mut p = Pose::default();
    let t = tk(k);
    let mut steam = 1.0f32;
    match k {
        K::In(t) => { steam = prog(t, 0.2, 0.8); p.hot = t > 0.4 && (t * 5.0) as i32 % 2 == 0; }
        K::Loop(t) => {
            p.hot = (t % 1.2) < 0.6;
            p.arm_r = (0, if (t / 0.15) as i32 % 2 == 0 { -3 } else { -1 });
            p.blink = (t % 2.6) > 2.45;
        }
        K::Out(t) => {
            steam = 1.0 - prog(t, 0.0, 0.3);
            p.arm_r = if t < 0.5 { let w = prog(t, 0.1, 0.5); (lerp(0.0, -6.0, w), lerp(0.0, -4.0, w)) } else { let r = prog(t, 0.5, 0.7); (lerp(-6.0, 0.0, r), lerp(-4.0, 0.0, r)) };
        }
        K::Swap(..) => {}
    }
    body(cv, &p);
    for (i, x0) in [5, 10, 7].into_iter().enumerate() {
        let f = ((t + i as f32 * 0.4) % 1.2) / 1.2;
        if f > steam { continue; }
        let x = x0 + lerp(0.0, if i % 2 == 0 { -2.0 } else { 2.0 }, f);
        cv.rect(x, 4 - lerp(0.0, 5.0, f), 2, 2 - (f > 0.6) as i32, STEAM);
    }
    if steam > 0.5 { drop(cv, 3, t % 1.0); }
    arms(cv, &p);
}

/// a tool failed: flinches, a red X pops up; scratches its head, a sweat drop
fn oops(cv: &mut Canvas, k: K) {
    let mut p = Pose { ex: 1, ..Default::default() };
    let mut mark = 2;
    match k {
        K::In(t) => {
            p.y = hop(prog(t, 0.0, 0.3), 1.0);
            mark = if t < 0.1 { 0 } else if t < 0.2 { 1 } else { 2 };
            p.arm_r = (lerp(0.0, -1.0, prog(t, 0.3, 0.6)), lerp(0.0, -5.0, prog(t, 0.3, 0.6)));
        }
        K::Loop(t) => { p.arm_r = (-1, -5 + (t * 6.0) as i32 % 2); if (t % 0.7) > 0.5 { mark = 0; } }
        K::Out(t) => {
            let r = prog(t, 0.0, 0.3);
            p.arm_r = (lerp(-1.0, 0.0, r), lerp(-5.0, 0.0, r));
            mark = if t < 0.2 { 2 } else if t < 0.35 { 1 } else { 0 };
        }
        K::Swap(..) => {}
    }
    body(cv, &p);
    match mark {
        2 => cv.sprite(19, 2, &["#...#", ".#.#.", "..#..", ".#.#.", "#...#"], |_| RED),
        1 => cv.sprite(20, 3, &["#.#", ".#.", "#.#"], |_| RED),
        _ => {}
    }
    if let K::Loop(t) = k { drop(cv, 14, (t % 1.2) / 1.2); }
    arms(cv, &p);
}

/// a stack of papers h rows tall (a dense kraft cube once squeezed small)
fn bundle(cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32) {
    if h >= 6 {
        cv.rect(x, y, w, h, IVORY);
        let mut r = y + 1;
        while r < y + h { cv.rect(x, r, w, 1, PAPER_LINE); r += 2; }
    } else {
        cv.rect(x, y, w, h, KRAFT);
        cv.outline(x, y, w, h, CLAY_DARK);
    }
}
/// compacting the conversation: a stack of papers lands, it presses it down into a cube, pushes the cube away, again
fn compact(cv: &mut Canvas, k: K) {
    let mut p = Pose { ex: 1, ..Default::default() };
    let (mut x, mut w, mut h, mut dy, mut puff) = (16, 7, 9, 0, false);
    match k {
        K::In(t) => dy = lerp(-15.0, 0.0, ease_out(prog(t, 0.0, 0.6))),
        K::Loop(t) => {
            let c = t % 2.6;
            if c < 1.5 {
                let s = ease_io(prog(c, 0.0, 1.2));
                (h, w) = (lerp(9.0, 4.0, s), lerp(7.0, 4.0, s));
                p.arm_r = (1, (15 - h) - 10); // the hand on top, pressing
                puff = c > 1.2;
                p.blink = puff && c < 1.3;
            } else if c < 2.0 {
                (h, w) = (4, 4);
                x = 16 + lerp(0.0, 20.0, ease_in(prog(c, 1.5, 2.0)));
                p.arm_r = (2, 1);
            } else {
                dy = lerp(-15.0, 0.0, ease_out(prog(c, 2.0, 2.5)));
            }
        }
        K::Out(t) => x = 16 + lerp(0.0, 20.0, ease_in(prog(t, 0.0, 0.6))),
        K::Swap(..) => {}
    }
    body(cv, &p);
    let top = 15 - h + dy;
    bundle(cv, x, top, w, h);
    if puff { for (px, py) in [(x - 1, 11), (x + w, 11), (x + 1, top - 2), (x + w - 1, top - 2)] { cv.set(px, py, IVORY); } }
    arms(cv, &p);
}

/// logged out: a padlock drops in; the key goes in, jiggles, won't turn, a shake of the head; again
fn locked(cv: &mut Canvas, k: K) {
    let mut p = Pose { ex: 1, ..Default::default() };
    let (mut ly, mut shake, mut key) = (5, 0, None);
    match k {
        K::In(t) => ly = lerp(-10.0, 5.0, ease_out(prog(t, 0.0, 0.5))) + hop(prog(t, 0.5, 0.7), 1.0),
        K::Loop(t) => {
            let c = t % 3.0;
            let into = ease_io(prog(c, 0.0, 0.9)) - ease_io(prog(c, 2.1, 2.8));
            let out = lerp(0.0, 4.0, into);
            key = Some(out);
            p.arm_r = (out, 0);
            if c > 0.9 && c < 1.7 { shake = (c * 10.0) as i32 % 2; p.ey = shake; }
            if c > 1.7 && c < 2.1 { p.ex = if (c * 10.0) as i32 % 2 == 0 { 0 } else { 2 }; }
            p.blink = c > 2.85;
        }
        K::Out(t) => ly = lerp(5.0, 16.0, ease_in(prog(t, 0.0, 0.6))),
        K::Swap(..) => {}
    }
    body(cv, &p);
    let lx = 22 + shake;
    cv.sprite(lx + 1, ly, &[".###.", "#...#", "#...#"], |_| SLATE);
    cv.rect(lx, ly + 3, 7, 5, GOLD);
    cv.rect(lx + 3, ly + 4, 1, 2, INK);
    if let Some(out) = key {
        let b = 17 + out; // the bow in the hand, the tip toward the keyhole
        cv.rect(b, 8, 2, 3, GOLD);
        cv.rect(b + 2, 9, 3, 1, GOLD);
        cv.set(b + 4, 10, GOLD);
    }
    arms(cv, &p);
}

/// interrupted: freezes with both hands up, a stop sign pops up from the floor
fn stopped(cv: &mut Canvas, k: K) {
    let mut p = Pose::default();
    let mut sy = 2;
    match k {
        K::In(t) => {
            p.y = -((t < 0.15) as i32);
            if t < 0.5 { p.arm_l = (0, -4); p.arm_r = (0, -4); }
            sy = lerp(16.0, 2.0, ease_out(prog(t, 0.1, 0.5)));
        }
        K::Loop(t) => { p.blink = (t % 3.0) > 2.85; p.ex = ((t % 6.0) >= 3.0) as i32; }
        K::Out(t) => sy = lerp(2.0, 16.0, ease_in(prog(t, 0.0, 0.5))),
        K::Swap(..) => {}
    }
    body(cv, &p);
    cv.rect(21, sy + 5, 2, 10, SLATE);
    cv.sprite(19, sy, &[".####.", "######", "#wwww#", "######", ".####."], |c| if c == 'w' { WHITE } else { RED });
    arms(cv, &p);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_map_to_scenes() {
        assert_eq!(act_for("Lendo", false), Act::Read);
        assert_eq!(act_for("Editando", false), Act::Code);
        assert_eq!(act_for("Pensando…", false), Act::Think);
        assert_eq!(act_for("Editando", true), Act::Wait);
    }
    #[test]
    fn read_then_code_plays_both_transitions() {
        let t0 = Instant::now();
        let at = |s: f32| t0 + Duration::from_secs_f32(s);
        let mut c = Clawd::new(Act::Read, t0);
        let mut cv = Canvas::new(W, H);
        c.frame(at(0.5), &mut cv);
        assert_eq!(c.phase, Phase::In);
        c.frame(at(2.0), &mut cv);
        assert_eq!(c.phase, Phase::Loop);
        c.set(Act::Code, at(3.0));
        c.frame(at(3.5), &mut cv); // held 0.5 s: the exit starts (fold, pocket, glasses off)
        assert_eq!((c.act, c.phase), (Act::Read, Phase::Out(Act::Code)));
        c.frame(at(5.0), &mut cv); // exit done: the laptop comes in
        assert_eq!((c.act, c.phase), (Act::Code, Phase::In));
    }
    #[test]
    fn a_short_think_between_tools_is_not_acted() {
        let t0 = Instant::now();
        let at = |s: f32| t0 + Duration::from_secs_f32(s);
        let mut c = Clawd::new(Act::Code, t0);
        let mut cv = Canvas::new(W, H);
        c.frame(at(2.0), &mut cv);
        c.set(Act::Think, at(2.0));
        c.frame(at(3.0), &mut cv);
        assert_eq!(c.phase, Phase::Loop, "1 s of thinking: still coding");
        c.set(Act::Run, at(3.1));
        c.frame(at(3.6), &mut cv);
        assert!(matches!(c.phase, Phase::Swap(Act::Code)) && c.act == Act::Run, "laptop to laptop: only the screen changes");
    }
    #[test]
    fn every_scene_draws_the_creature_in_every_phase() {
        for a in ALL {
            for k in [K::In(0.0), K::In(0.6), K::Loop(1.3), K::Out(0.0), K::Out(0.3)] {
                if (a == Act::Bye && matches!(k, K::Out(_))) || (a == Act::Hello && tk(k) == 0.0 && matches!(k, K::In(_))) { continue; } // walked off / still below
                let mut cv = Canvas::new(W, H);
                draw(&mut cv, a, k);
                assert!(cv.px.iter().any(|&c| c == CLAY || c == HOT), "{a:?} {}", tk(k));
            }
        }
    }
    #[test]
    fn statuses_map_to_their_own_scenes() {
        for (l, a) in [("Olá", Act::Hello), ("Pronto", Act::Done), ("Descansando", Act::Sleep), ("Até logo", Act::Bye), ("Sem créditos", Act::Broke), ("Limite atingido", Act::Limit), ("Erro", Act::Error), ("Sobrecarregado", Act::Hot), ("Ops", Act::Oops), ("Compactando", Act::Compact), ("Sem login", Act::Locked), ("Interrompido", Act::Stopped)] {
            assert_eq!(act_for(l, true), a, "{l}");
        }
    }
}

#[cfg(test)]
mod sheets {
    use super::*;
    /// every activity's entrance / loop / exit, 0.1 s apart
    #[test]
    #[ignore]
    fn sheet_scenes() {
        for a in ALL {
            let mut frames = vec![];
            for (kind, dur) in [(0, enter_s(a)), (1, 3.0f32), (2, exit_s(a))] {
                let mut t = 0.0;
                while t <= dur + 0.001 {
                    let mut cv = Canvas::new(W, H);
                    draw(&mut cv, a, match kind { 0 => K::In(t), 1 => K::Loop(t), _ => K::Out(t) });
                    frames.push(cv);
                    t += if kind == 1 { 0.2 } else { 0.1 };
                }
            }
            sheet(&format!("{a:?}").to_lowercase(), &frames, 8, 4);
        }
    }
}
