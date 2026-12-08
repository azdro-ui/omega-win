//! Learns how the game's camera follows the mouse from the frames alone. For each pair of real frames it measures how far
//! the picture moved (profile_shift), then finds the delay L and the scale k (pixels per mouse count) that best explain
//! those moves from the mouse history. A game where the mouse moves a cursor instead of the camera never fits (r stays
//! low), so the reprojection stays off there by itself.

/// How far `b` is moved relative to `a` (content at x in `a` sits at x + shift in `b`), by normalized cross-correlation.
/// Returns (shift, score in -1..1); None when the profiles are flat.
pub fn profile_shift(a: &[f32], b: &[f32], max: usize) -> Option<(f32, f32)> {
    let n = a.len().min(b.len());
    if n < 16 { return None; }
    let max = max.min(n / 2) as isize;
    let score = |s: isize| -> f32 {
        let (i0, i1) = ((-s).max(0) as usize, (n as isize - s.max(0)) as usize);
        let m = (i1 - i0) as f32;
        let (mut sa, mut sb) = (0f32, 0f32);
        for i in i0..i1 { sa += a[i]; sb += b[(i as isize + s) as usize]; }
        let (ma, mb) = (sa / m, sb / m);
        let (mut sab, mut saa, mut sbb) = (0f32, 0f32, 0f32);
        for i in i0..i1 { let (x, y) = (a[i] - ma, b[(i as isize + s) as usize] - mb); sab += x * y; saa += x * x; sbb += y * y; }
        if saa < 1e-6 || sbb < 1e-6 { f32::NAN } else { sab / (saa * sbb).sqrt() }
    };
    let scores: Vec<f32> = (-max..=max).map(score).collect();
    let (bi, &best) = scores.iter().enumerate().filter(|(_, v)| v.is_finite()).max_by(|x, y| x.1.total_cmp(y.1))?;
    // sub-pixel: the top of a parabola through the best score and its neighbours
    let mut sub = 0.0;
    if bi > 0 && bi + 1 < scores.len() && scores[bi - 1].is_finite() && scores[bi + 1].is_finite() {
        let (l, r) = (scores[bi - 1], scores[bi + 1]);
        let d = l - 2.0 * best + r;
        if d.abs() > 1e-6 { sub = (0.5 * (l - r) / d).clamp(-0.5, 0.5); }
    }
    Some((bi as f32 - max as f32 + sub, best))
}

/// Where a piece of `a` (len samples from start) went in `b`: searched over ±max, normalized cross-correlation.
/// Unlike profile_shift the piece is always compared whole, so big moves are measured as well as small ones.
pub fn template_shift(a: &[f32], b: &[f32], start: usize, len: usize, max: usize) -> Option<(f32, f32)> {
    if len < 8 || start + len > a.len() { return None; }
    let t = &a[start..start + len];
    let mt = t.iter().sum::<f32>() / len as f32;
    let stt: f32 = t.iter().map(|x| (x - mt).powi(2)).sum();
    if stt < 1e-6 { return None; }
    let score = |s: isize| -> f32 {
        let o = start as isize + s;
        if o < 0 || o as usize + len > b.len() { return f32::NAN; }
        let w = &b[o as usize..o as usize + len];
        let mw = w.iter().sum::<f32>() / len as f32;
        let (mut sab, mut sww) = (0f32, 0f32);
        for i in 0..len { let y = w[i] - mw; sab += (t[i] - mt) * y; sww += y * y; }
        if sww < 1e-6 { f32::NAN } else { sab / (stt * sww).sqrt() }
    };
    let m = max as isize;
    let scores: Vec<f32> = (-m..=m).map(score).collect();
    let (bi, &best) = scores.iter().enumerate().filter(|(_, v)| v.is_finite()).max_by(|x, y| x.1.total_cmp(y.1))?;
    let mut sub = 0.0;
    if bi > 0 && bi + 1 < scores.len() && scores[bi - 1].is_finite() && scores[bi + 1].is_finite() {
        let (l, r) = (scores[bi - 1], scores[bi + 1]);
        let d = l - 2.0 * best + r;
        if d.abs() > 1e-6 { sub = (0.5 * (l - r) / d).clamp(-0.5, 0.5); }
    }
    Some((bi as f32 - m as f32 + sub, best))
}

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
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v.truncate((v.len() * 3 / 4).max(1));
    let (res, seen, said): (f64, f64, f64) = v.iter().fold((0.0, 0.0, 0.0), |a, x| (a.0 + x.0, a.1 + x.1, a.2 + x.2));
    Some((1.0 - res / seen.max(said).max(1e-9)).max(0.0))
}
/// the share check() must reach for the Turbo to keep reprojecting
pub const CHECK_MIN: f64 = 0.7;

/// The game's focal length in pixels (its field of view), from how much faster the picture moves near the left and right
/// edges than at the centre when the camera turns: for a small turn the movement at x (from the centre) is the centre's
/// times 1 + x²/f². `segs` holds (left, centre, right) movements measured around x = -xs, 0, +xs. The median ratio, so
/// moves caused by something else than the camera don't drag it. None when the edges move like the centre (a flat 2D
/// game) or there is too little movement to tell.
pub fn focal(segs: &[(f32, f32, f32)], xs: f32) -> Option<f64> {
    let mut ratios: Vec<f64> = segs.iter()
        .filter(|&&(l, c, r)| c.abs() >= 2.0 && l.signum() == c.signum() && r.signum() == c.signum())
        .map(|&(l, c, r)| (l + r) as f64 / 2.0 / c as f64).collect();
    if ratios.len() < 15 { return None; }
    ratios.sort_by(|a, b| a.total_cmp(b));
    let ratio = ratios[ratios.len() / 2];
    (ratio > 1.02).then(|| xs as f64 / (ratio - 1.0).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u64) -> f32 { *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((*seed >> 33) as f32) / (1u64 << 31) as f32 }

    #[test]
    fn finds_a_sub_pixel_shift() {
        let mut s = 7u64;
        let base: Vec<f32> = (0..700).map(|_| lcg(&mut s)).collect();
        // smooth it a little, like a downscaled picture
        let sm: Vec<f32> = (0..698).map(|i| (base[i] + base[i + 1] + base[i + 2]) / 3.0).collect();
        let sample = |x: f32| { let i = x.floor() as usize; let f = x - i as f32; sm[i] * (1.0 - f) + sm[i + 1] * f };
        let a: Vec<f32> = (100..500).map(|i| sample(i as f32)).collect();
        let b: Vec<f32> = (100..500).map(|i| sample(i as f32 - 37.3)).collect();   // content moved right by 37.3
        let (sh, sc) = profile_shift(&a, &b, 120).unwrap();
        assert!((sh - 37.3).abs() < 0.35, "shift {sh}");
        assert!(sc > 0.9);
        let (sh, _) = profile_shift(&b, &a, 120).unwrap();
        assert!((sh + 37.3).abs() < 0.35, "shift back {sh}");
        // a piece from the middle, found even after a move as long as itself
        let b2: Vec<f32> = (100..500).map(|i| sample(i as f32 - 131.6)).collect();
        let (sh, sc) = template_shift(&a, &b2, 160, 80, 150).unwrap();
        assert!((sh - 131.6).abs() < 0.35 && sc > 0.9, "template {sh}");
    }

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
    fn finds_the_field_of_view() {
        // a 90° camera 960 px wide: f = 480; movements measured around x = -320, 0, +320 for turns of up to ~2°
        let (f, xs) = (480f64, 320f64);
        let mv = |x: f64, d: f64| f * ((x / f).atan() - d).tan() - x;
        let segs: Vec<(f32, f32, f32)> = (1..40).map(|i| { let d = (i as f64 - 20.0) * 0.002; (mv(-xs, d) as f32, mv(0.0, d) as f32, mv(xs, d) as f32) }).collect();
        let e = focal(&segs, xs as f32).unwrap();
        assert!((e - f).abs() / f < 0.03, "f {e}");
        // a flat game: edges move like the centre
        let flat: Vec<(f32, f32, f32)> = (1..40).map(|i| { let d = (i as f32 - 20.0) * 1.5; (d, d, d) }).collect();
        assert!(focal(&flat, xs as f32).is_none());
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
}
