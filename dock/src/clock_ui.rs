//! The clock's panel (2026-12-23): the time, the month with the days that have a reminder in the notes, what is coming, and
//! a timer that counts down in the dock itself. A click on the clock opens it; the right button, Windows' notifications.
use super::*;
use notes::note_text as nt;
use crate::when;
use digits::Digits;

const W: f32 = 304.0;
const CELL: f32 = 28.0;
const TIMERS: [(&str, u32); 4] = [("5 min", 300), ("10 min", 600), ("25 min", 1500), ("1 h", 3600)];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ClockHit { Month(i64), Day(i64), Note(isize), New(i64), Start(u32), More, Stop, Notif }

/// ends at this time (ms since 1970), of so many ms
#[derive(Clone, Copy)]
struct Timer { end: i64, total: i64 }

#[derive(Default)]
pub(super) struct Cal {
    /// months away from this one, and which way the new page comes in
    month: i64,
    slide: f32,
    day: Option<i64>,
    timer: Option<Timer>,
    big: Option<Digits>,
    left: Option<(Digits, SpriteVisual)>,
}

fn unix() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64) }
fn timer_file() -> std::path::PathBuf { std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".omega\timer.txt") }
/// 65_000 -> "1:05": what is left, the second not over yet counted
fn mmss(left: i64) -> String {
    let s = (left + 999).max(0) / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}
fn spent(total: i64) -> String {
    let m = total / 60_000;
    match m { 60 => "1 hora".into(), m if m % 60 == 0 => format!("{} horas", m / 60), 1 => "1 minuto".into(), m => format!("{m} minutos") }
}
/// the first of the month `off` months from `today`'s, and how many days it has
fn month(today: i64, off: i64) -> (i64, i64) {
    let (y, m, _) = when::civil(today);
    let k = y * 12 + m - 1 + off;
    let first = |k: i64| when::days(k.div_euclid(12), k.rem_euclid(12) + 1, 1);
    (first(k), first(k + 1) - first(k))
}

impl Dock {
    // ---------- the dock's clock ----------

    pub(super) fn clock_text(&self) -> (String, String) {
        let t = when::now();
        let (y, m, d) = when::civil(when::day_of(t));
        let under = match self.cal.timer { Some(k) => format!("Timer {}", mmss(k.end - unix())), None => format!("{d:02}/{m:02}/{y}") };
        (when::clock(t), under)
    }
    /// The time over the date in the clock's slot: its digits roll.
    pub(super) fn paint_clock(&mut self, i: usize) -> Result<()> {
        let (s, c) = (self.s, self.c.clone());
        let w = self.slot(&Kind::Clock).w * s;
        let still = self.perf || self.calm;
        let it = &mut self.items[i];
        if it.digits.is_none() {
            let d = Digits::new(&c, 13.0, TEXT)?;
            it.vis.Children()?.InsertAtTop(&d.vis)?;
            it.digits = Some(d);
        }
        let Some(d) = &mut it.digits else { return Ok(()) };
        d.set(&self.gfx, &c, s, &self.clock.0, true, still)?;
        d.vis.SetOffset(v3((w - 10.0 * s - d.w).round(), (6.0 * s).round()))
    }

    // ---------- the timer ----------

    /// one that was running when the dock last closed (an update, a restart) goes on
    pub(super) fn timer_load(&mut self) {
        let t = std::fs::read_to_string(timer_file()).unwrap_or_default();
        if let Some((e, n)) = t.trim().split_once(' ').and_then(|(e, n)| Some((e.parse().ok()?, n.parse().ok()?))) {
            self.cal.timer = Some(Timer { end: e, total: n });
            self.timer_tick();
        }
    }
    fn timer_set(&mut self, t: Option<Timer>) {
        self.cal.timer = t;
        match t { Some(t) => { let _ = std::fs::write(timer_file(), format!("{} {}", t.end, t.total)); } None => { let _ = std::fs::remove_file(timer_file()); } }
        if t.is_some() { self.timer_tick(); } else { unsafe { let _ = KillTimer(self.hwnd, T_TIMER); } self.clock_show(); }
        if self.panel_is(PanelKind::Clock) { self.panel_rebuild(PanelKind::Clock); }
    }
    /// Each second while the dock is up; hidden, only at the end.
    pub(super) fn timer_tick(&mut self) {
        let Some(t) = self.cal.timer else { return };
        let left = t.end - unix();
        if left <= 0 {
            self.timer_set(None);
            let late = if left < -60_000 { " Isso foi enquanto o computador estava desligado." } else { "" };
            self.send(&format!("toast O timer terminou\t{} já passaram.{late}", spent(t.total)));
            if self.game || self.fullscreen { return; }
            self.reveal_now();
            unsafe { SetTimer(self.hwnd, T_CONCEAL, 5000, None); }
            if let Some(i) = self.items.iter().position(|it| it.kind == Kind::Clock) { self.bounce(i); }
            return;
        }
        self.clock_show();
        let _ = self.timer_draw();
        let wait = if self.hide.to == 0.0 { left % 1000 + 5 } else { left + 5 };
        unsafe { SetTimer(self.hwnd, T_TIMER, wait as u32, None); }
    }
    fn timer_draw(&mut self) -> Result<()> {
        let (Some(t), true, still) = (self.cal.timer, self.panel_is(PanelKind::Clock), self.perf || self.calm) else { return Ok(()) };
        let (left, s) = (t.end - unix(), self.s);
        let Some((d, bar)) = &mut self.cal.left else { return Ok(()) };
        d.set(&self.gfx, &self.c, s, &mmss(left), false, still)?;
        let w = (W - 40.0) * s;
        fade(&self.c, bar, h!("Size.X"), w * (left - 1000).max(0) as f32 / t.total.max(1) as f32, if still { 1 } else { 1000 })
    }
    /// the clock's slot alone; everything only when its width changed
    pub(super) fn clock_show(&mut self) {
        let text = self.clock_text();
        if text == self.clock { return; }
        let was = self.slot(&Kind::Clock).w;
        self.clock = text;
        if self.slot(&Kind::Clock).w != was { self.refresh(); return; }
        if let Some(i) = self.items.iter().position(|it| it.kind == Kind::Clock) { let _ = self.paint(i); }
    }

    // ---------- the panel ----------

    pub(super) fn clock_panel(&mut self) {
        (self.cal.month, self.cal.day, self.cal.slide) = (0, None, 0.0);
        self.toggle_panel(PanelKind::Clock);
        self.sync_reveal();
    }
    /// a minute later: its time rolls, and a new day (or a reminder that rang) draws it again
    pub(super) fn clock_panel_tick(&mut self, day: bool) {
        if !self.panel_is(PanelKind::Clock) { return; }
        if day { self.panel_rebuild(PanelKind::Clock); return; }
        let (time, still) = (self.clock.0.clone(), self.perf || self.calm);
        if let Some(d) = &mut self.cal.big { let _ = d.set(&self.gfx, &self.c, self.s, &time, true, still); }
    }
    pub(super) fn clock_month(&mut self, by: i64) {
        self.cal.month = if by == 0 { 0 } else { self.cal.month + by };
        self.cal.slide = by.signum() as f32;
        self.panel_rebuild(PanelKind::Clock);
        self.cal.slide = 0.0;
    }
    pub(super) fn clock_click(&mut self, hit: ClockHit) {
        match hit {
            ClockHit::Month(by) => self.clock_month(by),
            ClockHit::Day(d) => { self.cal.day = if self.cal.day == Some(d) { None } else { Some(d) }; self.panel_rebuild(PanelKind::Clock); }
            ClockHit::Note(h) => { self.close_panel(); self.note_go(h); }
            ClockHit::New(at) => {
                self.close_panel();
                let (t, _) = nt::set_bell(&[], 0, at, when::now());
                self.note_with(None, t);
            }
            ClockHit::Start(s) => { let total = s as i64 * 1000; self.timer_set(Some(Timer { end: unix() + total, total })); }
            ClockHit::More => if let Some(t) = self.cal.timer { self.timer_set(Some(Timer { end: t.end + 300_000, total: t.total + 300_000 })); },
            ClockHit::Stop => self.timer_set(None),
            ClockHit::Notif => { self.close_panel(); self.send("notif"); }
        }
    }

    pub(super) fn clock_build(&mut self, vis: &ContainerVisual, hits: &mut Vec<PanelHits>) -> Result<(f32, f32)> {
        let (s, c) = (self.s, self.c.clone());
        let now = when::now();
        let today = when::day_of(now);
        let still = self.perf || self.calm;
        let add = |to: &ContainerVisual, v: &Visual, x: f32, y: f32| -> Result<()> { v.SetOffset(v3((x * s).round(), (y * s).round()))?; to.Children()?.InsertAtTop(v) };
        let block = |to: &ContainerVisual, col: Rgba, x: f32, y: f32, w: f32, h: f32, r: f32| -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            solid(&c, &v, col, (w * s).round(), (h * s).round(), r * s)?;
            add(to, &v.cast()?, x, y)?;
            Ok(v)
        };
        let light = |to: &ContainerVisual, x: f32, y: f32, w: f32, h: f32, r: f32| -> Result<SpriteVisual> { let v = block(to, Rgba(255, 255, 255, 0.10), x, y, w, h, r)?; v.SetOpacity(0.0)?; Ok(v) };
        let area = |x: f32, y: f32, w: f32, h: f32| (x * s, y * s, w * s, h * s);
        let write = |gfx: &Gfx, to: &ContainerVisual, x: f32, y: f32, w: f32, h: f32, align: i8, lines: &[Line]| -> Result<()> {
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(&gfx.text_brush(&c, (w * s) as u32, (h * s).ceil() as u32, s, align, lines)?)?;
            v.SetSize(v2((w * s).floor(), (h * s).ceil()))?;
            add(to, &v.cast()?, x, y)
        };

        // the time, large, and the day in words
        let mut big = Digits::new(&c, 38.0, TEXT)?;
        big.set(&self.gfx, &c, s, &when::clock(now), true, true)?;
        add(vis, &big.vis.cast()?, 19.0, 12.0)?;
        self.cal.big = Some(big);
        let (_, m, d) = when::civil(today);
        let week = when::WEEK[when::weekday(today)];
        let week = if (1..=5).contains(&when::weekday(today)) { format!("{week}-feira") } else { week.to_owned() };
        write(&self.gfx, vis, 20.0, 64.0, W - 40.0, 19.0, -1, &[Line { text: &format!("{week}, {d} de {}", when::MONTHS[m as usize - 1]), size: 12.5, bold: false, color: TEXT2, top: 0.0 }])?;
        let glow = light(vis, W - 50.0, 16.0, 34.0, 34.0, 17.0)?;
        if let Some(b) = self.svg("aj-bell", 18.0, TEXT2) { let v = c.CreateSpriteVisual()?; v.SetBrush(&b)?; v.SetSize(v2(18.0 * s, 18.0 * s))?; add(vis, &v.cast()?, W - 42.0, 24.0)?; }
        hits.push((area(W - 50.0, 16.0, 34.0, 34.0), PanelHit::Clock(ClockHit::Notif), Some(glow)));

        // the month
        let notes = crate::settings::flag("/dock/show_notes", false);
        let bells = if notes { self.notes_bells() } else { vec![] };
        let (first, len) = month(today, self.cal.month);
        let (y, m, _) = when::civil(first);
        let glow = light(vis, 12.0, 90.0, 190.0, 28.0, 10.0)?;
        write(&self.gfx, vis, 20.0, 95.0, 180.0, 20.0, -1, &[Line { text: &format!("{} de {y}", when::MONTHS[m as usize - 1]), size: 13.0, bold: true, color: TEXT, top: 0.0 }])?;
        if self.cal.month != 0 { hits.push((area(12.0, 90.0, 190.0, 28.0), PanelHit::Clock(ClockHit::Month(0)), Some(glow))); }
        for (x, icon, by) in [(W - 82.0, "chevron-left", -1), (W - 46.0, "chevron", 1)] {
            let glow = light(vis, x, 89.0, 30.0, 30.0, 15.0)?;
            if let Some(b) = self.svg(icon, 14.0, TEXT2) { let v = c.CreateSpriteVisual()?; v.SetBrush(&b)?; v.SetSize(v2(14.0 * s, 14.0 * s))?; add(vis, &v.cast()?, x + 8.0, 97.0)?; }
            hits.push((area(x, 89.0, 30.0, 30.0), PanelHit::Clock(ClockHit::Month(by)), Some(glow)));
        }
        let cw = (W - 32.0) / 7.0;
        let grid = c.CreateContainerVisual()?;
        vis.Children()?.InsertAtTop(&grid)?;
        let lead = when::weekday(first) as i64;
        let weeks = (lead + len + 6) / 7;
        const TOP: f32 = 142.0;
        for k in 0..weeks * 7 {
            let day = first - lead + k;
            let (x, y) = (16.0 + (k % 7) as f32 * cw, TOP + (k / 7) as f32 * CELL);
            let cx = x + cw / 2.0;
            if day == today { block(&grid, BLUE, cx - 13.0, y + 1.0, 26.0, 26.0, 13.0)?; }
            else if self.cal.day == Some(day) { block(&grid, Rgba(255, 255, 255, 0.18), cx - 13.0, y + 1.0, 26.0, 26.0, 13.0)?; }
            if notes {
                let glow = light(&grid, cx - 13.0, y + 1.0, 26.0, 26.0, 13.0)?;
                hits.push((area(x, y, cw, CELL), PanelHit::Clock(ClockHit::Day(day)), Some(glow)));
            }
        }
        for col in 0..7i64 {
            // a column is one drawing: 7 for the page, not 42
            let days: Vec<(String, bool, Rgba)> = (0..weeks).map(|r| {
                let day = first - lead + r * 7 + col;
                let inside = (first..first + len).contains(&day);
                (when::civil(day).2.to_string(), day == today, if day == today { Rgba(255, 255, 255, 1.0) } else if !inside { Rgba(255, 255, 255, 0.24) } else if col % 6 == 0 { TEXT2 } else { TEXT })
            }).collect();
            let mut lines = vec![Line { text: &["D", "S", "T", "Q", "Q", "S", "S"][col as usize], size: 10.5, bold: true, color: gfx::TEXT3, top: 0.0 }];
            lines.extend(days.iter().enumerate().map(|(r, (t, bold, color))| Line { text: t, size: 12.5, bold: *bold, color: *color, top: 24.0 + r as f32 * CELL }));
            write(&self.gfx, &grid, 16.0 + col as f32 * cw, TOP - 19.0, cw, 20.0 + weeks as f32 * CELL, 0, &lines)?;
        }
        let page = first - lead..first - lead + weeks * 7;
        let mut marked: Vec<i64> = bells.iter().map(|b| when::day_of(b.0)).filter(|d| page.contains(d)).collect();
        marked.dedup();
        for d in marked {
            let k = d - page.start;
            block(&grid, if d == today { Rgba(255, 255, 255, 1.0) } else { gfx::AMBER }, 16.0 + ((k % 7) as f32 + 0.5) * cw - 2.0, TOP + (k / 7) as f32 * CELL + 21.5, 4.0, 4.0, 2.0)?;
        }
        if self.cal.slide != 0.0 && !still {
            let ease = c.CreateCubicBezierEasingFunction(v2(0.2, 0.8), v2(0.2, 1.0))?;
            for (prop, from, to) in [(h!("Offset.X"), self.cal.slide * 26.0 * s, 0.0), (h!("Opacity"), 0.0, 1.0)] {
                let a = c.CreateScalarKeyFrameAnimation()?;
                a.InsertKeyFrame(0.0, from)?;
                a.InsertKeyFrameWithEasingFunction(1.0, to, &ease)?;
                a.SetDuration(ms(300))?;
                grid.StartAnimation(prop, &a)?;
            }
        }
        let mut y = TOP + weeks as f32 * CELL + 6.0;

        // what is written down for that day, or what comes next
        let w = W * s;
        let shown: Vec<_> = bells.iter().filter(|b| match self.cal.day { Some(d) => when::day_of(b.0) == d, None => b.0 > now }).take(2).cloned().collect();
        for (at, said, hwnd) in shown {
            let icon = self.svg("aj-bell", 16.0, if at > now { gfx::AMBER } else { gfx::TEXT3 });
            let text = format!("{} · {said}", if self.cal.day.is_some() { when::clock(at) } else { when::say(at, now) });
            let row = self.panel_row(vis, y * s, w, icon, &text, false)?;
            hits.push((row.0, PanelHit::Clock(ClockHit::Note(hwnd)), Some(row.1)));
            y += 36.0;
        }
        if let Some(d) = self.cal.day.filter(|&d| d >= today) {
            let at = if d == today { now + 60 } else { when::at(d, 9, 0) };
            let icon = self.svg("plus", 16.0, TEXT2);
            let row = self.panel_row(vis, y * s, w, icon, &format!("Novo lembrete · {}", when::say(at, now)), false)?;
            hits.push((row.0, PanelHit::Clock(ClockHit::New(at)), Some(row.1)));
            y += 36.0;
        }

        // the timer
        y += 4.0;
        block(vis, Rgba(255, 255, 255, 0.08), 20.0, y, W - 40.0, 1.0, 0.0)?;
        y += 9.0;
        let mut pill = |gfx: &Gfx, x: f32, w: f32, text: &str, hit: ClockHit| -> Result<()> {
            block(vis, Rgba(255, 255, 255, 0.10), x, y, w, 28.0, 14.0)?;
            let glow = light(vis, x, y, w, 28.0, 14.0)?;
            write(gfx, vis, x, y + 6.0, w, 18.0, 0, &[Line { text, size: 12.0, bold: false, color: TEXT, top: 0.0 }])?;
            hits.push((area(x, y, w, 28.0), PanelHit::Clock(hit), Some(glow)));
            Ok(())
        };
        self.cal.left = None;
        match self.cal.timer {
            None => {
                let mut x = 66.0;
                for (text, secs) in TIMERS { pill(&self.gfx, x, 51.0, text, ClockHit::Start(secs))?; x += 55.0; }
                write(&self.gfx, vis, 20.0, y + 6.0, 44.0, 18.0, -1, &[Line { text: "Timer", size: 12.0, bold: false, color: TEXT2, top: 0.0 }])?;
                y += 28.0;
            }
            Some(_) => {
                pill(&self.gfx, W - 154.0, 64.0, "+5 min", ClockHit::More)?;
                pill(&self.gfx, W - 84.0, 64.0, "Parar", ClockHit::Stop)?;
                let d = Digits::new(&c, 21.0, TEXT)?;
                add(vis, &d.vis.cast()?, 20.0, y)?;
                y += 36.0;
                block(vis, Rgba(255, 255, 255, 0.12), 20.0, y, W - 40.0, 3.0, 1.5)?;
                let bar = c.CreateSpriteVisual()?;
                bar.SetBrush(&c.CreateColorBrushWithColor(BLUE.ui())?)?;
                bar.SetSize(v2(0.0, 3.0 * s))?;
                add(vis, &bar.cast()?, 20.0, y)?;
                self.cal.left = Some((d, bar));
                y += 3.0;
            }
        }
        Ok((w, (y + 14.0) * s))
    }
    /// once it is the panel in place: the countdown's first drawing
    pub(super) fn clock_built(&mut self) -> Result<()> {
        let (Some(t), Some((d, bar))) = (self.cal.timer, &mut self.cal.left) else { return Ok(()) };
        let left = t.end - unix();
        d.set(&self.gfx, &self.c, self.s, &mmss(left), false, true)?;
        bar.SetSize(v2((W - 40.0) * self.s * left.max(0) as f32 / t.total.max(1) as f32, 3.0 * self.s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn months_and_what_is_left() {
        let today = when::days(2026, 12, 23);
        assert_eq!(month(today, 0), (when::days(2026, 12, 1), 31));
        assert_eq!(month(today, 2), (when::days(2027, 2, 1), 28));
        assert_eq!(month(today, -12), (when::days(2025, 12, 1), 31));
        assert_eq!((mmss(1500_000), mmss(999), mmss(0), mmss(3_661_000)), ("25:00".into(), "0:01".into(), "0:00".into(), "1:01:01".into()));
        assert_eq!((spent(60_000), spent(3_600_000), spent(1_800_000), spent(7_200_000)), ("1 minuto".into(), "1 hora".into(), "30 minutos".into(), "2 horas".into()));
    }
}
