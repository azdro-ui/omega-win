//! How the picture moved between two real frames, from the whole image (Turbo 2, 2026-12-11), in place of the two 32 px
//! bands: a grid of blocks in a small copy of each frame (SW px wide, made on the GPU), each block searched in the next
//! frame coarse to fine (3 levels), then a robust fit (RANSAC) of the camera turn: yaw, pitch and roll at the field of
//! view learnt so far. What the fit doesn't explain is kept per block:
//! - blocks that stayed put while the world turned: interface or a menu panel over part of the screen (not warped);
//! - blocks that moved on their own after the turn is taken out: objects, and the parallax of walking (extrapolated).

/// the small copy's width (its height follows the picture's shape)
pub const SW: usize = 160;
const BLOCK: usize = 8;
const STRIDE: usize = 8;

/// a picture's brightness, w × h, 0..255
#[derive(Clone)]
pub struct Lum { pub w: usize, pub h: usize, pub v: Vec<f32> }
impl Lum {
    fn at(&self, x: isize, y: isize) -> f32 { self.v[(y.clamp(0, self.h as isize - 1) as usize) * self.w + x.clamp(0, self.w as isize - 1) as usize] }
    fn half(&self) -> Lum {
        let (w, h) = (self.w / 2, self.h / 2);
        let mut v = Vec::with_capacity(w * h);
        for y in 0..h { for x in 0..w {
            let (a, b) = (2 * x, 2 * y);
            v.push((self.v[b * self.w + a] + self.v[b * self.w + a + 1] + self.v[(b + 1) * self.w + a] + self.v[(b + 1) * self.w + a + 1]) / 4.0);
        } }
        Lum { w, h, v }
    }
    /// from a BGRA read-back
    pub fn from_bgra(px: &[u8], pitch: usize, w: usize, h: usize) -> Lum {
        let mut v = Vec::with_capacity(w * h);
        for y in 0..h { for x in 0..w { let p = &px[y * pitch + x * 4..]; v.push(0.25 * p[2] as f32 + 0.5 * p[1] as f32 + 0.25 * p[0] as f32); } }
        Lum { w, h, v }
    }
}

fn var(a: &Lum, ax: isize, ay: isize, n: isize) -> f32 {
    let (mut s, mut ss) = (0f32, 0f32);
    for j in 0..n { for i in 0..n { let v = a.at(ax + i, ay + j); s += v; ss += v * v; } }
    let k = (n * n) as f32;
    ss / k - (s / k).powi(2)
}
/// the best offset of the n×n patch of `a` at (ax, ay) in `b`, around `c` (±r), and the costs one step either way on
/// each axis. The cost: the sum of absolute differences with both sides' means taken out (a change of brightness doesn't
/// move anything). Ties go to the offset nearest `c` (the guess): along a direction the patch has no detail in, every
/// offset costs the same.
fn search(a: &Lum, b: &Lum, ax: isize, ay: isize, n: isize, c: (isize, isize), r: isize) -> ((isize, isize), f32, [f32; 4]) {
    let nn = (n * n) as usize;
    let k = nn as f32;
    // the patch, read and centred once (n ≤ 8)
    let mut pa = [0f32; 64];
    for j in 0..n { for i in 0..n { pa[(j * n + i) as usize] = a.at(ax + i, ay + j); } }
    let ma = pa[..nn].iter().sum::<f32>() / k;
    for v in &mut pa[..nn] { *v -= ma; }
    let cost = |dx: isize, dy: isize| -> f32 {
        let mut pb = [0f32; 64];
        let (x0, y0) = (ax + dx, ay + dy);
        if x0 >= 0 && y0 >= 0 && x0 + n <= b.w as isize && y0 + n <= b.h as isize {
            // inside the picture: whole rows at a time
            for j in 0..n as usize { pb[j * n as usize..][..n as usize].copy_from_slice(&b.v[(y0 as usize + j) * b.w + x0 as usize..][..n as usize]); }
        } else {
            for j in 0..n { for i in 0..n { pb[(j * n + i) as usize] = b.at(x0 + i, y0 + j); } }
        }
        let mb = pb[..nn].iter().sum::<f32>() / k;
        pa[..nn].iter().zip(&pb[..nn]).map(|(x, y)| (x - (y - mb)).abs()).sum()
    };
    let mut best = (c, f32::MAX, f32::MAX);
    let tie = 0.05 * k;
    for dy in -r..=r { for dx in -r..=r {
        let s = cost(c.0 + dx, c.1 + dy);
        let t = s + tie * (dx.abs() + dy.abs()) as f32;
        if t < best.2 { best = ((c.0 + dx, c.1 + dy), s, t); }
    } }
    let (d, s) = (best.0, best.1);
    (d, s, [cost(d.0 - 1, d.1), cost(d.0 + 1, d.1), cost(d.0, d.1 - 1), cost(d.0, d.1 + 1)])
}
fn sub(l: f32, c: f32, r: f32) -> f32 { let d = l - 2.0 * c + r; if d.abs() < 1e-6 { 0.0 } else { (0.5 * (l - r) / d).clamp(-0.5, 0.5) } }

/// one block: its centre (full-size px from the picture's centre), how it moved (full-size px), and what the turn
/// doesn't explain
#[derive(Clone, Copy, Debug, Default)]
pub struct Block { pub x: f32, pub y: f32, pub u: f32, pub v: f32, pub valid: bool, pub inlier: bool, pub ru: f32, pub rv: f32,
    /// 1 where the axis was really measured, 0 where the block has no detail along it (a vertical edge says nothing about
    /// vertical movement)
    pub wu: f32, pub wv: f32 }

/// The picture's movement between two real frames: the turn as −f·yaw and −f·pitch (a, b in full-size px: the centre's
/// movement for small turns, and linear in the mouse's counts for big ones), the roll (radians), and the blocks.
#[derive(Clone, Debug, Default)]
pub struct Est { pub a: f32, pub b: f32, pub roll: f32, pub valid: usize, pub inliers: usize, pub blocks: Vec<Block>,
    /// the focal length (full px) that best explains this turn, when it was big enough to show it
    pub focal: Option<f32> }

/// Where content at (x, y) (full px from the centre) goes when the camera turns by yaw ψ, pitch θ and roll φ: the
/// exact rotation, the inverse of the shader's lookup (warp.rs `source`). Returns the movement (u, v).
pub fn moved(x: f32, y: f32, f: f32, m: [f32; 3]) -> (f32, f32) { Turn::new(m).moved(x, y, f) }
/// a turn's sines and cosines, worked out once for all the blocks
struct Turn { cp: f32, sp: f32, cy: f32, sy: f32, cr: f32, sr: f32 }
impl Turn {
    fn new(m: [f32; 3]) -> Turn { Turn { cp: m[1].cos(), sp: -m[1].sin(), cy: m[0].cos(), sy: -m[0].sin(), cr: m[2].cos(), sr: m[2].sin() } }
    fn moved(&self, x: f32, y: f32, f: f32) -> (f32, f32) {
        let (dx, dy, dz) = (x, y * self.cp + f * self.sp, -y * self.sp + f * self.cp);
        let (dx, dz) = (dx * self.cy + dz * self.sy, -dx * self.sy + dz * self.cy);
        if dz <= 1e-3 { return (f32::NAN, f32::NAN); }
        let (px, py) = (f * dx / dz, f * dy / dz);
        (px * self.cr - py * self.sr - x, px * self.sr + py * self.cr - y)
    }
    /// what the turn doesn't explain of a block's movement at focal `f` (on its measured axes)
    fn residual(&self, bl: &Block, f: f32) -> (f32, f32) { let (u, v) = self.moved(bl.x, bl.y, f); ((bl.u - u) * bl.wu, (bl.v - v) * bl.wv) }
}
/// Gauss-Newton on the turn (the first `n` of yaw, pitch, roll) over the blocks in `set`
fn refine(blocks: &[Block], set: &[usize], f: f32, mut m: [f32; 3], n: usize, iters: usize) -> [f32; 3] {
    for _ in 0..iters {
        let mut jtj = [[0f64; 3]; 3];
        let mut jtr = [0f64; 3];
        let t = Turn::new(m);
        let tp: Vec<Turn> = (0..n).map(|p| { let mut m2 = m; m2[p] += 1e-4; Turn::new(m2) }).collect();
        for &k in set {
            let b = &blocks[k];
            let (mu, mv) = t.moved(b.x, b.y, f);
            if !mu.is_finite() { continue; }
            let (ru, rv) = (((b.u - mu) * b.wu) as f64, ((b.v - mv) * b.wv) as f64);
            let mut jac = [[0f64; 2]; 3];
            for p in 0..n {
                let (u2, v2) = tp[p].moved(b.x, b.y, f);
                jac[p] = [((u2 - mu) / 1e-4 * b.wu) as f64, ((v2 - mv) / 1e-4 * b.wv) as f64];
            }
            for p in 0..n { jtr[p] += jac[p][0] * ru + jac[p][1] * rv; for q in 0..n { jtj[p][q] += jac[p][0] * jac[q][0] + jac[p][1] * jac[q][1]; } }
        }
        // a little damping (Levenberg) so one block or a single row still solves; the roll is kept small
        for p in 0..n { jtj[p][p] = jtj[p][p] * 1.001 + if p == 2 { 1e8 } else { 1.0 }; }
        let Some(d) = solve3(jtj, jtr, n) else { break };
        for p in 0..n { m[p] += d[p] as f32; }
        if d.iter().all(|x| x.abs() < 1e-6) { break; }
    }
    m
}
fn solve3(a: [[f64; 3]; 3], b: [f64; 3], n: usize) -> Option<[f64; 3]> {
    // Gaussian elimination on the n×n top-left
    let mut m = a; let mut r = b;
    for c in 0..n {
        let piv = (c..n).max_by(|&i, &j| m[i][c].abs().total_cmp(&m[j][c].abs()))?;
        if m[piv][c].abs() < 1e-12 { return None; }
        m.swap(c, piv); r.swap(c, piv);
        for i in 0..n { if i != c { let k = m[i][c] / m[c][c]; for j in c..n { m[i][j] -= k * m[c][j]; } r[i] -= k * r[c]; } }
    }
    let mut out = [0f64; 3];
    for c in 0..n { out[c] = r[c] / m[c][c]; }
    Some(out)
}

/// How the picture moved from `a` to `b` (small copies of a picture `full_w` px wide). `prior`: where the learnt mouse
/// says the centre went (full-size px): each block searches near it (±48 px at 1920 wide) and near zero (what stays
/// put); without one, or when that finds no turn (the fit went wrong: the game's sensitivity changed), each block searches
/// wide (±144 px). `focal`: the field of view learnt so far (full-size px).
pub fn estimate(a: &Lum, b: &Lum, full_w: f32, prior: Option<(f32, f32)>, focal: f32) -> Est {
    let (a1, b1) = (a.half(), b.half());
    let (a2, b2) = (a1.half(), b1.half());
    let lv = [(a, b), (&a1, &b1), (&a2, &b2)];
    if let Some(p) = prior { let e = fit_blocks(lv, full_w, p, focal, 2); if e.good() { return e; } }
    // wide: a fast flick moves the picture by a third of its width between two frames, more than each block can search
    // (±6 at a quarter size). The most detailed block of each of 4×4 regions searches ±12 first; their median is the
    // guess the blocks then search around (±3). Only here, without a trusted mouse: on a repeated pattern the median
    // can lock onto the wrong repeat, which the mouse's guess avoids.
    let g = probe(&a2, &b2, full_w / a2.w as f32);
    let e = fit_blocks(lv, full_w, g, focal, 3);
    if e.good() { e } else { fit_blocks(lv, full_w, prior.unwrap_or((0.0, 0.0)), focal, 6) }
}
/// the picture's movement at the quarter size from 16 detailed blocks searched ±12 (full-size px: `to_full` per quarter px)
fn probe(a2: &Lum, b2: &Lum, to_full: f32) -> (f32, f32) {
    let n = 6isize;
    let (cols, rows) = ((a2.w as isize - n) / 2, (a2.h as isize - n) / 2);
    let mut found: Vec<(isize, isize)> = vec![];
    for ry in 0..4 { for rx in 0..4 {
        // the most varied 6×6 patch in this region (every 2 px)
        let best = (0..rows).flat_map(|j| (0..cols).map(move |i| (2 * i, 2 * j)))
            .filter(|&(x, y)| x * 4 / (a2.w as isize - n).max(1) == rx && y * 4 / (a2.h as isize - n).max(1) == ry)
            .max_by(|&(x, y), &(u, v)| var(a2, x, y, n).total_cmp(&var(a2, u, v, n)));
        if let Some((x, y)) = best { if var(a2, x, y, n) >= 6.0 { found.push(search(a2, b2, x, y, n, (0, 0), 12).0); } }
    } }
    if found.is_empty() { return (0.0, 0.0); }
    let mid = |mut v: Vec<isize>| { v.sort(); v[v.len() / 2] as f32 };
    (mid(found.iter().map(|d| d.0).collect()) * to_full, mid(found.iter().map(|d| d.1).collect()) * to_full)
}
fn fit_blocks([(a, b), (a1, b1), (a2, b2)]: [(&Lum, &Lum); 3], full_w: f32, prior: (f32, f32), focal: f32, r2: isize) -> Est {
    let scale = full_w / a.w as f32;
    let gx = (a.w - 2 * STRIDE) / STRIDE;
    let gy = (a.h.saturating_sub(2 * STRIDE)) / STRIDE;
    let (cx, cy) = (a.w as f32 / 2.0, a.h as f32 / 2.0);
    // the mouse's guess as a turn (small angles: the centre moves by −f·angle)
    let guess = [-prior.0 / focal, -prior.1 / focal, 0.0];
    let n = BLOCK as isize;
    let at = |k: usize| ((STRIDE + (k % gx) * STRIDE) as isize, (STRIDE + (k / gx) * STRIDE) as isize);
    let vars: Vec<f32> = (0..gx * gy).map(|k| { let (bx, by) = at(k); var(a, bx, by, n) }).collect();
    // the mouse's guess for each block, at a quarter size: the centre's movement grown by the turn's perspective towards
    // the edges
    let p2: Vec<(isize, isize)> = (0..gx * gy).map(|k| {
        let (bx, by) = at(k);
        let (pu, pv) = moved(((bx + n / 2) as f32 - cx) * scale, ((by + n / 2) as f32 - cy) * scale, focal, guess);
        let (pu, pv) = if pu.is_finite() { (pu, pv) } else { prior };
        ((pu / scale / 4.0).round() as isize, (pv / scale / 4.0).round() as isize)
    }).collect();
    let mut blocks = Vec::with_capacity(gx * gy);
    for k in 0..gx * gy {
        let (bx, by) = at(k);
        let mut blk = Block { x: ((bx + n / 2) as f32 - cx) * scale, y: ((by + n / 2) as f32 - cy) * scale, ..Default::default() };
        if vars[k] < 6.0 { blocks.push(blk); continue; }   // flat: nothing to follow
        // coarse to fine: a 6 px patch at a quarter size (±r2 around the guess, and ±1 around zero when that's outside),
        // then 8 px at half and full size
        let c2 = p2[k];
        let (d2, s2, _) = search(a2, b2, bx / 4 - 2, by / 4 - 2, 6, c2, r2);
        let d2 = if c2.0.abs() > r2 || c2.1.abs() > r2 { let (z2, t2, _) = search(a2, b2, bx / 4 - 2, by / 4 - 2, 6, (0, 0), 1); if t2 < s2 { z2 } else { d2 } } else { d2 };
        // the half size corrects the quarter's blur (±2; ±1 got stuck at the window's edge, pulled towards the mouse's
        // guess, and the learnt scale drifted low), the full size only its rounding (±1)
        let (d1, _, _) = search(a1, b1, bx / 2 - 2, by / 2 - 2, 8, (d2.0 * 2, d2.1 * 2), 2);
        let (d0, s0, nb) = search(a, b, bx, by, n, (d1.0 * 2, d1.1 * 2), 1);

        // a match is only a match if what's left is small next to the block's own contrast (else the search got lost:
        // a repeated pattern, fine detail the small copies blur away, something that changed)
        if s0 > 0.45 * (n * n) as f32 * vars[k].sqrt() { blocks.push(blk); continue; }
        // how sharply the cost rises one step away on each axis: an axis with no rise wasn't measured
        let (cu, cv) = ((nb[0] + nb[1]) / 2.0 - s0, (nb[2] + nb[3]) / 2.0 - s0);
        let floor = 0.5 * (n * n) as f32;
        blk.wu = (cu > floor && cu > 0.2 * cv) as u8 as f32;
        blk.wv = (cv > floor && cv > 0.2 * cu) as u8 as f32;
        if blk.wu + blk.wv == 0.0 { blocks.push(blk); continue; }
        blk.u = (d0.0 as f32 + sub(nb[0], s0, nb[1])) * scale;
        blk.v = (d0.1 as f32 + sub(nb[2], s0, nb[3])) * scale;
        blk.valid = true;
        blocks.push(blk);
    }
    let valid: Vec<usize> = (0..blocks.len()).filter(|&k| blocks[k].valid).collect();
    let mut est = Est { valid: valid.len(), ..Default::default() };
    if valid.len() < 6 { est.blocks = blocks; return est; }
    let thr = 1.6 * scale;
    let agree = |t: &Turn, bl: &Block| { let (ru, rv) = t.residual(bl, focal); ru.is_finite() && ru.hypot(rv) < thr };
    // RANSAC: the turn each single block implies (yaw and pitch), the one most blocks agree with
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut rnd = |n: usize| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((seed >> 33) as usize) % n };
    let mut best: (usize, [f32; 3]) = (0, [0.0; 3]);
    for _ in 0..40 {
        let k = valid[rnd(valid.len())];
        let b = &blocks[k];
        let init = [if b.wu > 0.0 { -b.u / focal } else { guess[0] }, if b.wv > 0.0 { -b.v / focal } else { guess[1] }, 0.0];
        let m = refine(&blocks, &[k], focal, init, 2, 4);
        let t = Turn::new(m);
        let n = valid.iter().filter(|&&q| agree(&t, &blocks[q])).count();
        if n > best.0 { best = (n, m); }
    }
    let t = Turn::new(best.1);
    let inl: Vec<usize> = valid.iter().cloned().filter(|&k| agree(&t, &blocks[k])).collect();
    let m = if inl.len() >= 3 { refine(&blocks, &inl, focal, best.1, 3, 6) } else { best.1 };
    let t = Turn::new(m);
    for &k in &valid {
        let (ru, rv) = t.residual(&blocks[k], focal);
        blocks[k].ru = ru; blocks[k].rv = rv;
        blocks[k].inlier = ru.is_finite() && ru.hypot(rv) < thr;
    }
    est.inliers = blocks.iter().filter(|b| b.inlier).count();
    est.a = -focal * m[0]; est.b = -focal * m[1]; est.roll = m[2];
    // the field of view, when the turn is big enough to show it (the edges move more than the centre, by an amount that
    // depends on the focal length): the focal, ×0.7 to ×1.4 of the one in use, that best explains the agreeing blocks
    if inl.len() >= 20 && est.a.abs() > 0.02 * full_w {
        let cost = |f: f32| -> f32 {
            let m2 = refine(&blocks, &inl, f, [m[0] * focal / f, m[1] * focal / f, m[2]], 3, 3);
            let t = Turn::new(m2);
            inl.iter().map(|&k| { let (ru, rv) = t.residual(&blocks[k], f); if ru.is_finite() { (ru * ru + rv * rv).min(thr * thr) } else { thr * thr } }).sum()
        };
        let c: Vec<f32> = (-8..=8).map(|k| cost(focal * 2f32.powf(k as f32 / 16.0))).collect();
        let i = (0..c.len()).min_by(|&x, &y| c[x].total_cmp(&c[y])).unwrap();
        if i > 0 && i < c.len() - 1 { est.focal = Some(focal * 2f32.powf((i as f32 - 8.0 + sub(c[i - 1], c[i], c[i + 1])) / 16.0)); }
    }
    est.blocks = blocks;
    est
}

impl Est {
    /// the turn is trusted: most blocks agree on it (at 40% a fast flick's wrong matches got through, a few times a
    /// second, and threw the live check off)
    pub fn good(&self) -> bool { self.inliers >= 8 && self.inliers * 10 >= self.valid * 6 }
    /// per block, 0..1: stayed on screen while the world around moved by more than a few px (interface, a menu panel)
    pub fn locked(&self, scale: f32) -> Vec<f32> {
        let world = self.a.hypot(self.b);
        self.blocks.iter().map(|b| if self.good() && world > 4.0 * scale && b.valid && !b.inlier && (b.u * b.wu).hypot(b.v * b.wv) < 0.8 * scale { 1.0 } else { 0.0 }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lcg(s: &mut u64) -> f32 { *s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((*s >> 33) as f32) / (1u64 << 31) as f32 }
    /// a textured scene seen by a camera of focal f (in small px) turned by yaw / pitch: rendered by looking up rays
    fn scene(w: usize, h: usize, f: f32, yaw: f32, pitch: f32, tex: &[f32], tw: usize) -> Lum {
        let mut v = vec![0f32; w * h];
        for y in 0..h { for x in 0..w {
            let (dx, dy) = (x as f32 - w as f32 / 2.0, y as f32 - h as f32 / 2.0);
            let az = (dx / f).atan() + yaw;
            let el = (dy / (dx * dx + f * f).sqrt()).atan() + pitch;
            let u = ((az / std::f32::consts::TAU).rem_euclid(1.0) * tw as f32) as usize % tw;
            let vv = (((el + 1.2) / 2.4).clamp(0.0, 0.999) * 300.0) as usize;
            v[y * w + x] = tex[vv * tw + u];
        } }
        Lum { w, h, v }
    }
    /// value noise in three octaves (shapes of several sizes, like a game's picture shrunk), 1600 × 300
    fn texture() -> (Vec<f32>, usize) {
        let (tw, th) = (1600usize, 300usize);
        let mut t = vec![0f32; tw * th];
        let mut s = 5u64;
        for (cell, wt) in [(40usize, 1.0f32), (14, 0.7), (5, 0.4)] {
            let (gw, gh) = (tw / cell + 2, th / cell + 2);
            let lat: Vec<f32> = (0..gw * gh).map(|_| lcg(&mut s)).collect();
            for y in 0..th { for x in 0..tw {
                let (fx, fy) = (x as f32 / cell as f32, y as f32 / cell as f32);
                let (ix, iy) = (fx as usize, fy as usize);
                let (ax, ay) = (fx - ix as f32, fy - iy as f32);
                let l = |i: usize, j: usize| lat[(j % gh) * gw + (i % gw)];
                let v = l(ix, iy) * (1.0 - ax) * (1.0 - ay) + l(ix + 1, iy) * ax * (1.0 - ay) + l(ix, iy + 1) * (1.0 - ax) * ay + l(ix + 1, iy + 1) * ax * ay;
                t[y * tw + x] += v * wt * 120.0;
            } }
        }
        (t, tw)
    }

    #[test]
    fn finds_the_turn_from_the_whole_picture() {
        let (tex, tw) = texture();
        let (w, h, f) = (160usize, 90usize, 80f32);   // 90° at the small size
        let a = scene(w, h, f, 0.0, 0.0, &tex, tw);
        let b = scene(w, h, f, 0.05, 0.02, &tex, tw);   // camera turned right and down: content moves left and up
        let e = estimate(&a, &b, 1920.0, None, f * 12.0);
        eprintln!("small turn: {} of {} agree, a {} b {}", e.inliers, e.valid, e.a, e.b);
        // a bigger turn shows the field of view: started 15% off, it finds the true one within 3%
        let c = scene(w, h, f, 0.12, 0.0, &tex, tw);
        let e2 = estimate(&a, &c, 1920.0, Some((-f * 0.12 * 12.0, 0.0)), f * 12.0 * 1.15);
        let found = e2.focal.expect("a focal from a big turn") / 12.0;
        assert!((found / f - 1.0).abs() < 0.03, "focal {found} vs {f}");
        assert!(e.good(), "inliers {} of {}", e.inliers, e.valid);
        let (ea, eb) = (-f * 0.05 * 12.0, -f * 0.02 * 12.0);
        assert!((e.a - ea).abs() < 0.08 * ea.abs(), "a {} vs {ea}", e.a);
        assert!((e.b - eb).abs() < 0.15 * eb.abs(), "b {} vs {eb}", e.b);
        // a big turn, found from the mouse's guess
        let c = scene(w, h, f, 0.32, 0.0, &tex, tw);
        let e = estimate(&a, &c, 1920.0, Some((-f * 0.32 * 12.0 * 0.85, 0.0)), f * 12.0);
        let ea = -f * 0.32 * 12.0;
        assert!(e.good() && (e.a - ea).abs() < 0.08 * ea.abs(), "big turn a {} vs {ea} ({} inliers)", e.a, e.inliers);
    }

    #[test]
    fn a_fixed_panel_is_locked_and_an_object_is_left_over() {
        let (tex, tw) = texture();
        let (w, h, f) = (160usize, 90usize, 80f32);
        let mut a = scene(w, h, f, 0.0, 0.0, &tex, tw);
        let mut b = scene(w, h, f, 0.06, 0.0, &tex, tw);
        // a panel on the left third that doesn't move (an interface), textured
        for y in 20..70 { for x in 8..48 { let v = ((x * 7 + y * 13) % 31) as f32 * 8.0; a.v[y * w + x] = v; b.v[y * w + x] = v; } }
        let e = estimate(&a, &b, 1920.0, None, f * 12.0);
        assert!(e.good());
        let locked = e.locked(12.0);
        let on_panel = e.blocks.iter().zip(&locked).filter(|(b, _)| b.x < -40.0 * 12.0 + 12.0 * 8.0 && b.x > -72.0 * 12.0 && b.y.abs() < 20.0 * 12.0 && b.valid).collect::<Vec<_>>();
        assert!(!on_panel.is_empty() && on_panel.iter().filter(|(_, l)| **l > 0.5).count() * 2 >= on_panel.len(), "the panel's blocks are locked");
        let world = e.blocks.iter().zip(&locked).filter(|(b, _)| b.x > 0.0 && b.valid).collect::<Vec<_>>();
        assert!(world.iter().all(|(_, l)| **l < 0.5), "the turning world isn't");
    }

    #[test]
    fn a_picture_with_only_vertical_stripes_finds_no_pitch() {
        // detail only across (like the test target's pillars): the vertical movement can't be measured and isn't made up
        let (tex, tw) = texture();
        let stripes: Vec<f32> = (0..tex.len()).map(|k| tex[k % tw]).collect();
        let (w, h, f) = (160usize, 90usize, 80.0f32);
        let a = scene(w, h, f, 0.0, 0.0, &stripes, tw);
        let b = scene(w, h, f, 0.06, 0.0, &stripes, tw);
        let e = estimate(&a, &b, 960.0, Some((-f * 0.06 * 6.0 * 0.9, 0.0)), f * 6.0);
        assert!(e.good(), "inliers {} of {}", e.inliers, e.valid);
        assert!((e.a + f * 0.06 * 6.0).abs() < 4.0 && e.b.abs() < 4.0, "a {} b {}", e.a, e.b);
    }

    #[test]
    fn a_wrong_mouse_guess_doesnt_pull_the_measurement() {
        // the guess comes from the learnt scale: if it pulled the measurement, a scale learnt a bit low would stay low
        let (tex, tw) = texture();
        let (w, h, f) = (160usize, 90usize, 80.0f32);
        let a = scene(w, h, f, 0.0, 0.0, &tex, tw);
        let mut worst = 0f32;
        for k in 1..=12 {
            let yaw = 0.012 * k as f32;
            let b = scene(w, h, f, yaw, 0.0, &tex, tw);
            let truth = -f * yaw * 6.0;
            for guess in [0.94, 1.06] {
                let e = estimate(&a, &b, 960.0, Some((truth * guess, 0.0)), f * 6.0);
                worst = worst.max((e.a - truth).abs());
            }
        }
        assert!(worst < 0.4, "worst {worst} px");
    }

    #[test]
    fn a_flick_is_found_without_the_mouse() {
        // a quarter of the picture between two frames, before the mouse is learnt
        let (tex, tw) = texture();
        let (w, h, f) = (160usize, 90usize, 80.0f32);
        let a = scene(w, h, f, 0.0, 0.0, &tex, tw);
        let b = scene(w, h, f, 0.45, 0.0, &tex, tw);
        let e = estimate(&a, &b, 960.0, None, f * 6.0);
        let truth = -f * 0.45 * 6.0;
        assert!(e.good() && (e.a / truth - 1.0).abs() < 0.03, "a {} vs {truth} ({} of {})", e.a, e.inliers, e.valid);
    }

    #[test]
    #[ignore]
    fn cost() {
        // cargo test --release cost -- --ignored --nocapture
        let (tex, tw) = texture();
        let (w, h, f) = (160usize, 90usize, 80.0f32);
        let a = scene(w, h, f, 0.0, 0.0, &tex, tw);
        let b = scene(w, h, f, 0.05, 0.01, &tex, tw);
        let t = std::time::Instant::now();
        for _ in 0..50 { std::hint::black_box(estimate(&a, &b, 1920.0, Some((-f * 0.05 * 12.0, 0.0)), f * 12.0)); }
        eprintln!("estimate: {:.2} ms each", t.elapsed().as_secs_f64() * 1e3 / 50.0);
    }
}
