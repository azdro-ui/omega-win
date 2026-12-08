//! The order the user dragged the dock's items into (2026-12-08). Saved as one item key per line in
//! %USERPROFILE%\.omega\dock-order.txt; deleting the file (or "Restaurar a ordem da barra" in the Start menu) goes back
//! to the default order. Items that aren't in the file (an app opened for the first time, the media controls) take the
//! place right after the item they follow by default.
use crate::dock::Kind;

fn file() -> std::path::PathBuf { std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".omega\dock-order.txt") }

pub fn key(k: &Kind) -> String { format!("{k:?}") }

pub fn load() -> Vec<String> { std::fs::read_to_string(file()).map(|t| t.lines().filter(|l| !l.is_empty()).map(str::to_owned).collect()).unwrap_or_default() }

pub fn save(keys: &[String]) {
    if keys.is_empty() { let _ = std::fs::remove_file(file()); } else { let _ = std::fs::write(file(), keys.join("\n")); }
}

/// `first`'s order, with the keys only `second` has placed right after their predecessor in `second`.
pub fn merge(first: &[String], second: &[String]) -> Vec<String> {
    let mut out = first.to_vec();
    let mut at = 0;
    for k in second {
        match out.iter().position(|o| o == k) {
            Some(p) => at = p + 1,
            None => { out.insert(at, k.clone()); at += 1; }
        }
    }
    out
}

/// The default list in the saved order; then no separator at either end or next to another one.
pub fn apply(def: Vec<Kind>, saved: &[String]) -> Vec<Kind> {
    let mut v = def;
    if !saved.is_empty() {
        let order = merge(saved, &v.iter().map(key).collect::<Vec<_>>());
        v.sort_by_key(|k| { let k = key(k); order.iter().position(|o| *o == k) });
    }
    let mut out: Vec<Kind> = Vec::with_capacity(v.len());
    for k in v {
        if matches!(k, Kind::Sep(_)) && matches!(out.last(), None | Some(Kind::Sep(_))) { continue; }
        out.push(k);
    }
    while matches!(out.last(), Some(Kind::Sep(_))) { out.pop(); }
    out
}

/// Slot centres (same index as `c`) once the item at `from` moves to `to`: the slots are packed again from the first
/// one's left edge with `gap` between them.
pub fn moved_centers(c: &[f32], w: &[f32], gap: f32, from: usize, to: usize) -> Vec<f32> {
    let mut ord: Vec<usize> = (0..c.len()).collect();
    if from < ord.len() && to < ord.len() { let m = ord.remove(from); ord.insert(to, m); }
    let mut out = vec![0.0; c.len()];
    let Some(&first) = c.first() else { return out };
    let mut x = first - w[0] / 2.0;
    for &i in &ord { out[i] = x + w[i] / 2.0; x += w[i] + gap; }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(v: &[&str]) -> Vec<String> { v.iter().map(|x| x.to_string()).collect() }

    #[test]
    fn new_keys_follow_their_default_predecessor() {
        assert_eq!(merge(&s(&["c", "a"]), &s(&["a", "n", "b", "c"])), s(&["c", "a", "n", "b"]));
        assert_eq!(merge(&s(&[]), &s(&["a", "b"])), s(&["a", "b"]));
    }

    #[test]
    fn applies_the_saved_order_and_tidies_separators() {
        let def = vec![Kind::Start, Kind::App("x".into()), Kind::Sep(0), Kind::Clock, Kind::Sep(3), Kind::Desk];
        // the clock dragged before the start button, the desktop corner moved next to the separator
        let saved = vec![key(&Kind::Clock), key(&Kind::Start), key(&Kind::App("x".into())), key(&Kind::Sep(0)), key(&Kind::Sep(3)), key(&Kind::Desk)];
        assert_eq!(apply(def.clone(), &saved), vec![Kind::Clock, Kind::Start, Kind::App("x".into()), Kind::Sep(0), Kind::Desk]);
        assert_eq!(apply(def.clone(), &[]), def);
        assert_eq!(apply(vec![Kind::Sep(1), Kind::Start, Kind::Sep(2)], &[]), vec![Kind::Start]);
    }

    #[test]
    fn moving_repacks_the_slots() {
        let (c, w) = ([10.0, 30.0, 55.0], [20.0, 20.0, 30.0]);
        assert_eq!(moved_centers(&c, &w, 0.0, 1, 1), c.to_vec());
        // the wide one first: it takes 0..30, then the others
        assert_eq!(moved_centers(&c, &w, 0.0, 2, 0), vec![40.0, 60.0, 15.0]);
    }
}
