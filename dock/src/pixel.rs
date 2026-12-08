//! A tiny pixel-art canvas: frames are drawn at art resolution (one cell = one "pixel") and blown up by the compositor
//! as a grid of compositor cells (anim::PixelGrid), so motion moves in whole pixels like hand-made sprite animation.
//! Shared by the Claude mascot (clawd.rs) and the "Modo Omega" pill (omega.rs). 12 frames per second, and only while
//! something is shown.

/// ARGB, not premultiplied (0 alpha = empty)
pub type C = u32;
pub const NONE: C = 0;
pub const CLAY: C = 0xFFD97757; // Claude's orange
pub const CLAY_DARK: C = 0xFFB85F42;
pub const KRAFT: C = 0xFFD4A27F;
pub const IVORY: C = 0xFFF0EEE6;
pub const INK: C = 0xFF1F1A18;
pub const SLATE: C = 0xFF5A5A60;
pub const SCREEN: C = 0xFF16161A;
pub const DECK: C = 0xFF8E8E93;
pub const PAPER_LINE: C = 0xFF9A948C;
pub const GREEN: C = 0xFF4CC38A;
pub const AMBER: C = 0xFFFFB020;
pub const SKY: C = 0xFF5AA9FF;
pub const BLUE: C = 0xFF3884FC; // the user's blue
pub const WHITE: C = 0xFFF5F5F7;
pub const FRAME_MS: u32 = 83; // 12 fps

pub struct Canvas { pub w: i32, pub h: i32, pub px: Vec<C> }

impl Canvas {
    pub fn new(w: i32, h: i32) -> Canvas { Canvas { w, h, px: vec![NONE; (w * h) as usize] } }
    pub fn clear(&mut self) { self.px.fill(NONE); }
    pub fn set(&mut self, x: i32, y: i32, c: C) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h && c != NONE { self.px[(y * self.w + x) as usize] = c; }
    }
    #[cfg(test)]
    pub fn get(&self, x: i32, y: i32) -> C { if x >= 0 && y >= 0 && x < self.w && y < self.h { self.px[(y * self.w + x) as usize] } else { NONE } }
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: C) {
        for yy in y..y + h { for xx in x..x + w { self.set(xx, yy, c); } }
    }
    pub fn outline(&mut self, x: i32, y: i32, w: i32, h: i32, c: C) {
        self.rect(x, y, w, 1, c);
        self.rect(x, y + h - 1, w, 1, c);
        self.rect(x, y, 1, h, c);
        self.rect(x + w - 1, y, 1, h, c);
    }
    /// rows of characters; `pal` maps a character to a colour ('.' and ' ' are always empty)
    pub fn sprite(&mut self, x: i32, y: i32, rows: &[&str], pal: impl Fn(char) -> C) {
        for (j, r) in rows.iter().enumerate() {
            for (i, ch) in r.chars().enumerate() {
                if ch != '.' && ch != ' ' { self.set(x + i as i32, y + j as i32, pal(ch)); }
            }
        }
    }
    /// clears everything outside columns x0..x1 (a growing / shrinking frame)
    pub fn keep_cols(&mut self, x0: i32, x1: i32) {
        for y in 0..self.h { for x in 0..self.w { if x < x0 || x >= x1 { self.px[(y * self.w + x) as usize] = NONE; } } }
    }
    /// pixel font, 5 rows tall; returns the width drawn
    pub fn text(&mut self, x: i32, y: i32, s: &str, c: C) -> i32 {
        let mut cx = x;
        for ch in s.chars() {
            let g = glyph(ch);
            self.sprite(cx, y, g, |_| c);
            cx += g.first().map_or(2, |r| r.len() as i32) + 1;
        }
        cx - x - 1
    }
}

/// the letters the animations use (3x5, M and the check are 5 wide)
pub fn glyph(c: char) -> &'static [&'static str] {
    match c {
        'M' => &["#...#", "##.##", "#.#.#", "#...#", "#...#"],
        'O' => &["###", "#.#", "#.#", "#.#", "###"],
        'D' => &["##.", "#.#", "#.#", "#.#", "##."],
        'E' => &["###", "#..", "##.", "#..", "###"],
        'G' => &["###", "#..", "#.#", "#.#", "###"],
        'A' => &[".#.", "#.#", "###", "#.#", "#.#"],
        'R' => &["##.", "#.#", "##.", "#.#", "#.#"],
        '+' => &["...", ".#.", "###", ".#.", "..."],
        '!' => &["#", "#", "#", ".", "#"],
        '?' => &["##.", "..#", ".#.", "...", ".#."],
        '>' => &["#..", ".#.", "..#", ".#.", "#.."],
        '_' => &["...", "...", "...", "...", "###"],
        'V' => &["....#", "...#.", "#.#..", ".#...", "....."], // a check mark
        _ => &["..", "..", "..", "..", ".."],
    }
}

/// eased progress of `t` through [a, b] (0 before, 1 after)
pub fn prog(t: f32, a: f32, b: f32) -> f32 { ((t - a) / (b - a).max(1e-3)).clamp(0.0, 1.0) }
pub fn ease_out(p: f32) -> f32 { 1.0 - (1.0 - p).powi(3) }
pub fn ease_in(p: f32) -> f32 { p * p * p }
pub fn ease_io(p: f32) -> f32 { if p < 0.5 { 4.0 * p * p * p } else { 1.0 - (-2.0 * p + 2.0).powi(3) / 2.0 } }
pub fn lerp(a: f32, b: f32, p: f32) -> i32 { (a + (b - a) * p).round() as i32 }
/// a little jump: 0 at the ends, `-h` at the middle
pub fn hop(p: f32, h: f32) -> i32 { (-(4.0 * p * (1.0 - p)) * h).round() as i32 }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canvas_clips() {
        let mut c = Canvas::new(4, 2);
        c.rect(-1, -1, 3, 2, 0x80FF0000);
        c.set(9, 9, WHITE);
        assert_eq!(c.get(0, 0), 0x80FF0000);
        assert_eq!(c.get(2, 0), NONE);
    }
    #[test]
    fn easing_ends() {
        assert_eq!((prog(-1.0, 0.0, 1.0), prog(2.0, 0.0, 1.0)), (0.0, 1.0));
        assert_eq!((hop(0.0, 5.0), hop(0.5, 5.0), hop(1.0, 5.0)), (0, -5, 0));
        assert!((ease_io(0.5) - 0.5).abs() < 1e-4);
    }
}

/// Contact sheets of animation frames for looking at them (cargo test -- --ignored sheet): frames side by side, scaled,
/// written as BMP to %TEMP%\omega-frames.
#[cfg(test)]
pub fn sheet(name: &str, frames: &[Canvas], cols: usize, scale: i32) {
    let (fw, fh) = (frames[0].w * scale + 4, frames[0].h * scale + 4);
    let rows = frames.len().div_ceil(cols) as i32;
    let (w, h) = (fw * cols as i32, fh * rows);
    let mut px = vec![0xFF303036u32; (w * h) as usize];
    for (n, f) in frames.iter().enumerate() {
        let (ox, oy) = ((n % cols) as i32 * fw + 2, (n / cols) as i32 * fh + 2);
        for y in 0..f.h * scale { for x in 0..f.w * scale {
            let c = f.get(x / scale, y / scale);
            let bg = 0xFF202024u32;
            let a = c >> 24;
            let mix = |sh: u32| (((c >> sh) & 0xFF) * a + ((bg >> sh) & 0xFF) * (255 - a)) / 255;
            px[((oy + y) * w + ox + x) as usize] = 0xFF000000 | (mix(16) << 16) | (mix(8) << 8) | mix(0);
        } }
    }
    let mut b: Vec<u8> = vec![];
    let size = 54 + w * h * 4;
    b.extend(b"BM"); b.extend((size as u32).to_le_bytes()); b.extend([0u8; 4]); b.extend(54u32.to_le_bytes());
    b.extend(40u32.to_le_bytes()); b.extend(w.to_le_bytes()); b.extend((-h).to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(32u16.to_le_bytes());
    b.extend([0u8; 24]);
    for c in px { b.extend(c.to_le_bytes()); }
    let dir = std::env::temp_dir().join("omega-frames");
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(dir.join(format!("{name}.bmp")), b).unwrap();
}
