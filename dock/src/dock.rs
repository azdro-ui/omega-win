//! The dock: state from every source (agent, audio, media, network, tray), the slots it shows (tray.html's pill, in
//! order), their looks, the living shape and its springs, reveal/conceal, and all interaction.

use crate::agent::{Agent, App, Device, Msg};
use crate::audio::{Audio, Output};
use crate::gfx::{self, Gfx, Line, Rgba, BLUE, TEXT, TEXT2};
use crate::media::{Media, NowPlaying};
use crate::net::{self, Net};
use crate::shape::*;
use crate::spring::Spring;
use crate::taskband::Progress;
use crate::tray::{Click, Tray, TrayIcon, TrayMsg};
use crate::{anim, clawd, icons, log, omega, order, pixel, post};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use windows::{
    core::*,
    Foundation::Numerics::{Vector2, Vector3},
    Foundation::TimeSpan,
    System::DispatcherQueueController,
    UI::Composition::Desktop::DesktopWindowTarget,
    UI::Composition::*,
    Win32::Foundation::*,
    Win32::Graphics::Gdi::*,
    Win32::System::SystemInformation::GetLocalTime,
    Win32::System::WinRT::Composition::ICompositorDesktopInterop,
    Win32::System::WinRT::*,
    Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK},
    Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_SHIFT},
    Win32::UI::Shell::ShellExecuteW,
    Win32::UI::WindowsAndMessaging::*,
};

pub const WM_AGENT: u32 = WM_APP + 1;
pub const WM_AUDIO: u32 = WM_APP + 2;
pub const WM_NET: u32 = WM_APP + 3;
pub const WM_MEDIA: u32 = WM_APP + 4;
pub const WM_TRAY: u32 = WM_APP + 5;
pub const WM_DEMO: u32 = WM_APP + 6;
/// the taskbar or Start took the foreground (agent_win): back above the taskbar
pub const WM_RAISE: u32 = WM_APP + 7;
/// test probe (stress test): 0 = write the state, 1 = start recording frames, 2 = write the frames
pub const WM_PROBE: u32 = WM_APP + 8;
/// opens the Ajustes (the installer's last button; omega-dock --ajustes)
pub const WM_AJUSTES: u32 = WM_APP + 9;
/// a file pressed on the shelf's panel is being dragged out (shelf_ui.rs)
pub const WM_SHELF_DRAG: u32 = WM_APP + 10;
pub const WM_MOUSELEAVE_: u32 = 0x02A3; // not exported by windows 0.58

const T_CONCEAL: usize = 1;
const T_CLOCK: usize = 3;
const T_PREVIEW: usize = 4;
const T_TIP: usize = 5;
const T_BRIGHT: usize = 6;
const T_NET: usize = 7;
const T_MENU: usize = 8;
const T_PANEL: usize = 9;
const T_OMEGA: usize = 10;
const T_CLAWD: usize = 11;
const T_HOLD: usize = 12;
const T_RAISE: usize = 13;
const T_OCCLUDE: usize = 14;
const T_AJ_SAVE: usize = 15;
const T_MEDIA: usize = 16;
const T_MIX: usize = 17;
const T_TIMER: usize = 18;
const T_SPRING: usize = 19;
const HOLD_MS: u32 = 320; // click and hold: the item lifts, ready to be dragged
const SHIFT_SPRING: (f32, f32) = (0.32, 0.8); // neighbours making room under a drag: one soft overshoot
const PRESS: f32 = -0.4; // a pressed item: this much of the lift, the other way
const LIFT_SPRING: (f32, f32) = (0.26, 0.62); // the dragged item rising off the pill, a little bouncy
const CLAUDE_TEXT: f32 = 104.0; // the status line's width (DIP) in the Claude slot

const BOTTOM: f32 = 4.0; // gap to the screen's bottom edge (tray.js GAP)
/// height kept above the pill for panels, widest panel: the Omega Start panel (the window never resizes when one opens)
const PANEL_ROOM: (f32, f32) = (launcher::LH - ABOVE + 12.0, launcher::LW);
const X_SPRING: (f32, f32) = (0.3, 0.92); // swell.x: response (s), damping
const A_SPRING: (f32, f32) = (0.36, 0.78); // swell.a
const PANEL_SPRING: (f32, f32) = (0.42, 0.8); // panels rise with --ease-spring's single soft overshoot
const CONCEAL_MS: u32 = 450; // tray.js conceal delay when a maximized window comes up
const CONCEAL_FS_MS: u32 = 220; // over full screen: quick, but a cursor bouncing off the edge doesn't flicker it (games: at once)
// Omega Motion v2 (2026-12-10). Up: a small, slim capsule rises from under the edge, then stretches out to its whole
// width (and to its full height, wobbling once like a liquid), each icon popping in as the glass reaches it, centre
// first. Down: the icons leave first, then the glass draws in a little and accelerates away under the edge, gone
// before it could linger (an ease-in, not a spring: a spring starts with a jolt and ends with a long tail).
const RISE: (f32, f32) = (0.46, 0.78); // up from the edge: one soft overshoot, like an iOS sheet
const LAUNCH: f32 = -4.0; // and a flick up to start (per s): on screen within 42 ms, not 58
const STRETCH: (f32, f32) = (0.44, 0.7); // the capsule widening, a touch bouncier: it reads as elastic
const STRETCH_AT: f32 = 0.6; // the stretch starts once the capsule is this far from up (it rises small first)
const SHRINK: (f32, f32) = (0.3, 1.0);
const INHALE: f32 = 0.8; // going away the glass narrows to this much of its width (drawing in, not imploding)
const SINK_DELAY: f32 = 0.05; // s: the icons get a head start
const SINK_DUR: f32 = 0.24; // s: the glass's ease-in under the edge
const POP_IN: (f32, f32) = (0.36, 0.64); // an icon popping in: overshoots, settles
const POP_OUT: (f32, f32) = (0.18, 1.0);
const SMALL: f32 = 1.3; // the capsule it starts as, in pill heights
const SLIM: f32 = 0.76; // and its height then, of the pill's
const PREVIEW_MS: u32 = 550; // tray.js previewHover
const PEND_MS: u32 = 300; // resting on an app with pendências: its stretch
const TIP_MS: u32 = 260; // first label after resting; then instant while moving between items
/// battery rings shown (tray.js SLOTS = 3), and the low level (red ring, Windows notification): both set in the panel
fn batt_slots() -> usize { crate::settings::num("/dock/battery_slots", 3.0).clamp(1.0, 6.0) as usize }
fn low_level() -> u8 { crate::settings::num("/dock/low_battery", 20.0).clamp(5.0, 50.0) as u8 }
const ALIASES: [(&str, &str); 2] = [("25a7:fa7b", "Mouse"), ("25a7:fa7c", "Mouse 2")]; // shared.js
const ZEBAR_TITLE: PCWSTR = w!("Zebar - omega / tray");
const HIDDEN_PROP: PCWSTR = w!("OmegaDockHiddenZebar");
const LAYERED_PROP: PCWSTR = w!("OmegaDockLayeredTaskbar");

/// The real taskbar (auto-hidden, drawn invisible) never takes the dock's clicks: the mouse goes through it while the dock
/// runs. After Quick Settings or the notification centre Windows lifts it into an "immersive" z-band (6) above every
/// topmost window, where no app can follow it: sliding up over the dock it took every click and hover, the icons dead
/// until Explorer restarted (stress test 2026-12-10: 5 of 67 checks; the "aim above the icon" bug). Layered at full
/// opacity it looks exactly the same; transparent, it is skipped by hit-testing. `on = false` (the dock closing) gives it
/// the mouse back; a restarted Explorer (the uninstaller restarts it) makes a plain one anyway.
pub fn taskbar_clickthrough(on: bool) {
    unsafe {
        let me = windows::Win32::System::Threading::GetCurrentProcessId();
        for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut h = HWND::default();
            while let Ok(next) = FindWindowExW(HWND::default(), h, class, PCWSTR::null()) {
                if next.is_invalid() { break; }
                h = next;
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid == me { continue; } // the dock's own tray-icon window has the same class
                let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
                let (layered, clear) = (WS_EX_LAYERED.0, WS_EX_TRANSPARENT.0);
                if on {
                    if ex & (layered | clear) == layered | clear { continue; }
                    if ex & layered == 0 {
                        let _ = SetPropW(h, LAYERED_PROP, HANDLE(1 as _)); // ours to take away again
                        SetWindowLongW(h, GWL_EXSTYLE, (ex | layered) as i32);
                        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
                    }
                    SetWindowLongW(h, GWL_EXSTYLE, (ex | layered | clear) as i32);
                } else {
                    let ours = !RemovePropW(h, LAYERED_PROP).unwrap_or_default().is_invalid();
                    SetWindowLongW(h, GWL_EXSTYLE, (ex & !clear & if ours { !layered } else { !0 }) as i32);
                }
            }
        }
    }
}
const PILL_TINT: Rgba = Rgba(0, 0, 0, 0.58); // the WebView2 dock's DockBackground: black 58% over the blur
const HOVER: Rgba = Rgba(255, 255, 255, 0.08); // .ic:hover

/// One element of the pill, in tray.html's order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Start,
    App(String),
    Trash,
    Sep(u8),
    Art,
    Play,
    More,
    Net,
    Vol,
    Bright,
    Drive,
    Capture,
    /// the floating notes' button (notes.rs), when switched on
    Notes,
    /// files waiting to go somewhere (shelf_ui.rs)
    Shelf,
    Clock,
    Batt(String),
    BattMore,
    BattNone,
    Desk,
    Claude,
}

/// The Claude slot's own visuals: the mascot (animated by the compositor) and the status lines.
struct ClaudeParts { label: SpriteVisual, detail: SpriteVisual, grid: anim::PixelGrid }

/// The "Modo Omega" window (Omeguinha, small, top right) and its pixel canvas.
struct OmegaWin { hwnd: HWND, _target: DesktopWindowTarget, grid: anim::PixelGrid, cv: pixel::Canvas, t0: Instant }

struct Item {
    kind: Kind,
    vis: ContainerVisual,
    hover: SpriteVisual,
    back: SpriteVisual,
    content: SpriteVisual,
    dot: SpriteVisual,
    badge: SpriteVisual,
    badge_txt: SpriteVisual,
    pend: SpriteVisual,
    sig: String,
    tip: String,
    content_y: f32,
    claude: Option<ClaudeParts>,
    ring: Option<ring::Ring>,
    /// a ring that has just closed, on its way out
    ring_out: Option<ShapeVisual>,
    /// the clock's time (digits.rs)
    digits: Option<digits::Digits>,
    shift: Spring, // px off its slot: making room under a drag, or landing after one
    lift: Spring,  // 0..1: picked up
    pop: Spring,   // 0..1: popped in (the reveal), 0 = shrunk away
    opacity: f32,  // its look's own (an asleep battery is dimmed): the pop multiplies it
}

/// What an item shows, sizes in px.
struct Look {
    content: Option<(CompositionBrush, f32, f32)>,
    radius: f32, // content clip (album art, placeholders)
    back: Option<(Rgba, f32, f32, f32)>,
    hover: Option<(f32, f32, f32)>,
    dot: (f32, u8),
    badge: Option<String>,
    /// the pendência dot (pend_ui.rs)
    pend: Option<Rgba>,
    /// the app's own overlay icon, where the badge goes, and its progress (taskband.rs)
    overlay: Option<CompositionBrush>,
    ring: Option<Progress>,
    opacity: f32,
    tip: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum PanelKind {
    Tray,
    Sound,
    /// what is playing (media_ui.rs), over the album art
    Media,
    /// what an app has pending (pend_ui.rs): over `Dock::pend_key`'s icon
    Pend,
    /// an open app's windows, live, and its pendências under them (wins_ui.rs): a glass card floating over
    /// `Dock::wins_key`'s icon
    Wins,
    Shelf,
    /// the calendar and the timer (clock_ui.rs), over the clock
    Clock,
}
impl PanelKind {
    /// grown out of the dock itself (its material stretched upward, like the Start panel), not a separate panel
    fn stretch(self) -> bool { matches!(self, PanelKind::Pend | PanelKind::Tray) }
}

#[derive(Clone, Debug)]
enum PanelHit {
    Icon(String),
    Slider,
    /// the sound panel's Nth row (mix_ui.rs): its slider
    Knob(usize),
    /// its icon: silent, or not; None = the output itself
    Mute(Option<usize>),
    Output(String),
    Media(crate::media::Cmd),
    /// the app behind the media to the front
    MediaApp(String),
    Pend(pend_ui::PendAct),
    Shelf(shelf_ui::ShelfHit),
    Clock(clock_ui::ClockHit),
    /// a window's card: brings it; its X: closes it
    Win(i64),
    WinClose(i64),
}

/// a panel's clickable area (panel-local px), what it does, and what lights under the cursor
type PanelHits = ((f32, f32, f32, f32), PanelHit, Option<SpriteVisual>);

/// A card of a stretch panel: it comes in on its own, `i`-th in line (draw()); `rect` panel-local px.
struct Card { vis: ContainerVisual, i: usize, rect: (f32, f32, f32, f32) }

struct Panel {
    kind: PanelKind,
    vis: ContainerVisual,
    rect: (f32, f32, f32, f32), // window px
    hits: Vec<PanelHits>,
    t: Spring,
    slider: Option<SliderParts>,
    /// the sound panel's rows
    knobs: Vec<SliderParts>,
    cards: Vec<Card>,
    /// live windows (wins_ui.rs): DWM's, given back when the panel goes
    thumbs: Vec<wins_ui::Thumb>,
}
impl Drop for Panel {
    fn drop(&mut self) { for t in &self.thumbs { t.unregister(); } }
}

/// A panel's slider and what follows it: the speaker and the volume, or the time gone and the track's length.
struct SliderParts {
    lead: SpriteVisual,
    fill: SpriteVisual,
    thumb: SpriteVisual,
    tail: SpriteVisual,
    track_x: f32,
    track_y: f32,
    track_w: f32,
}

struct Tip {
    vis: ContainerVisual,
    bg: SpriteVisual,
    text: SpriteVisual,
    slot: Option<usize>, // the pill item it labels (it follows it while the pill moves)
    shown: bool,
    size: (f32, f32),
    label: String,
}

/// Any item being dragged to a new place in the pill (tray.js reorder, for every item since 2026-12-08).
struct Reorder {
    kind: Kind,
    x0: f32,   // cursor x at the press
    grab: f32, // cursor x minus the item's centre at the press
    x: f32,    // cursor x now
    to: usize, // the slot it would land in
    dragging: bool,
}

pub struct Dock {
    pub hwnd: HWND,
    _ctrl: DispatcherQueueController,
    _target: DesktopWindowTarget,
    c: Compositor,
    gfx: Gfx,
    root: ContainerVisual,
    pill: ContainerVisual,
    shape: CompositionPathGeometry,
    /// the items' layer: clipped to the capsule while it stretches or shrinks, so it reveals them (occlusion)
    content: ContainerVisual,
    content_shape: CompositionPathGeometry,
    content_clip: CompositionGeometricClip,
    content_clipped: bool,
    /// 0..1: the capsule's width, from a small pill to the whole dock (the reveal)
    grow: Spring,
    /// the cursor is over the dock's area (edge.rs): it stays up for that, whatever window gets the mouse messages
    near: bool,
    launcher: Option<launcher::Launcher>,
    /// Start's "All apps": (name, parsing name)
    all_apps: Vec<(String, String)>,
    /// the last command typed in the Start panel (answers.rs)
    run: Option<crate::answers::Run>,
    /// how often each app was opened from the Start panel (its suggestions)
    uses: HashMap<String, u32>,
    /// the Start panel's own pins ("Fixados", right-click a cell) and the recently opened files ("Recomendados")
    start_pins: Vec<String>,
    recent: Vec<(String, String)>,
    items: Vec<Item>,
    lay: Layout,
    s: f32,
    x: Spring,
    a: Spring,
    hide: Spring,
    hovering: bool,
    pub moving: bool,
    last: Instant,
    hit: Vec<(f32, f32)>, // drawn centre, half-width per item (window px)
    hovered: Option<usize>,
    tip: Tip,
    panel: Option<Panel>,
    reo: Option<Reorder>,
    order: Vec<String>, // the order the user dragged the items into (order.rs)
    lit: Option<usize>, // drop target under a file drag
    // data
    apps: Vec<App>,
    app_icons: HashMap<String, CompositionSurfaceBrush>,
    attn: HashSet<String>,
    badges: HashMap<String, String>,
    /// per window (taskband.rs)
    progress: HashMap<i64, Progress>,
    overlays: HashMap<i64, CompositionSurfaceBrush>,
    /// pendências (pend_ui.rs): notifications per app, downloads arriving and how fast (bytes, when, bytes/s), the
    /// app whose capsule is open
    toasts: crate::badges::Toasts,
    downloads: Vec<crate::pendencias::Dl>,
    dl_rate: HashMap<String, (u64, Instant, f64)>,
    pend_key: Option<String>,
    /// the app whose windows are up (wins_ui.rs), the windows and the number of pendências shown, when its cards came
    wins_key: Option<String>,
    wins_shown: Vec<i64>,
    pend_shown: usize,
    cards_born: Instant,
    /// each app's colour, from its icon (its cards are washed with it)
    tints: HashMap<String, Rgba>,
    /// the running light of each download's card (pend_ui.rs), kept across the card's rebuilds
    dl_runs: HashMap<String, SpriteVisual>,
    cycle: HashMap<String, usize>,
    /// the Recycle Bin: items, bytes (its basket's liquid level, bin.rs); -1 until the agent has looked
    trash: (i64, i64),
    shelf: shelf_ui::Shelf,
    bin: Option<bin::Wave>,
    /// the Omega settings inside the Start panel (ajustes.rs)
    ajustes: Option<ajustes::Ajustes>,
    /// the deck asking before something that can't be taken back (alerta.rs)
    alerta: Option<alerta::Alerta>,
    /// Claude asking you (claude_ask.rs): the questions waiting, the ones hidden with their X, the capsule shown
    asks: Vec<crate::claude::Ask>,
    asks_hidden: Vec<String>,
    ask_ui: Option<claude_ask::AskUi>,
    /// the floating notes (notes.rs), and whether they are out
    notes: Vec<notes::Note>,
    notes_shown: bool,
    /// the ones thrown away, for a while (as saved, with when)
    notes_trash: Vec<serde_json::Value>,
    now: Option<NowPlaying>,
    /// where the time bar was dragged to (media_ui.rs)
    seek: Option<crate::media::Timeline>,
    art: Option<(String, CompositionSurfaceBrush)>,
    tray_icons: Vec<TrayIcon>,
    tray_brushes: HashMap<String, (usize, CompositionSurfaceBrush)>,
    net: Net,
    vol: Option<(u8, bool)>,
    outputs: Vec<Output>,
    bright: Option<u8>,
    bright_at: Instant,
    drives: Vec<(char, String)>,
    devices: Vec<Device>,
    known_levels: HashMap<String, u8>,
    prev_levels: HashMap<String, u8>,
    clock: (String, String),
    cal: clock_ui::Cal,
    /// Windows asked for no animations (Settings > Accessibility > Visual effects)
    calm: bool,
    svg_cache: HashMap<String, CompositionSurfaceBrush>,
    // sources
    agent: Option<Agent>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    audio: Option<Audio>,
    media: Option<Media>,
    media_rx: Receiver<Option<NowPlaying>>,
    tray: Option<Tray>,
    tray_rx: Receiver<TrayMsg>,
    _net_watch: Option<net::Watch>,
    maxed: bool,
    hot: bool,
    fullscreen: bool,
    perf: bool,
    game: bool,
    edge_started: bool,
    claude: Option<crate::claude::Status>,
    omega: Option<OmegaWin>,
    clawd: Option<(clawd::Clawd, pixel::Canvas)>,
    /// the easter egg (clawd_dance.rs): the Spotify song last seen (title, artist), what he is typing and since when,
    /// and whether this song is beabadoobee's (then he dances whatever he was doing)
    song: Option<(String, String)>,
    /// the line and when its typing started: None until the dock is up to show it (else it went by unseen)
    say: Option<(String, Option<Instant>)>,
    say_shown: usize,
    /// the edge called it (when), and the last reveals: ms from the call to the dock on screen (the probe shows them)
    hot_at: Option<Instant>,
    /// the heaps last tidied (main.rs tidy)
    tidied: Instant,
    reveals: std::collections::VecDeque<u32>,
    /// the glass's last shape (draw): unchanged, nothing is rebuilt
    shape_key: [f32; 6],
    dance_beab: bool,
    pending_menu: Option<String>,
    /// each app's jump list (tasks, can be pinned), asked for while hovering it: the right-click menu opens at once
    /// (the first ask takes the shell ~0.5 s, once 1.5 s: the menu waited for it, stress test 2026-12-10)
    jump: HashMap<String, (Vec<(String, String)>, bool)>,
    wheel_at: Instant,
    slider_drag: bool,
    /// which of the sound panel's rows is being dragged (None: the main slider)
    knob: Option<usize>,
    mix: Vec<mix_ui::Mix>,
    /// whose sound each process makes: exe, name, icon
    mix_who: HashMap<u32, (String, String, String)>,
    zebar: Option<(HWND, bool)>,
    /// the monitor the dock is on (HMONITOR, 0 = primary): the one whose bottom edge was pushed last
    mon: isize,
    /// the right-click menu (menu_ui.rs)
    menu: Option<menu_ui::Menu>,
    /// frames recorded for the stress test (WM_PROBE 1/2)
    trace: Option<(Instant, String)>,
    /// going away: when the ease-in started and from where (hide follows it instead of its spring)
    sink: Option<(Instant, f32)>,
}

#[path = "launcher.rs"]
mod launcher;
pub use launcher::fold;
#[path = "bin.rs"]
mod bin;
#[path = "ajustes.rs"]
mod ajustes;
#[path = "pend_ui.rs"]
mod pend_ui;
#[path = "wins_ui.rs"]
mod wins_ui;
#[path = "tray_ui.rs"]
mod tray_ui;
#[path = "ring.rs"]
mod ring;
#[path = "media_ui.rs"]
mod media_ui;
use crate::media::filetime as now_filetime;
#[path = "mix_ui.rs"]
mod mix_ui;
#[path = "menu_ui.rs"]
mod menu_ui;
#[path = "shelf_ui.rs"]
mod shelf_ui;
use menu_ui::row;
#[path = "alerta.rs"]
mod alerta;
#[path = "claude_ask.rs"]
mod claude_ask;
#[path = "notes.rs"]
mod notes;
#[path = "digits.rs"]
mod digits;
#[path = "clock_ui.rs"]
mod clock_ui;

/// The capsule outline `pts` (width `full`) narrowed to `w`: the round ends keep their shape, only the straight middle
/// shortens. The reveal's stretch without the oval ends that scaling the shape would give.
fn squeeze(pts: Vec<(f32, f32)>, full: f32, w: f32, r: f32) -> Vec<(f32, f32)> {
    let (mid_full, mid) = ((full - 2.0 * r).max(0.001), (w - 2.0 * r).max(0.0));
    pts.into_iter().map(|(x, y)| {
        let nx = if x <= r { x * (w / (2.0 * r)).min(1.0) } else if x >= full - r { w - (full - x) * (w / (2.0 * r)).min(1.0) } else { r.min(w / 2.0) + (x - r) * mid / mid_full };
        (nx, y)
    }).collect()
}
fn v2(x: f32, y: f32) -> Vector2 { Vector2 { X: x, Y: y } }
fn v3(x: f32, y: f32) -> Vector3 { Vector3 { X: x, Y: y, Z: 0.0 } }
fn ms(n: u32) -> TimeSpan { TimeSpan { Duration: n as i64 * 10_000 } }

fn rounded_clip(c: &Compositor, w: f32, h: f32, r: f32) -> Result<CompositionGeometricClip> {
    let g = c.CreateRoundedRectangleGeometry()?;
    g.SetSize(v2(w, h))?;
    g.SetCornerRadius(v2(r, r))?;
    c.CreateGeometricClipWithGeometry(&g)
}

fn solid(c: &Compositor, sprite: &SpriteVisual, color: Rgba, w: f32, h: f32, r: f32) -> Result<()> {
    sprite.SetBrush(&c.CreateColorBrushWithColor(color.ui())?)?;
    sprite.SetSize(v2(w, h))?;
    sprite.SetClip(&rounded_clip(c, w, h, r)?)
}

/// Opacity (or any scalar) eased to `to` in `ms` by the compositor: no frames from this process.
fn fade(c: &Compositor, obj: &impl Interface, prop: &HSTRING, to: f32, dur: u32) -> Result<()> {
    let a = c.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(1.0, to)?;
    a.SetDuration(ms(dur.max(1)))?;
    obj.cast::<CompositionObject>()?.StartAnimation(prop, &a)
}


fn calm() -> bool {
    let mut on = windows::Win32::Foundation::TRUE;
    unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
    !on.as_bool()
}
fn screen() -> (i32, i32) { unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) } }
fn batt_file() -> std::path::PathBuf { std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".omega\dock-batteries.txt") }

impl Dock {
    pub fn build(hwnd: HWND, s: f32) -> Result<Dock> {
        let ctrl = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let c = Compositor::new()?;
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, true)? };
        let root = c.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        target.SetRoot(&root)?;
        let gfx = Gfx::new(&c)?;

        // the pill: blurred desktop + tint, clipped to the living outline
        let pill = c.CreateContainerVisual()?;
        let shape = c.CreatePathGeometry()?;
        pill.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
        for brush in [c.CreateHostBackdropBrush()?.cast::<CompositionBrush>()?, c.CreateColorBrushWithColor(PILL_TINT.ui())?.cast()?] {
            let v = c.CreateSpriteVisual()?;
            v.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
            v.SetBrush(&brush)?;
            pill.Children()?.InsertAtTop(&v)?;
        }
        root.Children()?.InsertAtTop(&pill)?;
        let content = c.CreateContainerVisual()?;
        content.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        let content_shape = c.CreatePathGeometry()?;
        let content_clip = c.CreateGeometricClipWithGeometry(&content_shape)?;
        root.Children()?.InsertAtTop(&content)?;
        // shown at start, at full width (the items pop in on their own)
        let mut grow = Spring::new(STRETCH, 0.001);
        grow.set(1.0, true);

        let tip = Tip { vis: c.CreateContainerVisual()?, bg: c.CreateSpriteVisual()?, text: c.CreateSpriteVisual()?, slot: None, shown: false, size: (0.0, 0.0), label: String::new() };
        tip.vis.Children()?.InsertAtTop(&tip.bg)?;
        tip.vis.Children()?.InsertAtTop(&tip.text)?;
        tip.vis.SetOpacity(0.0)?;

        let (tx, rx) = channel();
        let (media_tx, media_rx) = channel();
        let (tray_tx, tray_rx) = channel();
        let known_levels = std::fs::read_to_string(batt_file())
            .map(|t| t.lines().filter_map(|l| l.split_once('\t')).filter_map(|(k, v)| Some((k.to_owned(), v.parse().ok()?))).collect())
            .unwrap_or_default();
        let mut d = Dock {
            hwnd, _ctrl: ctrl, _target: target, c, gfx, root, pill, shape, content, content_shape, content_clip, content_clipped: false, grow,
            near: false, launcher: None, all_apps: Vec::new(), run: None, uses: launcher::load_uses(), start_pins: launcher::load_pins(), recent: Vec::new(), items: Vec::new(), lay: layout(&[], s, PANEL_ROOM), s,
            x: Spring::new(X_SPRING, 0.2 * s), a: Spring::new(A_SPRING, 0.002), hide: Spring::new(RISE, 0.002),
            hovering: false, moving: false, last: Instant::now(), hit: Vec::new(), hovered: None, tip, panel: None, reo: None, order: order::load(), lit: None,
            apps: Vec::new(), app_icons: HashMap::new(), badges: HashMap::new(), progress: HashMap::new(), overlays: HashMap::new(), toasts: HashMap::new(), downloads: Vec::new(), dl_rate: HashMap::new(), pend_key: None, wins_key: None, wins_shown: Vec::new(), pend_shown: 0, cards_born: Instant::now(), tints: HashMap::new(), dl_runs: HashMap::new(), attn: HashSet::new(), cycle: HashMap::new(), trash: (-1, -1), shelf: Default::default(), bin: None, ajustes: None, alerta: None, asks: Vec::new(), asks_hidden: Vec::new(), ask_ui: None, notes: Vec::new(), notes_shown: false, notes_trash: Vec::new(), now: None, art: None,
            tray_icons: Vec::new(), tray_brushes: HashMap::new(), net: net::read(), vol: None, outputs: Vec::new(), bright: None,
            bright_at: Instant::now() - Duration::from_secs(10), drives: Vec::new(), devices: Vec::new(), known_levels, prev_levels: HashMap::new(),
            clock: Default::default(), cal: Default::default(), calm: calm(), svg_cache: HashMap::new(), agent: None, tx, rx, audio: None, media: None, media_rx, tray: None,
            tray_rx, _net_watch: None, maxed: false, hot: false, fullscreen: false, perf: false, game: false, edge_started: false, pending_menu: None, jump: HashMap::new(), trace: None, sink: None,
            wheel_at: Instant::now(), slider_drag: false, knob: None, mix: Vec::new(), mix_who: HashMap::new(), zebar: None, claude: None, omega: None, clawd: None, song: None, seek: None, say: None, say_shown: 0, tidied: Instant::now(), hot_at: None, reveals: Default::default(), shape_key: [f32::NAN; 6], dance_beab: false, mon: 0, menu: None,
        };
        d.root.Children()?.InsertAtTop(&d.tip.vis)?;
        // sources: each wakes the UI thread with its own message
        crate::agent::listen(d.tx.clone(), || post(WM_AGENT));
        d.audio = Audio::new(|| post(WM_AUDIO)).map_err(|e| log(&format!("audio: {e}"))).ok();
        if let Some(a) = &d.audio { d.vol = a.state(); d.outputs = a.outputs(); }
        d.media = Some(Media::start(move |n| { let _ = media_tx.send(n); post(WM_MEDIA); }));
        d.tray = Some(Tray::start(move |m| { let _ = tray_tx.send(m); post(WM_TRAY); }));
        d._net_watch = net::Watch::start(|| post(WM_NET));
        unsafe { SetTimer(hwnd, T_NET, 15_000, None); } // Wi-Fi signal (Zebar's provider refreshed every 15 s)
        d.clock_tick();
        d.refresh();
        Ok(d)
    }

    // ---------- what the pill shows ----------

    fn kinds(&self) -> Vec<Kind> {
        // every slot after the apps can be switched off in the customization panel (settings.json /dock/show_*)
        let on = |name: &str| crate::settings::flag(&format!("/dock/show_{name}"), true);
        // the default order is the one the user dragged the dock into on 2026-12-08: apps | (media |) Claude, batteries,
        // hidden icons, network, sound, brightness, drives, capture, clock, Recycle Bin, desktop
        let mut k = vec![Kind::Start];
        k.extend(self.apps.iter().map(|a| Kind::App(a.key.clone())));
        k.push(Kind::Sep(0));
        if self.now.is_some() && on("media") { k.extend([Kind::Art, Kind::Play, Kind::Sep(1)]); }
        if self.claude.is_some() && on("claude") { k.push(Kind::Claude); }
        if on("batteries") {
            let devs = self.sorted_devices();
            let slots = batt_slots();
            if devs.is_empty() {
                k.push(Kind::BattNone);
            } else {
                let extra = devs.len() > slots;
                k.extend(devs.iter().take(if extra { slots - 1 } else { slots }).map(|d| Kind::Batt(d.id.clone())));
                if extra { k.push(Kind::BattMore); }
            }
        }
        if !self.tray_icons.is_empty() && on("tray") { k.push(Kind::More); }
        if on("net") { k.push(Kind::Net); }
        if on("volume") { k.push(Kind::Vol); }
        if self.bright.is_some() && on("brightness") { k.push(Kind::Bright); }
        if !self.drives.is_empty() && on("drives") { k.push(Kind::Drive); }
        if on("capture") { k.push(Kind::Capture); }
        if crate::settings::flag("/dock/show_notes", false) { k.push(Kind::Notes); } // off unless asked for
        if on("clock") { k.push(Kind::Clock); }
        if on("shelf") { k.push(Kind::Shelf); }
        if on("trash") { k.push(Kind::Trash); }
        if on("desktop") { k.push(Kind::Desk); }
        // the user's order; no separator left dangling at an end or next to another
        order::apply(k, &self.order)
    }

    fn sorted_devices(&self) -> Vec<Device> {
        let mut v = self.devices.clone();
        v.sort_by_key(|d| !d.online); // awake devices first (stable: the agent's order otherwise)
        v
    }

    fn slot(&self, k: &Kind) -> Slot {
        let (w, mag) = match k {
            Kind::Start | Kind::App(_) | Kind::Trash => (44.0, true),
            Kind::Art => (38.0, true),
            Kind::Sep(_) => (13.0, false),
            Kind::Clock => {
                let w = self.gfx.measure(&self.clock.0, 13.0, true).max(self.gfx.measure(&self.clock.1, 11.5, false));
                ((w + 20.0).ceil(), false)
            }
            Kind::Batt(_) | Kind::BattMore | Kind::BattNone => (34.0, false),
            Kind::Desk => (15.0, false),
            Kind::Claude => ((8.0 + clawd::W as f32 * self.art_px() / self.s + 8.0 + CLAUDE_TEXT + 4.0).ceil(), false),
            _ => (34.0, false),
        };
        Slot { w, mag }
    }

    fn app(&self, key: &str) -> Option<&App> { self.apps.iter().find(|a| a.key == key) }
    /// what its windows show, the most pressing first
    fn progress_of(&self, a: &App) -> Option<Progress> { a.wins.iter().filter_map(|w| self.progress.get(w)).max().copied() }
    fn device(&self, id: &str) -> Option<&Device> { self.devices.iter().find(|d| d.id == id) }

    /// A cheap signature of what `kind` shows: the item is only redrawn when it changes.
    fn sig(&self, k: &Kind) -> String {
        match k {
            Kind::App(key) => match self.app(key) {
                Some(a) => format!("app|{}|{}|{}|{}|{}|{:?}", a.name, self.app_icons.contains_key(key), a.active, a.wins.len(), self.attn.contains(key), self.badges.get(&key.to_lowercase())) + &format!("|{:?}|{:?}", self.pend_dot(key), self.progress_of(a)),
                None => "app?".into(),
            },
            Kind::Shelf => format!("shelf|{}|{:?}", self.shelf.files.len(), self.shelf.busy),
            Kind::Trash => format!("trash|{}|{}", self.trash.0, self.trash.1 >> 20),
            Kind::Art => format!("art|{:?}|{}", self.now.as_ref().map(|n| (&n.title, &n.artist)), self.art.as_ref().map_or("", |a| &a.0)),
            Kind::Play => format!("play|{}", self.now.as_ref().is_some_and(|n| n.playing)),
            Kind::More => format!("more|{}", self.panel_is(PanelKind::Tray)),
            Kind::Net => format!("net|{}|{}", self.net.icon(), self.net.tip()),
            Kind::Vol => format!("vol|{:?}|{}", self.vol, self.default_out_name()),
            Kind::Bright => format!("bright|{:?}", self.bright),
            Kind::Drive => format!("drive|{:?}", self.drives.last()),
            Kind::Clock => format!("clock|{}|{}", self.clock.0, self.clock.1),
            Kind::Batt(id) => format!("batt|{:?}|{:?}", self.device(id), self.known_levels.get(id)),
            Kind::BattMore => format!("more|{}", self.devices.len()),
            Kind::Claude => format!("claude|{:?}", self.claude),
            other => format!("{other:?}"),
        }
    }

    fn default_out_name(&self) -> String {
        let id = self.audio.as_ref().map(|a| a.default_id.clone()).unwrap_or_default();
        self.outputs.iter().find(|o| o.id == id).map(|o| icons::out_name(&o.name)).unwrap_or_default()
    }

    fn svg(&mut self, name: &str, dip: f32, color: Rgba) -> Option<CompositionBrush> {
        let px = (dip * self.s * 2.0).ceil() as u32; // drawn at 2x: the compositor scales it down, and up when magnified
        let key = format!("{name}|{px}|{color:?}");
        if !self.svg_cache.contains_key(&key) {
            let b = self.gfx.svg_brush(&self.c, name, px, color).map_err(|e| log(&format!("svg {name}: {e}"))).ok()?;
            self.svg_cache.insert(key.clone(), b);
        }
        self.svg_cache.get(&key).and_then(|b| b.cast().ok())
    }

    fn look(&mut self, k: &Kind) -> Look {
        let s = self.s;
        let mut l = Look { content: None, radius: 0.0, back: None, hover: None, dot: (0.0, 0), badge: None, pend: None, overlay: None, ring: None, opacity: 1.0, tip: String::new() };
        let ic = |l: &mut Look| l.hover = Some((34.0 * s, 34.0 * s, 12.0 * s)); // .ic:hover
        let icon = |me: &mut Self, name: &str, dip: f32, color: Rgba| me.svg(name, dip, color).map(|b| (b, dip * s, dip * s));
        match k {
            Kind::Start => { l.content = icon(self, "start", 19.0, BLUE); l.tip = "Iniciar".into(); } // the Windows mark, in the Omega blue
            Kind::App(key) => {
                let Some(a) = self.app(key).cloned() else { return l };
                l.tip = if a.wins.len() > 1 { format!("{} · {} janelas", a.name, a.wins.len()) } else { a.name.clone() };
                l.dot = if a.active { (14.0 * s, 242) } else if !a.wins.is_empty() { (4.0 * s, 128) } else { (0.0, 0) };
                l.badge = self.badges.get(&key.to_lowercase()).filter(|_| crate::settings::flag("/dock/badges", true)).cloned();
                l.pend = self.pend_dot(key);
                l.ring = self.progress_of(&a);
                l.tip += &l.ring.map(ring::words).unwrap_or_default();
                if l.badge.is_none() && crate::settings::flag("/dock/badges", true) { l.overlay = a.wins.iter().find_map(|w| self.overlays.get(w)).and_then(|b| b.cast().ok()); }
                match self.app_icons.get(key) {
                    Some(b) => l.content = b.cast().ok().map(|b| (b, 30.0 * s, 30.0 * s)),
                    None => {
                        // .ph: the first letter on a soft tile
                        l.back = Some((Rgba(255, 255, 255, 0.12), 30.0 * s, 30.0 * s, 9.0 * s));
                        let letter: String = a.name.chars().take(1).collect::<String>().to_uppercase();
                        let px = (30.0 * s) as u32;
                        l.content = self.gfx.text_brush(&self.c, px, px, s, 0, &[Line { text: &letter, size: 14.0, bold: true, color: TEXT, top: 6.0 }]).ok()
                            .and_then(|b| b.cast().ok()).map(|b| (b, 30.0 * s, 30.0 * s));
                    }
                }
            }
            Kind::Trash => {
                // a plain basket; how full it is shows as liquid inside it (bin.rs)
                l.content = icon(self, "basket", 28.0, Rgba(255, 255, 255, 0.82));
                let (n, b) = self.trash;
                l.tip = if n > 0 {
                    let size = if b >= 1 << 30 { format!("{:.1} GB", b as f64 / (1u64 << 30) as f64).replace('.', ",") } else { format!("{} MB", (b >> 20).max(1)) };
                    format!("Lixeira · {n} {} · {size} · botão direito esvazia", if n == 1 { "item" } else { "itens" })
                } else { "Lixeira (vazia)".into() };
            }
            Kind::Sep(_) => l.back = Some((Rgba(255, 255, 255, 0.12), 1.0 * s, 20.0 * s, 0.0)),
            Kind::Art => {
                let n = self.now.clone().unwrap_or_default();
                l.tip = if n.artist.is_empty() { n.title.clone() } else { format!("{} — {}", n.title, n.artist) };
                match &self.art {
                    Some((key, b)) if *key == n.art_key() => { l.content = b.cast().ok().map(|b| (b, 34.0 * s, 34.0 * s)); l.radius = 9.0 * s; }
                    _ => { l.back = Some((Rgba(255, 255, 255, 0.12), 34.0 * s, 34.0 * s, 9.0 * s)); l.content = icon(self, "music", 17.0, TEXT); }
                }
            }
            Kind::Play => {
                let playing = self.now.as_ref().is_some_and(|n| n.playing);
                l.content = icon(self, if playing { "pause" } else { "play" }, 17.0, TEXT);
                l.tip = if playing { "Pausar".into() } else { "Tocar".into() };
                ic(&mut l);
            }
            Kind::More => { l.content = icon(self, if self.panel_is(PanelKind::Tray) { "less" } else { "more" }, 17.0, TEXT); l.tip = "Ícones ocultos".into(); ic(&mut l); }
            Kind::Net => { let n = self.net.icon(); let off = matches!(self.net, net::Net::Off | net::Net::NoInternet(..)); l.content = icon(self, &n, 17.0, if off { gfx::AMBER } else { TEXT }); l.tip = self.net.tip(); ic(&mut l); }
            Kind::Vol => {
                let (v, muted) = self.vol.unwrap_or((0, true));
                l.content = icon(self, if muted || v == 0 { "mute" } else { "volume" }, 17.0, TEXT);
                let out = self.default_out_name();
                l.tip = format!("{}{} · clique para som e saída", if out.is_empty() { String::new() } else { format!("{out}: ") }, if muted { "mudo".into() } else { format!("{v}%") });
                ic(&mut l);
            }
            Kind::Bright => { l.content = icon(self, "sun", 17.0, TEXT); l.tip = format!("Brilho {}% · role para ajustar", self.bright.unwrap_or(0)); ic(&mut l); }
            Kind::Drive => {
                l.content = icon(self, "drive", 17.0, TEXT);
                if let Some((letter, label)) = self.drives.last() { l.tip = format!("{} ({letter}:) · clique abre, botão direito ejeta", if label.is_empty() { "Unidade" } else { label }); }
                ic(&mut l);
            }
            Kind::Capture => { l.content = icon(self, "capture", 17.0, TEXT); l.tip = "Ferramenta de Captura".into(); ic(&mut l); }
            Kind::Shelf => { l.content = icon(self, if self.shelf.files.is_empty() { "shelf" } else { "shelf-full" }, 18.0, if self.shelf.busy.is_some() { BLUE } else { TEXT }); l.tip = self.shelf_tip(); ic(&mut l); }
            Kind::Notes => { l.content = icon(self, "note", 17.0, TEXT); l.tip = "Notas".into(); ic(&mut l); }
            Kind::Clock => {
                let w = self.slot(k).w * s;
                let d = self.clock.1.clone();
                let color = if d.starts_with("Timer") { BLUE } else { TEXT2 };
                l.content = self.gfx.text_brush(&self.c, (w - 20.0 * s).ceil() as u32, (38.0 * s) as u32, s, 1, &[
                    Line { text: &d, size: 11.5, bold: false, color, top: 19.5 },
                ]).ok().and_then(|b| b.cast().ok()).map(|b| (b, w - 20.0 * s, 38.0 * s));
                l.hover = Some((w, 38.0 * s, 12.0 * s));
                l.tip = "Calendário, timer e lembretes".into();
            }
            Kind::Batt(id) => {
                let Some(d) = self.device(id).cloned() else { return l };
                let level = d.level.or_else(|| self.known_levels.get(id).copied()); // a sleeping 2.4G mouse: last reading
                let color = gfx::level_color(level, low_level()); // charging shows as the bolt inside
                let kind = if d.charging { "bolt".to_owned() } else if icons::svg(&d.kind).is_some() { d.kind.clone() } else { "device".to_owned() };
                l.content = self.gfx.chip_brush(&self.c, s, level, color, &kind).ok().and_then(|b| b.cast().ok()).map(|b| (b, 30.0 * s, 30.0 * s));
                l.opacity = if d.online { 1.0 } else { 0.4 };
                l.tip = format!("{} — {}{}", self.alias(&d), level.map_or("–".into(), |v| format!("{v}%")), if d.charging { " · carregando" } else { "" });
            }
            Kind::BattMore => {
                let devs = self.sorted_devices();
                let rest: Vec<String> = devs.iter().skip(batt_slots() - 1).map(|d| self.alias(d)).collect();
                let px = (30.0 * s) as u32;
                l.content = self.gfx.text_brush(&self.c, px, (26.0 * s) as u32, s, 0, &[Line { text: &format!("+{}", rest.len()), size: 12.0, bold: true, color: TEXT2, top: 5.0 }])
                    .ok().and_then(|b| b.cast().ok()).map(|b| (b, 30.0 * s, 26.0 * s));
                l.tip = rest.join(", ");
            }
            Kind::BattNone => {
                l.content = self.gfx.chip_brush(&self.c, s, None, gfx::TEXT3, "bluetooth").ok().and_then(|b| b.cast().ok()).map(|b| (b, 30.0 * s, 30.0 * s));
                l.opacity = 0.4;
                l.tip = "Sem dispositivos".into();
            }
            Kind::Desk => { l.back = Some((Rgba(255, 255, 255, 0.14), 5.0 * s, 28.0 * s, 3.0 * s)); l.tip = "Mostrar área de trabalho".into(); }
            Kind::Claude => {
                let w = self.slot(k).w * s;
                l.hover = Some((w - 4.0 * s, 38.0 * s, 12.0 * s));
                l.tip = self.claude.as_ref().map(|c| format!("Claude: {} {}", c.label, c.detail)).unwrap_or_default();
            }
        }
        l
    }

    /// one pixel of the mascot, in device px (whole pixels: the art stays crisp)
    fn art_px(&self) -> f32 { (2.0 * self.s).round().max(2.0) }

    /// The Claude slot: the mascot's canvas once (clawd.rs paints it 12 times a second), the status lines on every change.
    /// Working = the label in clay with Claude Code's shimmer; needs you (a permission, an error) = steady amber; idle = steady white.
    fn paint_claude(&mut self, i: usize) -> Result<()> {
        let (s, c) = (self.s, self.c.clone());
        let h = 44.0 * s;
        let u = self.art_px();
        let (sw, sh) = (clawd::W as f32 * u, clawd::H as f32 * u);
        let st = self.claude.clone().unwrap_or(crate::claude::Status { label: String::new(), detail: String::new(), waiting: false, idle: false });
        if self.items[i].claude.is_none() {
            let grid = anim::PixelGrid::new(&c, &self.gfx, clawd::W, clawd::H, u)?;
            let art = grid.root.clone();
            art.SetOffset(v3((8.0 * s).round(), ((h - sh) / 2.0).round()))?;
            let (label, detail) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
            let it = &mut self.items[i];
            it.vis.Children()?.InsertAtTop(&art)?;
            it.vis.Children()?.InsertAtTop(&label)?;
            it.vis.Children()?.InsertAtTop(&detail)?;
            it.claude = Some(ClaudeParts { label, detail, grid });
            self.claude_frame();
        }
        let tx = (8.0 * s + sw + 8.0 * s).round();
        let tw = CLAUDE_TEXT * s;
        // the easter egg's line, typed out, with the song under it
        let st = match &self.say {
            Some((text, Some(t0))) => {
                // two lines (one is too narrow for it): the artist, then "é bom demais! ...", typed one after the other
                let n = (t0.elapsed().as_secs_f32() * 22.0) as usize;
                let (who, rest) = text.split_once(" é ").map_or((text.as_str(), String::new()), |(a, b)| (a, format!("é {b}")));
                let k = who.chars().count();
                crate::claude::Status { label: who.chars().take(n).collect(), detail: rest.chars().take(n.saturating_sub(k)).collect(), waiting: false, idle: true }
            }
            _ => st,
        };
        let label_brush: CompositionBrush = if st.waiting {
            self.gfx.text_brush(&c, tw.ceil() as u32, (18.0 * s).ceil() as u32, s, -1, &[Line { text: &st.label, size: 12.5, bold: true, color: gfx::AMBER, top: 0.0 }])?.cast()?
        } else if st.idle {
            self.gfx.text_brush(&c, tw.ceil() as u32, (18.0 * s).ceil() as u32, s, -1, &[Line { text: &st.label, size: 12.5, bold: true, color: TEXT, top: 0.0 }])?.cast()?
        } else {
            let mask = self.gfx.text_brush(&c, tw.ceil() as u32, (18.0 * s).ceil() as u32, s, -1, &[Line { text: &st.label, size: 12.5, bold: true, color: TEXT, top: 0.0 }])?;
            anim::shimmer(&c, &mask, tw, anim::CLAY, Rgba(0xFF, 0xE2, 0xD2, 1.0), 2200.0)?
        };
        let detail_brush = self.gfx.text_brush(&c, tw.ceil() as u32, (16.0 * s).ceil() as u32, s, -1, &[Line { text: &st.detail, size: 11.0, bold: false, color: TEXT2, top: 0.0 }])?;
        let Some(p) = &self.items[i].claude else { return Ok(()) };
        p.label.SetBrush(&label_brush)?;
        p.label.SetSize(v2(tw, 18.0 * s))?;
        p.label.SetOffset(v3(tx, (h / 2.0 - 17.0 * s).round()))?;
        p.detail.SetBrush(&detail_brush)?;
        p.detail.SetSize(v2(tw, 16.0 * s))?;
        p.detail.SetOffset(v3(tx, (h / 2.0 + 1.0 * s).round()))?;
        Ok(())
    }

    /// Claude's status changed: the scene moves to the matching activity (with its transitions), or goes away.
    fn on_claude(&mut self, st: Option<crate::claude::Status>) {
        let now = Instant::now();
        match (st.as_ref().map(|s| clawd::act_for(&s.label, s.waiting)), &mut self.clawd) {
            (Some(a), Some((c, _))) => c.set(a, now),
            (Some(a), None) => {
                self.clawd = Some((clawd::Clawd::new(a, now), pixel::Canvas::new(clawd::W, clawd::H)));
                unsafe { SetTimer(self.hwnd, T_CLAWD, self.clawd_ms(), None); }
            }
            (None, _) => { self.clawd = None; unsafe { let _ = KillTimer(self.hwnd, T_CLAWD); } }
        }
        // needs you (a permission) or just finished: the slot bounces once, like an app asking for attention
        let calls = |c: &Option<crate::claude::Status>| c.as_ref().is_some_and(|c| c.waiting || c.label == "Pronto");
        if calls(&st) && self.claude.as_ref().map(|c| (c.waiting, &c.label)) != st.as_ref().map(|c| (c.waiting, &c.label)) {
            if let Some(i) = self.items.iter().position(|it| it.claude.is_some()) { self.bounce(i); }
        }
        self.claude = st;
        self.music_check();
    }

    /// 30 frames a second while he dances (the beat), 12 otherwise
    fn clawd_ms(&self) -> u32 { if self.clawd.as_ref().is_some_and(|c| c.0.dancing()) { 33 } else { pixel::FRAME_MS } }

    /// The easter egg: Spotify playing a new song -> he types "<artist> é bom demais! ..." and, if he isn't working,
    /// puts on headphones and dances. beabadoobee: he always stops to dance, whatever he was doing.
    fn music_check(&mut self) {
        let now = Instant::now();
        let song = self.now.as_ref().and_then(|n| n.spotify.clone()).filter(|s| s.2).map(|s| (s.0, s.1));
        let busy = self.claude.as_ref().is_some_and(|c| !c.idle);
        let Some((c, _)) = &mut self.clawd else { return };
        let Some((title, artist)) = song else {
            if c.dancing() { c.stop_dance(now); }
            return;
        };
        if self.song.as_ref() != Some(&(title.clone(), artist.clone())) {
            let who = if artist.trim().is_empty() { title.clone() } else { artist.clone() };
            let mut who = who.chars();
            let who: String = who.next().map(|c| c.to_uppercase().chain(who).collect()).unwrap_or_default();
            self.say = Some((format!("{who} é bom demais! ..."), None));
            self.dance_beab = artist.to_lowercase().replace(' ', "").contains("beabad");
            self.song = Some((title, artist));
        }
        if self.dance_beab || !busy { c.dance(now); } else if c.dancing() { c.stop_dance(now); }
        if let Some(i) = self.items.iter().position(|it| it.claude.is_some()) { let _ = self.paint_claude(i); }
        unsafe { SetTimer(self.hwnd, T_CLAWD, self.clawd_ms(), None); }
    }

    /// One frame of the mascot (skipped while the dock is hidden: nobody sees it)
    fn claude_frame(&mut self) {
        if self.hide.x > 0.98 { return; }
        let peak = self.audio.as_ref().map_or(0.0, |a| a.peak());
        // typing: a few letters more each frame; done after 5 s, the status comes back
        // waiting for the dock to be up (this frame runs only while it is): the typing starts now
        if let Some((_, t0 @ None)) = &mut self.say { if self.hide.x < 0.05 { *t0 = Some(Instant::now()); } }
        if let Some((_, Some(t0))) = &self.say {
            let el = t0.elapsed().as_secs_f32();
            // only when a letter more shows (or the line ends): not two new text surfaces every frame
            let n = (el * 22.0) as usize + (el > 5.0) as usize * 10_000;
            if el > 5.0 { self.say = None; }
            if n != self.say_shown {
                self.say_shown = n;
                if let Some(i) = self.items.iter().position(|it| it.claude.is_some()) { let _ = self.paint_claude(i); }
            }
        }
        let Some((c, cv)) = &mut self.clawd else { return };
        let Some(p) = self.items.iter_mut().find_map(|it| it.claude.as_mut()) else { return };
        let now = Instant::now();
        c.hear(peak, now);
        c.frame(now, cv);
        if let Err(e) = p.grid.show(&self.gfx, &cv.px) { log(&format!("clawd: {e}")); }
    }

    /// "Modo Omega": Omeguinha acting out frame generation and memory compression, small in the top-right corner, over whatever is in front (a game): its own click-through, never-activated
    /// window, painted 12 times a second (omega.rs) for a few seconds, then hidden.
    pub fn omega_show(&mut self) {
        if let Err(e) = self.omega_show_inner() { log(&format!("modo omega: {e}")); }
    }
    fn omega_px(&self) -> f32 { (3.0 * self.s).round().max(3.0) }
    fn omega_show_inner(&mut self) -> Result<()> {
        unsafe extern "system" fn wnd(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if m == WM_MOUSEACTIVATE { return LRESULT(MA_NOACTIVATE as isize); }
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        let u = self.omega_px();
        let (w, ht) = ((omega::W as f32 * u) as i32, (omega::H as f32 * u) as i32);
        if self.omega.is_none() {
            unsafe {
                let inst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)?;
                let wc = WNDCLASSW { lpfnWndProc: Some(wnd), hInstance: inst.into(), lpszClassName: w!("OmegaModePill"), ..Default::default() };
                RegisterClassW(&wc);
                let h = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
                    w!("OmegaModePill"), w!("Modo Omega"), WS_POPUP, 0, 0, 1, 1, None, None, HINSTANCE(inst.0), None,
                )?;
                let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA); // layered + transparent: clicks go through
                let target = self.c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, true)?;
                let grid = anim::PixelGrid::new(&self.c, &self.gfx, omega::W, omega::H, u)?;
                target.SetRoot(&grid.root)?;
                self.omega = Some(OmegaWin { hwnd: h, _target: target, grid, cv: pixel::Canvas::new(omega::W, omega::H), t0: Instant::now() });
            }
        }
        let Some(o) = &mut self.omega else { return Ok(()) };
        o.t0 = Instant::now();
        omega::frame(&mut o.cv, 0.0);
        o.grid.show(&self.gfx, &o.cv.px)?;
        let (sw, _) = screen();
        let m = (14.0 * self.s) as i32;
        unsafe {
            SetWindowPos(o.hwnd, HWND_TOPMOST, sw - w - m, m, w, ht, SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
            SetTimer(self.hwnd, T_OMEGA, pixel::FRAME_MS, None);
        }
        Ok(())
    }
    fn omega_frame(&mut self) {
        let Some(o) = &mut self.omega else { return };
        let t = o.t0.elapsed().as_secs_f32();
        if t > omega::SECONDS + 0.1 { unsafe { let _ = ShowWindow(o.hwnd, SW_HIDE); } return; }
        omega::frame(&mut o.cv, t);
        let _ = o.grid.show(&self.gfx, &o.cv.px);
        unsafe { SetTimer(self.hwnd, T_OMEGA, pixel::FRAME_MS, None); }
    }

    /// the device's name: renamed in the panel, else the built-in alias, else what Windows calls it
    fn alias(&self, d: &Device) -> String {
        crate::settings::get().pointer("/dock/aliases").and_then(|m| m.get(&d.id)).and_then(|v| v.as_str()).map(str::to_owned)
            .or_else(|| ALIASES.iter().find(|(id, _)| *id == d.id).map(|(_, n)| (*n).to_owned()))
            .unwrap_or_else(|| d.name.clone())
    }

    fn new_item(&self, kind: Kind) -> Result<Item> {
        let it = Item {
            kind,
            vis: self.c.CreateContainerVisual()?,
            hover: self.c.CreateSpriteVisual()?,
            back: self.c.CreateSpriteVisual()?,
            content: self.c.CreateSpriteVisual()?,
            dot: self.c.CreateSpriteVisual()?,
            badge: self.c.CreateSpriteVisual()?,
            badge_txt: self.c.CreateSpriteVisual()?,
            pend: self.c.CreateSpriteVisual()?,
            sig: String::new(),
            tip: String::new(),
            content_y: 0.0,
            claude: None,
            ring: None,
            ring_out: None,
            digits: None,
            shift: Spring::new(SHIFT_SPRING, 0.2 * self.s),
            lift: Spring::new(LIFT_SPRING, 0.002),
            pop: Spring::new(POP_IN, 0.002), // at 0: it pops in as soon as the dock is up (tick)
            opacity: 1.0,
        };
        it.hover.SetOpacity(0.0)?;
        for v in [&it.hover, &it.back, &it.content, &it.dot, &it.badge, &it.badge_txt, &it.pend] { it.vis.Children()?.InsertAtTop(v)?; }
        Ok(it)
    }

    fn paint(&mut self, i: usize) -> Result<()> {
        let kind = self.items[i].kind.clone();
        let sig = self.sig(&kind);
        if self.items[i].sig == sig { return Ok(()); }
        let look = self.look(&kind);
        let (s, c) = (self.s, self.c.clone());
        let w = self.slot(&kind).w * s;
        let h = 44.0 * s;
        let mut basket = None; // the trash item's icon box: its liquid goes there (after `it` is let go)
        let it = &mut self.items[i];
        it.vis.SetSize(v2(w, h))?;
        it.vis.SetCenterPoint(Vector3 { X: w / 2.0, Y: h + LIFT * s, Z: 0.0 })?; // scaling about a point under it lifts it (tray.js)
        it.opacity = look.opacity; // applied in draw(), times the pop
        match look.hover {
            Some((hw, hh, r)) => { solid(&c, &it.hover, HOVER, hw, hh, r)?; it.hover.SetOffset(v3((w - hw) / 2.0, (h - hh) / 2.0))?; }
            None => it.hover.SetSize(v2(0.0, 0.0))?,
        }
        match look.back {
            Some((col, bw, bh, r)) => { solid(&c, &it.back, col, bw, bh, r)?; it.back.SetOffset(v3((w - bw) / 2.0, (h - bh) / 2.0))?; }
            None => it.back.SetSize(v2(0.0, 0.0))?,
        }
        match look.content {
            Some((b, cw, ch)) => {
                it.content.SetBrush(&b)?;
                it.content.SetSize(v2(cw, ch))?;
                it.content_y = (h - ch) / 2.0;
                it.content.SetOffset(v3((w - cw) / 2.0, it.content_y))?;
                if look.radius > 0.0 { it.content.SetClip(&rounded_clip(&c, cw, ch, look.radius)?)?; } else { it.content.SetClip(None)?; }
                if kind == Kind::Trash { basket = Some(((w - cw) / 2.0, it.content_y, cw)); }
            }
            None => it.content.SetSize(v2(0.0, 0.0))?,
        }
        let (dw, alpha) = look.dot;
        if dw > 0.0 {
            solid(&c, &it.dot, Rgba(255, 255, 255, alpha as f32 / 255.0), dw, 4.0 * s, 2.0 * s)?;
            it.dot.SetOffset(v3((w - dw) / 2.0, h - 5.0 * s))?;
        } else {
            it.dot.SetSize(v2(0.0, 0.0))?;
        }
        // progress: the icon steps back a little and the ring goes round it
        let dur = if self.perf || self.calm { 1 } else { 320 };
        if it.ring.is_some() != look.ring.is_some() {
            let k = if look.ring.is_some() { 0.78 } else { 1.0 };
            it.content.SetCenterPoint(v3(15.0 * s, 15.0 * s))?;
            for p in [h!("Scale.X"), h!("Scale.Y")] { fade(&c, &it.content, p, k, dur)?; }
            match it.ring.take() {
                Some(r) => {
                    if let Some(v) = it.ring_out.take() { let _ = it.vis.Children()?.Remove(&v); }
                    if r.done && !(self.perf || self.calm) { r.finish(&c, s)?; it.ring_out = Some(r.vis); } else { it.vis.Children()?.Remove(&r.vis)?; }
                }
                None => {
                    let r = ring::Ring::new(&c, s)?;
                    r.vis.SetOffset(v3((w - ring::SIDE * s) / 2.0, (h - ring::SIDE * s) / 2.0))?;
                    it.vis.Children()?.InsertAbove(&r.vis, &it.content)?;
                    it.ring = Some(r);
                }
            }
        }
        if let (Some(r), Some(p)) = (&mut it.ring, look.ring) { r.show(&c, p, dur)?; }
        // badge: a red pill on the icon's top-right corner with the count, or a plain dot for "new message" glyphs;
        // the app's own overlay icon as it is
        match &look.badge {
            None if look.overlay.is_some() => {
                let d = 17.0 * s;
                it.badge.SetBrush(look.overlay.as_ref())?;
                it.badge.SetSize(v2(d, d))?;
                it.badge.SetClip(None)?;
                it.badge.SetOffset(v3(((w + 30.0 * s) / 2.0 + 5.0 * s - d).round(), ((h - 30.0 * s) / 2.0 - 5.0 * s).round()))?;
                it.badge_txt.SetSize(v2(0.0, 0.0))?;
            }
            Some(t) => {
                let bh = if t.is_empty() { 9.0 * s } else { 15.0 * s };
                let bw = if t.is_empty() { bh } else { ((8.0 + 6.0 * t.chars().count() as f32) * s).max(bh) };
                let (x, y) = (((w + 30.0 * s) / 2.0 + 4.0 * s - bw).round(), ((h - 30.0 * s) / 2.0 - 4.0 * s).round());
                solid(&c, &it.badge, gfx::RED, bw, bh, bh / 2.0)?;
                it.badge.SetOffset(v3(x, y))?;
                if t.is_empty() {
                    it.badge_txt.SetSize(v2(0.0, 0.0))?;
                } else {
                    let tb = self.gfx.text_brush(&c, bw.ceil() as u32, bh.ceil() as u32, s, 0, &[Line { text: t, size: 9.5, bold: true, color: TEXT, top: 1.0 }])?;
                    let it = &mut self.items[i];
                    it.badge_txt.SetBrush(&tb)?;
                    it.badge_txt.SetSize(v2(bw, bh))?;
                    it.badge_txt.SetOffset(v3(x, y))?;
                }
            }
            None => { it.badge.SetSize(v2(0.0, 0.0))?; it.badge_txt.SetSize(v2(0.0, 0.0))?; }
        }
        // the pendência dot: on the icon's top-left corner (the count has the right)
        let it = &self.items[i];
        match look.pend {
            Some(col) => {
                let d = 10.0 * s;
                solid(&c, &it.pend, col, d, d, d / 2.0)?;
                it.pend.SetOffset(v3(((w - 30.0 * s) / 2.0 - 3.0 * s).round(), ((h - 30.0 * s) / 2.0 - 3.0 * s).round()))?;
            }
            None => it.pend.SetSize(v2(0.0, 0.0))?,
        }
        let it = &mut self.items[i];
        it.tip = look.tip;
        it.sig = sig;
        if kind == Kind::Claude { self.paint_claude(i)?; }
        if kind == Kind::Clock { self.paint_clock(i)?; }
        if let Some((x, y, size)) = basket { self.bin_place(i, x, y, size); }
        if self.tip.slot == Some(i) { self.show_tip(i); } // the label follows (volume level, track title...)
        Ok(())
    }

    /// Brings the slots in line with the data: new/removed slots relayout the pill; changed ones are redrawn.
    pub fn refresh(&mut self) {
        let kinds = self.kinds();
        let slots: Vec<Slot> = kinds.iter().map(|k| self.slot(k)).collect();
        let same = kinds.len() == self.items.len() && kinds.iter().zip(&self.items).all(|(k, it)| *k == it.kind)
            && slots.iter().zip(&self.lay.widths).all(|(sl, w)| (sl.w * self.s - w).abs() < 0.5);
        if !same {
            // keep the visuals of slots that stay (no flicker), create the new ones, restack in order
            let mut old: HashMap<Kind, Item> = self.items.drain(..).map(|it| (it.kind.clone(), it)).collect();
            if let Ok(children) = self.content.Children() { let _ = children.RemoveAll(); }
            for k in &kinds {
                let it = match old.remove(k) { Some(it) => it, None => match self.new_item(k.clone()) { Ok(it) => it, Err(e) => { log(&format!("item: {e}")); continue; } } };
                if let Ok(children) = self.content.Children() { let _ = children.InsertAtTop(&it.vis); }
                self.items.push(it);
            }
            if let Some(it) = self.hovered.and_then(|i| self.items.get(i)) { let _ = fade(&self.c, &it.hover, h!("Opacity"), 0.0, 140); }
            self.hovered = None;
            self.hide_tip();
            let _ = self.relayout();
            self.kick(); // a new item pops in (after the relayout: in performance mode kick() draws at once)
            // items came or went in the middle of a drag: keep it on top and make room again
            if let Some(k) = self.reo.as_ref().filter(|r| r.dragging).map(|r| r.kind.clone()) { self.raise(&k); self.drag_update(); }
        }
        for i in 0..self.items.len() { if let Err(e) = self.paint(i) { log(&format!("paint {:?}: {e}", self.items[i].kind)); } }
        let _ = self.draw();
    }

    /// The dock's monitor (the primary one when unset or unplugged); the agent reads it for "a maximized window is in front"
    /// and to open launched apps there.
    fn monitor(&mut self) -> RECT {
        unsafe {
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if self.mon == 0 || !GetMonitorInfoW(HMONITOR(self.mon as _), &mut mi).as_bool() {
                let p = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
                self.mon = p.0 as isize;
                let _ = GetMonitorInfoW(p, &mut mi);
            }
            crate::agent_win::DOCK_MON.store(self.mon, std::sync::atomic::Ordering::Relaxed);
            mi.rcMonitor
        }
    }

    /// Window size and place for the current slots, bottom-centre of the dock's monitor.
    fn relayout(&mut self) -> Result<()> {
        let s = self.s;
        let slots: Vec<Slot> = self.items.iter().map(|it| self.slot(&it.kind)).collect();
        self.lay = layout(&slots, s, PANEL_ROOM);
        log(&format!("layout {}", self.items.iter().zip(&self.lay.centers).map(|(it, c)| format!("{:?}@{}", it.kind, *c as i32)).collect::<Vec<_>>().join(" ")));
        if self.a.resting() && self.a.to == 0.0 { self.x.set(self.lay.pill_w / 2.0, true); }
        let m = self.monitor();
        let (x, y) = (m.left + (m.right - m.left - self.lay.win_w) / 2, m.bottom - self.lay.win_h - (BOTTOM * s) as i32);
        unsafe { SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, self.lay.win_w, self.lay.win_h, SWP_NOACTIVATE)?; }
        if let Some(k) = self.panel.as_ref().map(|p| p.kind) { let _ = self.build_panel(k); }
        if self.launcher.is_some() { self.launcher_relayout(); }
        self.set_region();
        self.publish_area();
        Ok(())
    }

    /// Tells the edge watcher where the dock is on screen: the pill with its sides, from a little above it down to the
    /// screen's edge (the gap under the pill counts), or the whole Start panel while it is open.
    fn publish_area(&self) {
        let (l, s) = (&self.lay, self.s);
        let mut r = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut r) }.is_err() { return; }
        let (mut x0, mut x1, mut top) = (l.pill_x - SIDE * s, l.pill_x + l.pill_w + SIDE * s, l.pill_y - 24.0 * s);
        if let Some(lc) = &self.launcher { x0 = x0.min(lc.rect.0); x1 = x1.max(lc.rect.0 + lc.rect.2); top = lc.rect.1; }
        crate::edge::set_area(r.left + x0 as i32, r.top + top as i32, r.left + x1 as i32, r.bottom + (BOTTOM * s).ceil() as i32 + 1);
    }

    // ---------- frames ----------

    /// Hidden: nothing takes clicks. Hovered or settling: the band above the pill too (magnified icons, label).
    /// An open panel adds its own rectangle.
    pub fn set_region(&self) {
        let l = &self.lay;
        unsafe {
            let rgn = if self.hide.to == 1.0 && self.hide.resting() {
                CreateRectRgn(0, 0, 0, 0)
            } else if self.hovering || !self.a.resting() || self.reo.is_some() || !self.grow.resting() || !self.hide.resting() {
                // also while it rises or stretches: the springs overshoot past the resting pill, and the region clips
                // what is drawn (its round ends were cut during the stretch); settled() puts the tight shape back
                CreateRectRgn(0, (l.pill_y - ABOVE * l.s) as i32, l.win_w, l.win_h)
            } else {
                let r = (PILL_H * l.s) as i32;
                CreateRoundRectRgn(l.pill_x as i32, l.pill_y as i32, (l.pill_x + l.pill_w) as i32 + 1, l.win_h + 1, r, r)
            };
            // the Start panel and the dock's row under it are one material: its rectangle reaches the window's bottom (else
            // the row was cut to the pill's rounded shape whenever the cursor left, a separate capsule, 2026-12-11)
            // its opening overshoots ~2% above its rest: room for that, or the top corners were cut flat every time
            let over = 12.0 * l.s;
            let panel = self.launcher.as_ref().map(|lc| (lc.rect.0, (lc.rect.1 - over).max(0.0), lc.rect.2, l.win_h as f32 - (lc.rect.1 - over).max(0.0)));
            // the pendências stretch is the same one material: down to the window's bottom too
            let pend = |p: &Panel| if p.kind.stretch() { (p.rect.0, p.rect.1, p.rect.2, l.win_h as f32 - p.rect.1) } else { p.rect };
            // the alert grows past its rect as it pops (GROW overshoots 2-3%)
            let pad = |(x, y, w, h): (f32, f32, f32, f32)| (x - 8.0 * l.s, y - 8.0 * l.s, w + 16.0 * l.s, h + 16.0 * l.s);
            let alert = self.alert_rect().map(pad);
            let ask = self.ask_rect().map(pad);
            let menu = self.menu_rect().map(pad);
            let extra = self.panel.as_ref().map(pend).into_iter().chain(panel).chain(alert).chain(ask).chain(menu);
            for (x, y, w, h) in extra {
                let pr = CreateRectRgn(x as i32, y as i32, (x + w) as i32 + 1, (y + h) as i32 + 1);
                CombineRgn(rgn, rgn, pr, RGN_OR);
                let _ = DeleteObject(pr);
            }
            SetWindowRgn(self.hwnd, rgn, true); // the system owns the region from here on
        }
    }

    pub fn draw(&mut self) -> Result<()> {
        let l = &self.lay;
        let s = l.s;
        // the Start panel's morph (0 = the dock, 1 = the panel; it overshoots once) and its full width
        // the pendências capsule is the same stretch, low: the dock grown just tall enough for its row of cards
        let (lt, lw, lh) = match (&self.launcher, self.panel.as_ref().filter(|p| p.kind.stretch())) {
            (Some(lc), _) => (lc.t.x, lc.rect.2, launcher::LH * s),
            (None, Some(p)) => (p.t.x, p.rect.2, p.rect.3),
            _ => (0.0, 0.0, 0.0),
        };
        let (cx, a) = (self.x.x, self.a.x.max(0.0) * (1.0 - lt.clamp(0.0, 1.0))); // the bouncy spring may dip under 0: never a dent
        let f = frame(l, cx, a);
        let top = top_room(s);
        let full = l.pill_w + f.total;
        let left = l.pill_x - f.total / 2.0; // the pill widens to both sides
        // the reveal: a small capsule stretching to the whole width (the round ends stay round)
        let small = (PILL_H * SMALL * s).min(full);
        // moving fast it stretches along the motion and thins (squash and stretch), slim while small, full once wide:
        // the stretch's overshoot swells it for a moment, like a liquid settling
        let q = (self.hide.v.abs() * 0.012).min(0.07);
        let sy = (SLIM + (1.0 - SLIM) * self.grow.x.clamp(0.0, 1.15)) * (1.0 + q);
        let w = ((small + (full - small) * self.grow.x) * (1.0 - q * 0.5)).max(PILL_H * s * 0.5);
        let (mut pts, mut bx, mut by, mut bw, mut bh) = (squeeze(outline(l, &f, cx, a), full, w, PILL_H * s / 2.0), left + (full - w) / 2.0, l.pill_y - top, w, PILL_H * s + top);
        if (sy - 1.0).abs() > 0.001 { for p in &mut pts { p.1 = bh - (bh - p.1) * sy; } } // from the bottom up
        if lt != 0.0 {
            // Start / pendências: the same outline stretched, not swapped (2026-12-17: the swell's bump vanished in one
            // frame as it opened). Its top half rises by the panel's height, its two sides open to the panel's width:
            // continuous at lt = 0, and the bump (a·(1−lt)) fades on its own. The pill's round ends become the corners.
            let (ww, hh) = (w + (lw - w) * lt, PILL_H * s + lh * lt);
            let (nbx, nby) = (l.pill_x + l.pill_w / 2.0 - ww / 2.0, l.pill_y + PILL_H * s - hh - top);
            let (mid_x, mid_y, d, up) = (l.pill_x + l.pill_w / 2.0, l.pill_y + PILL_H * s / 2.0, (ww - w) / 2.0, lh * lt);
            pts = pts.into_iter().map(|(x, y)| {
                let (ax, ay) = (x + bx, y + by);
                let ax = if ax < mid_x { ax - d } else { ax + d };
                let ay = if ay < mid_y { ay - up } else { ay };
                (ax - nbx, ay - nby)
            }).collect();
            (bx, by, bw, bh) = (nbx, nby, ww, hh + top);
        }
        // the glass's shape again only when it changed: while only the Start panel's cells, its scroll or the Ajustes move,
        // no new geometry every frame
        let key = [bx, by, bw, bh, pts.len() as f32, pts.iter().fold(0.0, |k, p| k + p.0 * 1.3 + p.1 * 0.7)];
        let same = key == self.shape_key;
        if !same {
            self.shape.SetPath(&self.gfx.path(&pts)?)?;
            self.pill.SetOffset(v3(bx, by))?;
            self.pill.SetSize(v2(bw, bh))?;
            self.shape_key = key;
        }
        // while the capsule stretches or shrinks it also clips the icons: they appear as it reaches them
        let morphing = self.grow.x < 0.999 || self.grow.x > 1.001 || self.hide.x > 0.001;
        if morphing && !same {
            let moved: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| (x + bx, y + by)).collect();
            self.content_shape.SetPath(&self.gfx.path(&moved)?)?;
            if !self.content_clipped { self.content.SetClip(&self.content_clip)?; self.content_clipped = true; }
        } else if !morphing && self.content_clipped {
            self.content.SetClip(None)?;
            self.content_clipped = false;
        }
        self.hit.clear();
        let mid = l.pill_x + l.pill_w / 2.0;
        for (i, it) in self.items.iter().enumerate() {
            // picked up: a little bigger, which also raises it (the scale's centre is under the item)
            let (k, x) = (f.scales[i] * (1.0 + 0.18 * it.lift.x), left + displace(f.mids[i], &f) + it.shift.x);
            // popping in: from a little smaller, lower and closer to the centre, overshooting once into place
            let p = it.pop.x;
            let (kp, xp) = (k * (0.6 + 0.4 * p), mid + (x - mid) * (0.9 + 0.1 * p));
            it.vis.SetScale(Vector3 { X: kp, Y: kp, Z: 1.0 })?;
            it.vis.SetOffset(v3(xp - l.widths[i] / 2.0, l.pill_y + 5.0 * s + (1.0 - p) * 8.0 * s))?;
            it.vis.SetOpacity(it.opacity * (p * 1.6).clamp(0.0, 1.0))?;
            self.hit.push((x, l.widths[i] * k / 2.0)); // clicks go where it lands, not where it is mid-flight
        }
        self.launcher_draw()?;
        self.alert_draw()?;
        self.menu_draw()?;
        self.ask_draw()?;
        if let Some(i) = self.tip.slot { self.place_tip(i)?; }
        let dy = self.hide.x.max(-0.15) * (PILL_H + 6.0) * s; // the dock's own rise (root, below)
        if let Some(p) = self.panel.as_ref().filter(|p| !p.cards.is_empty()) {
            // cards: each comes in on its own, one after another, as the glass opens (and again for another app's):
            // from a little smaller and lower, settling into place; going, they leave before the glass closes
            let (t, born) = (p.t.x, self.cards_born.elapsed().as_secs_f32());
            let up = launcher::smooth((0.25 - self.hide.x) / 0.25);
            // floating (the windows): the glass itself pops in, from a little smaller and lower over its icon; grown out
            // of the dock (the pendências): the dock's own glass opens, the cards wait for it to cover them
            let float = !p.kind.stretch();
            let (kp, rise, gate) = if float { (0.94 + 0.06 * t.min(1.05), (1.0 - t.min(1.0)) * 12.0 * s, 0.3) } else { (1.0, 0.0, 0.62) };
            p.vis.SetOpacity(if float { launcher::smooth(t / 0.6) } else { 1.0 })?;
            p.vis.SetScale(Vector3 { X: kp, Y: kp, Z: 1.0 })?;
            p.vis.SetOffset(v3(p.rect.0, p.rect.1 + rise))?;
            let mut e = vec![0.0; p.cards.iter().map(|c| c.i + 1).max().unwrap_or(0)];
            for c in &p.cards {
                // only once the glass has grown over it (and the dock itself is up): never floating outside it
                let k = launcher::smooth((t - gate - 0.05 * c.i as f32) / 0.38).min(launcher::smooth((born - 0.035 * c.i as f32) / 0.26)).min(up);
                e[c.i] = k;
                let sc = 0.92 + 0.08 * k;
                c.vis.SetScale(Vector3 { X: sc, Y: sc, Z: 1.0 })?;
                c.vis.SetOffset(v3(c.rect.0, c.rect.1 + (1.0 - k) * 16.0 * s))?;
                c.vis.SetOpacity(k)?;
            }
            self.wins_frame(p, &e, dy, kp, rise);
        } else if let Some(p) = self.panel.as_ref().filter(|p| p.kind.stretch()) {
            // inside the growing dock: the cards come in once it is well on its way, riding up with it
            let t = p.t.x;
            p.vis.SetOpacity(launcher::smooth((t - 0.3) / 0.7))?;
            p.vis.SetOffset(v3(p.rect.0, p.rect.1 + (1.0 - t.clamp(0.0, 1.0)) * 14.0 * s))?;
        } else if let Some(p) = &self.panel {
            let t = p.t.x;
            p.vis.SetOpacity(t.clamp(0.0, 1.0))?;
            let k = 0.92 + 0.08 * t;
            p.vis.SetScale(Vector3 { X: k, Y: k, Z: 1.0 })?;
            p.vis.SetOffset(v3(p.rect.0, p.rect.1 + (1.0 - t) * 12.0 * s))?;
        }
        // rises from under the window's bottom (overshooting a few px above its place on the way up); solid at once
        // coming up, solid until the last stretch going down (it slides away, it doesn't dissolve)
        let h = self.hide.x.max(-0.15);
        self.root.SetOffset(v3(0.0, h * (PILL_H + 6.0) * s))?;
        self.root.SetOpacity(((1.0 - h) * 2.2).clamp(0.0, 1.0))?;
        Ok(())
    }

    /// One display frame of motion; returns whether anything still moves.
    pub fn tick(&mut self) -> bool {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.1); // a long gap lands, never overshoots wildly
        self.last = now;
        let mut moving = self.x.step(dt) | self.a.step(dt) | self.grow.step(dt);
        if let Some((t0, from)) = self.sink {
            // going away: an ease-in (t^2) under the edge; its speed is kept in hide.v for a turn-around
            let t = (((now - t0).as_secs_f32() - SINK_DELAY) / SINK_DUR).max(0.0);
            if t >= 1.0 {
                self.sink = None;
                self.hide.set(1.0, true);
            } else {
                self.hide.x = from + (1.0 - from) * t * t;
                self.hide.v = (1.0 - from) * 2.0 * t / SINK_DUR;
                moving = true;
            }
        } else {
            moving |= self.hide.step(dt);
        }
        // the stretch follows the rise: up as a small capsule first
        if self.hide.to == 0.0 && self.grow.to == 0.0 && self.hide.x < STRETCH_AT { self.grow.set(1.0, false); moving = true; }
        // the stretching capsule reaching an icon pops it in: centre first, outwards, as the shape opens
        if self.hide.to == 0.0 {
            let (l, s) = (&self.lay, self.s);
            let small = (PILL_H * SMALL * s).min(l.pill_w);
            let half = (small + (l.pill_w - small) * self.grow.x) / 2.0;
            let mid = l.pill_x + l.pill_w / 2.0;
            for (it, &c) in self.items.iter_mut().zip(&l.centers) {
                if it.pop.to == 1.0 { continue; }
                if (c - mid).abs() <= half - 6.0 * s || self.grow.x >= 0.999 { it.pop.tune(POP_IN); it.pop.set(1.0, false); } else { moving = true; }
            }
        }
        // the edge's call answered: the dock is (almost) up
        if self.hide.x < 0.05 { if let Some(t) = self.hot_at.take() { self.reveals.push_back(t.elapsed().as_millis() as u32); if self.reveals.len() > 20 { self.reveals.pop_front(); } } }
        moving |= self.launcher_tick(dt);
        moving |= self.bin_tick(dt);
        moving |= self.ajustes_tick(dt);
        moving |= self.alert_tick(dt);
        moving |= self.menu_tick(dt);
        moving |= self.ask_tick(dt);
        for it in &mut self.items { moving |= it.shift.step(dt) | it.lift.step(dt) | it.pop.step(dt); }
        if let Some(p) = &mut self.panel {
            moving |= p.t.step(dt) | (!p.cards.is_empty() && self.cards_born.elapsed().as_millis() < 600);
            if p.t.to == 0.0 && p.t.resting() { self.close_panel_now(); }
        }
        let _ = self.draw();
        if let Some((t0, tr)) = &mut self.trace {
            use std::fmt::Write;
            let n = self.items.len().max(1) as f32;
            let pops = self.items.iter().map(|it| it.pop.x).sum::<f32>() / n;
            let lt = self.launcher.as_ref().map_or(0.0, |lc| lc.t.x);
            let each: Vec<String> = self.items.iter().map(|it| format!("{:.3}", it.pop.x)).collect();
            let h = self.hide.x.max(-0.15);
            let vis = ((1.0 - h) * 2.2).clamp(0.0, 1.0) * (1.0 - h * (PILL_H + 6.0) / PILL_H).clamp(0.0, 1.0);
            let _ = writeln!(tr, "{:.2} {:.2} {:.4} {:.4} {:.4} {:.4} {:.4} {} v{:.4}", t0.elapsed().as_secs_f64() * 1000.0, dt * 1000.0, self.hide.x, self.grow.x, pops, lt, self.a.x, each.join(","), vis);
        }
        moving
    }

    /// Something has a new target: start stepping (or, in performance mode, jump there: no animation over a game).
    fn kick(&mut self) {
        if self.perf || self.calm {
            self.sink = None;
            if self.hide.to == 0.0 { self.grow.set(1.0, false); }
            for sp in [&mut self.x, &mut self.a, &mut self.hide, &mut self.grow] { sp.set(sp.to, true); }
            let up = self.hide.to == 0.0;
            for it in &mut self.items { it.shift.set(it.shift.to, true); it.lift.set(it.lift.to, true); it.pop.set(if up { 1.0 } else { 0.0 }, true); }
            if let Some(p) = &mut self.panel { p.t.set(p.t.to, true); }
            self.launcher_snap();
            self.bin_snap();
            self.ajustes_snap();
            self.alert_snap();
            self.menu_snap();
            self.ask_snap();
            if self.panel.as_ref().is_some_and(|p| p.t.to == 0.0) { self.close_panel_now(); }
            // snapped shut: their ticks would never run again to take them away (they kept the dock up over a game)
            self.launcher_tick(0.0);
            self.ajustes_tick(0.0);
            self.alert_tick(0.0);
            self.menu_tick(0.0);
            self.ask_tick(0.0);
            let _ = self.draw();
            self.set_region();
            return;
        }
        if !self.moving {
            self.moving = true;
            self.last = Instant::now();
        }
    }


    /// The stress test's eyes (WM_PROBE): the state into ~/.omega/dock-probe.txt, or the frames recorded since `1` into
    /// ~/.omega/dock-trace.txt. Reads only, but for the basket previews (3, 4, 100 + N), which change only its
    /// drawing, and the media panel's buttons (20 + N).
    pub fn probe(&mut self, what: usize) {
        use std::fmt::Write;
        let dir = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(".omega");
        match what {
            1 => { self.trace = Some((Instant::now(), String::new())); return; }
            2 => { let t = self.trace.take().map(|t| t.1).unwrap_or_default(); let _ = std::fs::write(dir.join("dock-trace.txt"), t); return; }
            // the basket's liquid as if the bin were emptied (3) or filled with N items of 100 MB (100 + N), and back to the
            // real bin (4): its animations seen without deleting anything
            3 => { let _ = self.bin_set_target(0.0); return; }
            4 => { let _ = self.bin_set_target(bin::fill(self.trash.0, self.trash.1)); return; }
            5 => { self.alert_demo(); return; }
            // the Start panel, as the Win key opens it
            7 => { self.toggle_launcher(); return; }
            // 12: the sound panel; 13: the notes' button (with the notes switched on)
            12 => { self.toggle_panel(PanelKind::Sound); self.sync_reveal(); return; }
            13 => { self.notes_button(); return; }
            // 99: the notes' right-click menu
            99 => { self.notes_menu(); return; }
            // the media panel, as the album art opens it
            14 => { self.media_panel(); return; }
            // the shelf; open, 20 + N: its Nth area, as a click on it does
            9 => { self.shelf_panel(); return; }
            20..=99 if self.panel_is(PanelKind::Shelf) => { if let Some(h) = self.panel.as_ref().and_then(|p| p.hits.get(what - 20)).map(|h| h.1.clone()) { self.panel_click(h, Click::Left); } return; }
            // 200: the clock's panel; open, 201: the month after; 210 + N: its Nth area that isn't a day, as a click does
            200 => { self.clock_panel(); return; }
            201 if self.panel_is(PanelKind::Clock) => { self.clock_month(1); return; }
            // 202: the network as if the line were down, until its next look (15 s at most)
            202 => { self.net = net::beyond(self.net.clone(), windows::Win32::Networking::WinSock::NetworkConnectivityLevelHintLocalAccess); self.refresh(); return; }
            // 240 + N: the day N on the page
            241..=271 if self.panel_is(PanelKind::Clock) => {
                let h = self.panel.as_ref().and_then(|p| p.hits.iter().map(|h| h.1.clone()).filter(|h| matches!(h, PanelHit::Clock(clock_ui::ClockHit::Day(d)) if crate::when::civil(*d).2 == what as i64 - 240)).next());
                if let Some(h) = h { self.panel_click(h, Click::Left); }
                return;
            }
            210..=230 if self.panel_is(PanelKind::Clock) => {
                let h = self.panel.as_ref().and_then(|p| p.hits.iter().map(|h| h.1.clone()).filter(|h| !matches!(h, PanelHit::Clock(clock_ui::ClockHit::Day(_)))).nth(what - 210));
                if let Some(h) = h { self.panel_click(h, Click::Left); }
                return;
            }
            // 15: the right-click menu of Start, 16: of the first app; 17, 18, 19: Down, Enter and Esc in it; 20 + N: its
            // Nth row lit
            15 | 16 => {
                let i = self.items.iter().position(|it| if what == 15 { it.kind == Kind::Start } else { matches!(it.kind, Kind::App(_)) });
                if let Some(&(x, _)) = i.and_then(|i| self.hit.get(i)) { self.right_click(x, self.lay.pill_y + 20.0 * self.s); }
                return;
            }
            17..=19 => { self.key_down([0x28, 0x0D, 0x1B][what - 17]); return; }
            20..=99 if self.menu_open() => { self.menu_probe_over(what - 20); return; }
            // 10: the windows of the open app with the most (Opera first); 11: Claude's pendências; again: closes
            10 | 11 => {
                if self.panel.is_some() { self.close_panel(); return; }
                let pick = |want: &str| self.apps.iter().filter(|a| a.name.to_lowercase().contains(want)).map(|a| a.key.clone()).next();
                if what == 10 {
                    let k = pick("opera").filter(|k| self.app(k).is_some_and(|a| !a.wins.is_empty()))
                        .or_else(|| self.apps.iter().max_by_key(|a| a.wins.len()).map(|a| a.key.clone()));
                    if let Some(k) = k { self.wins_open(&k); }
                } else if let Some(k) = pick("claude") { if !self.pend_open(&k) { self.wins_open(&k); } }
                self.sync_reveal();
                return;
            }
            // the background apps' stretch, as the chevron opens it
            8 => { self.toggle_panel(PanelKind::Tray); self.sync_reveal(); return; }
            // the easter egg as for beabadoobee: he stops whatever he is doing and dances (the stress test's eyes)
            6 => {
                self.dance_beab = true;
                self.say = Some(("Beabadoobee é bom demais! ...".into(), None));
                if let Some((c, _)) = &mut self.clawd { c.dance(Instant::now()); }
                unsafe { SetTimer(self.hwnd, T_CLAWD, self.clawd_ms(), None); }
                return;
            }
            // the open media panel's Nth area, as a click on it does; its time bar, as dropped at the middle
            20..=99 if self.panel_is(PanelKind::Media) => {
                match self.panel.as_ref().and_then(|p| p.hits.get(what - 20)).map(|h| h.1.clone()) {
                    Some(PanelHit::Slider) => { self.media_drag(0.5); self.media_drop(); }
                    Some(h) => self.panel_click(h, Click::Left),
                    None => {}
                }
                return;
            }
            // the sound panel: its Nth row silent or not, as a click on its icon; 50 + N: its level at 30
            20..=99 if self.panel_is(PanelKind::Sound) => { if what >= 50 { self.mix_set(what - 50, 30); } else { self.mix_mute(what - 20); } return; }
            101..=199 => {
                let n = what; let _ = self.bin_set_target(bin::fill(n as i64 - 100, (n as i64 - 100) * 100 << 20)); return; }
            _ => {}
        }
        let mut r = RECT::default();
        unsafe { let _ = GetWindowRect(self.hwnd, &mut r); }
        let l = &self.lay;
        let mut o = String::new();
        let _ = writeln!(o, "win {} {} {} {}", r.left, r.top, r.right, r.bottom);
        let _ = writeln!(o, "pill {} {} {} s {}", l.pill_x, l.pill_y, l.pill_w, l.s);
        let _ = writeln!(o, "hide {} {} grow {} a {} x {}", self.hide.x, self.hide.to, self.grow.x, self.a.x, self.x.x);
        let _ = writeln!(o, "flags near {} hot {} hovering {} maxed {} fullscreen {} game {} perf {} covered {} menu {} moving {} wants_up {}",
            self.near as u8, self.hot as u8, self.hovering as u8, self.maxed as u8, self.fullscreen as u8, self.game as u8, self.perf as u8,
            self.covered() as u8, self.menu_open() as u8, self.moving as u8, self.wants_up() as u8);
        let _ = writeln!(o, "hovered {:?} tip {} {:?}", self.hovered, self.tip.shown as u8, self.tip.label);
        let _ = writeln!(o, "vol {:?} playing {:?}", self.vol, self.now.as_ref().map(|n| n.playing));
        for (i, it) in self.items.iter().enumerate() {
            let (hx, hw) = self.hit.get(i).copied().unwrap_or((l.centers[i], 0.0));
            let pend = if let Kind::App(k) = &it.kind { format!(" pend {:?} rows {}", self.pend_dot(k), self.pend_rows(k).len()) } else { String::new() };
            let _ = writeln!(o, "item {i} {:?} c {} hw {} pop {} lift {}{pend}", it.kind, hx, hw, it.pop.x, it.lift.x);
        }
        if let Some(p) = &self.panel { let _ = writeln!(o, "panel {:?} {:?} t {}", p.kind, p.rect, p.t.x); }
        if let (Some(p), Some(n)) = (self.panel.as_ref().filter(|p| p.kind == PanelKind::Media), &self.now) {
            let _ = writeln!(o, "media playing {} at {:?} players {:?} areas {:?}", n.playing, self.media_time().map(|t| t.now(n.playing, now_filetime()) / 10_000_000), n.players, p.hits.iter().map(|h| &h.1).collect::<Vec<_>>());
        }
        let _ = writeln!(o, "taskband progress {:?} overlays {:?}", self.progress, self.overlays.keys().collect::<Vec<_>>());
        let _ = writeln!(o, "trash {} {} {}", self.trash.0, self.trash.1, self.bin_probe());
        if let Some(lc) = &self.launcher { let _ = writeln!(o, "{}", launcher::probe_line(lc)); }
        if let Some(a) = &self.ajustes { let _ = writeln!(o, "{}", ajustes::probe_line(a)); }
        let _ = writeln!(o, "music now {:?} song {:?} beab {} dancing {:?} claude {:?}", self.now.as_ref().map(|n| (&n.title, &n.app, &n.spotify)), self.song, self.dance_beab, self.clawd.as_ref().map(|c| c.0.dancing()), self.claude.as_ref().map(|c| (&c.label, c.idle)));
        if self.panel_is(PanelKind::Pend) { let _ = writeln!(o, "pend panel {:?} {:?}", self.pend_key, self.panel.as_ref().map(|p| p.rect)); }
        let _ = writeln!(o, "reveals ms {:?} edge {}", self.reveals, crate::edge::stats());
        if let Some(r) = self.alert_rect() { let _ = writeln!(o, "alerta {r:?}"); }
        if self.panel_is(PanelKind::Sound) { let _ = writeln!(o, "mix {}", self.mix_probe()); }
        o.push_str(&self.notes_state());
        if !self.shelf.files.is_empty() || self.panel_is(PanelKind::Shelf) { let _ = writeln!(o, "shelf {:?} busy {:?} areas {:?}", self.shelf.files, self.shelf.busy, self.panel.as_ref().map(|p| p.hits.iter().map(|h| &h.1).collect::<Vec<_>>())); }
        if let Some(m) = self.menu_probe() { let _ = writeln!(o, "{m}"); }
        let _ = std::fs::write(dir.join("dock-probe.txt"), o);
    }

    pub fn settled(&mut self) {
        self.moving = false;
        self.set_region(); // the window stops taking clicks above the pill (or at all, once hidden)
        // a burst of work just ended (the Start panel, the Ajustes, a list of apps): its freed pages go back, at most twice a minute
        if self.tidied.elapsed().as_secs() >= 30 { self.tidied = Instant::now(); crate::tidy(); }
    }

    // ---------- reveal / conceal ----------

    /// Something in front wants the screen: a maximized window ("hide over maximized windows" can be switched off in the
    /// panel), full screen, or a game (any game, on any monitor: no dock to click into while playing).
    fn covered(&self) -> bool { (self.maxed && crate::settings::flag("/dock/autohide", true)) || self.fullscreen || self.game }

    /// The dock is in use and must stay up: hovered, called from the edge, a panel, a drag, a right-click menu, or the
    /// window previews being looked at (2026-12-08: it slid away under the previews and under its own menus).
    fn in_use(&self) -> bool {
        self.hot || self.hovering || self.panel.is_some() || self.reo.is_some() || self.menu_open()
    }

    /// Presença: the one rule for the dock being up (2026-12-10; it used to be decided in several places, each with its
    /// own idea of where the mouse was). Up when:
    ///   - the Start panel is open, or the dock is in use (hovered, a panel, a drag, a menu, previews), or called from
    ///     the bottom edge (`hot`);
    ///   - nothing covers the screen (the desktop, normal windows);
    ///   - it is up and the cursor is over its area (`near`, from the mouse itself: a window sitting on the dock, like the
    ///     auto-hidden taskbar, takes its mouse messages and made it slide away under the cursor).
    /// A game in front takes the edge away (edge.rs is off), so only a panel or a menu keeps it up there.
    fn wants_up(&self) -> bool {
        self.launcher.is_some() || self.alerta.is_some() || self.in_use() || !self.covered() || (self.near && self.hide.to == 0.0)
            // Claude asking: up over a maximized window too, never over a game or full screen
            || (self.ask_ui.is_some() && !self.game && !self.fullscreen)
    }

    fn sync_reveal(&mut self) {
        unsafe {
            if self.wants_up() {
                let _ = KillTimer(self.hwnd, T_CONCEAL);
                if self.hide.to != 0.0 { self.reveal(); }
            } else if self.hide.to != 1.0 {
                let wait = if self.game { 0 } else if self.fullscreen { CONCEAL_FS_MS } else { CONCEAL_MS };
                if wait == 0 { self.conceal(); } else { SetTimer(self.hwnd, T_CONCEAL, wait, None); }
            }
        }
    }

    /// Up: from under the edge as a small capsule that stretches out, icons popping in as it reaches them (tick). Called
    /// back mid-way down, it just turns around, keeping its motion.
    fn reveal(&mut self) {
        let from_below = self.hide.x > 0.9; // still partly on screen: it turns around as it is (no jump to the small capsule)
        unsafe { let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } // above the taskbar again
        self.sink = None; // turning around mid-way down: the spring goes on with the ease-in's speed
        if self.hide.to != 0.0 { self.send("shown"); }
        if self.clawd.is_some() { unsafe { SetTimer(self.hwnd, T_CLAWD, self.clawd_ms(), None); } } // the mascot goes on
        let _ = self.bin_draw();
        self.hide.tune(RISE);
        self.hide.set(0.0, false);
        self.grow.tune(STRETCH);
        if from_below {
            self.grow.set(0.0, true); // tick starts the stretch once it has risen
            self.hide.v = LAUNCH;
            for it in &mut self.items { it.pop.set(0.0, true); }
        } else {
            self.grow.set(1.0, false);
        }
        self.set_region();
        self.kick();
        self.timer_tick(); // hidden, it only waited for its end
    }

    /// up at once, whatever covers the screen (something asked for the dock: the Ajustes from the installer)
    pub(super) fn reveal_now(&mut self) { if self.hide.to != 0.0 { self.reveal(); } }

    fn conceal(&mut self) {
        if self.wants_up() {
            // still in use (previews, a menu): look again shortly; nothing else would call this once they go
            if self.in_use() { unsafe { SetTimer(self.hwnd, T_CONCEAL, CONCEAL_MS, None); } }
            return;
        }
        self.hide_tip();
        if self.sink.is_none() && self.hide.x < 1.0 { self.sink = Some((Instant::now(), self.hide.x.max(0.0))); }
        self.send("hidden");
        let _ = self.bin_draw();
        self.hide.set(1.0, false);
        self.grow.tune(SHRINK);
        self.grow.set(INHALE, false);
        for it in &mut self.items { it.pop.tune(POP_OUT); it.pop.set(0.0, false); }
        self.kick();
    }

    // ---------- sources ----------

    pub fn on_agent(&mut self) {
        let mut grid_icons = 0;
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Apps(apps) => {
                    for a in &apps { if a.active || a.wins.is_empty() { self.attn.remove(&a.key); } } // looked at it / closed it
                    self.attn.retain(|k| apps.iter().any(|a| &a.key == k));
                    self.apps = apps;
                    let open = |h: &i64| unsafe { IsWindow(HWND(*h as _)) }.as_bool();
                    self.progress.retain(|h, _| open(h));
                    self.overlays.retain(|h, _| open(h));
                    self.wins_refresh();
                }
                Msg::Icon { key, w, h, px } => match { if let Some(t) = wins_ui::icon_tint(&px) { self.tints.insert(key.clone(), t); } self.gfx.pixels_brush(&self.c, &px, w, h) } {
                    Ok(b) => {
                        let start = key.starts_with('@'); // an icon for the Start panel's grid
                        self.app_icons.insert(key.clone(), b);
                        if start {
                            self.launcher_icon(&key);
                            self.mix_icon(&key);
                            if self.panel_is(PanelKind::Shelf) && key.strip_prefix("@file:").is_some_and(|p| self.shelf.files.iter().any(|e| e.path == p)) { self.panel_rebuild(PanelKind::Shelf); }
                            // a player's icon, asked for as the media panel opened
                            if self.panel_is(PanelKind::Media) && self.now.as_ref().is_some_and(|n| n.players.iter().any(|p| p.app == key[1..])) { self.panel_rebuild(PanelKind::Media); }
                            // the Start panel's icons come in a burst: a few per frame, the rest next frame (a burst made
                            // one 12 ms frame mid-way through the opening, stress test 2026-12-10)
                            grid_icons += 1;
                            if grid_icons >= 6 { post(WM_AGENT); return; }
                            continue;
                        }
                    }
                    Err(e) => log(&format!("icon {key}: {e}")),
                },
                Msg::AllApps(apps) => {
                    if !apps.is_empty() { self.all_apps = apps; }
                    // the Start panel's first rows get their icons now, in the background: no letters the first time it opens
                    if !self.app_icons.keys().any(|k| k.starts_with('@')) {
                        let mut ids: Vec<String> = self.all_apps.iter().filter(|(_, id)| self.uses.contains_key(id)).map(|(_, id)| id.clone()).collect();
                        ids.extend(self.all_apps.iter().take(32).map(|(_, id)| id.clone()));
                        ids.dedup();
                        for id in ids { self.send(&format!("appicon {id}")); }
                    }
                    if self.launcher.is_some() { self.launcher_layout(false); }
                    continue;
                }
                Msg::Near(n) => {
                    self.near = n;
                    // over the dock, yet its window gets no mouse: something sits on it (the taskbar sliding up). A
                    // moment later, if still so, the dock goes back on top
                    if n && !self.hovering && self.hide.to == 0.0 { unsafe { SetTimer(self.hwnd, T_OCCLUDE, 120, None); } }
                    self.sync_reveal();
                    continue;
                }
                Msg::OmegaIcon(key) => {
                    const LOGO: &[u8] = include_bytes!("../../brand/logo/final/symbol/omega-symbol-favicon-256.png");
                    if let Ok(b) = self.gfx.image_brush(&self.c, LOGO, Some(128)) { self.app_icons.insert(key, b); }
                }
                Msg::Chrome { maxed } => { self.maxed = maxed; self.sync_reveal(); continue; }
                Msg::Hot(h) => {
                    if h && !self.hot && self.hide.to != 0.0 { self.hot_at = Some(Instant::now()); }
                    self.hot = h;
                    // pushed against another monitor's bottom edge: the dock moves there
                    let m = crate::edge::hot_monitor();
                    if h && m != 0 && m != self.mon { self.mon = m; let _ = self.relayout(); }
                    self.sync_reveal();
                    // the same edge slides the auto-hidden taskbar up over every topmost window: stay above it, or the
                    // cursor lands on the taskbar, never hovers the dock, and the dock slides away again
                    if h { self.raise_top(true); }
                    continue;
                }
                // anything full screen (a video, a browser in F11, a slideshow) or a game: the bottom edge is off too, so
                // the dock never rises over it (2026-12-17: it came up over full-screen videos at the edge)
                Msg::Fullscreen(on) => { self.fullscreen = on; if on { self.hot = false; self.near = false; } crate::edge::set_enabled(!self.game && !self.fullscreen); self.sync_reveal(); self.notes_sync(); continue; }
                Msg::Perf { on, game } => { self.perf = on; self.game = game; if game { self.hot = false; self.near = false; } crate::edge::set_enabled(!self.game && !self.fullscreen); self.sync_reveal(); self.notes_sync(); continue; }
                Msg::Menu { key, tasks, pinned, wins, can_pin } => {
                    self.jump.insert(key.clone(), (tasks.clone(), can_pin));
                    if self.pending_menu.as_deref() == Some(key.as_str()) {
                        self.pending_menu = None;
                        unsafe { let _ = KillTimer(self.hwnd, T_MENU); }
                        self.app_menu(&key, &tasks, pinned, wins, can_pin);
                    }
                    continue;
                }
                Msg::Prefs { prefs, state, update } => { self.ajustes_data(prefs, state, update); continue; }
                Msg::PrefsDone { what, ok } => { self.ajustes_saved(&what, ok); continue; }
                Msg::WinState(st) => { self.ajustes_win(st); continue; }
                Msg::Trash { items, bytes } => {
                    self.trash = (items, bytes);
                    let _ = self.bin_set_target(bin::fill(items, bytes));
                }
                Msg::Files { q, found, listing } => { self.launcher_files(&q, found, listing); continue; }
                Msg::Listed => { self.launcher_find(); continue; }
                Msg::Ran { id, lines, code } => { self.launcher_ran(id, lines, code); continue; }
                Msg::Shelf(n) => { self.shelf_news(n); continue; }
                Msg::Badges(b) => self.badges = b,
                Msg::Progress { win, now } => { if now == Progress::default() { self.progress.remove(&win); } else { self.progress.insert(win, now); } }
                Msg::Overlay { win, icon } => {
                    match icon.and_then(|(w, h, px)| self.gfx.pixels_brush(&self.c, &px, w, h).ok()) { Some(b) => { self.overlays.insert(win, b); } None => { self.overlays.remove(&win); } }
                    let key = self.apps.iter().find(|a| a.wins.contains(&win)).map(|a| a.key.clone());
                    if let Some(it) = key.and_then(|k| self.items.iter_mut().find(|it| it.kind == Kind::App(k.clone()))) { it.sig.clear(); }
                }
                Msg::Toasts(t) => { self.toasts = t; self.pend_refresh(); }
                Msg::StartKey => { self.toggle_launcher(); continue; }
                Msg::Downloads(d) => { self.pend_downloads(d); self.pend_refresh(); }
                Msg::Attn(h) => {
                    let key = self.apps.iter().find(|a| !a.active && a.wins.contains(&h)).map(|a| a.key.clone());
                    if let Some(k) = key { if self.attn.insert(k.clone()) { self.bounce_key(&k); } }
                    self.pend_refresh();
                }
                Msg::Brightness(v) => {
                    if v.is_none() || self.bright_at.elapsed() > Duration::from_millis(1500) { self.bright = v; } // a confirmation of an older wheel step: don't jump back
                }
                Msg::Drive { letter, label, added } => {
                    self.drives.retain(|(l, _)| *l != letter);
                    if added { self.drives.push((letter, label)); }
                }
                Msg::Batteries(devs) => self.on_batteries(devs),
                Msg::Claude(st) => self.on_claude(st),
                Msg::ClaudeAsks(v) => self.on_claude_asks(v),
                Msg::Omega => { if crate::settings::flag("/dock/omega_pill", true) { self.omega_show(); } continue; }
                Msg::Settings => { self.on_settings(); continue; }
            }
            self.refresh();
        }
    }

    fn on_batteries(&mut self, devs: Vec<Device>) {
        let mut changed = false;
        for d in &devs {
            let Some(level) = d.level else { continue };
            // tray.js: a device crossing into low battery gets a Windows notification (the agent limits repeats)
            let low = low_level();
            if d.online && !d.charging && level <= low && self.prev_levels.get(&d.id).is_some_and(|&p| p > low) && crate::settings::flag("/notify/low_battery", true) {
                let name = self.alias(d);
                self.send(&format!("toast Bateria baixa: {name}\t{level}% restantes"));
            }
            self.prev_levels.insert(d.id.clone(), level);
            if self.known_levels.insert(d.id.clone(), level) != Some(level) { changed = true; }
        }
        if changed {
            let text: String = self.known_levels.iter().map(|(k, v)| format!("{k}\t{v}\n")).collect();
            let _ = std::fs::write(batt_file(), text);
        }
        self.devices = devs;
        self.write_devices();
    }

    /// what the customization panel lists: the battery devices (to rename them) and the audio outputs (to name the habits)
    fn write_devices(&self) {
        let devs: Vec<serde_json::Value> = self.devices.iter().map(|d| serde_json::json!({ "id": d.id, "name": d.name, "alias": self.alias(d), "kind": d.kind, "level": d.level })).collect();
        let outs: Vec<serde_json::Value> = self.outputs.iter().map(|o| serde_json::json!({ "id": o.id, "name": o.name })).collect();
        let f = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".omega\dock-devices.json");
        let _ = std::fs::write(f, serde_json::json!({ "batteries": devs, "outputs": outs }).to_string());
    }

    /// the customization panel saved: everything that reads settings.json at draw time is redrawn, the rest is pushed
    pub fn on_settings(&mut self) {
        crate::edge::set_half_width(crate::settings::num("/dock/hot_zone", 560.0) as i32);
        crate::shape::set_magnify(crate::settings::num("/dock/magnify", 26.0) as f32 / 100.0);
        for it in &mut self.items { it.sig.clear(); } // aliases, badges, ring colours
        self.refresh();
        let _ = self.relayout();
        self.sync_reveal();
        // the notes come with their button (at start too: settings arrive once then), and go with it
        let notes = crate::settings::flag("/dock/show_notes", false);
        if notes { self.notes_load(); }
        self.notes_keys(notes);
        self.notes_sync();
    }

    pub fn on_audio(&mut self) {
        let mut rows = false; // the panel's list of outputs changed
        if let Some(a) = &mut self.audio {
            let outs = a.outputs();
            rows = outs != self.outputs || a.moved();
            if outs != self.outputs || a.state().is_none() || a.moved() { a.bind(); } // a new default output: follow it
            self.outputs = outs;
            self.vol = a.state();
        }
        self.write_devices();
        self.refresh();
        if self.panel_is(PanelKind::Sound) { if rows && !self.slider_drag { self.panel_rebuild(PanelKind::Sound); } else { let _ = self.update_sound_panel(); } }
    }

    pub fn on_net(&mut self) {
        let n = net::read();
        if n != self.net { self.net = n; self.refresh(); }
    }

    pub fn on_media(&mut self) {
        let old = self.now.clone();
        while let Ok(n) = self.media_rx.try_recv() { self.now = n; }
        self.music_check();
        // album art comes with the track now (media.rs), no longer from the agent's 2 s polling
        match self.now.as_ref().map(|n| (n.art_key(), n.art.clone())) {
            Some((key, Some(img))) if self.art.as_ref().is_none_or(|a| a.0 != key) => {
                self.art = self.gfx.image_brush(&self.c, &img, Some((34.0 * self.s * 2.0) as u32)).ok().map(|br| (key, br));
            }
            None => self.art = None,
            _ => {}
        }
        self.refresh();
        self.media_changed(old);
    }

    pub fn on_tray(&mut self) {
        while let Ok(m) = self.tray_rx.try_recv() {
            match m {
                TrayMsg::Upsert(icon) => match self.tray_icons.iter_mut().find(|i| i.id == icon.id) {
                    Some(old) => *old = icon,
                    None => self.tray_icons.push(icon),
                },
                TrayMsg::Remove(id) => self.tray_icons.retain(|i| i.id != id),
            }
        }
        self.refresh();
        if self.panel_is(PanelKind::Tray) { self.panel_rebuild(PanelKind::Tray); }
    }

    pub fn start_agent(&mut self) {
        self.agent = Some(Agent::start(self.tx.clone(), || post(WM_AGENT)));
        if !self.edge_started { self.edge_started = true; crate::edge::start(self.tx.clone(), || post(WM_AGENT)); crate::edge::set_enabled(!self.game && !self.fullscreen); }
        self.send("brightness ?"); // does the monitor speak DDC/CI? (shows the sun)
        self.send("apps"); // the Start panel's list, ready before its first opening
        let _ = self.relayout();
        self.timer_load();
    }

    fn send(&mut self, cmd: &str) { if let Some(a) = &mut self.agent { a.send(cmd); } }

    /// Redraws the clock when the minute changes; the next tick is aligned to the next minute.
    pub fn clock_tick(&mut self) {
        let t = unsafe { GetLocalTime() };
        self.clock_show();
        let rang = self.notes_ring();
        self.clock_panel_tick(rang || (t.wHour, t.wMinute) == (0, 0));
        unsafe { SetTimer(self.hwnd, T_CLOCK, (60 - t.wSecond.min(59) as u32) * 1000 + 50, None); }
    }

    pub fn on_timer(&mut self, id: usize) {
        unsafe { let _ = KillTimer(self.hwnd, id); }
        match id {
            T_CONCEAL => self.conceal(),
            T_AJ_SAVE => self.ajustes_flush(),
            T_CLOCK => self.clock_tick(),
            T_PREVIEW => self.show_preview(),
            T_TIP => { if let Some(i) = self.hovered { self.show_tip(i); } }
            T_BRIGHT => { if let Some(v) = self.bright { self.send(&format!("brightness {v}")); } }
            T_MEDIA => self.media_tick(),
            T_MIX => self.mix_tick(),
            T_TIMER => self.timer_tick(),
            T_SPRING => self.drop_spring(),
            T_NET => { self.on_net(); unsafe { SetTimer(self.hwnd, T_NET, 15_000, None); } }
            T_MENU => { if let Some(k) = self.pending_menu.take() { let pinned = self.app(&k).is_some_and(|a| a.pin.is_some()); let wins = self.app(&k).map_or(0, |a| a.wins.len()); self.app_menu(&k, &[], pinned, wins, false); } }
            T_PANEL => { if !self.hovering && !self.slider_drag { self.close_panel(); self.menu_orphan(); } }
            T_HOLD => self.start_drag(),
            T_RAISE => self.raise_top(false),
            T_OCCLUDE => { if self.near && !self.hovering { self.raise_top(false); } }
            T_OMEGA => self.omega_frame(),
            // hidden: the mascot rests (no 12 fps wake-ups for nobody); reveal() starts it again
            T_CLAWD => { self.claude_frame(); if self.clawd.is_some() && self.hide.to == 0.0 { unsafe { SetTimer(self.hwnd, T_CLAWD, self.clawd_ms(), None); } } }
            _ => {}
        }
    }

    // ---------- label, previews, bounce ----------

    /// The label over pill item `i` (tray.css .tip: a black capsule 8 px above the pill).
    fn show_tip(&mut self, i: usize) {
        let text = self.items.get(i).map(|it| it.tip.clone()).unwrap_or_default();
        if text.is_empty() || self.panel.is_some() || self.reo.as_ref().is_some_and(|r| r.dragging) { self.hide_tip(); return; }
        self.tip.slot = Some(i);
        let Some(&(x, _)) = self.hit.get(i) else { return };
        self.show_label(&text, x, self.lay.pill_y - 8.0 * self.s);
    }

    /// A label centred on window x `cx`, its bottom at `bottom`.
    fn show_label(&mut self, text: &str, cx: f32, bottom: f32) {
        let s = self.s;
        if text != self.tip.label {
            let tw = self.gfx.measure(text, 13.0 * s, false).ceil().min(420.0 * s);
            let (w, h) = (tw + 24.0 * s, 26.0 * s);
            let Ok(b) = self.gfx.text_brush(&self.c, tw as u32 + 2, (18.0 * s) as u32, s, -1, &[Line { text, size: 13.0, bold: false, color: TEXT, top: 0.0 }]) else { return };
            let _ = solid(&self.c, &self.tip.bg, Rgba(0, 0, 0, 0.92), w, h, h / 2.0);
            let _ = self.tip.text.SetBrush(&b);
            let _ = self.tip.text.SetSize(v2(tw + 2.0, 18.0 * s));
            let _ = self.tip.text.SetOffset(v3(12.0 * s, 4.0 * s));
            self.tip.size = (w, h);
            self.tip.label = text.to_owned();
        }
        let (w, h) = self.tip.size;
        let _ = self.tip.vis.SetOffset(v3((cx - w / 2.0).clamp(2.0, self.lay.win_w as f32 - w - 2.0), bottom - h));
        if !self.tip.shown {
            self.tip.shown = true;
            let _ = fade(&self.c, &self.tip.vis, h!("Opacity"), 1.0, 120);
        }
    }

    fn place_tip(&self, i: usize) -> Result<()> {
        let Some(&(x, _)) = self.hit.get(i) else { return Ok(()) };
        let (w, h) = self.tip.size;
        let left = (x - w / 2.0).clamp(2.0, self.lay.win_w as f32 - w - 2.0);
        self.tip.vis.SetOffset(v3(left, self.lay.pill_y - 8.0 * self.s - h))
    }

    fn hide_tip(&mut self) {
        unsafe { let _ = KillTimer(self.hwnd, T_TIP); }
        self.tip.slot = None;
        if self.tip.shown {
            self.tip.shown = false;
            let _ = fade(&self.c, &self.tip.vis, h!("Opacity"), 0.0, 100);
        }
    }

    fn hover(&mut self, slot: Option<usize>) {
        if slot == self.hovered { return; }
        if let Some(it) = self.hovered.and_then(|i| self.items.get(i)) {
            let _ = fade(&self.c, &it.hover, h!("Opacity"), 0.0, 140);
            if it.kind == Kind::Desk { let _ = solid(&self.c, &it.back, Rgba(255, 255, 255, 0.14), 5.0 * self.s, 28.0 * self.s, 3.0 * self.s); let _ = it.back.SetOffset(v3(5.0 * self.s, 8.0 * self.s)); }
        }
        self.hovered = slot;
        unsafe { let _ = KillTimer(self.hwnd, T_PREVIEW); }
        if self.panel_is(PanelKind::Pend) && slot.is_some_and(|i| !matches!(&self.items[i].kind, Kind::App(k) if Some(k) == self.pend_key.as_ref())) { self.close_panel(); }
        // the windows up and the cursor slides to another app: its windows at once (no wait, like the taskbar), or none
        if self.panel.as_ref().is_some_and(|p| p.kind == PanelKind::Wins && p.t.to == 1.0) {
            if let Some(Kind::App(k)) = slot.map(|i| self.items[i].kind.clone()) {
                if Some(&k) != self.wins_key.as_ref() && !self.wins_open(&k) {
                    self.close_panel();
                    if self.pend_open(&k) { self.cards_born = Instant::now(); }
                }
            } else if slot.is_some() { self.close_panel(); }
        }
        let Some(i) = slot else { self.hide_tip(); return };
        let it = &self.items[i];
        let _ = fade(&self.c, &it.hover, h!("Opacity"), 1.0, 140);
        if it.kind == Kind::Desk { let _ = solid(&self.c, &it.back, Rgba(255, 255, 255, 0.4), 5.0 * self.s, 34.0 * self.s, 3.0 * self.s); let _ = it.back.SetOffset(v3(5.0 * self.s, 5.0 * self.s)); }
        if self.tip.shown { self.show_tip(i); } else { unsafe { SetTimer(self.hwnd, T_TIP, TIP_MS, None); } }
        if let Kind::App(k) = &self.items[i].kind { if !self.jump.contains_key(k) { self.send(&format!("menu {k}")); } } // its menu, ready before the right-click
        // resting on an app: its window previews and/or its pendências capsule
        let pend = crate::settings::flag("/dock/pendencias", true) && matches!(&self.items[i].kind, Kind::App(k) if !self.pend_rows(k).is_empty());
        if pend || crate::settings::flag("/dock/previews", true) && matches!(&self.items[i].kind, Kind::App(k) if self.app(k).is_some_and(|a| !a.wins.is_empty())) {
            // something pending answers sooner: the stretch is the dock's own, not a window popping up over it
            let ms = if pend { PEND_MS } else { crate::settings::num("/dock/preview_ms", PREVIEW_MS as f64) as u32 };
            unsafe { SetTimer(self.hwnd, T_PREVIEW, ms, None); }
        }
    }

    /// Resting on an app: its windows rise out of the dock (with its pendências under them), or its pendências alone.
    fn show_preview(&mut self) {
        let Some(i) = self.hovered else { return };
        let Kind::App(key) = self.items[i].kind.clone() else { return };
        if self.reo.is_some() || self.launcher.is_some() || self.panel.as_ref().is_some_and(|p| p.t.to == 1.0) { return; }
        if !self.wins_open(&key) { self.pend_open(&key); }
    }

    /// tray.css bounce: up 9 px at 40% and back, twice (launching an app, an app asking for attention).
    /// Windows' settings changed: its animations may have been switched off or on.
    pub fn set_calm(&mut self) { self.calm = calm(); }

    fn bounce(&self, i: usize) {
        let Some(it) = self.items.get(i) else { return };
        let run = || -> Result<()> {
            let ease = self.c.CreateCubicBezierEasingFunction(v2(0.32, 0.72), v2(0.0, 1.0))?;
            let a = self.c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(0.0, it.content_y)?;
            a.InsertKeyFrameWithEasingFunction(0.4, it.content_y - 9.0 * self.s, &ease)?;
            a.InsertKeyFrameWithEasingFunction(1.0, it.content_y, &ease)?;
            a.SetDuration(ms(520))?;
            a.SetIterationCount(2)?;
            it.content.StartAnimation(h!("Offset.Y"), &a)
        };
        if self.perf || self.calm { return; }
        let _ = run();
        // the clock's digits are apart from its date: they go along
        let along = |d: &digits::Digits| -> Result<()> {
            let y = d.vis.Offset()?.Y;
            let a = self.c.CreateScalarKeyFrameAnimation()?;
            for (at, up) in [(0.0, 0.0), (0.4, 9.0), (1.0, 0.0)] { a.InsertKeyFrame(at, y - up * self.s)?; }
            a.SetDuration(ms(520))?;
            a.SetIterationCount(2)?;
            d.vis.StartAnimation(h!("Offset.Y"), &a)
        };
        if let Some(d) = &it.digits { let _ = along(d); }
    }

    fn bounce_key(&self, key: &str) {
        if let Some(i) = self.items.iter().position(|it| matches!(&it.kind, Kind::App(k) if k == key)) { self.bounce(i); }
    }

    // ---------- input ----------

    /// The dock is the pill (and, while hovered, its widened sides and the magnified icons right above it), not the
    /// transparent rest of its window: that band is kept only so the icons aren't clipped while they shrink back
    /// (2026-12-07: the dock reacted to, and swallowed the clicks of, a cursor beside and above it on the desktop).
    fn in_dock(&self, x: f32, y: f32) -> bool {
        let (l, s) = (&self.lay, self.s);
        let (side, above) = if self.hovering { (SIDE * s, 24.0 * s) } else { (4.0 * s, 0.0) };
        x >= l.pill_x - side && x <= l.pill_x + l.pill_w + side && y >= l.pill_y - above
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        if self.slider_drag { self.slider_to(x); return; }
        if self.shelf_move(x, y) { return; }
        if self.menu_move(x, y) { return; }
        // sliding away: a cursor passing by doesn't call it back (only the bottom edge does)
        if self.hide.to == 1.0 && self.reo.is_none() { return; }
        if self.ask_at(x, y) {
            if !self.hovering { self.enter(); }
            self.hover(None);
            self.ask_hover(x, y);
            return;
        }
        if self.launcher_at(x, y) {
            if !self.hovering { self.enter(); }
            self.hover(None);
            self.a.set(0.0, false);
            self.kick();
            self.launcher_move(x, y);
            return;
        }
        if let Some(r) = &mut self.reo {
            r.x = x;
            let start = !r.dragging && (x - r.x0).abs() >= 6.0 * self.s;
            if start { self.start_drag(); }
            if self.reo.as_ref().is_some_and(|r| r.dragging) { self.drag_update(); return; }
        }
        if let Some(p) = &self.panel {
            let (px, py, pw, ph) = p.rect;
            if x >= px && x <= px + pw && y >= py && y <= py + ph {
                self.hover(None);
                self.panel_hover(x, y);
                if !self.hovering { self.enter(); }
                return;
            }
        }
        if !self.in_dock(x, y) {
            if self.hovering { self.mouse_leave(); } else { self.hover(None); }
            return;
        }
        let cx = x - self.lay.pill_x;
        if !self.hovering { self.enter(); if self.a.x < 0.05 { self.x.set(cx, true); } } // the swell rises under the cursor
        self.x.set(cx, false);
        self.a.set(1.0, false);
        self.kick();
        let over_pill = y >= self.lay.pill_y - 4.0 * self.s;
        self.hover(if over_pill { slot_at(&self.hit, x) } else { None });
    }

    fn enter(&mut self) {
        self.hovering = true;
        unsafe {
            let _ = KillTimer(self.hwnd, T_PANEL);
            let _ = KillTimer(self.hwnd, T_OCCLUDE);
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
        }
        self.set_region();
        self.sync_reveal();
    }

    pub fn mouse_leave(&mut self) {
        if self.reo.is_some() || self.slider_drag { return; } // captured: the drag goes on
        self.hovering = false;
        self.launcher_move(-1.0, -1.0);
        self.menu_leave();
        self.hover(None);
        self.a.set(0.0, false);
        self.kick();
        if self.panel.is_some() || self.menu_open() { unsafe { SetTimer(self.hwnd, T_PANEL, 600, None); } }
        self.sync_reveal();
    }

    pub fn button_down(&mut self, x: f32, y: f32) {
        if self.alerta.is_some() { self.alert_down(x, y); return; }
        if self.menu_open() { return; } // it closes, or picks, as the button comes up
        if self.ask_at(x, y) { return; }
        if self.launcher_at(x, y) { if self.ajustes_active() { self.ajustes_down(x, y); } return; }
        if let Some(hit @ (PanelHit::Slider | PanelHit::Knob(_))) = self.panel_hit(x, y) {
            self.slider_drag = true;
            self.knob = if let PanelHit::Knob(i) = hit { Some(i) } else { None };
            unsafe { SetCapture(self.hwnd); }
            self.slider_to(x);
            return;
        }
        if let Some(PanelHit::Shelf(h)) = self.panel_hit(x, y) { self.shelf_down(h, x, y); return; }
        if !self.in_dock(x, y) || self.panel.as_ref().is_some_and(|p| { let (px, py, pw, ph) = p.rect; x >= px && x <= px + pw && y >= py && y <= py + ph }) { return; }
        let Some(i) = slot_at(&self.hit, x) else { return };
        // every item can be dragged: moving the cursor, or holding the button, picks it up
        if !matches!(self.items[i].kind, Kind::Sep(_)) { self.items[i].lift.set(PRESS, false); self.kick(); } // it gives under the finger
        self.reo = Some(Reorder { kind: self.items[i].kind.clone(), x0: x, grab: x - self.hit[i].0, x, to: i, dragging: false });
        unsafe { SetCapture(self.hwnd); SetTimer(self.hwnd, T_HOLD, HOLD_MS, None); }
    }

    /// The pressed item comes off the pill: it grows, rises above its neighbours, and the swell flattens so the slots
    /// read as places to drop it.
    fn start_drag(&mut self) {
        let Some(r) = &mut self.reo else { return };
        if r.dragging { return; }
        r.dragging = true;
        let kind = r.kind.clone();
        unsafe { let _ = KillTimer(self.hwnd, T_HOLD); }
        self.hide_tip();
        self.hover(None);
        if self.panel.is_some() { self.close_panel(); }
        self.a.set(0.0, false);
        if let Some(it) = self.items.iter_mut().find(|it| it.kind == kind) { it.lift.set(1.0, false); }
        self.raise(&kind);
        self.drag_update();
    }

    /// Puts an item above the others (still under the label and the panels).
    fn raise(&self, kind: &Kind) {
        if let (Some(it), Ok(ch)) = (self.items.iter().find(|it| it.kind == *kind), self.content.Children()) { let _ = ch.Remove(&it.vis); let _ = ch.InsertAtTop(&it.vis); }
    }

    /// The dragged item follows the cursor (inside the pill); the others glide to where they'd be with it dropped in
    /// the nearest slot.
    fn drag_update(&mut self) {
        let Some(r) = &self.reo else { return };
        let Some(from) = self.items.iter().position(|it| it.kind == r.kind) else { return };
        let (c, w, gap) = (&self.lay.centers, &self.lay.widths, GAP * self.s);
        let (lo, hi) = (c[0] - w[0] / 2.0 + w[from] / 2.0, c[c.len() - 1] + w[w.len() - 1] / 2.0 - w[from] / 2.0);
        let want = (r.x - r.grab).clamp(lo, hi.max(lo));
        let to = (0..c.len())
            .min_by(|&a, &b| {
                let d = |t| (order::moved_centers(c, w, gap, from, t)[from] - want).abs();
                d(a).total_cmp(&d(b))
            })
            .unwrap_or(from);
        let target = order::moved_centers(c, w, gap, from, to);
        for (i, it) in self.items.iter_mut().enumerate() {
            if i == from { it.shift.set(want - c[i], true); } else { it.shift.set(target[i] - c[i], false); }
        }
        if let Some(r) = &mut self.reo { r.to = to; }
        self.kick();
    }

    /// Lets go of a dragged item: the new order is saved (and, for pinned apps, sent to Explorer's pin list), and every
    /// item glides from where it was drawn into its new slot.
    fn drop_item(&mut self, r: Reorder) {
        let Some(from) = self.items.iter().position(|it| it.kind == r.kind) else { return };
        let drawn: HashMap<Kind, f32> = self.items.iter().zip(&self.hit).map(|(it, h)| (it.kind.clone(), h.0)).collect();
        for it in &mut self.items { it.lift.set(0.0, false); }
        if r.to != from {
            let mut kinds: Vec<Kind> = self.items.iter().map(|it| it.kind.clone()).collect();
            let k = kinds.remove(from);
            kinds.insert(r.to.min(kinds.len()), k);
            self.order = order::merge(&kinds.iter().map(order::key).collect::<Vec<_>>(), &self.order);
            order::save(&self.order);
            // pinned apps that changed places: tray.js endReorder, the new order as indexes of the current pin list
            let pins: Vec<usize> = kinds.iter().filter_map(|k| match k { Kind::App(a) => self.app(a).and_then(|a| a.pin), _ => None }).collect();
            if pins.windows(2).any(|p| p[0] > p[1]) {
                self.send(&format!("order {}", pins.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")));
                let pinned: Vec<App> = pins.iter().filter_map(|&p| self.apps.iter().find(|a| a.pin == Some(p)).cloned()).collect();
                let rest: Vec<App> = self.apps.iter().filter(|a| a.pin.is_none()).cloned().collect();
                self.apps = pinned.into_iter().enumerate().map(|(n, mut a)| { a.pin = Some(n); a }).chain(rest).collect();
            }
        }
        for it in &mut self.items { it.shift.set(0.0, true); }
        self.refresh();
        // land: from where each item was drawn to its slot
        for (i, it) in self.items.iter_mut().enumerate() {
            if let (Some(&old), Some(&(now, _))) = (drawn.get(&it.kind), self.hit.get(i)) { it.shift.set(old - now, true); it.shift.set(0.0, false); }
        }
        let _ = self.draw();
        self.kick();
        self.set_region();
    }

    /// The mouse capture was taken away (another window, a focus change) mid-hold or mid-drag: the button-up will never
    /// come. A hold lets go (nothing happens), a slider stops, a drag lands where it is.
    pub fn capture_lost(&mut self) {
        if self.alerta.is_some() { self.alert_up(); }
        if std::mem::take(&mut self.slider_drag) { self.seek = None; }
        self.shelf_up();
        if let Some(r) = self.reo.take() {
            unsafe { let _ = KillTimer(self.hwnd, T_HOLD); }
            if r.dragging { self.drop_item(r); } else { self.unpress(); }
        }
    }
    fn unpress(&mut self) { for it in &mut self.items { it.lift.set(0.0, false); } self.kick(); }

    /// Left button up: ends a drag, or clicks what is under the cursor.
    pub fn click(&mut self, x: f32, y: f32) {
        if self.alerta.is_some() { self.alert_up(); return; }
        if self.menu_click(x, y) { return; }
        if self.ask_click(x, y) { return; }
        if self.shelf_up() { unsafe { let _ = ReleaseCapture(); } } // pressed and let go in place: a click
        if self.slider_drag { self.media_drop(); self.slider_drag = false; unsafe { let _ = ReleaseCapture(); } return; }
        if let Some(r) = self.reo.take() {
            unsafe { let _ = ReleaseCapture(); let _ = KillTimer(self.hwnd, T_HOLD); }
            if r.dragging { self.drop_item(r); return; }
            self.unpress();
        }
        if self.launcher_at(x, y) { self.launcher_click(x, y); return; }
        if let Some(hit) = self.panel_hit(x, y) { self.panel_click(hit, Click::Left); return; }
        if !self.in_dock(x, y) { return; }
        if self.panel.as_ref().is_some_and(|p| { let (px, py, pw, ph) = p.rect; x >= px && x <= px + pw && y >= py && y <= py + ph }) { return; }
        let Some(i) = slot_at(&self.hit, x) else { return };
        let (shift, ctrl) = unsafe { (GetKeyState(VK_SHIFT.0 as i32) < 0, GetKeyState(VK_CONTROL.0 as i32) < 0) };
        match self.items[i].kind.clone() {
            Kind::Start => self.toggle_launcher(),
            Kind::App(key) => {
                let Some(app) = self.app(&key).cloned() else { return };
                if shift {
                    self.send(&format!("{} {}", if ctrl { "runas" } else { "open" }, key));
                    self.bounce(i);
                } else if !app.wins.is_empty() {
                    let n = app.wins.len();
                    let next = if app.active && n > 1 { (self.cycle.get(&key).copied().unwrap_or(0) + 1) % n } else { 0 };
                    self.cycle.insert(key, next);
                    self.send(&format!("activate {}", app.wins[next]));
                } else if let Some(p) = app.pin {
                    self.send(&format!("launch {p}"));
                    self.bounce(i);
                }
            }
            Kind::Trash => self.send("trashopen"),
            Kind::Art => self.media_panel(),
            Kind::Play => self.media_send(crate::media::Cmd::Toggle),
            Kind::More => self.toggle_panel(PanelKind::Tray),
            Kind::Net => self.send("quick"),
            Kind::Vol => self.toggle_panel(PanelKind::Sound),
            Kind::Drive => { if let Some((l, _)) = self.drives.last().cloned() { self.send(&format!("opendrive {l}")); } }
            Kind::Capture => unsafe { ShellExecuteW(self.hwnd, w!("open"), w!("ms-screenclip:"), None, None, SW_SHOWNORMAL); },
            Kind::Notes => self.notes_button(),
            Kind::Shelf => self.shelf_panel(),
            Kind::Clock => self.clock_panel(),
            Kind::Batt(_) | Kind::BattMore | Kind::BattNone => unsafe { ShellExecuteW(self.hwnd, w!("open"), w!("ms-settings:bluetooth"), None, None, SW_SHOWNORMAL); },
            Kind::Desk => self.send("showdesktop"),
            Kind::Claude => {
                // Claude's window to the front (the desktop app: an app whose key names Claude)
                let win = self.apps.iter().find(|a| a.key.to_lowercase().contains("claude") && !a.wins.is_empty()).map(|a| a.wins[0]);
                if let Some(h) = win { self.send(&format!("focus {h}")); }
            }
            Kind::Sep(_) | Kind::Bright => {}
        }
    }

    pub fn right_click(&mut self, x: f32, y: f32) {
        if self.alerta.is_some() || self.menu_right_click(x, y) { return; }
        if self.launcher_at(x, y) { self.launcher_right_click(x, y); return; }
        if let Some(hit) = self.panel_hit(x, y) { self.panel_click(hit, Click::Right); return; }
        if !self.in_dock(x, y) { return; }
        let Some(i) = slot_at(&self.hit, x) else { return };
        self.hide_tip();
        match self.items[i].kind.clone() {
            Kind::App(key) => {
                self.send(&format!("menu {key}")); // fresh for next time (or for now, below)
                if let Some((tasks, can_pin)) = self.jump.get(&key).cloned() {
                    let pinned = self.app(&key).is_some_and(|a| a.pin.is_some());
                    let wins = self.app(&key).map_or(0, |a| a.wins.len());
                    self.app_menu(&key, &tasks, pinned, wins, can_pin);
                } else {
                    // not asked yet (a right-click with no hover before it): the agent's answer, or without one in
                    // 250 ms the menu opens without the jump list (it is cached for the next one)
                    self.pending_menu = Some(key.clone());
                    unsafe { SetTimer(self.hwnd, T_MENU, 250, None); }
                }
            }
            Kind::Trash => self.alert_open(alerta::Ask::Trash), // the deck asks first: hold to empty
            Kind::Drive => { if let Some((l, _)) = self.drives.last().cloned() { self.send(&format!("eject {l}")); } }
            Kind::Vol => { if let Some(a) = &self.audio { a.toggle_mute(); } }
            Kind::Start => self.start_menu(),
            Kind::Notes => self.notes_menu(),
            Kind::Clock => self.send("notif"),
            _ => {}
        }
    }

    pub fn middle_click(&mut self, x: f32, y: f32) {
        if self.menu_click(x, y) { return; }
        if !self.in_dock(x, y) { return; }
        let Some(i) = slot_at(&self.hit, x) else { return };
        match self.items[i].kind.clone() {
            Kind::App(key) => { self.send(&format!("open {key}")); self.bounce(i); }
            Kind::Notes => self.notes_new(),
            Kind::Vol => { if let Some(a) = &self.audio { a.toggle_mute(); } }
            _ => {}
        }
    }

    /// Wheel: an app with several windows steps through them; the speaker sets the volume (2 per notch); the sun the
    /// monitor's brightness (5 per notch). `x` window px; `delta` > 0 = up.
    fn vol_wheel(&self, up: bool) {
        if let (Some(a), Some((v, _))) = (&self.audio, self.vol) { a.set_volume(if up { v.saturating_add(2).min(100) } else { v.saturating_sub(2) }); }
    }

    pub fn wheel(&mut self, x: f32, y: f32, delta: i16) {
        if self.menu_open() { return; }
        if self.launcher_at(x, y) { self.launcher_wheel(delta); return; }
        let up = delta > 0;
        // over the panel the wheel is its row's, not the dock's item under it
        if self.panel_is(PanelKind::Sound) && self.panel.as_ref().is_some_and(|p| y < p.rect.1 + p.rect.3) {
            match self.panel_hit(x, y) {
                Some(PanelHit::Knob(i) | PanelHit::Mute(Some(i))) => self.mix_wheel(i, up),
                Some(PanelHit::Slider | PanelHit::Mute(None)) => self.vol_wheel(up),
                _ => {}
            }
            return;
        }
        if self.panel_is(PanelKind::Shelf) && self.panel_has(x, y) { self.shelf_wheel(up); return; }
        if self.panel_is(PanelKind::Clock) && self.panel_has(x, y) {
            if self.wheel_at.elapsed() >= Duration::from_millis(160) { self.wheel_at = Instant::now(); self.clock_month(if up { -1 } else { 1 }); }
            return;
        }
        let Some(i) = slot_at(&self.hit, x) else { return };
        match self.items[i].kind.clone() {
            Kind::App(key) => {
                let Some(app) = self.app(&key).cloned() else { return };
                if app.wins.len() < 2 || self.wheel_at.elapsed() < Duration::from_millis(180) { return; }
                self.wheel_at = Instant::now();
                let n = app.wins.len() as i64;
                let cur = self.cycle.get(&key).copied().unwrap_or(0) as i64;
                let next = (cur + if up { -1 } else { 1 }).rem_euclid(n) as usize;
                self.cycle.insert(key, next);
                self.send(&format!("focus {}", app.wins[next]));
            }
            Kind::Vol => self.vol_wheel(up),
            Kind::Bright => {
                let v = self.bright.unwrap_or(50) as i32;
                let nv = (((v + if up { 5 } else { -5 }) as f32 / 5.0).round() as i32 * 5).clamp(0, 100) as u8;
                self.bright = Some(nv);
                self.bright_at = Instant::now();
                unsafe { SetTimer(self.hwnd, T_BRIGHT, 60, None); }
                self.refresh();
            }
            _ => {}
        }
    }

    // ---------- menus (menu_ui.rs) ----------

    /// tray.js onMenu: the app's own jump-list tasks, then new window (unless it has its own), close, pin.
    fn app_menu(&mut self, key: &str, tasks: &[(String, String)], pinned: bool, wins: usize, can_pin: bool) {
        let send = |icon, text: String, cmd: String| row(icon, text, move |d| d.send(&cmd));
        let mut rows: Vec<_> = tasks.iter().map(|(id, t)| send("chevron", t.clone(), format!("jl {id}"))).collect();
        if !rows.is_empty() { rows.push(None); }
        if !tasks.iter().any(|(_, t)| t.eq_ignore_ascii_case("nova janela")) { rows.push(send("window", "Nova janela".into(), format!("open {key}"))); }
        if wins > 0 { rows.push(send("close", if wins > 1 { format!("Fechar {wins} janelas") } else { "Fechar janela".into() }, format!("close {key}"))); }
        if pinned { rows.push(send("unpin", "Desafixar do dock".into(), format!("unpin {key}"))); } else if can_pin { rows.push(send("pin", "Fixar no dock".into(), format!("pin {key}"))); }
        self.menu_show(Some(&Kind::App(key.to_owned())), rows);
    }

    fn start_menu(&mut self) {
        let mut rows = vec![row("gear", "Personalizar o Omega…", |d| d.ajustes_open(ajustes::Sec::Root))];
        if !self.order.is_empty() { rows.push(row("aj-dock", "Restaurar a ordem da barra", |d| { d.order.clear(); order::save(&[]); d.refresh(); })); }
        rows.extend([
            None,
            row("start", "Menu Iniciar do Windows", |d| d.send("startmenu")),
            row("aj-live", "Gerenciador de Tarefas", |d| d.send("taskmgr")),
            row("w-system", "Configurações", |d| d.send("shellopen ms-settings:")),
            None,
            row("exit", "Sair do dock nativo", |d| unsafe { let _ = PostMessageW(d.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)); }),
        ]);
        self.menu_show(Some(&Kind::Start), rows);
    }

    // ---------- panels: tray icons, sound ----------

    fn panel_is(&self, k: PanelKind) -> bool { self.panel.as_ref().is_some_and(|p| p.kind == k && p.t.to == 1.0) }

    fn toggle_panel(&mut self, k: PanelKind) {
        if self.panel_is(k) && self.panel.as_ref().is_some_and(|p| p.t.to == 1.0) { self.close_panel(); return; }
        if self.launcher.is_some() { self.close_launcher(); }
        // the same kind still closing: built again in place, its spring turns around (no drop to nothing first)
        if !self.panel_is(k) { self.close_panel_now(); }
        if k == PanelKind::Sound { self.mix_open(); }
        if self.build_panel(k).is_err() { self.panel = None; return; }
        self.last = Instant::now(); // the build's time isn't a frame: no skip
        if let Some(p) = &mut self.panel { p.t.set(1.0, false); }
        self.cards_born = Instant::now();
        self.hide_tip();
        self.set_region();
        self.refresh(); // the chevron turns
        self.kick();
    }

    fn close_panel(&mut self) {
        if let Some(p) = &mut self.panel { p.t.set(0.0, false); }
        self.slider_drag = false;
        self.refresh();
        self.kick();
    }

    fn close_panel_now(&mut self) {
        if let Some(p) = self.panel.take() { if let Ok(ch) = self.root.Children() { let _ = ch.Remove(&p.vis); } }
        self.set_region();
        self.refresh();
        self.sync_reveal(); // the panel kept it up: over a maximized window it may go now
    }

    /// Lays out the panel (from scratch: it is small) above the pill's right end, like tray.css (transform-origin: bottom right).
    fn build_panel(&mut self, k: PanelKind) -> Result<()> {
        let s = self.s;
        let c = self.c.clone();
        let t = self.panel.as_ref().map_or_else(|| Spring::new(PANEL_SPRING, 0.002), |p| p.t);
        // the same windows built again: their thumbnails carry over (no blink)
        let (mut old_thumbs, old_wins) = (Vec::new(), self.wins_shown.clone());
        if let Some(mut old) = self.panel.take() {
            if old.kind == PanelKind::Wins && k == PanelKind::Wins { old_thumbs = std::mem::take(&mut old.thumbs); }
            if let Ok(ch) = self.root.Children() { let _ = ch.Remove(&old.vis); }
        }
        let vis = c.CreateContainerVisual()?;
        let bg = c.CreateSpriteVisual()?;
        vis.Children()?.InsertAtTop(&bg)?;
        let mut hits = Vec::new();
        let (mut cards, mut thumbs) = (Vec::new(), Vec::new());
        let mut slider = None;
        let (w, h);
        match k {
            PanelKind::Tray => {
                let (pw, ph) = self.tray_build(&vis, &mut hits)?;
                (w, h) = (pw, ph);
            }
            PanelKind::Pend => {
                let (pw, ph) = self.pend_build(&vis, &mut hits, &mut cards)?;
                (w, h) = (pw, ph);
            }
            PanelKind::Wins => {
                let (pw, ph) = self.wins_build(&vis, &mut hits, &mut cards, &mut thumbs, old_thumbs, &old_wins)?;
                (w, h) = (pw, ph);
            }
            PanelKind::Media => (w, h, slider) = self.media_build(&vis, &mut hits)?,
            PanelKind::Shelf => (w, h) = self.shelf_build(&vis, &mut hits)?,
            PanelKind::Clock => (w, h) = self.clock_build(&vis, &mut hits)?,
            PanelKind::Sound => {
                // .snd: 288 wide, the volume row, each app's and the microphone's (mix_ui.rs), then the outputs
                let outs = if self.outputs.len() >= 2 { self.outputs.clone() } else { Vec::new() };
                w = 288.0 * s;
                let below = 44.0 + self.mix.len() as f32 * mix_ui::ROW;
                let alone = outs.is_empty() && self.mix.is_empty();
                h = s * if alone { 44.0 } else if outs.is_empty() { below + 6.0 } else { below + 2.0 + outs.len() as f32 * 37.0 + 8.0 };
                // the dock's own glass; alone (no outputs to pick) a pill like the dock itself
                self.glass(&vis, w, h, if alone { h / 2.0 } else { 22.0 * s })?;
                let ic = c.CreateSpriteVisual()?;
                ic.SetSize(v2(17.0 * s, 17.0 * s))?;
                ic.SetOffset(v3(16.0 * s, 15.0 * s))?;
                vis.Children()?.InsertAtTop(&ic)?;
                let (tx, tw) = (43.0 * s, w - 43.0 * s - 52.0 * s);
                let (fill, thumb) = self.slider(&vis, tx, 21.0 * s, tw)?;
                let value = c.CreateSpriteVisual()?;
                value.SetOffset(v3(w - 42.0 * s, 15.0 * s))?;
                vis.Children()?.InsertAtTop(&value)?;
                hits.push(((tx - 8.0 * s, 8.0 * s, tw + 16.0 * s, 30.0 * s), PanelHit::Slider, None));
                hits.push(((8.0 * s, 8.0 * s, 26.0 * s, 30.0 * s), PanelHit::Mute(None), None));
                let knobs = self.mix_build(&vis, &mut hits, 44.0, w)?;
                slider = Some(SliderParts { lead: ic, fill, thumb, tail: value, track_x: tx, track_y: 21.0 * s, track_w: tw });
                let cur = self.audio.as_ref().map(|a| a.default_id.clone()).unwrap_or_default();
                for (n, o) in outs.iter().enumerate() {
                    let icon = self.svg(icons::out_icon(&o.name), 16.0, TEXT2);
                    let (area, hover) = self.panel_row(&vis, (below + 2.0 + n as f32 * 37.0) * s, w, icon, &icons::out_name(&o.name), o.id == cur)?;
                    hits.push((area, PanelHit::Output(o.id.clone()), Some(hover)));
                }
                self.panel = Some(Panel { kind: k, vis: vis.clone(), rect: (0.0, 0.0, w, h), hits, t, slider, knobs, cards, thumbs });
                let x = (self.lay.pill_x + self.lay.pill_w - w).max(4.0 * s);
                let y = self.lay.pill_y - 8.0 * s - h;
                if let Some(p) = &mut self.panel { p.rect = (x, y, w, h); }
                vis.SetSize(v2(w, h))?;
                vis.SetCenterPoint(Vector3 { X: w, Y: h, Z: 0.0 })?;
                vis.SetOffset(v3(x, y))?;
                vis.SetOpacity(t.x)?;
                self.root.Children()?.InsertAtTop(&vis)?;
                for i in 0..self.mix.len() { self.mix_paint(i)?; }
                return self.update_sound_panel();
            }
        }
        // the pendência capsule rises out of its own icon; the windows float over theirs; the others sit over the pill's right end
        let (x, cx) = if k.stretch() {
            (self.lay.pill_x + self.lay.pill_w / 2.0 - w / 2.0, w / 2.0)
        } else if matches!(k, PanelKind::Wins | PanelKind::Media | PanelKind::Shelf | PanelKind::Clock) {
            let over = match k { PanelKind::Media => Some(Kind::Art), PanelKind::Shelf => Some(Kind::Shelf), PanelKind::Clock => Some(Kind::Clock), _ => self.wins_key.clone().map(Kind::App) };
            let ix = over.map_or(self.lay.pill_x + self.lay.pill_w / 2.0, |kind| self.icon_x(&kind));
            let x = (ix - w / 2.0).clamp(4.0 * s, (self.lay.win_w as f32 - w - 4.0 * s).max(4.0 * s));
            self.glass(&vis, w, h, 24.0 * s)?;
            (x, (ix - x).clamp(0.0, w))
        } else { ((self.lay.pill_x + self.lay.pill_w - w).max(4.0 * s), w) };
        // the pendências sit in the dock grown upward (no gap); the others float a little above it
        let y = if k.stretch() { self.lay.pill_y - h } else { self.lay.pill_y - 8.0 * s - h };
        vis.SetSize(v2(w, h))?;
        vis.SetCenterPoint(Vector3 { X: cx, Y: h, Z: 0.0 })?;
        vis.SetOffset(v3(x, y))?;
        vis.SetOpacity(t.x)?;
        self.root.Children()?.InsertAtTop(&vis)?;
        self.panel = Some(Panel { kind: k, vis, rect: (x, y, w, h), hits, t, slider, knobs: Vec::new(), cards, thumbs });
        if k == PanelKind::Media { self.media_slider()?; }
        if k == PanelKind::Clock { self.clock_built()?; }
        Ok(())
    }

    /// A slider's track, fill and thumb into a panel, its bar at `y` (slider_set puts it at a value).
    fn slider(&self, vis: &ContainerVisual, x: f32, y: f32, w: f32) -> Result<(SpriteVisual, SpriteVisual)> {
        let (s, c) = (self.s, &self.c);
        let (track, fill, thumb) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        solid(c, &track, Rgba(255, 255, 255, 0.16), w, 6.0 * s, 3.0 * s)?;
        track.SetOffset(v3(x, y))?;
        fill.SetBrush(&wins_ui::wash(c, Rgba(0x2F, 0x7B, 0xF6, 1.0), 1.0, Rgba(0x7C, 0xB8, 0xFF, 1.0), true)?)?;
        fill.SetOffset(v3(x, y))?;
        solid(c, &thumb, Rgba(255, 255, 255, 1.0), 16.0 * s, 16.0 * s, 8.0 * s)?;
        for v in [&track, &fill, &thumb] { vis.Children()?.InsertAtTop(v)?; }
        Ok((fill, thumb))
    }
    /// `k` 0..1
    fn slider_set(&self, sp: &SliderParts, k: f32) -> Result<()> {
        let (s, w) = (self.s, sp.track_w * k.clamp(0.0, 1.0));
        sp.fill.SetSize(v2(w, 6.0 * s))?;
        sp.fill.SetClip(&rounded_clip(&self.c, w.max(0.1), 6.0 * s, 3.0 * s)?)?;
        sp.thumb.SetOffset(v3(sp.track_x + w - 8.0 * s, sp.track_y - 5.0 * s))
    }

    /// A row of a panel's list at `y`: an icon, a name, a check on the one in use. Its area and its hover light.
    fn panel_row(&mut self, vis: &ContainerVisual, y: f32, w: f32, icon: Option<CompositionBrush>, name: &str, on: bool) -> Result<((f32, f32, f32, f32), SpriteVisual)> {
        let (s, c) = (self.s, self.c.clone());
        let (rx, rw, rh) = (12.0 * s, w - 24.0 * s, 35.0 * s);
        let hover = c.CreateSpriteVisual()?;
        solid(&c, &hover, Rgba(255, 255, 255, 0.07), rw, rh, 12.0 * s)?;
        hover.SetOffset(v3(rx, y))?;
        hover.SetOpacity(0.0)?;
        vis.Children()?.InsertAtTop(&hover)?;
        let name_w = rw - 72.0 * s;
        let text = self.gfx.text_brush(&c, name_w as u32, (20.0 * s) as u32, s, -1, &[Line { text: name, size: 13.0, bold: false, color: TEXT, top: 1.0 }]).ok().and_then(|b| b.cast().ok());
        let check = if on { self.svg("check", 16.0, BLUE) } else { None };
        for (b, x, dy, bw, bh) in [(icon, 10.0 * s, 9.5, 16.0 * s, 16.0), (text, 36.0 * s, 8.0, name_w, 20.0), (check, rw - 26.0 * s, 9.5, 16.0 * s, 16.0)] {
            let Some(b) = b else { continue };
            let sp = c.CreateSpriteVisual()?;
            sp.SetBrush(&b)?;
            sp.SetSize(v2(bw, bh * s))?;
            sp.SetOffset(v3(rx + x, y + dy * s))?;
            vis.Children()?.InsertAtTop(&sp)?;
        }
        Ok(((rx, y, rw, rh), hover))
    }

    /// The sound panel's live parts: speaker icon, slider, value.
    fn update_sound_panel(&mut self) -> Result<()> {
        let (v, muted) = self.vol.unwrap_or((0, true));
        let shown = if muted { 0 } else { v };
        let s = self.s;
        let icon = self.svg(if muted || v == 0 { "mute" } else { "volume" }, 17.0, TEXT2);
        let value = self.gfx.text_brush(&self.c, (26.0 * s) as u32, (18.0 * s) as u32, s, 1, &[Line { text: &shown.to_string(), size: 12.0, bold: true, color: TEXT, top: 0.0 }]).ok();
        let Some(sp) = self.panel.as_ref().and_then(|p| p.slider.as_ref()) else { return Ok(()) };
        if let Some(b) = icon { sp.lead.SetBrush(&b)?; }
        self.slider_set(sp, shown as f32 / 100.0)?;
        if let Some(b) = value {
            sp.tail.SetBrush(&b)?;
            sp.tail.SetSize(v2(26.0 * s, 18.0 * s))?;
        }
        Ok(())
    }

    fn slider_to(&mut self, x: f32) {
        let Some(p) = &self.panel else { return };
        let Some(sp) = (match self.knob { Some(i) => p.knobs.get(i), None => p.slider.as_ref() }) else { return };
        let k = ((x - p.rect.0 - sp.track_x) / sp.track_w).clamp(0.0, 1.0);
        if p.kind == PanelKind::Media { self.media_drag(k); return; }
        let v = (k * 100.0).round() as u8;
        if let Some(i) = self.knob { self.mix_set(i, v); return; }
        if let Some(a) = &self.audio { a.set_volume(v); }
        self.vol = Some((v, false));
        let _ = self.update_sound_panel();
    }

    fn panel_has(&self, x: f32, y: f32) -> bool { self.panel.as_ref().is_some_and(|p| { let (px, py, pw, ph) = p.rect; x >= px && x <= px + pw && y >= py && y <= py + ph }) }
    fn panel_hit(&self, x: f32, y: f32) -> Option<PanelHit> {
        let p = self.panel.as_ref().filter(|p| p.t.to == 1.0)?;
        let (lx, ly) = (x - p.rect.0, y - p.rect.1);
        p.hits.iter().find(|((hx, hy, hw, hh), ..)| lx >= *hx && lx <= hx + hw && ly >= *hy && ly <= hy + hh).map(|(_, h, _)| h.clone())
    }

    /// Lights the panel row/icon under the cursor; a tray icon also gets its app's tooltip above the panel.
    fn panel_hover(&mut self, x: f32, y: f32) {
        let Some(p) = &self.panel else { return };
        let (lx, ly) = (x - p.rect.0, y - p.rect.1);
        let mut label = None;
        for ((hx, hy, hw, hh), hit, hover) in &p.hits {
            let on = lx >= *hx && lx <= hx + hw && ly >= *hy && ly <= hy + hh;
            if let Some(h) = hover { let _ = h.SetOpacity(if on { 1.0 } else { 0.0 }); }
            // the app's name above the icon under the cursor (the icons carry no text)
            if let (true, PanelHit::Icon(id)) = (on, hit) {
                label = self.tray_icons.iter().find(|i| &i.id == id).map(|i| (tray_ui::tip_name(&i.tip, &i.id), p.rect.0 + hx + hw / 2.0, p.rect.1 - 6.0 * self.s));
            }
        }
        self.tip.slot = None;
        match label {
            Some((text, cx, bottom)) if !text.is_empty() => self.show_label(&text, cx, bottom),
            _ => self.hide_tip(),
        }
    }

    fn panel_click(&mut self, hit: PanelHit, click: Click) {
        match hit {
            PanelHit::Icon(id) => { if let (Some(t), Some(icon)) = (&self.tray, self.tray_icons.iter().find(|i| i.id == id)) { t.click(icon, click); } }
            PanelHit::Output(id) => { if matches!(click, Click::Left) { self.send(&format!("audioout {id}")); self.close_panel(); } }
            PanelHit::Slider | PanelHit::Knob(_) => {}
            PanelHit::Mute(Some(i)) => self.mix_mute(i),
            PanelHit::Mute(None) => { if let Some(a) = &self.audio { a.toggle_mute(); } }
            PanelHit::Media(cmd) => { if matches!(click, Click::Left) { self.media_send(cmd); } }
            PanelHit::MediaApp(app) => { if matches!(click, Click::Left) { self.send(&format!("mediaapp {app}")); self.close_panel(); } }
            PanelHit::Pend(act) => { if matches!(click, Click::Left) { self.pend_click(act); } }
            PanelHit::Shelf(h) => self.shelf_click(h, click),
            PanelHit::Clock(h) => { if matches!(click, Click::Left) { self.clock_click(h); } }
            PanelHit::Win(_) | PanelHit::WinClose(_) => { if matches!(click, Click::Left) { self.wins_click(hit); } }
        }
    }

    // ---------- file drops ----------

    /// Where a drop at (x, y) goes: the open shelf takes it anywhere on its panel.
    fn drop_slot(&self, x: f32, y: f32) -> Option<usize> {
        if self.panel_is(PanelKind::Shelf) && self.panel_has(x, y) { return self.items.iter().position(|it| it.kind == Kind::Shelf); }
        slot_at(&self.hit, x).filter(|&i| matches!(self.items[i].kind, Kind::App(_) | Kind::Trash | Kind::Shelf))
    }

    pub fn drop_over(&mut self, x: f32, y: f32) -> bool {
        let i = self.drop_slot(x, y);
        if i != self.lit {
            if let Some(it) = self.lit.and_then(|j| self.items.get(j)) { let _ = it.hover.SetOpacity(0.0); }
            if let Some(j) = i {
                let it = &self.items[j];
                let s = self.s;
                let d = if it.kind == Kind::Shelf { 34.0 } else { 44.0 };
                let _ = solid(&self.c, &it.hover, Rgba(255, 255, 255, 0.14), d * s, d * s, 12.0 * s); // .app.drop
                let _ = it.hover.SetOffset(v3(0.0, (44.0 - d) / 2.0 * s));
                let _ = it.hover.SetOpacity(1.0);
                self.items[j].sig.clear(); // its own hover tile is repainted after the drag
            }
            self.lit = i;
            unsafe { SetTimer(self.hwnd, T_SPRING, 650, None); }
        }
        i.is_some()
    }
    /// A file held over an open app's icon: its window comes to the front, to be dropped inside it.
    fn drop_spring(&mut self) {
        let Some(Kind::App(key)) = self.lit.and_then(|i| self.items.get(i)).map(|it| it.kind.clone()) else { return };
        let Some(win) = self.app(&key).and_then(|a| a.wins.first().copied()) else { return };
        self.send(&format!("focus {win}"));
        self.bounce_key(&key);
    }

    pub fn drop_files(&mut self, x: f32, y: f32, files: Vec<String>) {
        unsafe { let _ = KillTimer(self.hwnd, T_SPRING); }
        let Some(i) = self.drop_slot(x, y) else { return };
        match self.items[i].kind.clone() {
            Kind::Shelf => { self.shelf_add(files); self.bounce(i); }
            Kind::Trash => self.send(&format!("trash {}", files.join("\t"))), // a tab never appears in a file name
            Kind::App(key) => { self.send(&format!("dropopen {key}\t{}", files.join("\t"))); self.bounce(i); }
            _ => {}
        }
    }

    pub fn drop_leave(&mut self) {
        unsafe { let _ = KillTimer(self.hwnd, T_SPRING); }
        if let Some(it) = self.lit.take().and_then(|j| self.items.get(j)) { let _ = it.hover.SetOpacity(0.0); }
        self.refresh();
    }

    // ---------- Zebar's pill, while both run ----------

    /// While both run (Zebar not yet switched off), Zebar's own pill is hidden; shown again on exit if it was showing.
    pub fn hide_zebar(&mut self) {
        unsafe {
            let Ok(h) = FindWindowW(w!("Tauri Window"), ZEBAR_TITLE) else { return };
            let restore = IsWindowVisible(h).as_bool() || !GetPropW(h, HIDDEN_PROP).is_invalid(); // or a killed run left it hidden
            let _ = SetPropW(h, HIDDEN_PROP, HANDLE(1 as _));
            let _ = ShowWindow(h, SW_HIDE);
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_show), pid, 0, WINEVENT_OUTOFCONTEXT);
            self.zebar = Some((h, restore));
        }
    }

    pub fn shutdown(&mut self) {
        if !self.notes.is_empty() { self.notes_write(true); }
        taskbar_clickthrough(false);
        self.agent = None; // restores performance-mode settings
        if let Some((h, restore)) = self.zebar {
            unsafe {
                let _ = RemovePropW(h, HIDDEN_PROP);
                if restore { let _ = ShowWindow(h, SW_SHOWNA); }
            }
        }
    }

    pub fn zebar_window(&self) -> Option<HWND> { self.zebar.map(|z| z.0) }

    /// Back above the taskbar (WM_RAISE): now, and once more when the taskbar's slide-up has ended.
    pub fn raise_top(&mut self, again: bool) {
        taskbar_clickthrough(true); // a new taskbar (Explorer restarted) shows up through here too
        if self.hide.to != 0.0 { return; }
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            if again { SetTimer(self.hwnd, T_RAISE, 350, None); }
        }
    }

    pub fn set_scale(&mut self, s: f32) {
        crate::edge::refresh_monitors(); // also a display change (monitor plugged, unplugged, rearranged)
        self.s = s;
        self.svg_cache.clear();
        for it in &mut self.items {
            it.sig.clear();
            if let (Some(d), Ok(ch)) = (it.digits.take(), it.vis.Children()) { let _ = ch.Remove(&d.vis); }
            if let (Some(r), Ok(ch)) = (it.ring.take(), it.vis.Children()) { let _ = ch.Remove(&r.vis); } // made again at its new size
        }
        self.notes_redraw();
        self.x = Spring::new(X_SPRING, 0.2 * s);
        self.menu_drop();
        let _ = self.relayout();
        self.refresh();
    }
}

/// Zebar shows its pill again on its own (reveal, re-layout): hide it again the moment it does.
unsafe extern "system" fn on_show(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, _: i32, _: u32, _: u32) {
    if obj == 0 && crate::dock_ref().and_then(|d| d.zebar_window()) == Some(h) { unsafe { let _ = ShowWindow(h, SW_HIDE); } }
}
