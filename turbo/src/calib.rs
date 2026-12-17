//! Learns how the game's camera follows the mouse from the frames alone. For each pair of real frames it measures how far
//! the picture moved (motion.rs), then finds the delay L and the scale k (pixels per mouse count) that best explain
//! those moves from the mouse history. A game where the mouse moves a cursor instead of the camera never fits (r stays
//! low), so the reprojection stays off there by itself.

/// Two real frames in a row: when each arrived (100 ns) and how far the picture moved between them.
#[derive(Clone, Copy, Debug)]
pub struct Pair { pub a0: i64, pub a1: i64, pub dx: f32, pub dy: f32 }

#[derive(Clone, Copy, Debug)]
pub struct Fit {
    /// a frame arriving at t shows the camera the mouse had at t - lag (100 ns)
    pub lag: i64,
    /// picture movement per mouse count; usually negative (mouse right, picture left)
    pub kx: f64, pub ky: f64,
    /// how well the mouse explains the movement (|r|, 0..1), on the axes that moved
    pub r: f64,
}

/// The fit a game's camera needs before the Turbo reprojects (trimmed |r|, see fit)
pub const R_MIN: f64 = 0.9;

/// One axis through zero: (k, |r| uncentred, mouse energy) over the pairs in `idx`
fn lsq(d: &[f64], c: &[f64], idx: &[usize]) -> Option<(f64, f64, f64)> {
    let (mut sdd, mut sdc, mut scc) = (0f64, 0f64, 0f64);
    for &i in idx { sdd += d[i] * d[i]; sdc += d[i] * c[i]; scc += c[i] * c[i]; }
    (scc > 1.0 && sdd > 1.0).then(|| (sdc / scc, (sdc / (sdd * scc).sqrt()).abs(), scc))
}
/// the pairs that fit: off by less than 3× the typical (median) error, at least 1 px; the rest moved for another reason
/// (walking, other players, effects). Never fewer than a third of the pairs.
fn trim(d: &[f64], c: &[f64], k: f64) -> Vec<usize> {
    let mut by: Vec<(f64, usize)> = (0..d.len()).map(|i| ((d[i] - k * c[i]).abs(), i)).collect();
    by.sort_by(|a, b| a.0.total_cmp(&b.0));
    let cut = (3.0 * by[by.len() / 2].0).max(1.0);
    let n = by.iter().filter(|x| x.0 <= cut).count().max(by.len() / 3).max(1);
    by[..n].iter().map(|x| x.1).collect()
}

/// Finds the delay and scale that best explain the measured movements. `cum(t)` is the mouse position (counts) at t.
/// Coarse: every 2.5 ms up to 150 ms, each lag fitted, trimmed and fitted again. Fine: every 0.25 ms around the best,
/// on the pairs the best coarse lag kept (re-trimming at every lag would flatten the choice).
pub fn fit(pairs: &[Pair], cum: impl Fn(i64) -> (f64, f64)) -> Option<Fit> {
    // only pairs where something moved: the picture, or the mouse at any lag searched. Idle pairs say nothing, and with
    // flicks between long rests they are most of them: their zero error made the trim's typical error zero, which threw
    // out every pair where the camera did turn.
    let mouse_moved = |p: &Pair| (0..=6).any(|i| { let l = i * 250_000; let (a, b) = (cum(p.a0 - l), cum(p.a1 - l)); (b.0 - a.0).abs() + (b.1 - a.1).abs() > 0.5 });
    let pairs: Vec<Pair> = pairs.iter().filter(|p| p.dx.abs() + p.dy.abs() > 0.5 || mouse_moved(p)).copied().collect();
    let pairs = &pairs[..];
    if pairs.len() < 30 { return None; }
    let (dx, dy): (Vec<f64>, Vec<f64>) = pairs.iter().map(|p| (p.dx as f64, p.dy as f64)).unzip();
    let all: Vec<usize> = (0..pairs.len()).collect();
    let deltas = |lag: i64| -> (Vec<f64>, Vec<f64>) { pairs.iter().map(|p| { let (a, b) = (cum(p.a0 - lag), cum(p.a1 - lag)); (b.0 - a.0, b.1 - a.1) }).unzip() };
    let combine = |lag: i64, x: Option<(f64, f64, f64)>, y: Option<(f64, f64, f64)>| -> Option<Fit> {
        let (r, kx, ky) = match (x, y) {
            (Some(x), Some(y)) => ((x.1 * x.2 + y.1 * y.2) / (x.2 + y.2), x.0, y.0),
            (Some(x), None) => (x.1, x.0, 0.0),
            (None, Some(y)) => (y.1, 0.0, y.0),
            (None, None) => return None,
        };
        Some(Fit { lag, kx, ky, r })
    };
    let robust = |lag: i64| -> Option<(Fit, Vec<usize>)> {
        let (cx, cy) = deltas(lag);
        let (x0, y0) = (lsq(&dx, &cx, &all), lsq(&dy, &cy, &all));
        // the axis that moved most picks which pairs to keep
        let keep = match (x0, y0) { (Some(x), Some(y)) if y.2 > x.2 => trim(&dy, &cy, y.0), (Some(x), _) => trim(&dx, &cx, x.0), (None, Some(y)) => trim(&dy, &cy, y.0), _ => return None };
        Some((combine(lag, lsq(&dx, &cx, &keep), lsq(&dy, &cy, &keep))?, keep))
    };
    let (mut best, mut keep) = (0..=1_500_000).step_by(25_000).filter_map(robust).max_by(|a, b| a.0.r.total_cmp(&b.0.r))?;
    // a few rounds: the finer lag on the kept pairs, then which pairs to keep at that lag (else the choice of pairs
    // anchors the lag where the coarse search left it)
    for _ in 0..3 {
        let lag = best.lag;
        best = (-10..=10).map(|i| lag + i * 2_500).filter(|l| *l >= 0)
            .filter_map(|lag| { let (cx, cy) = deltas(lag); combine(lag, lsq(&dx, &cx, &keep), lsq(&dy, &cy, &keep)) })
            .max_by(|a, b| a.r.total_cmp(&b.r))?;
        let Some((_, k)) = robust(best.lag) else { break };
        if k == keep { break; }
        keep = k;
    }
    let (cx, cy) = deltas(best.lag);
    combine(best.lag, lsq(&dx, &cx, &keep), lsq(&dy, &cy, &keep))
}

/// Does the picture still follow the mouse the way `f` says, right now? Over the last moments' pairs: the share of the
/// movement the fit explains (1 = all of it), after leaving out the worst quarter (something else moved). 0 when the
/// mouse moved and the picture didn't: a menu, the map, a cursor. None when the mouse hardly moved (nothing to judge).
pub fn check(pairs: &[Pair], cum: impl Fn(i64) -> (f64, f64), f: &Fit) -> Option<f64> {
    let mut v: Vec<(f64, f64, f64)> = pairs.iter().map(|p| {
        let (a, b) = (cum(p.a0 - f.lag), cum(p.a1 - f.lag));
        let (px, py) = (f.kx * (b.0 - a.0), f.ky * (b.1 - a.1));   // where the fit says the picture moved
        ((p.dx as f64 - px).powi(2) + (p.dy as f64 - py).powi(2), (p.dx as f64).powi(2) + (p.dy as f64).powi(2), px * px + py * py)
    }).collect();
    if v.iter().map(|x| x.2).sum::<f64>() < 400.0 { return None; }   // under ~20 px of predicted movement in all
    // only pairs where something moved: between flicks most are idle, and leaving out "the worst quarter" of all pairs
    // then left out the flicks themselves, so one bad flick frame decided the whole check
    v.retain(|x| x.1 > 0.25 || x.2 > 0.25);
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v.truncate((v.len() * 3 / 4).max(1));
    let (res, seen, said): (f64, f64, f64) = v.iter().fold((0.0, 0.0, 0.0), |a, x| (a.0 + x.0, a.1 + x.1, a.2 + x.2));
    Some((1.0 - res / seen.max(said).max(1e-9)).max(0.0))
}
/// the share check() must reach for the Turbo to keep reprojecting
pub const CHECK_MIN: f64 = 0.7;

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u64) -> f32 { *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((*seed >> 33) as f32) / (1u64 << 31) as f32 }

    #[test]
    fn notices_when_the_picture_stops_following_the_mouse() {
        let yaw = |t: i64| { let s = t as f64 / 1e7; 3000.0 * (std::f64::consts::TAU * s / 2.3).sin() };
        let (k, lag) = (-0.25f64, 41_000i64);
        let f = Fit { lag, kx: k, ky: 0.0, r: 1.0 };
        let arr: Vec<i64> = (0..40).map(|i| 50_000_000 + i * 333_333 + lag).collect();
        let game: Vec<Pair> = arr.windows(2).map(|w| Pair { a0: w[0], a1: w[1], dx: (k * (yaw(w[1] - lag) - yaw(w[0] - lag))) as f32, dy: 0.0 }).collect();
        assert!(check(&game, |t| (yaw(t), 0.0), &f).unwrap() > 0.95, "in the game");
        let menu: Vec<Pair> = game.iter().map(|p| Pair { dx: 0.0, ..*p }).collect();
        assert!(check(&menu, |t| (yaw(t), 0.0), &f).unwrap() < CHECK_MIN, "a menu: the mouse moves a cursor, the picture stays");
        let other = Fit { kx: k * 0.4, ..f };
        assert!(check(&game, |t| (yaw(t), 0.0), &other).unwrap() < CHECK_MIN, "a remembered sensitivity far from the current one (0.4x)");
        assert!(check(&game, |_| (0.0, 0.0), &f).is_none(), "mouse still: nothing to judge");
    }

    #[test]
    fn learns_delay_and_scale_and_refuses_a_cursor() {
        let yaw = |t: i64| { let s = t as f64 / 1e7; 3000.0 * (std::f64::consts::TAU * s / 2.3).sin() + 1200.0 * (std::f64::consts::TAU * s / 0.9 + 1.0).sin() };
        let (k, lag) = (-0.25f64, 41_000i64); // 4.1 ms
        let mut s = 3u64;
        let arr: Vec<i64> = (0..120).map(|i| 50_000_000 + i * 333_333 + lag).collect();
        let pairs: Vec<Pair> = arr.windows(2).map(|w| Pair { a0: w[0], a1: w[1],
            dx: (k * (yaw(w[1] - lag) - yaw(w[0] - lag))) as f32 + (lcg(&mut s) - 0.5) * 0.6, dy: 0.0 }).collect();
        let f = fit(&pairs, |t| (yaw(t), 0.0)).unwrap();
        assert!((f.lag - lag).abs() <= 5_000, "lag {}", f.lag);
        assert!((f.kx - k).abs() < 0.005, "k {}", f.kx);
        assert!(f.r > 0.99);
        // a real game: in a third of the pairs the picture also moved for another reason (walking, other players)
        let noisy: Vec<Pair> = pairs.iter().enumerate().map(|(i, p)| if i % 3 == 0 { Pair { dx: p.dx + (lcg(&mut s) - 0.5) * 120.0, ..*p } } else { *p }).collect();
        let f = fit(&noisy, |t| (yaw(t), 0.0)).unwrap();
        assert!((f.lag - lag).abs() <= 10_000 && (f.kx - k).abs() / k.abs() < 0.03 && f.r >= R_MIN, "noisy fit {f:?}");
        // a cursor game: the picture moves on its own, unrelated to the mouse
        let pairs: Vec<Pair> = arr.windows(2).map(|w| Pair { a0: w[0], a1: w[1], dx: (lcg(&mut s) - 0.5) * 40.0, dy: 0.0 }).collect();
        let f = fit(&pairs, |t| (yaw(t), 0.0)).unwrap();
        assert!(f.r < 0.6, "cursor game fit r {}", f.r);
    }
    #[test]
    fn learns_from_flicks_between_long_rests() {
        // a 60 ms flick every 450 ms, still in between: most pairs are idle
        let flick = |t: i64| { let s = t as f64 / 1e7; let (k, u) = ((s / 0.45).floor(), (s % 0.45 / 0.06).min(1.0)); k * 900.0 + 900.0 * u * u * (3.0 - 2.0 * u) };
        let (k, lag) = (-0.25f64, 41_000i64);
        let arr: Vec<i64> = (0..1200).map(|i| 50_000_000 + i * 166_667 + lag).collect();
        let pairs: Vec<Pair> = arr.windows(2).map(|w| Pair { a0: w[0], a1: w[1], dx: (k * (flick(w[1] - lag) - flick(w[0] - lag))) as f32, dy: 0.0 }).collect();
        let f = fit(&pairs, |t| (flick(t), 0.0)).unwrap();
        assert!((f.kx - k).abs() / k.abs() < 0.02 && (f.lag - lag).abs() <= 5_000 && f.r >= R_MIN, "{f:?}");
    }
}
