//! A note's text, apart from its window (notes.rs): lists, styles, links, reminders, sums, and what the keys turn it into.
use crate::answers::{calc, number};
use crate::when;

/// One UTF-16 unit and how it is written (BOLD | ITALIC | UNDER | MARK): cutting and joining text carries the style.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ch(pub u16, pub u8);
pub const BOLD: u8 = 1;
pub const ITALIC: u8 = 2;
pub const UNDER: u8 = 4;
/// the highlighter
pub const MARK: u8 = 8;

pub const BOX: u16 = 0x2610; // ☐
pub const TICK: u16 = 0x2611; // ☑
pub const DOT: u16 = 0x2022; // •
/// a reminder waiting ("⏰ 23/12 14:32"), and one that has rung
pub const BELL: u16 = 0x23F0;
pub const RUNG: u16 = 0x2713; // ✓
const NL: Ch = Ch(10, 0);
const SP: Ch = Ch(32, 0);
/// one step of indentation, in spaces
const STEP: usize = 4;

pub fn units(s: &str) -> Vec<Ch> { s.encode_utf16().map(|u| Ch(u, 0)).collect() }
pub fn raw(t: &[Ch]) -> Vec<u16> { t.iter().map(|c| c.0).collect() }
pub fn string(t: &[Ch]) -> String { String::from_utf16_lossy(&raw(t)) }
pub fn is_space(c: Ch) -> bool { matches!(c.0, 9 | 10 | 32) }

/// the line around `i`: its start and its end (before the '\n')
pub fn line_of(t: &[Ch], i: usize) -> (usize, usize) {
    let st = t[..i.min(t.len())].iter().rposition(|c| c.0 == 10).map_or(0, |p| p + 1);
    let en = t[st..].iter().position(|c| c.0 == 10).map_or(t.len(), |p| st + p);
    (st, en)
}
/// the starts of the lines from `a` to `b`
pub fn starts(t: &[Ch], a: usize, b: usize) -> Vec<usize> {
    let mut v = vec![line_of(t, a.min(b)).0];
    loop {
        let en = line_of(t, v[v.len() - 1]).1;
        if en >= a.max(b) || en >= t.len() { return v; }
        v.push(en + 1);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Box, Tick, Dot, Num(u32) }
/// A list line: `at` where its mark is (after the indent), `text` where what it says starts.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Item { pub at: usize, pub text: usize, pub kind: Kind }

pub fn item(t: &[Ch], st: usize) -> Option<Item> {
    let at = st + t[st..].iter().take_while(|c| c.0 == 32).count();
    let space = |i: usize| t.get(i).is_some_and(|c| c.0 == 32);
    let kind = match t.get(at)?.0 { BOX => Kind::Box, TICK => Kind::Tick, DOT => Kind::Dot, _ => {
        let n = t[at..].iter().take(4).take_while(|c| (48..58).contains(&c.0)).count();
        if n == 0 || n > 3 || t.get(at + n).map(|c| c.0) != Some(46) || !space(at + n + 1) { return None; }
        return Some(Item { at, text: at + n + 2, kind: Kind::Num(string(&t[at..at + n]).parse().ok()?) });
    } };
    space(at + 1).then_some(Item { at, text: at + 2, kind })
}
fn mark(k: Kind) -> Vec<Ch> {
    match k { Kind::Box => vec![Ch(BOX, 0), SP], Kind::Tick => vec![Ch(TICK, 0), SP], Kind::Dot => vec![Ch(DOT, 0), SP], Kind::Num(n) => units(&format!("{n}. ")) }
}

/// Enter at `at`: carries a list on, or ends it on an empty item. The text and where the caret goes.
pub fn enter(t: &[Ch], at: usize) -> (Vec<Ch>, usize) {
    let (st, en) = line_of(t, at);
    let mut v = t.to_vec();
    match item(t, st) {
        Some(it) if en == it.text && at == en => { v.drain(st..en); (v, st) } // an empty item: the list ends, the line stays
        Some(it) if at >= it.text => {
            let next = match it.kind { Kind::Tick => Kind::Box, Kind::Num(n) => Kind::Num(n + 1), k => k };
            let add: Vec<Ch> = [NL].into_iter().chain(vec![SP; it.at - st]).chain(mark(next)).collect();
            let to = at + add.len();
            v.splice(at..at, add);
            if let Kind::Num(n) = next { renumber(&mut v, to, it.at - st, n); }
            (v, to)
        }
        _ => { v.insert(at, NL); (v, at + 1) }
    }
}
/// the numbered lines right after the one at `i` (numbered `n`, the same indent) count on from it
fn renumber(v: &mut Vec<Ch>, i: usize, indent: usize, mut n: u32) {
    let mut st = line_of(v, i).1 + 1;
    while st < v.len() {
        let Some(it) = item(v, st).filter(|it| matches!(it.kind, Kind::Num(_)) && it.at - st == indent) else { return };
        n += 1;
        v.splice(it.at..it.text, mark(Kind::Num(n)));
        st = line_of(v, st).1 + 1;
    }
}

/// A space just typed before `at`: "[] " and "[ ] " start a to-do, "- " and "* " a bullet.
pub fn autoform(t: &[Ch], at: usize) -> Option<(Vec<Ch>, usize)> {
    let st = line_of(t, at).0;
    let from = st + t[st..at].iter().take_while(|c| c.0 == 32).count();
    let kind = match string(&t[from..at]).as_str() { "[] " | "[ ] " => Kind::Box, "[x] " | "[X] " => Kind::Tick, "- " | "* " => Kind::Dot, _ => return None };
    let mut v = t.to_vec();
    v.splice(from..at, mark(kind));
    Some((v, from + 2))
}

/// The list buttons: the lines from `a` to `b` become items of `kind`, or plain lines again if they all were.
pub fn toggle_list(t: &[Ch], a: usize, b: usize, kind: Kind) -> Vec<Ch> {
    let mut lines = starts(t, a, b);
    if lines.len() > 1 { lines.retain(|&s| line_of(t, s).1 > s); } // the empty lines between stay empty
    let same = |k: Kind| k == kind || (kind == Kind::Box && k == Kind::Tick);
    let all = lines.iter().all(|&s| item(t, s).is_some_and(|it| same(it.kind)));
    let mut v = t.to_vec();
    for &s in lines.iter().rev() {
        match item(t, s) {
            Some(it) if all => { v.drain(it.at..it.text); }
            Some(it) if same(it.kind) => {}
            Some(it) => { v.splice(it.at..it.text, mark(kind)); }
            None => { v.splice(s..s, mark(kind)); }
        }
    }
    v
}

/// Tab / Shift+Tab over the lines from `a` to `b`.
pub fn indent(t: &[Ch], a: usize, b: usize, out: bool) -> Vec<Ch> {
    let mut v = t.to_vec();
    for &s in starts(t, a, b).iter().rev() {
        if out { let n = t[s..].iter().take(STEP).take_while(|c| c.0 == 32).count(); v.drain(s..s + n); }
        else { v.splice(s..s, vec![SP; STEP]); }
    }
    v
}

/// Alt+Up / Alt+Down: the line at `at` trades places with the one above or below.
pub fn move_line(t: &[Ch], at: usize, down: bool) -> Option<(Vec<Ch>, usize)> {
    let (st, en) = line_of(t, at);
    let other = if down { if en >= t.len() { return None } en + 1 } else { st.checked_sub(1)? };
    let (os, oe) = line_of(t, other);
    let (first, second) = if down { ((st, en), (os, oe)) } else { ((os, oe), (st, en)) };
    let mut v = t[..first.0].to_vec();
    v.extend_from_slice(&t[second.0..second.1]);
    v.push(NL);
    v.extend_from_slice(&t[first.0..first.1]);
    v.extend_from_slice(&t[second.1..]);
    let to = if down { st + (oe - os) + 1 } else { os };
    Some((v, to + at - st))
}

/// Without the lines already ticked.
pub fn sweep(t: &[Ch]) -> Vec<Ch> {
    let kept: Vec<&[Ch]> = t.split(|c| c.0 == 10).filter(|l| !item(l, 0).is_some_and(|it| it.kind == Kind::Tick)).collect();
    kept.join(&NL)
}
/// to-dos: done, and in all
pub fn count(t: &[Ch]) -> (usize, usize) {
    t.split(|c| c.0 == 10).filter_map(|l| item(l, 0)).fold((0, 0), |(d, n), it| match it.kind { Kind::Tick => (d + 1, n + 1), Kind::Box => (d, n + 1), _ => (d, n) })
}
/// what a line says, without its list mark and its reminders
pub fn says(l: &[Ch]) -> String {
    let mut v = l.to_vec();
    for b in bells(l, 0).iter().rev() { v.drain(b.at..b.end); }
    string(&v[item(&v, 0).map_or(0, |it| it.text)..]).split_whitespace().collect::<Vec<_>>().join(" ")
}
/// the first line that says something
pub fn title(t: &[Ch]) -> String { t.split(|c| c.0 == 10).map(says).find(|l| !l.is_empty()).unwrap_or_else(|| "Nota vazia".into()) }

// ---------- reminders: they live in the text, so they are moved, copied and deleted with it ----------

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bell { pub at: usize, pub end: usize, pub when: i64, pub rung: bool }
pub fn bells(t: &[Ch], now: i64) -> Vec<Bell> {
    let word = |i: usize| i + t[i.min(t.len())..].iter().take(12).take_while(|&&c| !is_space(c)).count();
    t.iter().enumerate().filter(|(_, c)| matches!(c.0, BELL | RUNG)).filter_map(|(at, c)| {
        let (d, h) = (at + 2, word(at + 2) + 1);
        let end = word(h);
        if end > t.len() || end <= h || t.get(at + 1).is_none_or(|c| c.0 != 32) { return None; }
        Some(Bell { at, end, when: when::read(&string(&t[d..h - 1]), &string(&t[h..end]), now)?, rung: c.0 == RUNG })
    }).collect()
}
fn bell(at: i64, now: i64) -> Vec<Ch> { units(&format!("\u{23F0} {}", when::stamp(at, now))) }

/// "@amanhã 9h" just before the caret (`at`) becomes a reminder; `done`: no hour is coming any more (Enter).
pub fn remind(t: &[Ch], at: usize, now: i64, done: bool) -> Option<(Vec<Ch>, usize)> {
    let st = line_of(t, at).0;
    let a = st + t[st..at].iter().rposition(|c| c.0 == 64)?;
    if a > st && !is_space(t[a - 1]) { return None; } // an e-mail's
    let said = string(&t[a + 1..at]);
    if said.starts_with(' ') { return None; }
    let (when, used) = when::parse(&said.split_whitespace().take(4).collect::<Vec<_>>(), now, done)?;
    let mut end = a + 1;
    for k in 0..used { if k > 0 { while is_space(t[end]) { end += 1; } } while end < at && !is_space(t[end]) { end += 1; } }
    let new = bell(when, now);
    let to = a + new.len() + (at - end);
    let mut v = t.to_vec();
    v.splice(a..end, new);
    Some((v, to))
}
/// The bell's button: a reminder at the end of the caret's line, in place of the one waiting there.
pub fn set_bell(t: &[Ch], at: usize, when: i64, now: i64) -> (Vec<Ch>, usize) {
    let (st, en) = line_of(t, at);
    let mut v = t.to_vec();
    let old = bells(&t[st..en], now).into_iter().find(|b| !b.rung).map(|b| (st + b.at, st + b.end));
    let (a, b) = old.unwrap_or((en, en));
    let mut new = bell(when, now);
    if a > st && !is_space(t[a - 1]) { new.insert(0, SP); }
    let to = a + new.len();
    v.splice(a..b, new);
    (v, to)
}
/// The reminders due by `now` are marked as rung; (what each line says, when it was for). A ticked line's goes quietly.
pub fn ring(t: &mut [Ch], now: i64) -> Vec<(String, i64)> {
    let mut out = vec![];
    for b in bells(t, now).into_iter().filter(|b| !b.rung && b.when <= now) {
        let (st, en) = line_of(t, b.at);
        t[b.at].0 = RUNG;
        if item(t, st).is_none_or(|it| it.kind != Kind::Tick) { out.push((says(&t[st..en]), b.when)); }
    }
    out
}

// ---------- sums ----------

/// An "=" just typed before `at`: the answer goes after it. "3 * 12,50 =", or "total =" for the numbers that end the
/// lines above, up to an empty one.
pub fn sum(t: &[Ch], at: usize) -> Option<(Vec<Ch>, usize)> {
    let st = line_of(t, at).0;
    let from = item(t, st).map_or(st, |it| it.text);
    if from + 1 >= at { return None; }
    let said = string(&t[from..at - 1]);
    let said = said.trim_end();
    let last = said.rsplit(' ').next()?.to_lowercase();
    let answer = if matches!(last.as_str(), "total" | "soma") { total(&t[..st])? } else {
        // the longest end of the line that is a sum; two numbers side by side aren't one number
        let starts = std::iter::once(0).chain(said.match_indices(' ').map(|(i, _)| i + 1));
        let apart = |s: &str| { let b: Vec<char> = s.chars().collect(); b.windows(3).any(|w| w[1] == ' ' && w[0].is_ascii_digit() && w[2].is_ascii_digit()) };
        number(starts.map(|i| &said[i..]).filter(|s| !apart(s)).find_map(calc)?, true)
    };
    let mut new = units(&format!(" {answer}"));
    if t.get(at).is_some_and(|&c| !is_space(c)) { new.push(SP); }
    let to = at + new.len();
    let mut v = t.to_vec();
    v.splice(at..at, new);
    Some((v, to))
}
fn total(above: &[Ch]) -> Option<String> {
    let lines: Vec<String> = above.split(|c| c.0 == 10).map(says).collect();
    let end = lines.len().checked_sub(1)?; // what follows the last line end is the total's own line
    let (mut all, mut n, mut cents) = (0.0, 0, false);
    for l in lines[..end].iter().rev().take_while(|l| !l.is_empty()) {
        let word = l.rsplit(' ').next().unwrap_or("").trim_start_matches("R$");
        let Some(v) = word.starts_with(|c: char| c == '-' || c.is_ascii_digit()).then(|| calc(&format!("{word}+0"))).flatten() else { continue };
        (all, n, cents) = (all + v, n + 1, cents || word.contains(','));
    }
    if n == 0 { return None; }
    let s = number((all * 100.0).round() / 100.0, true);
    Some(match s.split_once(',') { Some((_, d)) if cents && d.len() == 1 => s + "0", None if cents => s + ",00", _ => s })
}

/// web addresses, e-mails and paths: (start, end)
/// shortcut: a path ends at its first space, take quoted ones whole if anyone writes them
pub fn links(t: &[Ch]) -> Vec<(usize, usize)> {
    let mut v = vec![];
    let mut i = 0;
    while i < t.len() {
        if is_space(t[i]) { i += 1; continue; }
        let end = t[i..].iter().position(|&c| is_space(c)).map_or(t.len(), |p| i + p);
        let word = raw(&t[i..end]);
        let trim = |c: &u16, set: &str| set.encode_utf16().any(|x| x == *c);
        let a = i + word.iter().take_while(|c| trim(c, "(<\"'")).count();
        let b = end - word.iter().rev().take_while(|c| trim(c, ".,;:!?)>\"'")).count();
        if a < b {
            let w = string(&t[a..b]).to_lowercase();
            let web = ["http://", "https://", "www."].iter().any(|p| w.len() > p.len() + 2 && w.starts_with(p));
            if web || is_path(&w) || is_mail(&w) { v.push((a, b)); }
        }
        i = end;
    }
    v
}
fn is_path(w: &str) -> bool { let b = w.as_bytes(); b.len() > 3 && b[0].is_ascii_alphabetic() && &b[1..3] == b":\\" && !w.contains(['"', '<', '>', '|', '*', '?']) }
fn is_mail(w: &str) -> bool {
    let safe = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || "._-+".contains(c));
    w.split_once('@').is_some_and(|(who, at)| safe(who) && safe(at) && at.split('.').count() > 1 && at.split('.').all(|p| !p.is_empty()))
}
/// What a click on one asks the agent for: a path is shown in its folder, never run.
pub fn open(w: &str) -> String {
    let l = w.to_lowercase();
    if is_path(&l) { format!("showfile {w}") } else if is_mail(&l) { format!("shellopen mailto:{w}") } else if l.starts_with("www.") { format!("shellopen https://{w}") } else { format!("shellopen {w}") }
}

/// The styled stretches: (start, length, style); what is plain is left out.
pub fn runs(t: &[Ch]) -> Vec<(usize, usize, u8)> {
    let mut v: Vec<(usize, usize, u8)> = vec![];
    for (i, c) in t.iter().enumerate().filter(|(_, c)| c.1 != 0) {
        match v.last_mut() { Some(r) if r.0 + r.1 == i && r.2 == c.1 => r.1 += 1, _ => v.push((i, 1, c.1)) }
    }
    v
}
/// Ctrl+B and the like over `a..b`: on for all of it, or off when all of it had it (line ends and marks don't count).
pub fn toggle_style(t: &mut [Ch], a: usize, b: usize, bit: u8) {
    let counts = |c: &Ch| !matches!(c.0, 10 | BOX | TICK | DOT);
    let all = t[a..b].iter().filter(|c| counts(c)).all(|c| c.1 & bit != 0);
    for c in t[a..b].iter_mut().filter(|c| counts(c)) { if all { c.1 &= !bit } else { c.1 |= bit } }
}

/// A moved note (`x`, `y`, w x h) drawn to the edges within `d`: the work area's (inset by `gap`) and the other notes'
/// (beside them with the gap, or level with them).
pub fn snap((x, y, w, h): (i32, i32, i32, i32), area: (i32, i32, i32, i32), others: &[(i32, i32, i32, i32)], gap: i32, d: i32) -> (i32, i32) {
    let mut xs = vec![area.0 + gap, area.2 - gap - w];
    let mut ys = vec![area.1 + gap, area.3 - gap - h];
    for &(l, t, r, b) in others {
        if y < b + d && y + h > t - d { xs.extend([l, r - w, r + gap, l - gap - w]); }
        if x < r + d && x + w > l - d { ys.extend([t, b - h, b + gap, t - gap - h]); }
        else if x < r + gap + d && x + w > l - gap - d { ys.extend([t, b - h]); }
    }
    let near = |v: i32, at: Vec<i32>| at.into_iter().filter(|a| (a - v).abs() <= d).min_by_key(|a| (a - v).abs()).unwrap_or(v);
    (near(x, xs), near(y, ys))
}
/// "Arrumar": down the right side of `area`, then the next column to its left. What doesn't fit starts over at the right.
pub fn tidy(sizes: &[(i32, i32)], area: (i32, i32, i32, i32), gap: i32) -> Vec<(i32, i32)> {
    let (mut right, mut y, mut wide) = (area.2 - gap, area.1 + gap, 0);
    sizes.iter().map(|&(w, h)| {
        if y + h > area.3 - gap && y > area.1 + gap { right -= wide + gap; y = area.1 + gap; wide = 0; }
        if right - w < area.0 { right = area.2 - gap; }
        let at = (right - w, y);
        y += h + gap;
        wide = wide.max(w);
        at
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn u(s: &str) -> Vec<Ch> { units(s) }
    fn end(f: fn(&[Ch], usize) -> (Vec<Ch>, usize), s: &str) -> (String, usize) { let t = u(s); let (v, p) = f(&t, t.len()); (string(&v), p) }

    #[test]
    fn lists_carry_on_and_end() {
        assert_eq!(end(enter, "☐ leite"), ("☐ leite\n☐ ".into(), 10));
        assert_eq!(end(enter, "☐ leite\n☐ "), ("☐ leite\n".into(), 8), "Enter on an empty item: the list ends");
        assert_eq!(end(enter, "    ☑ pão"), ("    ☑ pão\n    ☐ ".into(), 16), "the indent goes along, the tick doesn't");
        assert_eq!(end(enter, "oi"), ("oi\n".into(), 3));
        let (v, p) = enter(&u("1. a\n2. b\n3. c\nfim"), 4);
        assert_eq!((string(&v).as_str(), p), ("1. a\n2. \n3. b\n4. c\nfim", 8), "a number in the middle: the rest count on");
        assert_eq!(string(&enter(&u("☐ x"), 0).0), "\n☐ x", "before the mark: only a new line");
        assert_eq!(item(&u("10.5 km"), 0), None);
        assert_eq!(item(&u("2026. x"), 0), None);
    }
    #[test]
    fn typing_turns_into_lists() {
        let f = |s: &str| { let t = u(s); autoform(&t, t.len()).map(|(v, p)| (string(&v), p)) };
        assert_eq!(f("[] "), Some(("☐ ".into(), 2)));
        assert_eq!(f("oi\n[ ] "), Some(("oi\n☐ ".into(), 5)));
        assert_eq!(f("  - "), Some(("  • ".into(), 4)));
        assert_eq!(f("a - "), None);
    }
    #[test]
    fn list_buttons_turn_lines_into_items_and_back() {
        let t = u("pão\n\n• leite\n☑ café");
        let v = toggle_list(&t, 0, t.len(), Kind::Box);
        assert_eq!(string(&v), "☐ pão\n\n☐ leite\n☑ café");
        assert_eq!(string(&toggle_list(&v, 0, v.len(), Kind::Box)), "pão\n\nleite\ncafé");
        assert_eq!(string(&toggle_list(&[], 0, 0, Kind::Dot)), "• ");
        assert_eq!(string(&indent(&indent(&v, 0, 1, false), 0, 1, true)), string(&v));
        assert_eq!((count(&v), string(&sweep(&v))), ((1, 3), "☐ pão\n\n☐ leite".into()));
    }
    #[test]
    fn lines_trade_places() {
        let t = u("a\nbb\nccc");
        let m = |at, down| move_line(&t, at, down).map(|(v, p)| (string(&v), p));
        assert_eq!(m(3, false), Some(("bb\na\nccc".into(), 1)));
        assert_eq!(m(3, true), Some(("a\nccc\nbb".into(), 7)));
        assert_eq!((m(0, false), m(6, true)), (None, None));
    }
    #[test]
    fn styles_go_with_their_text() {
        let mut t = u("☐ pão e leite");
        toggle_style(&mut t, 0, 5, BOLD);
        assert_eq!(runs(&t), [(1, 4, BOLD)], "the box isn't bold");
        let plain = toggle_list(&t, 3, 3, Kind::Box);
        assert_eq!(runs(&plain), [(0, 3, BOLD)]);
        toggle_style(&mut t, 0, 5, BOLD);
        assert_eq!(runs(&t), []);
    }
    #[test]
    fn links_and_titles() {
        let t = u("veja (https://a.com/x?y=1), www.b.com. http:// fim");
        let l: Vec<String> = links(&t).iter().map(|&(a, b)| string(&t[a..b])).collect();
        assert_eq!(l, ["https://a.com/x?y=1", "www.b.com"]);
        assert_eq!((title(&u("\n  ☐ pão\nx")).as_str(), title(&[]).as_str()), ("pão", "Nota vazia"));
        let t = u("a@b.com, C:\\x\\y.txt @15:30 a@b x@.com c:\\ joao.s+1@mail.com.br");
        let l: Vec<String> = links(&t).iter().map(|&(a, b)| string(&t[a..b])).collect();
        assert_eq!(l, ["a@b.com", "C:\\x\\y.txt", "joao.s+1@mail.com.br"]);
        assert_eq!([open("a@b.com"), open("WWW.b.com"), open("C:\\x\\y.exe")], ["shellopen mailto:a@b.com", "shellopen https://WWW.b.com", "showfile C:\\x\\y.exe"]);
    }
    // Wednesday, 23/12/2026, 14:32
    fn now() -> i64 { when::at(when::days(2026, 12, 23), 14, 32) }
    #[test]
    fn reminders_are_written_and_ring() {
        let f = |s: &str, done| { let t = u(s); remind(&t, t.len(), now(), done).map(|(v, p)| (string(&v), p)) };
        assert_eq!(f("ligar @15:30 ", false), Some(("ligar ⏰ 23/12 15:30 ".into(), 20)));
        assert_eq!(f("x\n☐ pagar @amanhã às 9h ", false), Some(("x\n☐ pagar ⏰ 24/12 09:00 ".into(), 24)));
        assert_eq!(f("@sexta comprar ", false), Some(("⏰ 25/12 09:00 comprar ".into(), 22)));
        assert_eq!((f("@amanhã ", false), f("a@15:30 ", false), f("@joao ", true), f("@ 15:30 ", true), f("@", true)), (None, None, None, None, None));
        assert_eq!(f("@amanhã", true), Some(("⏰ 24/12 09:00".into(), 13)));

        let mut t = u("☐ ligar ⏰ 23/12 14:30\n☑ feito ⏰ 23/12 14:00\nreunião ⏰ 24/12 09:00 na sala\n⏰ amanhã\n⏰");
        let b = bells(&t, now());
        assert_eq!((b.len(), string(&t[b[2].at..b[2].end])), (3, "⏰ 24/12 09:00".into()));
        assert_eq!(ring(&mut t, now()), [("ligar".to_owned(), now() - 2)], "the ticked one goes quietly");
        assert_eq!(ring(&mut t, now()), []);
        assert_eq!((title(&t), bells(&t, now()).iter().filter(|b| b.rung).count()), ("ligar".into(), 2));

        let s = |s: &str, at| { let (v, p) = set_bell(&u(s), at, now() + 60, now()); (string(&v), p) };
        assert_eq!(s("pão\nfim", 1), ("pão ⏰ 23/12 15:32\nfim".into(), 17));
        assert_eq!(s("pão ⏰ 24/12 09:00 já", 0), ("pão ⏰ 23/12 15:32 já".into(), 17), "in place of the one there");
        assert_eq!(s("", 0), ("⏰ 23/12 15:32".into(), 13));
    }
    #[test]
    fn sums_answer_at_the_equals_sign() {
        let f = |s: &str| { let t = u(s); sum(&t, t.len()).map(|(v, p)| { assert_eq!(p, v.len()); string(&v)[s.len()..].to_owned() }) };
        assert_eq!(f("3*12,5="), Some(" 37,5".into()));
        assert_eq!(f("• aluguel 1.200 + 300 ="), Some(" 1.500".into()));
        assert_eq!(f("em 2026 3+4="), Some(" 7".into()), "two numbers side by side aren't one");
        for s in ["=", "a=", "x = ", "12=", "https://a.com/?q=", "a >="] { assert_eq!(f(s), None, "{s}"); }
        assert_eq!(f("Compras\nx 99\n\nMercado\n☐ pão 5,50\n☑ leite R$ 10\nsem número\nTotal ="), Some(" 15,50".into()));
        assert_eq!(f("a 1.000\nb -200 ⏰ 23/12 15:30\ntotal="), Some(" 800".into()));
        assert_eq!(f("total="), None);
    }
    #[test]
    fn notes_snap_and_tidy() {
        let area = (0, 0, 1000, 800);
        assert_eq!(snap((15, 400, 200, 100), area, &[], 12, 10), (12, 400));
        assert_eq!(snap((318, 105, 200, 100), area, &[(100, 100, 300, 250)], 12, 10), (312, 100), "beside another, level with it");
        assert_eq!(snap((500, 400, 200, 100), area, &[(100, 100, 300, 250)], 12, 10), (500, 400));
        assert_eq!(tidy(&[(200, 400), (300, 500), (200, 100)], area, 10), [(790, 10), (480, 10), (580, 520)]);
    }
}
