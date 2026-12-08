//! Geometry of the dock: resting layout of slots of any width, magnification, neighbours making room, and the living
//! outline of tray.js. Pure math (no Windows calls); inputs in DIPs, results in physical pixels.

// The WebView2 dock's numbers (tray.css / tray.js), in DIPs.
pub const GAP: f32 = 2.0; // .pill gap
pub const PAD_L: f32 = 10.0; // .pill padding: 0 12px 0 10px
pub const PAD_R: f32 = 12.0;
pub const PILL_H: f32 = 54.0;
pub const LIFT: f32 = 26.0; // translateY -(s-1)*26
pub const SIGMA: f32 = 54.0;
/// how much icons grow under the cursor (0.26 = +26 %; the customization panel's "/dock/magnify")
static MAG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3E851EB8); // 0.26f32
pub fn set_magnify(m: f32) { MAG.store(m.clamp(0.0, 0.6).to_bits(), std::sync::atomic::Ordering::Relaxed); }
fn mag() -> f32 { f32::from_bits(MAG.load(std::sync::atomic::Ordering::Relaxed)) }
pub const BUMP: f32 = 7.0; // the swell's height
pub const STEP: f32 = 3.0; // outline sampling, as tray.js
pub const ABOVE: f32 = 56.0; // above the pill: magnified icons (+18), the swell (+7) and the hover label
pub const SIDE: f32 = 40.0; // beside it: neighbours spread and the pill widens while hovered

/// One element of the pill: its width (DIPs) and whether it grows under the cursor (tray.css `.mag`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub w: f32,
    pub mag: bool,
}

/// Window-relative layout of the pill at rest, physical pixels.
#[derive(Debug, PartialEq)]
pub struct Layout {
    pub win_w: i32,
    pub win_h: i32,
    pub pill_x: f32,
    pub pill_y: f32,
    pub pill_w: f32,
    /// slot centres, window x
    pub centers: Vec<f32>,
    pub widths: Vec<f32>,
    pub mags: Vec<bool>,
    pub s: f32,
}

/// `panel` (DIPs) is the room kept above the pill for panels (tray icons, sound) and the widest one: the window never
/// resizes when one opens, its region just grows.
pub fn layout(slots: &[Slot], s: f32, panel: (f32, f32)) -> Layout {
    let inner: f32 = slots.iter().map(|x| x.w).sum::<f32>() + slots.len().saturating_sub(1) as f32 * GAP;
    let pill_w = (PAD_L + inner + PAD_R) * s;
    let win_w = pill_w.max(panel.1 * s) + 2.0 * SIDE * s;
    let pill_x = ((win_w - pill_w) / 2.0).floor();
    let mut x = pill_x + PAD_L * s;
    let mut centers = Vec::with_capacity(slots.len());
    for sl in slots {
        centers.push(x + sl.w * s / 2.0);
        x += (sl.w + GAP) * s;
    }
    Layout {
        win_w: win_w.ceil() as i32,
        win_h: ((panel.0 + ABOVE + PILL_H) * s).ceil() as i32,
        pill_x,
        pill_y: (panel.0 + ABOVE) * s,
        pill_w,
        centers,
        widths: slots.iter().map(|x| x.w * s).collect(),
        mags: slots.iter().map(|x| x.mag).collect(),
        s,
    }
}

/// One frame of the living shape, in pill coordinates (x = 0 at the resting pill's left edge).
pub struct Frame {
    pub scales: Vec<f32>,
    /// how much wider the pill is (sum of every slot's growth)
    pub total: f32,
    pub mids: Vec<f32>,
    pub widths: Vec<f32>,
}

/// tray.js g(x): the swell's height at x, 0..a.
pub fn swell(x: f32, cx: f32, a: f32, s: f32) -> f32 { a * (-(x - cx).powi(2) / (2.0 * (SIGMA * s).powi(2))).exp() }

pub fn frame(l: &Layout, cx: f32, a: f32) -> Frame {
    let mids: Vec<f32> = l.centers.iter().map(|c| c - l.pill_x).collect();
    let scales: Vec<f32> = mids.iter().zip(&l.mags).map(|(&m, &g)| if g { 1.0 + mag() * swell(m, cx, a, l.s) } else { 1.0 }).collect();
    let total = scales.iter().zip(&l.widths).map(|(k, w)| (k - 1.0) * w).sum();
    Frame { scales, total, mids, widths: l.widths.clone() }
}

/// Where resting pill coordinate x lands once each slot has grown by its share: a slot pushes everything right of it by
/// its growth, and points inside it by the matching part. 0 stays 0; the right end moves by `total`.
pub fn displace(x: f32, f: &Frame) -> f32 {
    x + f.mids.iter().zip(&f.scales).zip(&f.widths).map(|((&m, &k), &w)| (k - 1.0) * w * ((x - (m - w / 2.0)) / w).clamp(0.0, 1.0)).sum::<f32>()
}

/// Space above the pill's body inside the outline's box: room for the swell.
pub fn top_room(s: f32) -> f32 { (BUMP + 2.0) * s }

/// tray.js drawShape: the capsule's outline with the swell on its top edge, fading into the rounded ends.
/// Points are relative to a box `top_room` taller than the pill; width = pill_w + total. Closed polygon, clockwise.
pub fn outline(l: &Layout, f: &Frame, cx: f32, a: f32) -> Vec<(f32, f32)> {
    let s = l.s;
    let (w, h) = (l.pill_w + f.total, PILL_H * s);
    let (r, top) = (h / 2.0, top_room(s));
    let round = |x: f32| {
        if x < r {
            r - (r * r - (r - x).powi(2)).max(0.0).sqrt()
        } else if x > w - r {
            r - (r * r - (x - w + r).powi(2)).max(0.0).sqrt()
        } else {
            0.0
        }
    };
    let mut xs: Vec<f32> = (0..).map(|i| i as f32 * STEP * s).take_while(|&x| x < l.pill_w).collect();
    xs.push(l.pill_w);
    let mut pts: Vec<(f32, f32)> = xs
        .iter()
        .map(|&x| {
            let px = displace(x, f);
            (px, top + round(px) - BUMP * s * swell(x, cx, a, s) * (px.min(w - px) / r).min(1.0))
        })
        .collect();
    pts.extend(xs.iter().rev().map(|&x| {
        let px = displace(x, f);
        (px, top + h - round(px))
    }));
    pts
}

/// Index of the slot drawn under window x, given the drawn centres and half-widths.
pub fn slot_at(hit: &[(f32, f32)], x: f32) -> Option<usize> {
    hit.iter().position(|&(c, half)| (x - c).abs() <= half)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots(n: usize) -> Vec<Slot> {
        // start + apps (mag) then a utility group as the real pill: sep, icons, clock, battery chips
        let mut v = vec![Slot { w: 44.0, mag: true }; n];
        v.extend([Slot { w: 13.0, mag: false }, Slot { w: 34.0, mag: false }, Slot { w: 34.0, mag: false }, Slot { w: 80.0, mag: false }, Slot { w: 34.0, mag: false }]);
        v
    }

    #[test]
    fn layout_places_every_slot_inside_the_pill() {
        for s in [1.0, 1.25, 1.5, 2.0] {
            for n in [1, 4, 12] {
                let sl = slots(n);
                let l = layout(&sl, s, (300.0, 300.0));
                let first = l.centers[0] - l.widths[0] / 2.0;
                let last = l.centers.last().unwrap() + l.widths.last().unwrap() / 2.0;
                assert!((first - (l.pill_x + PAD_L * s)).abs() < 0.01 && (l.pill_x + l.pill_w - PAD_R * s - last).abs() < 0.01, "padding ({n} at {s})");
                assert!(l.pill_x >= SIDE * s - 0.5 && l.pill_x + l.pill_w <= l.win_w as f32 - SIDE * s + 1.0, "room beside the pill ({n} at {s})");
                let f = frame(&l, l.centers[n / 2] - l.pill_x, 1.0);
                assert!(f.total / 2.0 <= SIDE * s, "fully magnified, the widened pill fits ({n} at {s}): {}", f.total);
                assert!(top_room(s) <= ABOVE * s && l.pill_y + PILL_H * s <= l.win_h as f32 + 0.5);
                assert!(f.scales.iter().zip(&l.mags).all(|(&k, &m)| m || k == 1.0), "only .mag slots grow");
            }
        }
    }

    #[test]
    fn outline_is_the_capsule_at_rest_and_swells_smoothly() {
        let l = layout(&slots(5), 1.0, (0.0, 0.0));
        let cx = l.centers[2] - l.pill_x;
        let rest = outline(&l, &frame(&l, cx, 0.0), cx, 0.0);
        let n = rest.len() / 2;
        let top = top_room(1.0);
        let r = PILL_H / 2.0;
        assert!(rest[..n].iter().all(|&(x, y)| y >= top - 0.01 && (x < r || x > l.pill_w - r || (y - top).abs() < 0.01)), "flat top at rest");
        let f = frame(&l, cx, 1.0);
        let up = outline(&l, &f, cx, 1.0);
        let peak = up[..n].iter().map(|p| p.1).fold(f32::MAX, f32::min);
        assert!((top - peak - BUMP).abs() < 0.3, "peak rises by BUMP: {}", top - peak);
        assert!(up[..n].windows(2).all(|w| w[1].0 >= w[0].0), "x never folds back");
        let w = l.pill_w + f.total; // the rounded ends are steep by nature: check the swell's stretch
        assert!(up[..n].windows(2).filter(|p| p[0].0 >= r && p[1].0 <= w - r).all(|p| (p[1].1 - p[0].1).abs() < 1.5), "no kinks along the top edge");
        assert!((up[n - 1].0 - w).abs() < 0.01, "right end at the widened width");
        assert!(up[n..].iter().all(|&(_, y)| y <= top + PILL_H + 0.01), "bottom edge never moves down");
    }

    #[test]
    fn displaced_centres_keep_order_and_the_hovered_slot_stays_put() {
        let l = layout(&slots(7), 1.25, (0.0, 0.0));
        let f = frame(&l, l.centers[3] - l.pill_x, 1.0);
        let xs: Vec<f32> = f.mids.iter().map(|&m| displace(m, &f)).collect();
        assert!(xs.windows(2).all(|w| w[1] > w[0]));
        assert!((displace(l.pill_w, &f) - (l.pill_w + f.total)).abs() < 0.01);
        let left_growth: f32 = (0..3).map(|i| (f.scales[i] - 1.0) * f.widths[i]).sum::<f32>() + (f.scales[3] - 1.0) * f.widths[3] / 2.0;
        assert!((xs[3] - f.mids[3] - left_growth).abs() < 0.01);
    }

    #[test]
    fn click_maps_to_the_slot_under_it() {
        let hit = [(100.0, 22.0), (146.0, 22.0), (190.0, 17.0)];
        assert_eq!(slot_at(&hit, 150.0), Some(1));
        assert_eq!(slot_at(&hit, 206.0), Some(2));
        assert_eq!(slot_at(&hit, 60.0), None);
    }
}
