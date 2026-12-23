//! Notes floating on the screen (2026-12-21: "notas que você consegue deixar flutuando na tela, com a ID do Deck, aonde
//! você pode escrever, ou fazer listas... você pode mover eles pela tela, de forma fluida"; made over 2026-12-22: "ta
//! crua... melhore também o design"). Optional: the Ajustes' "Notas na tela" puts a button among the dock's own; it shows
//! and hides them all, its right-click lists them (and the ones thrown away), its middle click makes a new one.
//! Each note is its own small window of the dock's glass, tinted by its colour, its outline lit while written in:
//! - the first line is its title; to-dos ("[] "), bullets ("- ") and numbers ("1. ") carry on with Enter; bold, italic,
//!   underline and highlighter; web addresses, e-mails and paths open with a click; "@15:30" or "@amanhã 9h" becomes a
//!   reminder, "12*3=" its answer, "total=" the sum of the lines above (the text's own rules: note_text.rs);
//! - the top bar's buttons show only under the mouse or while writing, and change with what is being done: a palette
//!   for the colour, the styles while text is selected, "mais" for the rest. The foot says what the one under the
//!   mouse does, or how much of the list is done;
//! - moved by its top bar (drawn to the screen's edges and the other notes; not with Shift), sized by any edge, rolled up
//!   to its title by a double click on the bar, on top of the windows or behind them;
//! - thrown away in one click: a strip with "Desfazer" stays for a moment, and the note 30 days in the button's menu.
//! Win+Alt+N makes one from anywhere. A reminder due brings its note up, lit, with a Windows notification.
//! Kept in %USERPROFILE%\.omega\notes.json, with yesterday's beside it; hidden while a game or anything full screen is in
//! front.
use super::*;
#[path = "note_text.rs"]
pub(super) mod note_text;
use note_text::{self as nt, Ch, BOLD, ITALIC, MARK, UNDER};
use serde_json::{json, Value};
use crate::when;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetDoubleClickTime, SetFocus, VK_MENU};

const HEAD: f32 = 36.0;
const FOOT: f32 = 26.0;
const PAD: f32 = 16.0;
const FONT: f32 = 14.0;
const TITLE: f32 = 18.0;
const MIN_W: f32 = 232.0;
const MIN_H: f32 = 150.0;
/// how far from an edge the mouse takes hold of it to resize
const EDGE: f32 = 6.0;
const RADIUS: f32 = 18.0;
/// a button of the top bar
const BTN: f32 = 28.0;
/// between notes, and from the screen's edges
const GAP: f32 = 12.0;
/// the notes thrown away: how long and how many are kept
const KEEP_MS: u64 = 30 * 86_400_000;
const KEEP: usize = 30;
const COLORS: [(Rgba, &str); 7] = [(Rgba(255, 214, 10, 1.0), "Amarelo"), (Rgba(10, 132, 255, 1.0), "Azul"), (Rgba(48, 209, 88, 1.0), "Verde"), (Rgba(255, 55, 95, 1.0), "Rosa"),
    (Rgba(191, 90, 242, 1.0), "Roxo"), (Rgba(255, 149, 0, 1.0), "Laranja"), (Rgba(152, 152, 157, 1.0), "Grafite")];
const LINK: Rgba = Rgba(100, 180, 255, 1.0);
const T_SAVE: usize = 1;
const T_HIDE: usize = 2;
const T_ROLL: usize = 3;
const T_GONE: usize = 4;
const HINT: &str = "Título\nEscreva aqui. Digite [] para uma lista de tarefas, @15:30 para um lembrete ou 12*3= para a conta.";
/// the bell's choices: what the button says, what it is read as (when.rs), what the foot says of it
const SOON: [(&str, &str, &str); 4] = [("10 min", "10min", "Lembrar em 10 minutos"), ("1 h", "+1h", "Lembrar em 1 hora"), ("19h", "19h", "Lembrar às 19:00"), ("Amanhã", "amanhã", "Lembrar amanhã às 9:00")];

#[derive(Clone, Copy, PartialEq, Debug)]
enum NBtn { Palette, Paint(usize), List, Bullets, New, More, Delete, Style(u8), Copy, Back, Pin, Twin, Sweep, Roll, Undo, Bell, Soon(usize) }
/// what the top bar offers
#[derive(Clone, Copy, PartialEq, Debug)]
enum Bar { Main, Palette, Style, More, Bell, Gone }
/// what the last edit was: letters typed one after another undo together
#[derive(Clone, Copy, PartialEq)]
enum Edit { Typing, Whole }

type Area = (f32, f32, f32, f32);
fn inside(r: &Area, x: f32, y: f32) -> bool { x >= r.0 && x <= r.0 + r.2 && y >= r.1 && y <= r.1 + r.3 }

pub(super) struct Note {
    pub hwnd: HWND,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    ui: Ui,
    text: Vec<Ch>,
    at: usize,
    anchor: usize,
    /// the style for what is typed next, when set by hand with nothing selected
    pen: Option<u8>,
    scroll: f32,
    /// the text's height, laid out
    tall: f32,
    color: usize,
    zoom: f32,
    layout: Option<IDWriteTextLayout>,
    links: Vec<(usize, usize)>,
    undo: Vec<(Vec<Ch>, usize)>,
    redo: Vec<(Vec<Ch>, usize)>,
    typed: Option<Instant>,
    bar: Bar,
    selecting: bool,
    /// the last double click (a third one takes the line), the address pressed, the window's grip while moved
    double: Option<Instant>,
    pressed: Option<usize>,
    grip: Option<(i32, i32)>,
    focused: bool,
    hot: bool,
    over: Option<NBtn>,
    shown: bool,
    rolled: bool,
    /// on top of the other windows
    pin: bool,
    /// thrown away (when): the strip with "Desfazer"
    gone: Option<u64>,
    /// the box just ticked: it pops as it is drawn
    ticked: Option<usize>,
    /// where it is on screen, at its full height, kept as it moves: saved from here (at exit its window may be gone)
    rect: RECT,
    /// the size it was last drawn for
    built: (i32, i32),
}
/// A note's visuals, made with its window; what changes with size, colour or text is filled in again.
struct Ui {
    clip: CompositionRoundedRectangleGeometry,
    edge: CompositionRoundedRectangleGeometry,
    rim: CompositionSpriteShape,
    rim_vis: ShapeVisual,
    card: ContainerVisual,
    back: ContainerVisual,
    body: ContainerVisual,
    page: ContainerVisual,
    marks: ContainerVisual,
    sel: ContainerVisual,
    text: SpriteVisual,
    surf: Option<(CompositionDrawingSurface, u32, u32)>,
    boxes: ContainerVisual,
    caret: SpriteVisual,
    thumb: SpriteVisual,
    foot: ContainerVisual,
    said: String,
    title: SpriteVisual,
    dot: SpriteVisual,
    bar: ContainerVisual,
    btns: Vec<(Area, NBtn, SpriteVisual)>,
}

fn notes_file() -> std::path::PathBuf { std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".omega\notes.json") }
fn notes_bak() -> std::path::PathBuf { notes_file().with_extension("bak.json") }
/// `text` into `f`, whole or not at all; the one there goes to `bak` first when that is a day old.
fn keep(f: &std::path::Path, bak: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let old = |p: &std::path::Path| p.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_none_or(|d| d.as_secs() > 86_400);
    if f.exists() && old(bak) {
        let new = bak.with_extension("tmp");
        std::fs::write(&new, std::fs::read(f)?)?; // not a copy: that would keep the original's date
        std::fs::rename(new, bak)?;
    }
    let tmp = f.with_extension("json.tmp");
    let mut o = std::fs::File::create(&tmp)?;
    o.write_all(text.as_bytes())?;
    o.sync_all()?; // a power cut right after the rename left files full of zeros
    drop(o);
    std::fs::rename(tmp, f)
}
/// the clipboard's text as a note takes it
fn clean(t: &[u16]) -> Vec<Ch> { t.iter().filter(|&&c| c != 13 && c != 0).map(|&c| Ch(c, 0)).collect() }
fn next_bell(t: &[Ch]) -> Option<i64> { let now = when::now(); nt::bells(t, now).iter().filter(|b| !b.rung && b.when > now).map(|b| b.when).min() }
fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64) }
fn down(vk: u16) -> bool { unsafe { GetKeyState(vk as i32) < 0 } }
fn cursor() -> POINT { let mut p = POINT::default(); unsafe { let _ = GetCursorPos(&mut p); } p }
fn work_area(r: &RECT) -> (i32, i32, i32, i32) {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { let _ = GetMonitorInfoW(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST), &mut mi); }
    (mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom)
}
/// `prop` eased to `to` by the compositor, starting fast and landing softly
fn glide(c: &Compositor, obj: &impl Interface, prop: &HSTRING, to: Vector3, dur: u32) -> Result<()> {
    let a = c.CreateVector3KeyFrameAnimation()?;
    a.InsertKeyFrameWithEasingFunction(1.0, to, &c.CreateCubicBezierEasingFunction(v2(0.2, 0.9), v2(0.25, 1.0))?)?;
    a.SetDuration(ms(dur.max(1)))?;
    obj.cast::<CompositionObject>()?.StartAnimation(prop, &a)
}

impl Dock {
    // ---------- the dock's button ----------

    /// The button: none yet, the first one; else they all show or hide.
    pub(super) fn notes_button(&mut self) {
        if self.notes.is_empty() { self.notes_load(); }
        if self.notes.is_empty() { self.note_new(None); return; }
        self.notes_shown = !self.notes_shown;
        self.notes_sync();
        if self.notes_shown {
            for n in self.notes.iter().filter(|n| !n.pin) { unsafe { let _ = SetWindowPos(n.hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } }
            if let Some(n) = self.notes.last() { unsafe { let _ = SetForegroundWindow(n.hwnd); } }
        }
        self.notes_save();
    }

    /// Its right-click: every note by its title, and the last ones thrown away.
    pub(super) fn notes_menu(&mut self) {
        let mut rows = vec![row("plus", "Nova nota  ·  Win+Alt+N", |d| d.note_new(None))];
        if let Some(t) = clip_get().map(|v| clean(&v)).filter(|t| t.iter().any(|&c| !nt::is_space(c))) { rows.push(row("copy", "Nota com o texto copiado", move |d| d.note_with(None, t))); }
        let live: Vec<(isize, String, bool)> = self.notes.iter().filter(|n| n.gone.is_none()).map(|n| (n.hwnd.0 as isize, nt::title(&n.text), next_bell(&n.text).is_some())).collect();
        if !live.is_empty() { rows.push(row("note", if self.notes_shown { "Esconder as notas" } else { "Mostrar as notas" }, |d| d.notes_button())); }
        if live.len() > 1 { rows.push(row("w-apps", "Arrumar na tela", |d| d.notes_tidy())); }
        rows.push(None);
        let short = |t: &str| if t.chars().count() > 34 { format!("{}…", t.chars().take(33).collect::<String>().trim_end()) } else { t.to_owned() };
        for (h, t, bell) in live.iter().rev().take(8) { let h = *h; rows.push(row(if *bell { "aj-bell" } else { "chevron" }, short(t), move |d| d.note_go(h))); }
        rows.push(None);
        for v in self.notes_trash.iter().rev().take(4) {
            let id = v["gone"].as_u64().unwrap_or(0);
            rows.push(row("undo", format!("Recuperar: {}", short(&nt::title(&nt::units(v["text"].as_str().unwrap_or(""))))), move |d| d.note_restore(id)));
        }
        self.menu_show(Some(&Kind::Notes), rows);
    }

    pub(super) fn notes_new(&mut self) { self.note_new(None); }
    /// Win+Alt+N, wherever the keyboard is; never over a game
    pub fn notes_hotkey(&mut self) { if !self.game && !self.fullscreen { self.note_new(None); } }
    /// The shortcut is taken only while the notes are switched on.
    pub(super) fn notes_keys(&self, on: bool) {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        unsafe {
            let _ = UnregisterHotKey(self.hwnd, 1);
            if on { if let Err(e) = RegisterHotKey(self.hwnd, 1, MOD_WIN | MOD_ALT | MOD_NOREPEAT, 0x4E) { log(&format!("Win+Alt+N: {e}")); } }
        }
    }

    // ---------- reminders ----------

    /// Once a minute, with the clock: what is due rings (after a time off too), its note comes up lit without taking the
    /// keyboard. Nothing of its own runs in between.
    pub(super) fn notes_ring(&mut self) -> bool {
        if self.notes.is_empty() || !crate::settings::flag("/dock/show_notes", false) { return false; }
        let t = when::now();
        let mut rang = false;
        for i in 0..self.notes.len() {
            let n = &mut self.notes[i];
            if n.gone.is_some() { continue; }
            let was = nt::raw(&n.text);
            let due = nt::ring(&mut n.text, t);
            if nt::raw(&n.text) == was { let _ = self.note_foot(i); continue; } // "amanhã" becomes "hoje" by itself
            for (v, _) in n.undo.iter_mut().chain(&mut n.redo) { nt::ring(v, t); } // Ctrl+Z doesn't make it ring again
            rang = true;
            let title = nt::title(&n.text);
            let _ = self.note_text(i);
            if due.is_empty() { continue; }
            for (said, at) in &due {
                let head = if t - at > 2 { format!("Lembrete de {}", when::stamp(*at, t)) } else { "Lembrete".into() };
                self.send(&format!("toast {head}\t{}", if said.is_empty() { &title } else { said }.chars().take(200).collect::<String>()));
            }
            if self.notes[i].rolled { self.note_roll(i, false); }
            if self.game || self.fullscreen { continue; }
            let _ = self.note_show(i, true, false);
            unsafe { let _ = SetWindowPos(self.notes[i].hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
            let _ = self.note_pop(i, 1.06);
            let _ = self.note_shine(i, 4);
        }
        if rang { self.notes_save(); }
        rang
    }
    /// Every reminder still to come: when, what for, whose; the soonest first (the clock's calendar).
    pub(super) fn notes_bells(&self) -> Vec<(i64, String, isize)> {
        let now = when::now();
        let mut v: Vec<_> = self.notes.iter().filter(|n| n.gone.is_none()).flat_map(|n| nt::bells(&n.text, now).into_iter().filter(|b| !b.rung).map(|b| {
            let (st, en) = nt::line_of(&n.text, b.at);
            let said = nt::says(&n.text[st..en]);
            (b.when, if said.is_empty() { nt::title(&n.text) } else { said }, n.hwnd.0 as isize)
        })).collect();
        v.sort();
        v
    }
    /// The outline glows in the note's colour, `times` over.
    fn note_shine(&self, i: usize, times: i32) -> Result<()> {
        let (c, n, s) = (&self.c, &self.notes[i], self.s);
        let t = COLORS[n.color].0;
        let rest = if n.focused { Rgba(t.0, t.1, t.2, 0.55) } else { Rgba(255, 255, 255, 0.13) }.ui();
        let (col, wide) = (c.CreateColorKeyFrameAnimation()?, c.CreateScalarKeyFrameAnimation()?);
        for (at, v, w) in [(0.0, rest, 1.0), (0.3, t.ui(), 2.5 * s), (1.0, rest, 1.0)] { col.InsertKeyFrame(at, v)?; wide.InsertKeyFrame(at, w)?; }
        for a in [col.cast::<KeyFrameAnimation>()?, wide.cast()?] { a.SetDuration(ms(900))?; a.SetIterationCount(times)?; }
        let b = c.CreateColorBrushWithColor(rest)?;
        n.ui.rim.SetStrokeBrush(&b)?;
        b.StartAnimation(h!("Color"), &col)?;
        n.ui.rim.StartAnimation(h!("StrokeThickness"), &wide)
    }

    /// notes for the Start panel's search: those that say all of `words` (already folded)
    pub(super) fn notes_find(&self, words: &[String]) -> Vec<String> {
        self.notes.iter().filter(|n| n.gone.is_none() && !words.is_empty()).filter(|n| { let t = fold(&nt::string(&n.text)); words.iter().all(|w| t.contains(w)) }).map(|n| format!("note:{}", n.hwnd.0 as isize)).collect()
    }
    pub(super) fn note_name(&self, h: &str) -> String { self.notes.iter().find(|n| (n.hwnd.0 as isize).to_string() == h).map_or_else(String::new, |n| nt::title(&n.text)) }

    /// Brings one to the front, open, to write in.
    pub(super) fn note_go(&mut self, h: isize) {
        let Some(i) = self.notes.iter().position(|n| n.hwnd.0 as isize == h && n.gone.is_none()) else { return };
        self.notes_shown = true;
        self.notes_sync();
        if self.notes[i].rolled { self.note_roll(i, false); }
        unsafe {
            let _ = SetWindowPos(self.notes[i].hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let _ = SetForegroundWindow(self.notes[i].hwnd);
        }
        let _ = self.note_pop(i, 1.04);
        self.notes_save();
    }

    fn notes_tidy(&mut self) {
        self.notes_shown = true;
        self.notes_sync();
        let live: Vec<usize> = (0..self.notes.len()).filter(|&i| self.notes[i].gone.is_none()).collect();
        let Some(&first) = live.first() else { return };
        let area = work_area(&self.notes[first].rect);
        let sizes: Vec<(i32, i32)> = live.iter().map(|&i| { let r = self.notes[i].rect; (r.right - r.left, if self.notes[i].rolled { self.head_px() } else { r.bottom - r.top }) }).collect();
        for (&i, (x, y)) in live.iter().zip(nt::tidy(&sizes, area, (GAP * self.s) as i32)) {
            unsafe { let _ = SetWindowPos(self.notes[i].hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
            let _ = self.note_pop(i, 0.94);
        }
        self.notes_save();
    }

    /// shown when asked to and nothing is in front that wants the whole screen
    pub(super) fn notes_sync(&mut self) {
        let blocked = self.game || self.fullscreen;
        let on = self.notes_shown && !blocked && crate::settings::flag("/dock/show_notes", false);
        for i in 0..self.notes.len() { let _ = self.note_show(i, on, blocked); }
    }
    /// fades and grows in, or out (`now`: at once, a game is coming)
    fn note_show(&mut self, i: usize, on: bool, now: bool) -> Result<()> {
        let c = self.c.clone();
        let n = &mut self.notes[i];
        if n.shown == on { return Ok(()); }
        n.shown = on;
        let (h, root) = (n.hwnd, n.root.clone());
        unsafe {
            let _ = KillTimer(h, T_HIDE);
            if on {
                root.StopAnimation(h!("Opacity"))?;
                root.SetOpacity(0.0)?;
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                fade(&c, &root, h!("Opacity"), 1.0, 160)?;
                self.note_pop(i, 0.94)?;
            } else if now { let _ = ShowWindow(h, SW_HIDE); } else {
                fade(&c, &root, h!("Opacity"), 0.0, 130)?;
                glide(&c, &root, h!("Scale"), Vector3 { X: 0.96, Y: 0.96, Z: 1.0 }, 130)?;
                SetTimer(h, T_HIDE, 140, None);
            }
        }
        Ok(())
    }
    /// from `from` times its size to its own
    fn note_pop(&self, i: usize, from: f32) -> Result<()> {
        let a = self.c.CreateVector3KeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, Vector3 { X: from, Y: from, Z: 1.0 })?;
        a.InsertKeyFrameWithEasingFunction(1.0, Vector3 { X: 1.0, Y: 1.0, Z: 1.0 }, &self.c.CreateCubicBezierEasingFunction(v2(0.2, 1.4), v2(0.4, 1.0))?)?;
        a.SetDuration(ms(260))?;
        self.notes[i].root.StartAnimation(h!("Scale"), &a)
    }

    // ---------- kept on disk ----------

    /// The saved notes, at start (only when the button is on: nothing is made for someone who never uses them).
    pub(super) fn notes_load(&mut self) {
        if !self.notes.is_empty() { return; }
        let (f, bak) = (notes_file(), notes_bak());
        let read = |p: &std::path::Path| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).filter(Value::is_object);
        let v = match read(&f) {
            Some(v) => v,
            None => {
                // it can't be read: set aside, never written over, and yesterday's take its place
                if f.exists() { let _ = std::fs::rename(&f, f.with_file_name(format!("notes-ilegivel-{}.json", now()))); }
                let Some(v) = read(&bak) else { return };
                self.send("toast Notas\tO arquivo das notas estava ilegível. Voltei com a última cópia boa.");
                v
            }
        };
        self.notes_shown = v["shown"].as_bool().unwrap_or(true);
        self.notes_trash = v["trash"].as_array().cloned().unwrap_or_default();
        for n in v["notes"].as_array().into_iter().flatten() { if let Err(e) = self.note_from(n) { log(&format!("note: {e}")); } }
        self.notes_sync();
        self.notes_ring(); // what was due while the computer was off
    }
    fn note_from(&mut self, v: &Value) -> Result<()> {
        let s = self.s;
        let r = |k: &str, d: i64| v[k].as_i64().unwrap_or(d) as i32;
        let (x, y) = (r("x", 200), r("y", 200));
        let rect = RECT { left: x, top: y, right: x + r("w", 280).max((MIN_W * s) as i32), bottom: y + r("h", 220).max((MIN_H * s) as i32) };
        let mut text = nt::units(v["text"].as_str().unwrap_or(""));
        for run in v["style"].as_array().into_iter().flatten() {
            let f = |k: usize| run[k].as_u64().unwrap_or(0) as usize;
            for ch in text.iter_mut().skip(f(0)).take(f(1)) { ch.1 = f(2) as u8 & 15; }
        }
        self.note_make(rect, text, v["color"].as_u64().unwrap_or(0) as usize % COLORS.len())?;
        let i = self.notes.len() - 1;
        let n = &mut self.notes[i];
        n.zoom = v["zoom"].as_f64().map_or(1.0, |z| (z as f32).clamp(0.8, 1.8));
        if n.zoom != 1.0 { self.note_text(i)?; }
        if v["pin"].as_bool() == Some(false) { self.note_pin(i, false); }
        self.note_home(i);
        if v["rolled"].as_bool() == Some(true) { self.note_roll(i, true); }
        Ok(())
    }
    fn note_value(n: &Note) -> Value {
        let r = n.rect;
        json!({ "x": r.left, "y": r.top, "w": r.right - r.left, "h": r.bottom - r.top, "color": n.color, "text": nt::string(&n.text), "style": nt::runs(&n.text), "zoom": n.zoom, "pin": n.pin, "rolled": n.rolled })
    }
    pub(super) fn notes_save(&self) { self.notes_write(false); }
    /// Off the UI thread (a busy disk would hold it), the newest one winning; `wait`: done on return (the dock is closing).
    pub(super) fn notes_write(&self, wait: bool) {
        use std::sync::{atomic::{AtomicU64, Ordering}, Mutex};
        static ASKED: AtomicU64 = AtomicU64::new(0);
        static WRITTEN: Mutex<u64> = Mutex::new(0);
        let notes: Vec<Value> = self.notes.iter().filter(|n| n.gone.is_none()).map(Self::note_value).collect();
        let old = now().saturating_sub(KEEP_MS);
        let trash: Vec<&Value> = self.notes_trash.iter().skip(self.notes_trash.len().saturating_sub(KEEP)).filter(|v| v["gone"].as_u64().unwrap_or(0) > old).collect();
        let text = json!({ "shown": self.notes_shown, "notes": notes, "trash": trash }).to_string();
        let me = ASKED.fetch_add(1, Ordering::Relaxed) + 1;
        let job = move || {
            let Ok(mut last) = WRITTEN.lock() else { return };
            if *last > me { return; }
            *last = me;
            if let Err(e) = keep(&notes_file(), &notes_bak(), &text) { log(&format!("notes: {e}")); }
        };
        if wait { job() } else { std::thread::spawn(job); }
    }
    fn note_later(&self, i: usize) { unsafe { SetTimer(self.notes[i].hwnd, T_SAVE, 700, None); } }

    /// A monitor unplugged, a smaller screen: a note out of every screen comes back to the nearest one.
    fn note_home(&mut self, i: usize) {
        let n = &self.notes[i];
        let (r, a) = (n.rect, work_area(&n.rect));
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let grab = (60.0 * self.s) as i32; // enough of its bar in sight to take hold of
        if r.left + grab <= a.2 && r.right - grab >= a.0 && r.top >= a.1 && r.top + grab / 2 <= a.3 { return; }
        let gap = (GAP * self.s) as i32;
        let (x, y) = (r.left.min(a.2 - w - gap).max(a.0 + gap), r.top.min(a.3 - h - gap).max(a.1 + gap));
        unsafe { let _ = SetWindowPos(n.hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
    }

    // ---------- made, thrown away, brought back ----------

    /// A new note, next to `from` (or over the dock's right side), focused to write in.
    fn note_new(&mut self, from: Option<HWND>) { self.note_with(from, vec![]); }
    pub(super) fn note_with(&mut self, from: Option<HWND>, text: Vec<Ch>) {
        if self.notes.is_empty() { self.notes_load(); }
        let s = self.s;
        let (w, h) = ((290.0 * s) as i32, (250.0 * s) as i32);
        let from = from.and_then(|h0| self.note_idx(h0)).map(|i| self.notes[i].rect);
        let (x, y) = match from {
            Some(r) => {
                let (a, gap) = (work_area(&r), (GAP * s) as i32);
                (if r.right + gap + w < a.2 { r.right + gap } else { (r.left - gap - w).max(a.0) }, r.top)
            }
            None => {
                let mut r = RECT::default();
                unsafe { let _ = GetWindowRect(self.hwnd, &mut r); }
                // one over another would hide it: each a step up and to the left
                let step = self.notes.iter().filter(|n| n.gone.is_none()).count() as i32 % 6 * (26.0 * s) as i32;
                (r.left + (self.lay.pill_x + self.lay.pill_w) as i32 - w - step, r.top + self.lay.pill_y as i32 - h - (24.0 * s) as i32 - step)
            }
        };
        // the first colour no note has yet
        let color = (0..COLORS.len()).find(|c| self.notes.iter().all(|n| n.color != *c)).unwrap_or(self.notes.len() % COLORS.len());
        if let Err(e) = self.note_make(RECT { left: x, top: y, right: x + w, bottom: y + h }, text, color) { log(&format!("note: {e}")); return; }
        self.note_born();
    }
    /// the last one made: on screen and written in
    fn note_born(&mut self) {
        self.notes_shown = true;
        self.notes_sync();
        if let Some(n) = self.notes.last() { unsafe { let _ = SetForegroundWindow(n.hwnd); } }
        self.notes_save();
    }

    /// Thrown away: the note shrinks to a strip with "Desfazer", and stays in the trash.
    fn note_throw(&mut self, i: usize) {
        if self.notes[i].text.iter().all(|&c| nt::is_space(c)) { self.note_drop(i); return; }
        let id = now().max(self.notes_trash.last().map_or(0, |v| v["gone"].as_u64().unwrap_or(0) + 1));
        let mut v = Self::note_value(&self.notes[i]);
        v["gone"] = json!(id);
        self.notes_trash.push(v);
        self.notes[i].gone = Some(id);
        self.note_mode(i, Bar::Gone);
        self.note_fold(i, true);
        unsafe { SetTimer(self.notes[i].hwnd, T_GONE, 6000, None); }
        self.notes_save();
    }
    fn note_drop(&mut self, i: usize) {
        let n = &mut self.notes[i];
        n.gone = n.gone.or(Some(0));
        let _ = self.note_show(i, false, false);
        unsafe { SetTimer(self.notes[i].hwnd, T_HIDE, 140, None); } // also one already hidden: its window goes
        if self.notes.iter().all(|n| n.gone.is_some()) { self.notes_shown = false; }
        self.notes_save();
    }
    fn note_restore(&mut self, id: u64) {
        let Some(k) = self.notes_trash.iter().position(|v| v["gone"].as_u64() == Some(id)) else { return };
        let v = self.notes_trash.remove(k);
        // its strip still up: it just opens again
        if let Some(i) = self.notes.iter().position(|n| n.gone == Some(id)) {
            unsafe { let _ = KillTimer(self.notes[i].hwnd, T_GONE); }
            self.notes[i].gone = None;
            self.note_mode(i, Bar::Main);
            if !self.notes[i].rolled { self.note_fold(i, false); }
            self.notes_shown = true;
            self.notes_sync();
            self.notes_save();
            return;
        }
        match self.note_from(&v) { Ok(()) => self.note_born(), Err(e) => { log(&format!("note: {e}")); self.notes_trash.push(v); } }
    }

    fn note_make(&mut self, r: RECT, text: Vec<Ch>, color: usize) -> Result<()> {
        unsafe {
            let inst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)?;
            static CLASS: std::sync::Once = std::sync::Once::new();
            CLASS.call_once(|| {
                let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(crate::note_wndproc), hInstance: inst.into(), lpszClassName: w!("OmegaNote"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
                RegisterClassW(&wc);
            });
            let h = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w!("OmegaNote"), w!("Nota"), WS_POPUP,
                r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, HINSTANCE(inst.0), None)?;
            let on = BOOL(1);
            let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(17), &on as *const _ as _, 4); // the host backdrop
            let c = &self.c;
            let target = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, true)?;
            let root = c.CreateContainerVisual()?;
            target.SetRoot(&root)?;
            let boxed = || c.CreateContainerVisual();
            let round = || -> Result<CompositionRoundedRectangleGeometry> { let g = c.CreateRoundedRectangleGeometry()?; g.SetCornerRadius(v2(RADIUS * self.s, RADIUS * self.s))?; Ok(g) };
            let (clip, edge) = (round()?, round()?);
            let rim = c.CreateSpriteShapeWithGeometry(&edge)?;
            let rim_vis = c.CreateShapeVisual()?;
            rim_vis.Shapes()?.Append(&rim)?;
            let ui = Ui { clip, edge, rim, rim_vis, card: boxed()?, back: boxed()?, body: boxed()?, page: boxed()?, marks: boxed()?, sel: boxed()?, text: c.CreateSpriteVisual()?, surf: None,
                boxes: boxed()?, caret: c.CreateSpriteVisual()?, thumb: c.CreateSpriteVisual()?, foot: boxed()?, said: String::new(), title: c.CreateSpriteVisual()?, dot: c.CreateSpriteVisual()?, bar: boxed()?, btns: vec![] };
            ui.card.SetClip(&c.CreateGeometricClipWithGeometry(&ui.clip)?)?;
            ui.body.SetClip(&c.CreateInsetClip()?)?;
            for v in [ui.marks.cast::<Visual>()?, ui.sel.cast()?, ui.text.cast()?, ui.boxes.cast()?, ui.caret.cast()?] { ui.page.Children()?.InsertAtTop(&v)?; }
            ui.body.Children()?.InsertAtTop(&ui.page)?;
            for v in [ui.back.cast::<Visual>()?, ui.body.cast()?, ui.thumb.cast()?, ui.foot.cast()?, ui.title.cast()?, ui.bar.cast()?, ui.dot.cast()?] { ui.card.Children()?.InsertAtTop(&v)?; }
            root.Children()?.InsertAtTop(&ui.card)?;
            root.Children()?.InsertAtTop(&ui.rim_vis)?;
            for v in [ui.caret.cast::<Visual>()?, ui.title.cast()?, ui.bar.cast()?] { v.SetOpacity(0.0)?; }
            let len = text.len();
            self.notes.push(Note { hwnd: h, _target: target, root, ui, text, at: len, anchor: len, pen: None, scroll: 0.0, tall: 0.0, color, zoom: 1.0, layout: None, links: vec![], undo: vec![], redo: vec![], typed: None,
                bar: Bar::Main, selecting: false, double: None, pressed: None, grip: None, focused: false, hot: false, over: None, shown: false, rolled: false, pin: true, gone: None, ticked: None, rect: r, built: (0, 0) });
        }
        let i = self.notes.len() - 1;
        self.note_chrome(i)?;
        self.note_text(i)
    }

    fn note_idx(&self, h: HWND) -> Option<usize> { self.notes.iter().position(|n| n.hwnd == h) }
    fn head_px(&self) -> i32 { (HEAD * self.s).round() as i32 }
    /// its full size, also while rolled up
    fn note_size(&self, i: usize) -> (f32, f32) { let r = self.notes[i].rect; ((r.right - r.left) as f32, (r.bottom - r.top) as f32) }
    fn body_rect(&self, i: usize) -> Area {
        let s = self.s;
        let (w, h) = self.note_size(i);
        (PAD * s, HEAD * s, (w - 2.0 * PAD * s).max(10.0), (h - (HEAD + FOOT) * s).max(10.0))
    }

    // ---------- drawn ----------

    /// The glass, the colour, where everything sits (again on every size or colour change).
    fn note_chrome(&mut self, i: usize) -> Result<()> {
        let (s, c) = (self.s, self.c.clone());
        let (w, h) = self.note_size(i);
        let small = self.notes[i].rolled || self.notes[i].gone.is_some();
        self.notes[i].built = (w as i32, h as i32);
        let n = &self.notes[i];
        let (ui, tint) = (&n.ui, COLORS[n.color].0);
        let tall = if small { HEAD * s } else { h };
        n.root.SetSize(v2(w, h))?;
        n.root.SetCenterPoint(Vector3 { X: w / 2.0, Y: tall / 2.0, Z: 0.0 })?;
        ui.card.SetSize(v2(w, h))?;
        ui.clip.StopAnimation(h!("Size"))?;
        ui.edge.StopAnimation(h!("Size"))?;
        ui.clip.SetSize(v2(w, tall))?;
        ui.clip.SetCornerRadius(v2(RADIUS * s, RADIUS * s))?;
        ui.back.Children()?.RemoveAll()?;
        self.glass(&ui.back, w, h, RADIUS * s)?;
        // its colour through the glass: more at the top, a breath of it at the bottom
        let g = c.CreateLinearGradientBrush()?;
        g.SetEndPoint(v2(0.0, 1.0))?;
        for (o, a) in [(0.0, 0.24), (0.45, 0.10), (1.0, 0.06)] { g.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(o, Rgba(tint.0, tint.1, tint.2, a).ui())?)?; }
        let veil = c.CreateSpriteVisual()?;
        veil.SetSize(v2(w, h))?;
        veil.SetBrush(&g)?;
        ui.back.Children()?.InsertAtTop(&veil)?;
        // a hairline around it
        ui.rim_vis.SetSize(v2(w, h))?;
        ui.edge.SetOffset(v2(0.5, 0.5))?;
        ui.edge.SetSize(v2(w - 1.0, tall - 1.0))?;
        ui.edge.SetCornerRadius(v2(RADIUS * s - 0.5, RADIUS * s - 0.5))?;
        ui.rim.SetStrokeThickness(1.0)?;
        self.note_rim(i)?;
        let ui = &self.notes[i].ui;
        let (bx, by, bw, bh) = self.body_rect(i);
        ui.body.SetOffset(v3(bx, by))?;
        ui.body.SetSize(v2(bw, bh))?;
        let d = 12.0 * s;
        solid(&c, &ui.dot, tint, d, d, d / 2.0)?;
        ui.dot.SetOffset(v3((8.0 + (BTN - 12.0) / 2.0) * s, (HEAD * s - d) / 2.0))?;
        ui.foot.SetOffset(v3(PAD * s, (h - (FOOT - 3.0) * s).round()))?;
        self.note_bar(i)?;
        self.note_title(i)?;
        self.notes[i].ui.said.clear();
        self.note_foot(i)
    }
    /// the outline: its colour while written in, a trace of light otherwise
    fn note_rim(&self, i: usize) -> Result<()> {
        let n = &self.notes[i];
        let t = COLORS[n.color].0;
        n.ui.rim.SetStrokeBrush(&self.c.CreateColorBrushWithColor(if n.focused { Rgba(t.0, t.1, t.2, 0.55) } else { Rgba(255, 255, 255, 0.13) }.ui())?)
    }
    /// rolled up, its title is all it says
    fn note_title(&mut self, i: usize) -> Result<()> {
        let s = self.s;
        let (w, _) = self.note_size(i);
        let n = &self.notes[i];
        if n.rolled && n.gone.is_none() {
            let tw = (w - (8.0 + 2.0 + 3.0 * BTN + 14.0 + BTN) * s).max(20.0);
            let b = self.gfx.text_brush(&self.c, tw.ceil() as u32, (20.0 * s) as u32, s, -1, &[Line { text: &nt::title(&n.text), size: 13.5, bold: true, color: TEXT, top: 0.0 }])?;
            n.ui.title.SetBrush(&b)?;
            n.ui.title.SetSize(v2(tw.ceil(), (20.0 * s).floor()))?;
            n.ui.title.SetOffset(v3((8.0 + BTN + 2.0) * s, (8.0 * s).round()))?;
        }
        fade(&self.c, &n.ui.title, h!("Opacity"), if n.rolled && n.gone.is_none() { 1.0 } else { 0.0 }, 160)
    }

    fn note_label(&self, i: usize, b: NBtn) -> &'static str {
        let n = &self.notes[i];
        match b {
            NBtn::Palette => "Cor",
            NBtn::Paint(k) => COLORS[k].1,
            NBtn::List => "Lista de tarefas · Ctrl+L",
            NBtn::Bullets => "Marcadores · Ctrl+Shift+L",
            NBtn::New => "Nova nota · Ctrl+N",
            NBtn::More => "Mais",
            NBtn::Delete => "Apagar",
            NBtn::Style(BOLD) => "Negrito · Ctrl+B",
            NBtn::Style(ITALIC) => "Itálico · Ctrl+I",
            NBtn::Style(UNDER) => "Sublinhado · Ctrl+U",
            NBtn::Style(_) => "Marca-texto · Ctrl+M",
            NBtn::Copy => if n.at != n.anchor { "Copiar · Ctrl+C" } else { "Copiar a nota toda" },
            NBtn::Back => "Voltar",
            NBtn::Pin => if n.pin { "Deixar atrás das janelas" } else { "Manter na frente" },
            NBtn::Twin => "Duplicar",
            NBtn::Sweep => "Tirar os itens feitos",
            NBtn::Roll => "Recolher · 2 cliques no topo",
            NBtn::Bell => "Lembrar",
            NBtn::Soon(k) => SOON[k].2,
            NBtn::Undo => "",
        }
    }

    /// The top bar's buttons, for what is being done.
    fn note_bar(&mut self, i: usize) -> Result<()> {
        let (s, c) = (self.s, self.c.clone());
        let (w, _) = self.note_size(i);
        let n = &self.notes[i];
        let (bar, color, rolled, pin) = (n.ui.bar.clone(), n.color, n.rolled, n.pin);
        let used = n.text[n.at.min(n.anchor)..n.at.max(n.anchor)].iter().filter(|c| c.0 != 10).fold(15, |a, c| a & c.1);
        let some = n.at != n.anchor;
        bar.Children()?.RemoveAll()?;
        let (left, right): (Vec<(NBtn, &str)>, Vec<(NBtn, &str)>) = match n.bar {
            Bar::Main if rolled => (vec![(NBtn::Palette, "")], vec![(NBtn::New, "plus"), (NBtn::Roll, "less"), (NBtn::Delete, "trash")]),
            Bar::Main => (vec![(NBtn::Palette, "")], vec![(NBtn::List, "checklist"), (NBtn::New, "plus"), (NBtn::More, "dots"), (NBtn::Delete, "trash")]),
            Bar::Palette => ((0..COLORS.len()).map(|k| (NBtn::Paint(k), "")).collect(), vec![]),
            Bar::Style => (vec![(NBtn::Style(BOLD), "bold"), (NBtn::Style(ITALIC), "italic"), (NBtn::Style(UNDER), "underline"), (NBtn::Style(MARK), "marker")], vec![(NBtn::Bullets, "bullets"), (NBtn::List, "checklist"), (NBtn::Copy, "copy")]),
            Bar::More => (vec![(NBtn::Back, "chevron-left")], vec![(NBtn::Bell, "aj-bell"), (NBtn::Pin, if pin { "unpin" } else { "pin" }), (NBtn::Twin, "twin"), (NBtn::Copy, "copy"), (NBtn::Sweep, "sweep"), (NBtn::Roll, "more")]),
            Bar::Bell => (std::iter::once((NBtn::Back, "chevron-left")).chain((0..SOON.len()).map(|k| (NBtn::Soon(k), ""))).collect(), vec![]),
            Bar::Gone => (vec![], vec![(NBtn::Undo, "")]),
        };
        let pad = 8.0 * s;
        let x0 = w - pad - right.len() as f32 * BTN * s;
        let all = left.into_iter().enumerate().map(|(k, b)| (pad + k as f32 * BTN * s, b)).chain(right.into_iter().enumerate().map(|(k, b)| (x0 + k as f32 * BTN * s, b)));
        let (d, y) = (BTN * s, (HEAD - BTN) / 2.0 * s);
        let mut btns = vec![];
        let put = |v: &SpriteVisual, x: f32, y: f32| -> Result<()> { v.SetOffset(v3(x.round(), y.round()))?; bar.Children()?.InsertAtTop(v) };
        let mut pill = pad + (BTN + 2.0) * s;
        for (x, (kind, icon)) in all {
            if let NBtn::Soon(k) = kind {
                let (tw, th) = ((self.gfx.measure(SOON[k].0, 11.5 * s, false) + 2.0).ceil(), (16.0 * s).floor());
                let area = (pill.round(), 6.0 * s, tw + 12.0 * s, 24.0 * s);
                pill += area.2 + 3.0 * s;
                let text = c.CreateSpriteVisual()?;
                text.SetBrush(&self.gfx.text_brush(&c, tw as u32, th as u32, s, 0, &[Line { text: SOON[k].0, size: 11.5, bold: false, color: TEXT, top: 0.0 }])?)?;
                text.SetSize(v2(tw, th))?;
                let (base, hv) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
                for v in [&base, &hv] { solid(&c, v, Rgba(255, 255, 255, 0.10), area.2, area.3, area.3 / 2.0)?; put(v, area.0, area.1)?; }
                hv.SetOpacity(0.0)?;
                put(&text, area.0 + 6.0 * s, area.1 + 4.0 * s)?;
                btns.push((area, kind, hv));
                continue;
            }
            if kind == NBtn::Undo {
                // the strip: what happened, and the way back
                let bw = 78.0 * s;
                let area = (w - pad - bw, 5.0 * s, bw, 26.0 * s);
                let base = c.CreateSpriteVisual()?;
                solid(&c, &base, Rgba(255, 255, 255, 0.12), area.2, area.3, area.3 / 2.0)?;
                put(&base, area.0, area.1)?;
                let hv = c.CreateSpriteVisual()?;
                solid(&c, &hv, Rgba(255, 255, 255, 0.12), area.2, area.3, area.3 / 2.0)?;
                hv.SetOpacity(0.0)?;
                put(&hv, area.0, area.1)?;
                for (t, x, w, al, col) in [("Desfazer", area.0, bw, 0, TEXT), ("Nota apagada", 16.0 * s, w - bw - 32.0 * s, -1, TEXT2)] {
                    let v = c.CreateSpriteVisual()?;
                    v.SetBrush(&self.gfx.text_brush(&c, w as u32, (18.0 * s) as u32, s, al, &[Line { text: t, size: 12.5, bold: al == 0, color: col, top: 0.0 }])?)?;
                    v.SetSize(v2(w.floor(), (18.0 * s).floor()))?;
                    put(&v, x, 9.0 * s)?;
                }
                btns.push((area, kind, hv));
                continue;
            }
            // lit: a style the whole selection has
            let lit = matches!(kind, NBtn::Style(b) if some && used & b != 0);
            if lit { let v = c.CreateSpriteVisual()?; solid(&c, &v, Rgba(255, 255, 255, 0.16), d - 2.0 * s, d - 2.0 * s, 9.0 * s)?; put(&v, x + s, y + s)?; }
            let hv = c.CreateSpriteVisual()?;
            solid(&c, &hv, Rgba(255, 255, 255, 0.13), d - 2.0 * s, d - 2.0 * s, 9.0 * s)?;
            hv.SetOpacity(0.0)?;
            put(&hv, x + s, y + s)?;
            btns.push(((x, y, d, d), kind, hv));
            if let NBtn::Paint(k) = kind {
                let r = 14.0 * s;
                if k == color { let v = c.CreateSpriteVisual()?; solid(&c, &v, Rgba(255, 255, 255, 0.85), r + 6.0 * s, r + 6.0 * s, r / 2.0 + 3.0 * s)?; put(&v, x + (d - r) / 2.0 - 3.0 * s, y + (d - r) / 2.0 - 3.0 * s)?;
                    let v = c.CreateSpriteVisual()?; solid(&c, &v, Rgba(24, 24, 26, 1.0), r + 3.0 * s, r + 3.0 * s, r / 2.0 + 1.5 * s)?; put(&v, x + (d - r) / 2.0 - 1.5 * s, y + (d - r) / 2.0 - 1.5 * s)?; }
                let v = c.CreateSpriteVisual()?;
                solid(&c, &v, COLORS[k].0, r, r, r / 2.0)?;
                put(&v, x + (d - r) / 2.0, y + (d - r) / 2.0)?;
            } else if !icon.is_empty() {
                let r = 15.0 * s;
                if let Some(b) = self.svg(icon, 15.0, if lit { TEXT } else { Rgba(235, 235, 245, 0.72) }) {
                    let v = c.CreateSpriteVisual()?;
                    v.SetBrush(&b)?;
                    v.SetSize(v2(r, r))?;
                    put(&v, x + (d - r) / 2.0, y + (d - r) / 2.0)?;
                }
            }
        }
        let n = &mut self.notes[i];
        n.ui.btns = btns;
        n.over = None;
        n.ui.dot.SetOpacity(if n.bar == Bar::Main { 1.0 } else { 0.0 })?;
        self.note_bar_show(i)
    }
    /// the buttons: only under the mouse, or while it is written in
    fn note_bar_show(&self, i: usize) -> Result<()> {
        let n = &self.notes[i];
        let on = n.hot || n.focused || n.bar == Bar::Gone;
        fade(&self.c, &n.ui.bar, h!("Opacity"), if on { 1.0 } else { 0.0 }, if on { 120 } else { 320 })
    }
    fn note_mode(&mut self, i: usize, b: Bar) {
        if self.notes[i].bar == b { return; }
        self.notes[i].bar = b;
        let _ = self.notes[i].ui.bar.StopAnimation(h!("Opacity")).and_then(|_| self.notes[i].ui.bar.SetOpacity(0.0));
        let _ = self.note_bar(i);
        let _ = self.note_foot(i);
    }

    /// The foot: what the button under the mouse does; else how far the list is.
    fn note_foot(&mut self, i: usize) -> Result<()> {
        let (s, c) = (self.s, self.c.clone());
        let (w, _) = self.note_size(i);
        let n = &self.notes[i];
        let (done, all) = nt::count(&n.text);
        let bell = next_bell(&n.text).map(|t| format!("lembra {}", when::say(t, when::now())));
        let said = match n.over {
            Some(b) => self.note_label(i, b).to_owned(),
            None if n.bar == Bar::Bell => "ou escreva @15:30, @amanhã 9h".into(),
            None => (all > 0).then(|| format!("{done} de {all}")).into_iter().chain(bell).collect::<Vec<_>>().join("  ·  "),
        };
        if said == n.ui.said { return Ok(()); }
        let (foot, tint) = (n.ui.foot.clone(), COLORS[n.color].0);
        foot.Children()?.RemoveAll()?;
        let mut x = 0.0;
        if n.over.is_none() && all > 0 && n.bar != Bar::Bell {
            let (bw, bh) = (64.0 * s, 4.0 * s);
            for (len, col) in [(bw, Rgba(255, 255, 255, 0.14)), (bw * done as f32 / all as f32, tint)] {
                if len < 1.0 { continue; }
                let v = c.CreateSpriteVisual()?;
                solid(&c, &v, col, len.max(bh), bh, bh / 2.0)?;
                v.SetOffset(v3(0.0, (6.0 * s).round()))?;
                foot.Children()?.InsertAtTop(&v)?;
            }
            x = bw + 8.0 * s;
        }
        if !said.is_empty() {
            let (tw, th) = ((w - 2.0 * PAD * s - x).max(10.0).floor(), (16.0 * s).floor());
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(&self.gfx.text_brush(&c, tw as u32, th as u32, s, -1, &[Line { text: &said, size: 11.0, bold: false, color: TEXT2, top: 0.0 }])?)?;
            v.SetSize(v2(tw, th))?;
            v.SetOffset(v3(x.round(), 0.0))?;
            foot.Children()?.InsertAtTop(&v)?;
        }
        self.notes[i].ui.said = said;
        Ok(())
    }

    /// The text laid out and painted again, with its boxes and highlights (after any change to it).
    fn note_text(&mut self, i: usize) -> Result<()> {
        let (s, c) = (self.s, self.c.clone());
        let (_, _, bw, _) = self.body_rect(i);
        let n = &self.notes[i];
        let (empty, z) = (n.text.is_empty(), n.zoom);
        let hint;
        let t: &[Ch] = if empty { hint = nt::units(HINT); &hint } else { &n.text };
        let tint = COLORS[n.color].0;
        let layout = self.gfx.note_layout(&nt::raw(t), bw, FONT * s * z)?;
        let range = |a: usize, len: usize| DWRITE_TEXT_RANGE { startPosition: a as u32, length: len as u32 };
        let mut fx = vec![]; // stretches in another colour
        let mut boxes = vec![];
        unsafe {
            // a little air between the lines
            layout.cast::<IDWriteTextLayout3>()?.SetLineSpacing(&DWRITE_LINE_SPACING { method: DWRITE_LINE_SPACING_METHOD_PROPORTIONAL, height: 1.14, baseline: 1.08, ..Default::default() })?;
            let wide: IDWriteTextLayout1 = layout.cast()?;
            // the first line is the title, unless it is a list
            let (_, en) = nt::line_of(t, 0);
            if nt::item(t, 0).is_none() {
                layout.SetFontSize(TITLE * s * z, range(0, en))?;
                layout.SetFontWeight(DWRITE_FONT_WEIGHT_SEMI_BOLD, range(0, en))?;
                let _ = layout.SetFontFamilyName(w!("Segoe UI Variable Display"), range(0, en));
            }
            for (a, len, st) in nt::runs(t) {
                if st & BOLD != 0 { layout.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range(a, len))?; }
                if st & ITALIC != 0 { layout.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, range(a, len))?; }
                if st & UNDER != 0 { layout.SetUnderline(true, range(a, len))?; }
            }
            let links = if empty { vec![] } else { nt::links(t) };
            for &(a, b) in &links { layout.SetUnderline(true, range(a, b - a))?; fx.push((a as u32, (b - a) as u32, LINK)); }
            for b in if empty { vec![] } else { nt::bells(t, when::now()) } {
                // the plain symbol: the emoji font's clock has its own colours
                layout.SetFontFamilyName(w!("Segoe UI Symbol"), range(b.at, 1))?;
                fx.push((b.at as u32, (b.end - b.at) as u32, if b.rung { gfx::TEXT3 } else { tint }));
            }
            for st in nt::starts(t, 0, t.len()) {
                let Some(it) = nt::item(t, st) else { continue };
                match it.kind {
                    nt::Kind::Dot => {
                        // under the boxes, its words level with theirs
                        wide.SetCharacterSpacing(5.0 * s * z, 6.5 * s * z, 0.0, range(it.at, 1))?;
                        fx.push((it.at as u32, 1, tint));
                    }
                    nt::Kind::Num(_) => fx.push((it.at as u32, (it.text - it.at) as u32, tint)),
                    k => {
                        // its own glyph isn't seen: the note draws a box there. A plain symbol font: the emoji font's ☑ has its own colours
                        wide.SetCharacterSpacing(0.0, 5.0 * s * z, 0.0, range(it.at, 1))?;
                        layout.SetFontFamilyName(w!("Segoe UI Symbol"), range(it.at, 1))?;
                        fx.push((it.at as u32, 1, Rgba(0, 0, 0, 0.0)));
                        boxes.push((it.at, k == nt::Kind::Tick));
                        if k == nt::Kind::Tick {
                            let en = nt::line_of(t, st).1;
                            layout.SetStrikethrough(true, range(it.text, en - it.text))?;
                            fx.push((it.text as u32, (en - it.text) as u32, gfx::TEXT3));
                        }
                    }
                }
            }
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m)?;
            let n = &mut self.notes[i];
            (n.links, n.tall) = (links, m.height.ceil().max(1.0));
        }
        // shortcut: 16000 px of text at most (a surface's limit, some 800 lines), paint only what is seen if notes get that long
        let (pw, ph) = (bw.ceil() as u32 + 1, (self.notes[i].tall as u32 + 2).min(16000));
        let n = &mut self.notes[i];
        if n.ui.surf.as_ref().is_none_or(|(_, w, h)| *w != pw || *h < ph || *h > ph + 400) {
            let h = (ph + 200).min(16000);
            let (sf, b) = self.gfx.surface(&c, pw, h)?;
            n.ui.text.SetBrush(&b)?;
            n.ui.text.SetSize(v2(pw as f32, h as f32))?;
            n.ui.surf = Some((sf, pw, h));
        }
        let (sf, sw, sh) = n.ui.surf.as_ref().unwrap();
        self.gfx.paint_layout(sf, *sw, *sh, &layout, &fx)?;
        n.ui.text.SetOpacity(if empty { 0.34 } else { 1.0 })?;
        n.layout = Some(layout);
        // the highlighter, under the text
        n.ui.marks.Children()?.RemoveAll()?;
        for (a, len, _) in nt::runs(&n.text).into_iter().filter(|r| r.2 & MARK != 0) { lay_under(&c, n, &n.ui.marks, a, len, Rgba(tint.0, tint.1, tint.2, 0.34), s)?; }
        // the boxes: a rounded square; ticked, filled with the note's colour and a dark tick
        n.ui.boxes.Children()?.RemoveAll()?;
        let d = (15.0 * s * z).round();
        let (open, tick) = (self.svg("box", 15.0 * z, TEXT2), self.svg("check", 11.0 * z, Rgba(20, 20, 22, 1.0)));
        let new = self.notes[i].ticked.take();
        let n = &self.notes[i];
        let land = c.CreateVector3KeyFrameAnimation()?; // a box just ticked springs into place
        for (at, k) in [(0.0, 0.3), (0.55, 1.22), (1.0, 1.0)] { land.InsertKeyFrame(at, Vector3 { X: k, Y: k, Z: 1.0 })?; }
        land.SetDuration(ms(300))?;
        for (at, ticked) in boxes {
            let (x, y, h) = caret_xy(n, at);
            let (ox, oy) = ((x + s).round(), (y + (h - d) / 2.0 + 0.5 * s).round());
            let put = |b: &CompositionBrush, w: f32, o: f32| -> Result<()> {
                let v = c.CreateSpriteVisual()?;
                v.SetBrush(b)?;
                v.SetSize(v2(w, w))?;
                v.SetOffset(v3(ox + o, oy + o))?;
                if new == Some(at) { v.SetCenterPoint(v3(w / 2.0, w / 2.0))?; v.StartAnimation(h!("Scale"), &land)?; }
                n.ui.boxes.Children()?.InsertAtTop(&v)
            };
            if ticked {
                let f = c.CreateSpriteVisual()?;
                solid(&c, &f, tint, d, d, 4.5 * s * z)?;
                f.SetOffset(v3(ox, oy))?;
                if new == Some(at) { f.SetCenterPoint(v3(d / 2.0, d / 2.0))?; f.StartAnimation(h!("Scale"), &land)?; }
                n.ui.boxes.Children()?.InsertAtTop(&f)?;
                if let Some(b) = &tick { put(b, d * 11.0 / 15.0, d * 2.0 / 15.0)?; }
            } else if let Some(b) = &open { put(b, d, 0.0)?; }
        }
        self.note_place(i, true)?;
        if new.is_some() && matches!(nt::count(&self.notes[i].text), (d, n) if d == n && n > 1) { self.note_shine(i, 1)?; } // the whole list done
        self.note_foot(i)
    }

    /// The caret, the selection and the scroll: all that moves without the text changing. `follow`: the caret kept in view.
    fn note_place(&mut self, i: usize, follow: bool) -> Result<()> {
        let (s, c) = (self.s, self.c.clone());
        let (bx, by, bw, bh) = self.body_rect(i);
        let n = &mut self.notes[i];
        let (x, y, h) = caret_xy(n, if n.text.is_empty() { 0 } else { n.at });
        let was = n.scroll;
        if follow {
            if y < n.scroll { n.scroll = y; }
            if y + h > n.scroll + bh { n.scroll = y + h - bh; }
        }
        n.scroll = n.scroll.clamp(0.0, (n.tall - bh).max(0.0)).round();
        if n.scroll != was || n.scroll == 0.0 { glide(&c, &n.ui.page, h!("Offset"), v3(0.0, -n.scroll), 140)?; }
        // how far down it is, when there is more than fits
        if n.tall > bh + 1.0 {
            let len = (bh * bh / n.tall).max(24.0 * s);
            solid(&c, &n.ui.thumb, Rgba(255, 255, 255, 0.24), 3.0 * s, len, 1.5 * s)?;
            glide(&c, &n.ui.thumb, h!("Offset"), v3(bx + bw + 8.0 * s, by + (bh - len) * n.scroll / (n.tall - bh)), 140)?;
            n.ui.thumb.SetOpacity(1.0)?;
        } else { n.ui.thumb.SetOpacity(0.0)?; }
        // the caret glides to its place and blinks once it rests
        n.ui.caret.StopAnimation(h!("Opacity"))?;
        if n.focused && n.at == n.anchor {
            solid(&c, &n.ui.caret, COLORS[n.color].0, (2.0 * s).max(1.0), h.round(), 1.0 * s)?;
            glide(&c, &n.ui.caret, h!("Offset"), v3(x.round(), y.round()), 60)?;
            let blink = c.CreateScalarKeyFrameAnimation()?;
            for (at, v) in [(0.0, 1.0), (0.45, 1.0), (0.55, 0.0), (0.95, 0.0), (1.0, 1.0)] { blink.InsertKeyFrame(at, v)?; }
            blink.SetDuration(ms(1060))?;
            blink.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            n.ui.caret.StartAnimation(h!("Opacity"), &blink)?;
        } else { n.ui.caret.SetOpacity(0.0)?; }
        n.ui.sel.Children()?.RemoveAll()?;
        let (a, b) = (n.at.min(n.anchor), n.at.max(n.anchor));
        if b > a { lay_under(&c, n, &n.ui.sel, a, b - a, if n.focused { Rgba(10, 132, 255, 0.45) } else { Rgba(255, 255, 255, 0.14) }, s)?; }
        // the styles come up with a selection and go with it (not while it is still being dragged)
        if !n.selecting {
            match (b > a && n.focused, n.bar) { (true, Bar::Main) => self.note_mode(i, Bar::Style), (true, Bar::Style) => self.note_bar(i)?, (false, Bar::Style) => self.note_mode(i, Bar::Main), _ => {} }
        }
        Ok(())
    }

    // ---------- rolled up ----------

    fn note_roll(&mut self, i: usize, on: bool) {
        if self.notes[i].rolled == on || self.notes[i].gone.is_some() { return; }
        self.notes[i].rolled = on;
        self.notes[i].bar = Bar::Main;
        let _ = self.note_bar(i);
        let _ = self.note_title(i);
        self.note_fold(i, on);
        self.notes_save();
    }
    /// Its height to the bar's, or back to its own: the glass shrinks, then the window (or the window grows first).
    fn note_fold(&mut self, i: usize, on: bool) {
        let (h, (w, tall), head) = (self.notes[i].hwnd, self.note_size(i), self.head_px());
        unsafe {
            let _ = KillTimer(h, T_ROLL);
            if on { SetTimer(h, T_ROLL, 230, None); } else { let _ = SetWindowPos(h, None, 0, 0, w as i32, tall as i32, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); }
        }
        let to = if on { head as f32 } else { tall };
        let ui = &self.notes[i].ui;
        let grow = |g: &CompositionRoundedRectangleGeometry, v: Vector2| -> Result<()> {
            let a = self.c.CreateVector2KeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1.0, v, &self.c.CreateCubicBezierEasingFunction(v2(0.25, 0.9), v2(0.3, 1.0))?)?;
            a.SetDuration(ms(220))?;
            g.StartAnimation(h!("Size"), &a)
        };
        let _ = grow(&ui.clip, v2(w, to));
        let _ = grow(&ui.edge, v2(w - 1.0, to - 1.0));
        for v in [ui.body.cast::<Visual>(), ui.foot.cast(), ui.thumb.cast()].into_iter().flatten() { let _ = v.SetIsVisible(true); }
        let _ = self.notes[i].root.SetCenterPoint(Vector3 { X: w / 2.0, Y: to / 2.0, Z: 0.0 });
    }
    fn note_pin(&mut self, i: usize, on: bool) {
        self.notes[i].pin = on;
        unsafe { let _ = SetWindowPos(self.notes[i].hwnd, if on { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
    }

    // ---------- changed ----------

    /// A change to the text: kept for Ctrl+Z (one step per pause in typing), laid out, saved shortly.
    fn note_edit(&mut self, i: usize, text: Vec<Ch>, at: usize, how: Edit) {
        let n = &mut self.notes[i];
        let typing = how == Edit::Typing;
        if !(typing && n.typed.is_some_and(|t| t.elapsed().as_millis() < 900)) { n.undo.push((n.text.clone(), n.at)); if n.undo.len() > 200 { n.undo.remove(0); } }
        n.redo.clear();
        n.typed = typing.then(Instant::now);
        n.text = text;
        n.at = at.min(n.text.len());
        n.anchor = n.at;
        if let Err(e) = self.note_text(i) { log(&format!("note: {e}")); }
        self.note_later(i);
    }
    fn note_back(&mut self, i: usize, redo: bool) {
        let n = &mut self.notes[i];
        let Some((t, at)) = (if redo { n.redo.pop() } else { n.undo.pop() }) else { return };
        let now = (std::mem::replace(&mut n.text, t), n.at);
        if redo { n.undo.push(now) } else { n.redo.push(now) }
        (n.at, n.anchor, n.typed, n.pen) = (at, at, None, None);
        let _ = self.note_text(i);
        self.note_later(i);
    }
    /// the selection's ends, in order
    fn note_sel(&self, i: usize) -> (usize, usize) { let n = &self.notes[i]; (n.at.min(n.anchor), n.at.max(n.anchor)) }
    /// the text with the selection replaced by `ins`, and where the caret lands
    fn replaced(&self, i: usize, ins: &[Ch]) -> (Vec<Ch>, usize) {
        let (a, b) = self.note_sel(i);
        let mut v = self.notes[i].text.clone();
        v.splice(a..b, ins.iter().copied());
        (v, a + ins.len())
    }
    /// the lines of the selection changed by `f`: the same lines stay selected
    fn note_lines(&mut self, i: usize, f: impl FnOnce(&[Ch], usize, usize) -> Vec<Ch>) {
        let (a, b) = self.note_sel(i);
        let n = &self.notes[i];
        let t = f(&n.text, a, b);
        let (grew, st) = (t.len() as isize - n.text.len() as isize, nt::line_of(&n.text, a).0);
        let end = (b as isize + grew).max(st as isize) as usize;
        self.note_edit(i, t, end, Edit::Whole);
        if b > a { self.notes[i].anchor = st; let _ = self.note_place(i, true); }
    }
    fn note_style(&mut self, i: usize, bit: u8) {
        let (a, b) = self.note_sel(i);
        let n = &mut self.notes[i];
        if a == b { n.pen = Some(n.pen.unwrap_or_else(|| style_at(&n.text, a)) ^ bit); return; }
        let (mut t, at, anchor) = (n.text.clone(), n.at, n.anchor);
        nt::toggle_style(&mut t, a, b, bit);
        self.note_edit(i, t, at, Edit::Whole);
        self.notes[i].anchor = anchor;
        let _ = self.note_place(i, true);
    }

    fn note_button(&mut self, i: usize, b: NBtn) {
        let h = self.notes[i].hwnd;
        match b {
            NBtn::Palette => self.note_mode(i, Bar::Palette),
            NBtn::More => self.note_mode(i, Bar::More),
            NBtn::Back => { let to = if self.notes[i].bar == Bar::Bell { Bar::More } else { Bar::Main }; self.note_mode(i, to); }
            NBtn::Bell => self.note_mode(i, Bar::Bell),
            NBtn::Soon(k) => {
                let now = when::now();
                let Some((at, _)) = when::parse(&[SOON[k].1], now, true) else { return };
                let n = &self.notes[i];
                let (t, p) = nt::set_bell(&n.text, n.at, at, now);
                self.note_mode(i, Bar::Main);
                self.note_edit(i, t, p, Edit::Whole);
            }
            NBtn::Paint(k) => { self.notes[i].color = k; self.notes[i].bar = Bar::Main; let _ = self.note_chrome(i); let _ = self.note_text(i); self.notes_save(); }
            NBtn::List => self.note_lines(i, |t, a, b| nt::toggle_list(t, a, b, nt::Kind::Box)),
            NBtn::Bullets => self.note_lines(i, |t, a, b| nt::toggle_list(t, a, b, nt::Kind::Dot)),
            NBtn::Style(s) => self.note_style(i, s),
            NBtn::New => self.note_new(Some(h)),
            NBtn::Copy => { let (a, b) = self.note_sel(i); let t = &self.notes[i].text; clip_set(&nt::raw(if b > a { &t[a..b] } else { t })); self.note_mode(i, if b > a { Bar::Style } else { Bar::Main }); }
            NBtn::Pin => { let on = !self.notes[i].pin; self.note_pin(i, on); self.note_mode(i, Bar::Main); self.notes_save(); }
            NBtn::Twin => {
                let mut v = Self::note_value(&self.notes[i]);
                let d = (28.0 * self.s) as i32;
                (v["x"], v["y"]) = (json!(self.notes[i].rect.left + d), json!(self.notes[i].rect.top + d));
                self.note_mode(i, Bar::Main);
                match self.note_from(&v) { Ok(()) => self.note_born(), Err(e) => log(&format!("note: {e}")) }
            }
            NBtn::Sweep => { let t = nt::sweep(&self.notes[i].text); self.note_mode(i, Bar::Main); if t.len() != self.notes[i].text.len() { let at = self.notes[i].at; self.note_edit(i, t, at, Edit::Whole); } }
            NBtn::Roll => { let on = !self.notes[i].rolled; self.note_roll(i, on); }
            NBtn::Delete => self.note_throw(i),
            NBtn::Undo => if let Some(id) = self.notes[i].gone { self.note_restore(id) },
        }
    }

    // ---------- the note's window ----------

    /// Everything the note's window gets; None: the system's default.
    pub fn note_msg(&mut self, h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let i = self.note_idx(h)?;
        let (x, y) = ((lp.0 & 0xffff) as i16 as f32, ((lp.0 >> 16) & 0xffff) as i16 as f32);
        let s = self.s;
        let small = self.notes[i].rolled || self.notes[i].gone.is_some();
        const NONE: Option<LRESULT> = Some(LRESULT(0));
        match msg {
            WM_NCHITTEST => {
                let r = self.notes[i].rect;
                let (px, py) = (x - r.left as f32, y - r.top as f32);
                let (w, hh) = self.note_size(i);
                let ht = |v: u32| Some(LRESULT(v as isize));
                if !small {
                    let e = EDGE * s;
                    let (l, r, t, b) = (px < e, px > w - e, py < e / 2.0, py > hh - e);
                    // a corner is easier to take than an edge
                    let (cl, cr, ct, cb) = (px < 3.0 * e, px > w - 3.0 * e, py < 2.0 * e, py > hh - 3.0 * e);
                    if (b && cr) || (r && cb) { return ht(HTBOTTOMRIGHT); }
                    if (b && cl) || (l && cb) { return ht(HTBOTTOMLEFT); }
                    if (t && cr) || (r && ct) { return ht(HTTOPRIGHT); }
                    if (t && cl) || (l && ct) { return ht(HTTOPLEFT); }
                    if l { return ht(HTLEFT); }
                    if r { return ht(HTRIGHT); }
                    if b { return ht(HTBOTTOM); }
                    if t { return ht(HTTOP); }
                }
                // the top bar moves it (the system's own move), but for its buttons
                if py < HEAD * s && !self.notes[i].ui.btns.iter().any(|b| inside(&b.0, px, py)) { return ht(HTCAPTION); }
                ht(HTCLIENT)
            }
            WM_NCLBUTTONDBLCLK => { if wp.0 as u32 == HTCAPTION { let on = !self.notes[i].rolled; self.note_roll(i, on); } NONE }
            WM_NCRBUTTONUP | WM_RBUTTONUP => { if !small { let to = if self.notes[i].bar == Bar::Main { Bar::More } else { Bar::Main }; self.note_mode(i, to); } NONE }
            WM_GETMINMAXINFO => {
                let mm = unsafe { &mut *(lp.0 as *mut MINMAXINFO) };
                mm.ptMinTrackSize = POINT { x: (MIN_W * s) as i32, y: if small { self.head_px() } else { (MIN_H * s) as i32 } };
                NONE
            }
            WM_ENTERSIZEMOVE => { let (p, r) = (cursor(), self.notes[i].rect); self.notes[i].grip = Some((p.x - r.left, p.y - r.top)); NONE }
            WM_MOVING => {
                let (gx, gy) = self.notes[i].grip?;
                let r = unsafe { &mut *(lp.0 as *mut RECT) };
                let (p, w, hh) = (cursor(), r.right - r.left, r.bottom - r.top);
                let (mut x, mut y) = (p.x - gx, p.y - gy); // from the cursor: once drawn to an edge it still comes away
                if !down(VK_SHIFT.0) {
                    let head = self.head_px();
                    let others: Vec<_> = self.notes.iter().enumerate().filter(|(k, n)| *k != i && n.shown).map(|(_, n)| (n.rect.left, n.rect.top, n.rect.right, if n.rolled || n.gone.is_some() { n.rect.top + head } else { n.rect.bottom })).collect();
                    (x, y) = nt::snap((x, y, w, hh), work_area(&RECT { left: p.x, top: p.y, right: p.x + 1, bottom: p.y + 1 }), &others, (GAP * s) as i32, (10.0 * s) as i32);
                }
                *r = RECT { left: x, top: y, right: x + w, bottom: y + hh };
                Some(LRESULT(1))
            }
            WM_EXITSIZEMOVE => { self.notes[i].grip = None; self.notes_save(); NONE }
            WM_WINDOWPOSCHANGED => {
                let mut r = RECT::default();
                if unsafe { GetWindowRect(h, &mut r) }.is_err() { return None; }
                let n = &mut self.notes[i];
                if small || r.bottom - r.top < (MIN_H * s) as i32 / 2 { r.bottom = r.top + n.rect.bottom - n.rect.top; } // rolled up: its own height is kept
                n.rect = r;
                if n.built != (0, 0) && n.built != (r.right - r.left, r.bottom - r.top) { let _ = self.note_chrome(i); let _ = self.note_text(i); }
                NONE
            }
            WM_SETCURSOR => {
                if lp.0 as u32 & 0xffff != HTCLIENT { return None; }
                let (p, r) = (cursor(), self.notes[i].rect);
                let (px, py) = ((p.x - r.left) as f32, (p.y - r.top) as f32);
                let (_, by, _, bh) = self.body_rect(i);
                let id = if small || py < by || py > by + bh { IDC_ARROW } else if self.note_link(i, px, py).is_some() { IDC_HAND } else if self.note_box(i, px, py).is_some() { IDC_ARROW } else { IDC_IBEAM };
                unsafe { let _ = SetCursor(LoadCursorW(None, id).unwrap_or_default()); }
                Some(LRESULT(1))
            }
            WM_SETFOCUS | WM_KILLFOCUS => {
                let n = &mut self.notes[i];
                n.focused = msg == WM_SETFOCUS;
                (n.typed, n.pen) = (None, None);
                if !n.focused && matches!(n.bar, Bar::Palette | Bar::More | Bar::Bell) { self.note_mode(i, Bar::Main); }
                let _ = self.note_rim(i);
                let _ = self.note_bar_show(i);
                let _ = self.note_place(i, false);
                NONE
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { self.note_down(i, x, y, msg == WM_LBUTTONDBLCLK); NONE }
            WM_MOUSEMOVE | WM_NCMOUSEMOVE => {
                let (px, py) = if msg == WM_MOUSEMOVE { (x, y) } else { (-1.0, -1.0) };
                self.note_hover(i, px, py, msg == WM_NCMOUSEMOVE);
                if self.notes[i].selecting {
                    let pos = self.note_pos(i, px, py).0;
                    if pos != self.notes[i].at { self.notes[i].at = pos; let _ = self.note_place(i, true); }
                }
                NONE
            }
            WM_LBUTTONUP => {
                unsafe { let _ = ReleaseCapture(); }
                let n = &mut self.notes[i];
                let link = n.pressed.take().filter(|_| n.at == n.anchor);
                if std::mem::take(&mut n.selecting) { let _ = self.note_place(i, true); }
                if let Some(&(a, b)) = link.and_then(|k| self.notes[i].links.get(k)) {
                    let cmd = nt::open(&nt::string(&self.notes[i].text[a..b]));
                    self.send(&cmd);
                }
                NONE
            }
            WM_MOUSELEAVE_ | 0x02A2 => {
                // from the bar to the body (or back) it is still over the note
                let (p, r) = (cursor(), self.notes[i].rect);
                let bottom = if small { r.top + self.head_px() } else { r.bottom };
                let n = &mut self.notes[i];
                n.hot = p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < bottom && unsafe { WindowFromPoint(p) } == h;
                n.over = None;
                for b in &n.ui.btns { let _ = b.2.SetOpacity(0.0); }
                let _ = self.note_bar_show(i);
                let _ = self.note_foot(i);
                NONE
            }
            WM_MOUSEWHEEL => {
                let d = ((wp.0 >> 16) & 0xffff) as i16 as f32 / 120.0;
                if wp.0 & 8 != 0 { let z = self.notes[i].zoom + 0.1 * d.signum(); self.note_zoom(i, z); return NONE; }
                self.notes[i].scroll -= d * 3.0 * FONT * 1.35 * s;
                let _ = self.note_place(i, false);
                NONE
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let vk = wp.0 as u16;
                if msg == WM_SYSKEYDOWN {
                    // Alt+Up / Alt+Down only; Alt+F4 and the rest are the system's
                    if !matches!(vk, 0x26 | 0x28) { return if vk == 0x73 { NONE } else { None }; }
                    let n = &self.notes[i];
                    if let Some((t, at)) = nt::move_line(&n.text, n.at, vk == 0x28) { self.note_edit(i, t, at, Edit::Whole); }
                    return NONE;
                }
                if self.notes[i].gone.is_some() { return NONE; }
                if self.notes[i].rolled && !(0x10..=0x12).contains(&vk) { self.note_roll(i, false); }
                self.note_key(i, vk as u32);
                NONE
            }
            WM_CHAR => {
                let u = wp.0 as u16;
                if u < 0x20 || u == 0x7F || self.notes[i].gone.is_some() { return NONE; }
                let a = self.note_sel(i).0;
                let n = &self.notes[i];
                let (t, at) = self.replaced(i, &[Ch(u, n.pen.unwrap_or_else(|| style_at(&n.text, a)))]);
                self.note_edit(i, t, at, Edit::Typing);
                // on its own step: Ctrl+Z gives back what was typed
                let t = &self.notes[i].text;
                let made = match u { 32 => nt::autoform(t, at).or_else(|| nt::remind(t, at, when::now(), false)), 61 => nt::sum(t, at), _ => None };
                if let Some((t, at)) = made { self.note_edit(i, t, at, Edit::Whole); }
                NONE
            }
            WM_CLOSE => NONE,
            WM_TIMER => {
                unsafe { let _ = KillTimer(h, wp.0); }
                match wp.0 {
                    T_SAVE => self.notes_save(),
                    T_HIDE if self.notes[i].gone.is_some() => { let n = self.notes.remove(i); unsafe { let _ = DestroyWindow(n.hwnd); } }
                    T_HIDE => unsafe { let _ = ShowWindow(h, SW_HIDE); },
                    T_ROLL if small => {
                        // under the bar nothing is seen any more: the window ends there too
                        let (w, _) = self.note_size(i);
                        unsafe { let _ = SetWindowPos(h, None, 0, 0, w as i32, self.head_px(), SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); }
                    }
                    T_GONE => self.note_drop(i),
                    _ => {}
                }
                NONE
            }
            _ => None,
        }
    }

    fn note_zoom(&mut self, i: usize, z: f32) {
        self.notes[i].zoom = (z.clamp(0.8, 1.8) * 10.0).round() / 10.0;
        let _ = self.note_text(i);
        self.note_later(i);
    }

    fn note_hover(&mut self, i: usize, x: f32, y: f32, bar: bool) {
        let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: if bar { TME_LEAVE | windows::Win32::UI::Input::KeyboardAndMouse::TME_NONCLIENT } else { TME_LEAVE }, hwndTrack: self.notes[i].hwnd, dwHoverTime: 0 };
        unsafe { let _ = TrackMouseEvent(&mut t); }
        let n = &mut self.notes[i];
        if !n.hot { n.hot = true; let _ = self.note_bar_show(i); }
        let n = &mut self.notes[i];
        let over = n.ui.btns.iter().find(|b| inside(&b.0, x, y)).map(|b| b.1);
        if over == n.over { return; }
        n.over = over;
        for b in &n.ui.btns { let _ = b.2.SetOpacity(if Some(b.1) == over { 1.0 } else { 0.0 }); }
        let _ = self.note_foot(i);
    }

    /// the text position under (x, y) of the window, and whether that is on a letter
    fn note_pos(&self, i: usize, x: f32, y: f32) -> (usize, bool) {
        let (bx, by, ..) = self.body_rect(i);
        let n = &self.notes[i];
        let Some(l) = n.layout.as_ref().filter(|_| !n.text.is_empty()) else { return (0, false) };
        let (mut trailing, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        if unsafe { l.HitTestPoint(x - bx, y - by + n.scroll, &mut trailing, &mut inside, &mut m) }.is_err() { return (n.at, false); }
        ((m.textPosition as usize + if trailing.as_bool() { m.length as usize } else { 0 }).min(n.text.len()), inside.as_bool())
    }
    fn note_link(&self, i: usize, x: f32, y: f32) -> Option<usize> {
        let (p, on) = self.note_pos(i, x, y);
        self.notes[i].links.iter().position(|&(a, b)| on && p >= a && p <= b)
    }
    /// the to-do whose box is under (x, y): where its mark is
    fn note_box(&self, i: usize, x: f32, y: f32) -> Option<usize> {
        let t = &self.notes[i].text;
        let it = nt::item(t, nt::line_of(t, self.note_pos(i, x, y).0).0).filter(|it| matches!(it.kind, nt::Kind::Box | nt::Kind::Tick))?;
        let ((mx, my, mh), (tx, ..)) = (caret_xy(&self.notes[i], it.at), caret_xy(&self.notes[i], it.text));
        let (bx, by, ..) = self.body_rect(i);
        let (px, py) = (x - bx, y - by + self.notes[i].scroll);
        (px >= mx - 4.0 * self.s && px < tx - 1.0 && py >= my && py <= my + mh).then_some(it.at)
    }

    fn note_down(&mut self, i: usize, x: f32, y: f32, double: bool) {
        let s = self.s;
        let h = self.notes[i].hwnd;
        unsafe { let _ = SetFocus(h); }
        if let Some(b) = self.notes[i].ui.btns.iter().find(|b| inside(&b.0, x, y)).map(|b| b.1) { self.note_button(i, b); return; }
        if y < HEAD * s || self.notes[i].gone.is_some() { return; }
        if matches!(self.notes[i].bar, Bar::Palette | Bar::More | Bar::Bell) { self.note_mode(i, Bar::Main); }
        // a box: ticked or unticked, the caret stays where it was
        if let Some(at) = self.note_box(i, x, y) {
            let n = &self.notes[i];
            let (mut t, keep) = (n.text.clone(), n.at);
            let tick = t[at].0 == nt::BOX;
            t[at].0 = if tick { nt::TICK } else { nt::BOX };
            self.notes[i].ticked = tick.then_some(at);
            self.note_edit(i, t, keep, Edit::Whole);
            return;
        }
        let (pos, _) = self.note_pos(i, x, y);
        let link = self.note_link(i, x, y);
        let shift = down(VK_SHIFT.0);
        let third = self.notes[i].double.take().is_some_and(|t| t.elapsed().as_millis() < unsafe { GetDoubleClickTime() } as u128);
        let n = &mut self.notes[i];
        (n.typed, n.pen) = (None, None);
        if double {
            // the word under the cursor; once more, its line
            let a = n.text[..pos].iter().rposition(|&c| nt::is_space(c)).map_or(0, |p| p + 1);
            let b = n.text[pos..].iter().position(|&c| nt::is_space(c)).map_or(n.text.len(), |p| pos + p);
            (n.anchor, n.at, n.double) = (a, b, Some(Instant::now()));
        } else if third {
            (n.anchor, n.at) = nt::line_of(&n.text, pos);
        } else {
            n.at = pos;
            if !shift { n.anchor = pos; }
            (n.selecting, n.pressed) = (true, link.filter(|_| !shift));
            unsafe { SetCapture(h); }
        }
        let _ = self.note_place(i, true);
    }

    fn note_key(&mut self, i: usize, vk: u32) {
        let shift = down(VK_SHIFT.0);
        let ctrl = down(VK_CONTROL.0) && !down(VK_MENU.0); // AltGr types, it isn't Ctrl
        let n = &self.notes[i];
        let (t, at, len) = (&n.text, n.at, n.text.len());
        let (a, b) = self.note_sel(i);
        let word_left = |mut p: usize| { while p > 0 && nt::is_space(t[p - 1]) { p -= 1; } while p > 0 && !nt::is_space(t[p - 1]) { p -= 1; } p };
        let word_right = |mut p: usize| { while p < len && !nt::is_space(t[p]) { p += 1; } while p < len && nt::is_space(t[p]) { p += 1; } p };
        // a surrogate pair moves as one
        let left = |p: usize| if p >= 2 && (0xDC00..0xE000).contains(&t[p - 1].0) { p - 2 } else { p.saturating_sub(1) };
        let right = |p: usize| if p + 1 < len && (0xD800..0xDC00).contains(&t[p].0) { p + 2 } else { (p + 1).min(len) };
        let by = |dy: f32| -> usize {
            let (x, y, h) = caret_xy(n, at);
            let (bx, by, ..) = self.body_rect(i);
            self.note_pos(i, x + bx, y + by - n.scroll + h / 2.0 + dy).0
        };
        let (h, page) = (caret_xy(n, at).2, self.body_rect(i).3);
        // Home goes to the item's words first, then to its mark
        let home = || { let (st, _) = nt::line_of(t, at); nt::item(t, st).map(|it| it.text).filter(|&p| at != p && at >= p).unwrap_or(st) };
        let to = match vk {
            0x25 => Some(if ctrl { word_left(at) } else if !shift && b > a { a } else { left(at) }),
            0x27 => Some(if ctrl { word_right(at) } else if !shift && b > a { b } else { right(at) }),
            0x26 => Some(by(-h)),
            0x28 => Some(by(h)),
            0x21 => Some(by(-page)),
            0x22 => Some(by(page)),
            0x24 => Some(if ctrl { 0 } else { home() }),
            0x23 => Some(if ctrl { len } else { nt::line_of(t, at).1 }),
            _ => None,
        };
        if let Some(p) = to {
            let n = &mut self.notes[i];
            n.at = p;
            if !shift { n.anchor = p; }
            (n.typed, n.pen) = (None, None);
            let _ = self.note_place(i, true);
            return;
        }
        match (vk, ctrl) {
            (0x08 | 0x2E, _) => {
                // Backspace / Delete: the selection, else a character (or a word with Ctrl); Backspace right after a
                // list item's mark takes the mark away
                if b > a { let (t, at) = self.replaced(i, &[]); self.note_edit(i, t, at, Edit::Whole); return; }
                let it = nt::item(t, nt::line_of(t, at).0);
                let (from, upto) = if vk == 0x08 {
                    if let Some(it) = it.filter(|it| it.text == at) { (it.at, at) } else if ctrl { (word_left(at), at) } else { (left(at), at) }
                } else if ctrl { (at, word_right(at)) } else { (at, right(at)) };
                if from == upto { return; }
                let mut v = t.clone();
                v.drain(from..upto);
                self.note_edit(i, v, from, Edit::Typing);
            }
            (0x0D, _) => {
                let (t2, at2) = self.replaced(i, &[]);
                let (t2, at2) = nt::remind(&t2, at2, when::now(), true).unwrap_or((t2, at2));
                let (v, p) = nt::enter(&t2, at2);
                self.note_edit(i, v, p, Edit::Whole);
            }
            (0x09, false) => {
                // in a list, or over several lines: the lines go in or out; else four spaces
                let lines = nt::starts(t, a, b);
                if shift || lines.len() > 1 || nt::item(t, lines[0]).is_some() { self.note_lines(i, |t, a, b| nt::indent(t, a, b, shift)); }
                else { let (t, at) = self.replaced(i, &nt::units("    ")); self.note_edit(i, t, at, Edit::Whole); }
            }
            (0x1B, _) => {
                let n = &mut self.notes[i];
                if n.at != n.anchor { n.anchor = n.at; let _ = self.note_place(i, true); } else { self.note_mode(i, Bar::Main); }
            }
            (0x41, true) => { let n = &mut self.notes[i]; (n.anchor, n.at) = (0, len); let _ = self.note_place(i, false); }
            (0x43 | 0x58, true) => {
                // with nothing selected: the whole line, as editors do
                let (a, b) = if b > a { (a, b) } else { nt::line_of(t, at) };
                if b == a { return; }
                clip_set(&nt::raw(&t[a..b]));
                if vk == 0x58 { let mut v = t.clone(); v.drain(a..b); self.note_edit(i, v, a, Edit::Whole); }
            }
            (0x56, true) => if let Some(v) = clip_get() {
                let (t, at) = self.replaced(i, &clean(&v));
                self.note_edit(i, t, at, Edit::Whole);
            },
            (0x5A, true) => self.note_back(i, shift),
            (0x59, true) => self.note_back(i, true),
            (0x42, true) => self.note_style(i, BOLD),
            (0x49, true) => self.note_style(i, ITALIC),
            (0x55, true) => self.note_style(i, UNDER),
            (0x4D, true) => self.note_style(i, MARK),
            (0x4C, true) => self.note_button(i, if shift { NBtn::Bullets } else { NBtn::List }),
            (0x4E, true) => self.note_new(Some(self.notes[i].hwnd)),
            (0x30 | 0x60, true) => self.note_zoom(i, 1.0),
            (0xBB | 0x6B, true) => { let z = self.notes[i].zoom + 0.1; self.note_zoom(i, z); }
            (0xBD | 0x6D, true) => { let z = self.notes[i].zoom - 0.1; self.note_zoom(i, z); }
            _ => {}
        }
    }

    /// Dock scale changed, or the screens did: placed and drawn again.
    pub(super) fn notes_redraw(&mut self) { for i in 0..self.notes.len() { self.note_home(i); let _ = self.note_chrome(i); let _ = self.note_text(i); } }

    /// for the test probe: every note, as it stands
    pub(super) fn notes_state(&self) -> String {
        self.notes.iter().map(|n| format!("note {} {:?} {:?} at {}..{} rolled {} pin {} gone {} zoom {} shown {} focused {} buttons {:?}\n", n.hwnd.0 as isize, n.rect, n.bar, n.anchor, n.at, n.rolled, n.pin, n.gone.is_some(), n.zoom, n.shown, n.focused,
            n.ui.btns.iter().map(|b| (b.1, (b.0.0 + b.0.2 / 2.0) as i32, (b.0.1 + b.0.3 / 2.0) as i32)).collect::<Vec<_>>())).collect()
    }
}

/// what is typed at `p` is written like the letter before it (in the same line)
fn style_at(t: &[Ch], p: usize) -> u8 { p.checked_sub(1).map_or(0, |k| t[k].1) }

/// the caret's place for text position `p`: x, y (in the text) and line height
fn caret_xy(n: &Note, p: usize) -> (f32, f32, f32) {
    let Some(l) = &n.layout else { return (0.0, 0.0, 18.0) };
    let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
    if unsafe { l.HitTestTextPosition(p as u32, false, &mut x, &mut y, &mut m) }.is_err() { return (0.0, 0.0, 18.0) }
    (x, m.top, m.height)
}
/// `col` behind `len` letters from `a` (a selection, the highlighter)
fn lay_under(c: &Compositor, n: &Note, into: &ContainerVisual, a: usize, len: usize, col: Rgba, s: f32) -> Result<()> {
    let Some(l) = &n.layout else { return Ok(()) };
    let mut count = 0u32;
    let _ = unsafe { l.HitTestTextRange(a as u32, len as u32, 0.0, 0.0, None, &mut count) };
    let mut rs = vec![DWRITE_HIT_TEST_METRICS::default(); count as usize];
    unsafe { l.HitTestTextRange(a as u32, len as u32, 0.0, 0.0, Some(&mut rs), &mut count)? };
    for r in rs.iter().take(count as usize) {
        let v = c.CreateSpriteVisual()?;
        solid(c, &v, col, r.width.max(4.0 * s), r.height, 3.0 * s)?;
        v.SetOffset(v3(r.left, r.top))?;
        into.Children()?.InsertAtTop(&v)?;
    }
    Ok(())
}

pub(super) fn clip_set(t: &[u16]) {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    unsafe {
        if OpenClipboard(None).is_err() { return; }
        let _ = EmptyClipboard();
        let mut v: Vec<u16> = t.iter().flat_map(|&c| if c == 10 { vec![13, 10] } else { vec![c] }).collect();
        v.push(0);
        if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, v.len() * 2) {
            let p = GlobalLock(g) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len());
                let _ = GlobalUnlock(g);
                let _ = SetClipboardData(13, HANDLE(g.0)); // CF_UNICODETEXT
            }
        }
        let _ = CloseClipboard();
    }
}
pub(super) fn clip_get() -> Option<Vec<u16>> {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    unsafe {
        OpenClipboard(None).ok()?;
        let out = GetClipboardData(13).ok().and_then(|h| {
            let p = GlobalLock(HGLOBAL(h.0)) as *const u16;
            if p.is_null() { return None; }
            let mut n = 0;
            while *p.add(n) != 0 && n < 1 << 20 { n += 1; }
            let v = std::slice::from_raw_parts(p, n).to_vec();
            let _ = GlobalUnlock(HGLOBAL(h.0));
            Some(v)
        });
        let _ = CloseClipboard();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::keep;
    #[test]
    fn notes_are_kept_whole_with_a_copy() {
        let dir = std::env::temp_dir().join(format!("omega-notas-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (f, bak) = (dir.join("n.json"), dir.join("n.bak.json"));
        let read = |p: &std::path::Path| std::fs::read_to_string(p).unwrap_or_default();
        keep(&f, &bak, "1").unwrap();
        assert_eq!((read(&f), read(&bak)), ("1".into(), "".into()));
        keep(&f, &bak, "2").unwrap();
        keep(&f, &bak, "3").unwrap();
        assert_eq!((read(&f), read(&bak)), ("3".into(), "1".into()), "the copy is from the day before, not from each save");
        std::fs::OpenOptions::new().write(true).open(&bak).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(90_000)).unwrap();
        keep(&f, &bak, "4").unwrap();
        assert_eq!((read(&f), read(&bak)), ("4".into(), "3".into()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
