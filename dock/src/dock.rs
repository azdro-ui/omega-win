//! The dock: state from every source (agent, audio, media, network, tray), the slots it shows (tray.html's pill, in
//! order), their looks, the living shape and its springs, reveal/conceal, and all interaction.

use crate::agent::{Agent, App, Device, Msg};
use crate::audio::{Audio, Output};
use crate::gfx::{self, Gfx, Line, Rgba, BLUE, TEXT, TEXT2};
use crate::media::{Media, NowPlaying};
use crate::net::{self, Net};
use crate::shape::*;
use crate::spring::Spring;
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
const HOLD_MS: u32 = 320; // click and hold: the item lifts, ready to be dragged
const SHIFT_SPRING: (f32, f32) = (0.32, 0.8); // neighbours making room under a drag: one soft overshoot
const LIFT_SPRING: (f32, f32) = (0.26, 0.62); // the dragged item rising off the pill, a little bouncy
const CLAUDE_TEXT: f32 = 104.0; // the status line's width (DIP) in the Claude slot

const BOTTOM: f32 = 4.0; // gap to the screen's bottom edge (tray.js GAP)
const PANEL_ROOM: (f32, f32) = (300.0, 288.0); // height kept above the pill for panels, widest panel (the sound one)
const X_SPRING: (f32, f32) = (0.3, 0.92); // swell.x: response (s), damping
const A_SPRING: (f32, f32) = (0.36, 0.78); // swell.a
const HIDE_SPRING: (f32, f32) = (0.42, 1.0); // reveal/conceal: tray.css' 560 ms ease-out, no bounce
const PANEL_SPRING: (f32, f32) = (0.42, 0.8); // panels rise with --ease-spring's single soft overshoot
const CONCEAL_MS: u32 = 450; // tray.js conceal delay when a maximized window comes up (instant for full screen)
const PREVIEW_MS: u32 = 550; // tray.js previewHover
const TIP_MS: u32 = 260; // first label after resting; then instant while moving between items
/// battery rings shown (tray.js SLOTS = 3), and the low level (red ring, Windows notification): both set in the panel
fn batt_slots() -> usize { crate::settings::num("/dock/battery_slots", 3.0).clamp(1.0, 6.0) as usize }
fn low_level() -> u8 { crate::settings::num("/dock/low_battery", 20.0).clamp(5.0, 50.0) as u8 }
const ALIASES: [(&str, &str); 2] = [("25a7:fa7b", "Mouse"), ("25a7:fa7c", "Mouse 2")]; // shared.js
const ZEBAR_TITLE: PCWSTR = w!("Zebar - omega / tray");
const HIDDEN_PROP: PCWSTR = w!("OmegaDockHiddenZebar");
const PILL_TINT: Rgba = Rgba(0, 0, 0, 0.58); // the WebView2 dock's DockBackground: black 58% over the blur
const MATERIAL: Rgba = Rgba(28, 28, 30, 0.94); // tokens.css --material (panels)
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
    sig: String,
    tip: String,
    content_y: f32,
    claude: Option<ClaudeParts>,
    shift: Spring, // px off its slot: making room under a drag, or landing after one
    lift: Spring,  // 0..1: picked up
}

/// What an item shows, sizes in px.
struct Look {
    content: Option<(CompositionBrush, f32, f32)>,
    radius: f32, // content clip (album art, placeholders)
    back: Option<(Rgba, f32, f32, f32)>,
    hover: Option<(f32, f32, f32)>,
    dot: (f32, u8),
    badge: Option<String>,
    opacity: f32,
    tip: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum PanelKind {
    Tray,
    Sound,
}

#[derive(Clone, Debug)]
enum PanelHit {
    Icon(String),
    Slider,
    Output(String),
}

struct Panel {
    kind: PanelKind,
    vis: ContainerVisual,
    rect: (f32, f32, f32, f32), // window px
    hits: Vec<((f32, f32, f32, f32), PanelHit, Option<SpriteVisual>)>,
    t: Spring,
    sound: Option<SoundParts>,
}

/// The sound panel's live parts.
struct SoundParts {
    speaker: SpriteVisual,
    fill: SpriteVisual,
    thumb: SpriteVisual,
    value: SpriteVisual,
    track_x: f32,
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
    cycle: HashMap<String, usize>,
    trash_full: bool,
    now: Option<NowPlaying>,
    art: Option<(String, CompositionSurfaceBrush)>,
    art_bytes: Option<(String, Vec<u8>)>,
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
    pending_menu: Option<String>,
    wheel_at: Instant,
    slider_drag: bool,
    zebar: Option<(HWND, bool)>,
    /// the monitor the dock is on (HMONITOR, 0 = primary): the one whose bottom edge was pushed last
    mon: isize,
    /// a right-click menu is open (its modal loop still runs the conceal timer)
    menu_open: bool,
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

/// the customization panel (served by omega-ram): in an app window of Edge when there is one, else the default browser
pub fn open_panel() {
    const URL: &str = "http://127.0.0.1:47820/settings";
    let args = HSTRING::from(format!("--app={URL} --window-size=1180,860"));
    let r = unsafe { ShellExecuteW(None, w!("open"), w!("msedge.exe"), &args, None, SW_SHOWNORMAL) };
    if (r.0 as isize) <= 32 { unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(URL), None, None, SW_SHOWNORMAL); } }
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
            hwnd, _ctrl: ctrl, _target: target, c, gfx, root, pill, shape, items: Vec::new(), lay: layout(&[], s, PANEL_ROOM), s,
            x: Spring::new(X_SPRING, 0.2 * s), a: Spring::new(A_SPRING, 0.002), hide: Spring::new(HIDE_SPRING, 0.002),
            hovering: false, moving: false, last: Instant::now(), hit: Vec::new(), hovered: None, tip, panel: None, reo: None, order: order::load(), lit: None,
            apps: Vec::new(), app_icons: HashMap::new(), badges: HashMap::new(), attn: HashSet::new(), cycle: HashMap::new(), trash_full: false, now: None, art: None,
            art_bytes: None, tray_icons: Vec::new(), tray_brushes: HashMap::new(), net: net::read(), vol: None, outputs: Vec::new(), bright: None,
            bright_at: Instant::now() - Duration::from_secs(10), drives: Vec::new(), devices: Vec::new(), known_levels, prev_levels: HashMap::new(),
            clock: Default::default(), svg_cache: HashMap::new(), agent: None, tx, rx, audio: None, media: None, media_rx, tray: None,
            tray_rx, _net_watch: None, maxed: false, hot: false, fullscreen: false, perf: false, game: false, edge_started: false, pending_menu: None,
            wheel_at: Instant::now(), slider_drag: false, zebar: None, claude: None, omega: None, clawd: None, mon: 0, menu_open: false,
        };
        d.root.Children()?.InsertAtTop(&d.tip.vis)?;
        // sources: each wakes the UI thread with its own message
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
        if on("clock") { k.push(Kind::Clock); }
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
    fn device(&self, id: &str) -> Option<&Device> { self.devices.iter().find(|d| d.id == id) }

    /// A cheap signature of what `kind` shows: the item is only redrawn when it changes.
    fn sig(&self, k: &Kind) -> String {
        match k {
            Kind::App(key) => match self.app(key) {
                Some(a) => format!("app|{}|{}|{}|{}|{}|{:?}", a.name, self.app_icons.contains_key(key), a.active, a.wins.len(), self.attn.contains(key), self.badges.get(&key.to_lowercase())),
                None => "app?".into(),
            },
            Kind::Trash => format!("trash|{}", self.trash_full),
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
        let mut l = Look { content: None, radius: 0.0, back: None, hover: None, dot: (0.0, 0), badge: None, opacity: 1.0, tip: String::new() };
        let ic = |l: &mut Look| l.hover = Some((34.0 * s, 34.0 * s, 12.0 * s)); // .ic:hover
        let icon = |me: &mut Self, name: &str, dip: f32, color: Rgba| me.svg(name, dip, color).map(|b| (b, dip * s, dip * s));
        match k {
            Kind::Start => { l.content = icon(self, "start", 19.0, BLUE); l.tip = "Iniciar".into(); } // the Windows mark, in the Omega blue
            Kind::App(key) => {
                let Some(a) = self.app(key).cloned() else { return l };
                l.tip = if a.wins.len() > 1 { format!("{} · {} janelas", a.name, a.wins.len()) } else { a.name.clone() };
                l.dot = if a.active { (14.0 * s, 242) } else if !a.wins.is_empty() { (4.0 * s, 128) } else { (0.0, 0) };
                l.badge = self.badges.get(&key.to_lowercase()).filter(|_| crate::settings::flag("/dock/badges", true)).cloned();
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
                l.content = icon(self, if self.trash_full { "trash-full" } else { "trash" }, 28.0, Rgba(255, 255, 255, 0.82));
                l.tip = if self.trash_full { "Lixeira · botão direito esvazia".into() } else { "Lixeira (vazia)".into() };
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
            Kind::Net => { let n = self.net.icon(); l.content = icon(self, &n, 17.0, TEXT); l.tip = self.net.tip(); ic(&mut l); }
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
            Kind::Clock => {
                let w = self.slot(k).w * s;
                let (t, d) = self.clock.clone();
                l.content = self.gfx.text_brush(&self.c, (w - 20.0 * s).ceil() as u32, (38.0 * s) as u32, s, 1, &[
                    Line { text: &t, size: 13.0, bold: true, color: TEXT, top: 3.0 },
                    Line { text: &d, size: 11.5, bold: false, color: TEXT2, top: 19.5 },
                ]).ok().and_then(|b| b.cast().ok()).map(|b| (b, w - 20.0 * s, 38.0 * s));
                l.hover = Some((w, 38.0 * s, 12.0 * s));
                l.tip = "Notificações e calendário".into();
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
            let grid = anim::PixelGrid::new(&c, clawd::W, clawd::H, u)?;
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
                unsafe { SetTimer(self.hwnd, T_CLAWD, pixel::FRAME_MS, None); }
            }
            (None, _) => { self.clawd = None; unsafe { let _ = KillTimer(self.hwnd, T_CLAWD); } }
        }
        // needs you (a permission) or just finished: the slot bounces once, like an app asking for attention
        let calls = |c: &Option<crate::claude::Status>| c.as_ref().is_some_and(|c| c.waiting || c.label == "Pronto");
        if calls(&st) && self.claude.as_ref().map(|c| (c.waiting, &c.label)) != st.as_ref().map(|c| (c.waiting, &c.label)) {
            if let Some(i) = self.items.iter().position(|it| it.claude.is_some()) { self.bounce(i); }
        }
        self.claude = st;
    }

    /// One frame of the mascot (skipped while the dock is hidden: nobody sees it)
    fn claude_frame(&mut self) {
        if self.hide.x > 0.98 { return; }
        let Some((c, cv)) = &mut self.clawd else { return };
        let Some(p) = self.items.iter_mut().find_map(|it| it.claude.as_mut()) else { return };
        c.frame(Instant::now(), cv);
        if let Err(e) = p.grid.show(&cv.px) { log(&format!("clawd: {e}")); }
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
                let grid = anim::PixelGrid::new(&self.c, omega::W, omega::H, u)?;
                target.SetRoot(&grid.root)?;
                self.omega = Some(OmegaWin { hwnd: h, _target: target, grid, cv: pixel::Canvas::new(omega::W, omega::H), t0: Instant::now() });
            }
        }
        let Some(o) = &mut self.omega else { return Ok(()) };
        o.t0 = Instant::now();
        omega::frame(&mut o.cv, 0.0);
        o.grid.show(&o.cv.px)?;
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
        let _ = o.grid.show(&o.cv.px);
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
            sig: String::new(),
            tip: String::new(),
            content_y: 0.0,
            claude: None,
            shift: Spring::new(SHIFT_SPRING, 0.2 * self.s),
            lift: Spring::new(LIFT_SPRING, 0.002),
        };
        it.hover.SetOpacity(0.0)?;
        for v in [&it.hover, &it.back, &it.content, &it.dot, &it.badge, &it.badge_txt] { it.vis.Children()?.InsertAtTop(v)?; }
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
        let it = &mut self.items[i];
        it.vis.SetSize(v2(w, h))?;
        it.vis.SetCenterPoint(Vector3 { X: w / 2.0, Y: h + LIFT * s, Z: 0.0 })?; // scaling about a point under it lifts it (tray.js)
        it.vis.SetOpacity(look.opacity)?;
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
        // badge: a red pill on the icon's top-right corner with the count, or a plain dot for "new message" glyphs
        match &look.badge {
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
        let it = &mut self.items[i];
        it.tip = look.tip;
        it.sig = sig;
        if kind == Kind::Claude { self.paint_claude(i)?; }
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
            if let Ok(children) = self.root.Children() { let _ = children.RemoveAll(); let _ = children.InsertAtTop(&self.pill); }
            for k in &kinds {
                let it = match old.remove(k) { Some(it) => it, None => match self.new_item(k.clone()) { Ok(it) => it, Err(e) => { log(&format!("item: {e}")); continue; } } };
                if let Ok(children) = self.root.Children() { let _ = children.InsertAtTop(&it.vis); }
                self.items.push(it);
            }
            if let Ok(children) = self.root.Children() { let _ = children.InsertAtTop(&self.tip.vis); }
            if let Some(p) = &self.panel { if let Ok(children) = self.root.Children() { let _ = children.InsertAtTop(&p.vis); } }
            self.hovered = None;
            self.hide_tip();
            let _ = self.relayout();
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
        self.set_region();
        Ok(())
    }

    // ---------- frames ----------

    /// Hidden: nothing takes clicks. Hovered or settling: the band above the pill too (magnified icons, label).
    /// An open panel adds its own rectangle.
    pub fn set_region(&self) {
        let l = &self.lay;
        unsafe {
            let rgn = if self.hide.to == 1.0 && self.hide.resting() {
                CreateRectRgn(0, 0, 0, 0)
            } else if self.hovering || !self.a.resting() || self.reo.is_some() {
                CreateRectRgn(0, (l.pill_y - ABOVE * l.s) as i32, l.win_w, l.win_h)
            } else {
                let r = (PILL_H * l.s) as i32;
                CreateRoundRectRgn(l.pill_x as i32, l.pill_y as i32, (l.pill_x + l.pill_w) as i32 + 1, l.win_h + 1, r, r)
            };
            if let Some(p) = &self.panel {
                let (x, y, w, h) = p.rect;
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
        let (cx, a) = (self.x.x, self.a.x.max(0.0)); // the bouncy spring may dip under 0: never a dent
        let f = frame(l, cx, a);
        let top = top_room(s);
        let left = l.pill_x - f.total / 2.0; // the pill widens to both sides
        self.shape.SetPath(&self.gfx.path(&outline(l, &f, cx, a))?)?;
        self.pill.SetOffset(v3(left, l.pill_y - top))?;
        self.pill.SetSize(v2(l.pill_w + f.total, PILL_H * s + top))?;
        self.hit.clear();
        for (i, it) in self.items.iter().enumerate() {
            // picked up: a little bigger, which also raises it (the scale's centre is under the item)
            let (k, x) = (f.scales[i] * (1.0 + 0.18 * it.lift.x), left + displace(f.mids[i], &f) + it.shift.x);
            it.vis.SetScale(Vector3 { X: k, Y: k, Z: 1.0 })?;
            it.vis.SetOffset(v3(x - l.widths[i] / 2.0, l.pill_y + 5.0 * s))?;
            self.hit.push((x, l.widths[i] * k / 2.0));
        }
        if let Some(i) = self.tip.slot { self.place_tip(i)?; }
        if let Some(p) = &self.panel {
            let t = p.t.x;
            p.vis.SetOpacity(t.clamp(0.0, 1.0))?;
            let k = 0.92 + 0.08 * t;
            p.vis.SetScale(Vector3 { X: k, Y: k, Z: 1.0 })?;
            p.vis.SetOffset(v3(p.rect.0, p.rect.1 + (1.0 - t) * 12.0 * s))?;
        }
        let h = self.hide.x.clamp(0.0, 1.0);
        self.root.SetOffset(v3(0.0, h * (PILL_H + BOTTOM + 12.0) * s))?; // slides under the screen edge
        self.root.SetOpacity(1.0 - h)?;
        Ok(())
    }

    /// One display frame of motion; returns whether anything still moves.
    pub fn tick(&mut self) -> bool {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.1); // a long gap lands, never overshoots wildly
        self.last = now;
        let mut moving = self.x.step(dt) | self.a.step(dt) | self.hide.step(dt);
        for it in &mut self.items { moving |= it.shift.step(dt) | it.lift.step(dt); }
        if let Some(p) = &mut self.panel {
            moving |= p.t.step(dt);
            if p.t.to == 0.0 && p.t.resting() { self.close_panel_now(); }
        }
        let _ = self.draw();
        moving
    }

    /// Something has a new target: start stepping (or, in performance mode, jump there: no animation over a game).
    fn kick(&mut self) {
        if self.perf {
            for sp in [&mut self.x, &mut self.a, &mut self.hide] { sp.set(sp.to, true); }
            for it in &mut self.items { it.shift.set(it.shift.to, true); it.lift.set(it.lift.to, true); }
            if let Some(p) = &mut self.panel { p.t.set(p.t.to, true); }
            if self.panel.as_ref().is_some_and(|p| p.t.to == 0.0) { self.close_panel_now(); }
            let _ = self.draw();
            self.set_region();
            return;
        }
        if !self.moving {
            self.moving = true;
            self.last = Instant::now();
        }
    }

    pub fn settled(&mut self) {
        self.moving = false;
        self.set_region(); // the window stops taking clicks above the pill (or at all, once hidden)
    }

    // ---------- reveal / conceal ----------

    /// Something in front wants the screen: a maximized window ("hide over maximized windows" can be switched off in the
    /// panel), full screen, or a game (any game, on any monitor: no dock to click into while playing).
    fn covered(&self) -> bool { (self.maxed && crate::settings::flag("/dock/autohide", true)) || self.fullscreen || self.game }

    /// The dock is in use and must stay up: hovered, called from the edge, a panel, a drag, a right-click menu, or the
    /// window previews being looked at (2026-12-08: it slid away under the previews and under its own menus).
    fn in_use(&self) -> bool {
        self.hot || self.hovering || self.panel.is_some() || self.reo.is_some() || self.menu_open || crate::agent_win::preview_visible()
    }

    /// tray.js syncReveal: shown on the desktop and over normal windows; out of the way of maximized windows and
    /// full-screen games; back from the bottom edge (the agent reports `hot`, and never over a game).
    fn sync_reveal(&mut self) {
        let want = self.in_use() || !self.covered();
        unsafe {
            if want {
                let _ = KillTimer(self.hwnd, T_CONCEAL);
                if self.hide.to != 0.0 {
                    let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); // above the taskbar again
                    self.hide.set(0.0, false);
                    self.set_region();
                    self.kick();
                }
            } else if self.hide.to != 1.0 {
                if self.fullscreen || self.game { self.conceal(); } else { SetTimer(self.hwnd, T_CONCEAL, CONCEAL_MS, None); }
            }
        }
    }

    fn conceal(&mut self) {
        if !self.covered() { return; } // changed meanwhile
        // still in use (previews, a menu): look again shortly; nothing else would call this once they go
        if self.in_use() { unsafe { SetTimer(self.hwnd, T_CONCEAL, CONCEAL_MS, None); } return; }
        self.hide_tip();
        self.hide.set(1.0, false);
        self.kick();
    }

    // ---------- sources ----------

    pub fn on_agent(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Apps(apps) => {
                    for a in &apps { if a.active || a.wins.is_empty() { self.attn.remove(&a.key); } } // looked at it / closed it
                    self.attn.retain(|k| apps.iter().any(|a| &a.key == k));
                    self.apps = apps;
                }
                Msg::Icon { key, w, h, px } => match self.gfx.pixels_brush(&self.c, &px, w, h) {
                    Ok(b) => { self.app_icons.insert(key, b); }
                    Err(e) => log(&format!("icon {key}: {e}")),
                },
                Msg::Chrome { maxed } => { self.maxed = maxed; self.sync_reveal(); continue; }
                Msg::Hot(h) => {
                    self.hot = h;
                    // pushed against another monitor's bottom edge: the dock moves there
                    let m = crate::edge::hot_monitor();
                    if h && m != 0 && m != self.mon { self.mon = m; let _ = self.relayout(); }
                    self.sync_reveal();
                    continue;
                }
                Msg::Fullscreen(on) => { self.fullscreen = on; crate::edge::set_enabled(!(self.fullscreen || self.game)); self.sync_reveal(); continue; }
                Msg::Perf { on, game } => { self.perf = on; self.game = game; crate::edge::set_enabled(!(self.fullscreen || self.game)); self.sync_reveal(); continue; }
                Msg::Menu { key, tasks, pinned, wins, can_pin } => {
                    if self.pending_menu.as_deref() == Some(key.as_str()) {
                        self.pending_menu = None;
                        unsafe { let _ = KillTimer(self.hwnd, T_MENU); }
                        self.app_menu(&key, &tasks, pinned, wins, can_pin);
                    }
                    continue;
                }
                Msg::Trash(full) => self.trash_full = full,
                Msg::Badges(b) => self.badges = b,
                Msg::Attn(h) => {
                    let key = self.apps.iter().find(|a| !a.active && a.wins.contains(&h)).map(|a| a.key.clone());
                    if let Some(k) = key { if self.attn.insert(k.clone()) { self.bounce_key(&k); } }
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
    }

    pub fn on_audio(&mut self) {
        if let Some(a) = &mut self.audio {
            let outs = a.outputs();
            if outs != self.outputs || a.state().is_none() { a.bind(); } // a new default output: follow it
            self.outputs = outs;
            self.vol = a.state();
        }
        self.write_devices();
        self.refresh();
        if self.panel_is(PanelKind::Sound) { let _ = self.update_sound_panel(); }
    }

    pub fn on_net(&mut self) {
        let n = net::read();
        if n != self.net { self.net = n; self.refresh(); }
    }

    pub fn on_media(&mut self) {
        while let Ok(n) = self.media_rx.try_recv() { self.now = n; }
        // album art comes with the track now (media.rs), no longer from the agent's 2 s polling
        match self.now.as_ref().map(|n| (n.art_key(), n.art.clone())) {
            Some((key, Some(img))) if self.art.as_ref().is_none_or(|a| a.0 != key) => {
                self.art = self.gfx.image_brush(&self.c, &img, Some((34.0 * self.s * 2.0) as u32)).ok().map(|br| (key.clone(), br));
                self.art_bytes = Some((key, img.to_vec()));
            }
            None => { self.art = None; self.art_bytes = None; }
            _ => {}
        }
        self.refresh();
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
        if self.panel_is(PanelKind::Tray) { let _ = self.build_panel(PanelKind::Tray); self.set_region(); }
    }

    pub fn start_agent(&mut self) {
        self.agent = Some(Agent::start(self.tx.clone(), || post(WM_AGENT)));
        if !self.edge_started { self.edge_started = true; crate::edge::start(self.tx.clone(), || post(WM_AGENT)); crate::edge::set_enabled(!(self.fullscreen || self.game)); }
        self.send("brightness ?"); // does the monitor speak DDC/CI? (shows the sun)
        let _ = self.relayout();
    }

    fn send(&mut self, cmd: &str) { if let Some(a) = &mut self.agent { a.send(cmd); } }

    /// Redraws the clock when the minute changes; the next tick is aligned to the next minute.
    pub fn clock_tick(&mut self) {
        let t = unsafe { GetLocalTime() };
        let text = (format!("{:02}:{:02}", t.wHour, t.wMinute), format!("{:02}/{:02}/{}", t.wDay, t.wMonth, t.wYear));
        if text != self.clock { self.clock = text; self.refresh(); }
        unsafe { SetTimer(self.hwnd, T_CLOCK, (60 - t.wSecond.min(59) as u32) * 1000 + 50, None); }
    }

    pub fn on_timer(&mut self, id: usize) {
        unsafe { let _ = KillTimer(self.hwnd, id); }
        match id {
            T_CONCEAL => self.conceal(),
            T_CLOCK => self.clock_tick(),
            T_PREVIEW => self.show_preview(),
            T_TIP => { if let Some(i) = self.hovered { self.show_tip(i); } }
            T_BRIGHT => { if let Some(v) = self.bright { self.send(&format!("brightness {v}")); } }
            T_NET => { self.on_net(); unsafe { SetTimer(self.hwnd, T_NET, 15_000, None); } }
            T_MENU => { if let Some(k) = self.pending_menu.take() { let pinned = self.app(&k).is_some_and(|a| a.pin.is_some()); let wins = self.app(&k).map_or(0, |a| a.wins.len()); self.app_menu(&k, &[], pinned, wins, false); } }
            T_PANEL => { if !self.hovering && !self.slider_drag { self.close_panel(); } }
            T_HOLD => self.start_drag(),
            T_RAISE => self.raise_top(false),
            T_OMEGA => self.omega_frame(),
            T_CLAWD => { self.claude_frame(); if self.clawd.is_some() { unsafe { SetTimer(self.hwnd, T_CLAWD, pixel::FRAME_MS, None); } } }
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
        self.send("preview -");
        let Some(i) = slot else { self.hide_tip(); return };
        let it = &self.items[i];
        let _ = fade(&self.c, &it.hover, h!("Opacity"), 1.0, 140);
        if it.kind == Kind::Desk { let _ = solid(&self.c, &it.back, Rgba(255, 255, 255, 0.4), 5.0 * self.s, 34.0 * self.s, 3.0 * self.s); let _ = it.back.SetOffset(v3(5.0 * self.s, 5.0 * self.s)); }
        if self.tip.shown { self.show_tip(i); } else { unsafe { SetTimer(self.hwnd, T_TIP, TIP_MS, None); } }
        if crate::settings::flag("/dock/previews", true) && matches!(&self.items[i].kind, Kind::App(k) if self.app(k).is_some_and(|a| !a.wins.is_empty())) {
            unsafe { SetTimer(self.hwnd, T_PREVIEW, crate::settings::num("/dock/preview_ms", PREVIEW_MS as f64) as u32, None); }
        }
    }

    /// Resting on an open app: the agent shows its windows' live thumbnails (DWM), each with a close X.
    fn show_preview(&mut self) {
        let Some(i) = self.hovered else { return };
        let Kind::App(key) = self.items[i].kind.clone() else { return };
        if self.reo.is_some() || self.panel.is_some() { return; }
        let mut r = RECT::default();
        unsafe { let _ = GetWindowRect(self.hwnd, &mut r); }
        let top = r.top + (self.lay.pill_y - top_room(self.s)) as i32;
        let x = r.left + self.hit[i].0 as i32;
        self.hide_tip(); // the label would sit under the previews
        log(&format!("preview {key} {x} {top}"));
        self.send(&format!("preview {key} {x} {top}"));
    }

    /// tray.css bounce: up 9 px at 40% and back, twice (launching an app, an app asking for attention).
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
        if !self.perf { let _ = run(); }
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
        // sliding away: a cursor passing by doesn't call it back (only the bottom edge does)
        if self.hide.to == 1.0 && self.reo.is_none() { return; }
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
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
        }
        self.set_region();
        self.sync_reveal();
    }

    pub fn mouse_leave(&mut self) {
        if self.reo.is_some() || self.slider_drag { return; } // captured: the drag goes on
        self.hovering = false;
        self.hover(None);
        self.a.set(0.0, false);
        self.kick();
        if self.panel.is_some() { unsafe { SetTimer(self.hwnd, T_PANEL, 600, None); } }
        self.sync_reveal();
    }

    pub fn button_down(&mut self, x: f32, y: f32) {
        if let Some(PanelHit::Slider) = self.panel_hit(x, y) {
            self.slider_drag = true;
            unsafe { SetCapture(self.hwnd); }
            self.slider_to(x);
            return;
        }
        if !self.in_dock(x, y) || self.panel.as_ref().is_some_and(|p| { let (px, py, pw, ph) = p.rect; x >= px && x <= px + pw && y >= py && y <= py + ph }) { return; }
        let Some(i) = slot_at(&self.hit, x) else { return };
        // every item can be dragged: moving the cursor, or holding the button, picks it up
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
        self.send("preview -");
        if self.panel.is_some() { self.close_panel(); }
        self.a.set(0.0, false);
        if let Some(it) = self.items.iter_mut().find(|it| it.kind == kind) { it.lift.set(1.0, false); }
        self.raise(&kind);
        self.drag_update();
    }

    /// Puts an item above the others (still under the label and the panels).
    fn raise(&self, kind: &Kind) {
        if let (Some(it), Ok(ch)) = (self.items.iter().find(|it| it.kind == *kind), self.root.Children()) { let _ = ch.Remove(&it.vis); let _ = ch.InsertBelow(&it.vis, &self.tip.vis); }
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

    /// Left button up: ends a drag, or clicks what is under the cursor.
    pub fn click(&mut self, x: f32, y: f32) {
        if self.slider_drag { self.slider_drag = false; unsafe { let _ = ReleaseCapture(); } return; }
        if let Some(r) = self.reo.take() {
            unsafe { let _ = ReleaseCapture(); let _ = KillTimer(self.hwnd, T_HOLD); }
            if r.dragging { self.drop_item(r); return; }
        }
        if let Some(hit) = self.panel_hit(x, y) { self.panel_click(hit, Click::Left); return; }
        if !self.in_dock(x, y) { return; }
        if self.panel.as_ref().is_some_and(|p| { let (px, py, pw, ph) = p.rect; x >= px && x <= px + pw && y >= py && y <= py + ph }) { return; }
        let Some(i) = slot_at(&self.hit, x) else { return };
        self.send("preview -");
        let (shift, ctrl) = unsafe { (GetKeyState(VK_SHIFT.0 as i32) < 0, GetKeyState(VK_CONTROL.0 as i32) < 0) };
        match self.items[i].kind.clone() {
            Kind::Start => self.send("startmenu"),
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
            Kind::Art => self.send("mediaapp"),
            Kind::Play => { if let Some(m) = &self.media { m.toggle(); } }
            Kind::More => self.toggle_panel(PanelKind::Tray),
            Kind::Net => self.send("quick"),
            Kind::Vol => self.toggle_panel(PanelKind::Sound),
            Kind::Drive => { if let Some((l, _)) = self.drives.last().cloned() { self.send(&format!("opendrive {l}")); } }
            Kind::Capture => unsafe { ShellExecuteW(self.hwnd, w!("open"), w!("ms-screenclip:"), None, None, SW_SHOWNORMAL); },
            Kind::Clock => self.send("notif"),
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
        if let Some(hit) = self.panel_hit(x, y) { self.panel_click(hit, Click::Right); return; }
        if !self.in_dock(x, y) { return; }
        let Some(i) = slot_at(&self.hit, x) else { return };
        self.send("preview -");
        self.hide_tip();
        match self.items[i].kind.clone() {
            Kind::App(key) => {
                // the app's jump list comes from the agent; without an answer in 400 ms the menu opens without it
                self.pending_menu = Some(key.clone());
                self.send(&format!("menu {key}"));
                unsafe { SetTimer(self.hwnd, T_MENU, 400, None); }
            }
            Kind::Trash => self.send("trashempty"), // Windows asks first
            Kind::Drive => { if let Some((l, _)) = self.drives.last().cloned() { self.send(&format!("eject {l}")); } }
            Kind::Vol => { if let Some(a) = &self.audio { a.toggle_mute(); } }
            Kind::Start => self.start_menu(),
            _ => {}
        }
    }

    pub fn middle_click(&mut self, x: f32, y: f32) {
        if !self.in_dock(x, y) { return; }
        let Some(i) = slot_at(&self.hit, x) else { return };
        match self.items[i].kind.clone() {
            Kind::App(key) => { self.send(&format!("open {key}")); self.bounce(i); }
            Kind::Vol => { if let Some(a) = &self.audio { a.toggle_mute(); } }
            _ => {}
        }
    }

    /// Wheel: an app with several windows steps through them; the speaker sets the volume (2 per notch); the sun the
    /// monitor's brightness (5 per notch). `x` window px; `delta` > 0 = up.
    pub fn wheel(&mut self, x: f32, delta: i16) {
        let Some(i) = slot_at(&self.hit, x) else { return };
        let up = delta > 0;
        match self.items[i].kind.clone() {
            Kind::App(key) => {
                let Some(app) = self.app(&key).cloned() else { return };
                if app.wins.len() < 2 || self.wheel_at.elapsed() < Duration::from_millis(180) { return; }
                self.wheel_at = Instant::now();
                let n = app.wins.len() as i64;
                let cur = self.cycle.get(&key).copied().unwrap_or(0) as i64;
                let next = (cur + if up { -1 } else { 1 }).rem_euclid(n) as usize;
                self.cycle.insert(key, next);
                self.send("preview -");
                self.send(&format!("focus {}", app.wins[next]));
            }
            Kind::Vol => {
                if let (Some(a), Some((v, _))) = (&self.audio, self.vol) {
                    a.set_volume(if up { v.saturating_add(2).min(100) } else { v.saturating_sub(2) });
                }
            }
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

    // ---------- menus (native, dark) ----------

    fn popup(&mut self, items: &[(usize, String, bool)]) -> usize {
        self.menu_open = true;
        let cmd = self.popup_inner(items);
        self.menu_open = false;
        self.sync_reveal();
        cmd
    }
    fn popup_inner(&self, items: &[(usize, String, bool)]) -> usize {
        unsafe {
            let Ok(m) = CreatePopupMenu() else { return 0 };
            for (id, text, checked) in items {
                if *id == 0 {
                    let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
                } else {
                    let w: Vec<u16> = text.encode_utf16().chain([0]).collect();
                    let _ = AppendMenuW(m, if *checked { MF_STRING | MF_CHECKED } else { MF_STRING }, *id, PCWSTR(w.as_ptr()));
                }
            }
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = SetForegroundWindow(self.hwnd); // without it the menu doesn't close on a click elsewhere
            let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_BOTTOMALIGN | TPM_CENTERALIGN | TPM_NONOTIFY, p.x, p.y - (8.0 * self.s) as i32, 0, self.hwnd, None).0 as usize;
            let _ = DestroyMenu(m);
            cmd
        }
    }

    /// tray.js onMenu: the app's own jump-list tasks, then new window (unless it has its own), close, pin.
    fn app_menu(&mut self, key: &str, tasks: &[(String, String)], pinned: bool, wins: usize, can_pin: bool) {
        let mut items: Vec<(usize, String, bool)> = tasks.iter().enumerate().map(|(i, (_, t))| (100 + i, t.clone(), false)).collect();
        if !items.is_empty() { items.push((0, String::new(), false)); }
        if !tasks.iter().any(|(_, t)| t.eq_ignore_ascii_case("nova janela")) { items.push((1, "Nova janela".into(), false)); }
        if wins > 0 { items.push((2, if wins > 1 { format!("Fechar {wins} janelas") } else { "Fechar janela".into() }, false)); }
        if pinned { items.push((3, "Desafixar do dock".into(), false)); } else if can_pin { items.push((4, "Fixar no dock".into(), false)); }
        match self.popup(&items) {
            0 => {}
            1 => self.send(&format!("open {key}")),
            2 => self.send(&format!("close {key}")),
            3 => self.send(&format!("unpin {key}")),
            4 => self.send(&format!("pin {key}")),
            n if n >= 100 => { if let Some((id, _)) = tasks.get(n - 100) { self.send(&format!("jl {id}")); } }
            _ => {}
        }
    }

    fn start_menu(&mut self) {
        let mut items = vec![(3, "Personalizar o Omega…".to_owned(), false)];
        if !self.order.is_empty() { items.push((4, "Restaurar a ordem da barra".into(), false)); }
        items.extend([(0, String::new(), false), (1, "Gerenciador de Tarefas".to_owned(), false), (2, "Configurações".into(), false), (0, String::new(), false), (9, "Sair do dock nativo".into(), false)]);
        match self.popup(&items) {
            3 => open_panel(),
            4 => { self.order.clear(); order::save(&[]); self.refresh(); }
            1 => self.send("taskmgr"),
            2 => unsafe { ShellExecuteW(self.hwnd, w!("open"), w!("ms-settings:"), None, None, SW_SHOWNORMAL); },
            9 => unsafe { let _ = DestroyWindow(self.hwnd); },
            _ => {}
        }
    }

    // ---------- panels: tray icons, sound ----------

    fn panel_is(&self, k: PanelKind) -> bool { self.panel.as_ref().is_some_and(|p| p.kind == k && p.t.to == 1.0) }

    fn toggle_panel(&mut self, k: PanelKind) {
        if self.panel_is(k) { self.close_panel(); return; }
        self.close_panel_now();
        if self.build_panel(k).is_err() { self.panel = None; return; }
        if let Some(p) = &mut self.panel { p.t.set(1.0, false); }
        self.hide_tip();
        self.send("preview -");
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
    }

    /// Lays out the panel (from scratch: it is small) above the pill's right end, like tray.css (transform-origin: bottom right).
    fn build_panel(&mut self, k: PanelKind) -> Result<()> {
        let s = self.s;
        let c = self.c.clone();
        let t = self.panel.as_ref().map_or_else(|| Spring::new(PANEL_SPRING, 0.002), |p| p.t);
        if let Some(old) = self.panel.take() { if let Ok(ch) = self.root.Children() { let _ = ch.Remove(&old.vis); } }
        let vis = c.CreateContainerVisual()?;
        let bg = c.CreateSpriteVisual()?;
        vis.Children()?.InsertAtTop(&bg)?;
        let mut hits = Vec::new();
        let mut sound = None;
        let (w, h);
        match k {
            PanelKind::Tray => {
                // .sys: 30 x 34 buttons, 2 px apart, 16 px icons, at most 6 per row, rows packed to the right
                let n = self.tray_icons.len().max(1);
                let cols = n.min(6);
                let rows = n.div_ceil(6);
                w = (14.0 + cols as f32 * 30.0 + (cols - 1) as f32 * 2.0) * s;
                h = (14.0 + rows as f32 * 34.0 + (rows - 1) as f32 * 2.0) * s;
                let icons = self.tray_icons.clone();
                for (n_i, icon) in icons.iter().enumerate() {
                    let (row, col) = (n_i / 6, n_i % 6);
                    let in_row = if row == rows - 1 { icons.len() - row * 6 } else { 6 };
                    let x = w - 7.0 * s - (in_row - col) as f32 * 32.0 * s + 2.0 * s;
                    let y = (7.0 + row as f32 * 36.0) * s;
                    let hover = c.CreateSpriteVisual()?;
                    solid(&c, &hover, Rgba(255, 255, 255, 0.08), 30.0 * s, 34.0 * s, 10.0 * s)?;
                    hover.SetOffset(v3(x, y))?;
                    hover.SetOpacity(0.0)?;
                    vis.Children()?.InsertAtTop(&hover)?;
                    let hash = icon.px.len() ^ icon.px.iter().step_by(97).fold(0usize, |h, &b| h.wrapping_mul(31).wrapping_add(b as usize));
                    let brush = match self.tray_brushes.get(&icon.id) {
                        Some((hh, b)) if *hh == hash => Some(b.clone()),
                        _ => self.gfx.pixels_brush(&c, &icon.px, icon.w, icon.h).ok(),
                    };
                    if let Some(b) = brush {
                        self.tray_brushes.insert(icon.id.clone(), (hash, b.clone()));
                        let sp = c.CreateSpriteVisual()?;
                        sp.SetBrush(&b)?;
                        sp.SetSize(v2(16.0 * s, 16.0 * s))?;
                        sp.SetOffset(v3(x + 7.0 * s, y + 9.0 * s))?;
                        vis.Children()?.InsertAtTop(&sp)?;
                    }
                    hits.push(((x, y, 30.0 * s, 34.0 * s), PanelHit::Icon(icon.id.clone()), Some(hover)));
                }
                self.tray_brushes.retain(|id, _| icons.iter().any(|i| &i.id == id));
                solid(&c, &bg, MATERIAL, w, h, 18.0 * s)?;
            }
            PanelKind::Sound => {
                // .snd: 288 wide, the volume row, then the outputs (one click from headset to monitor)
                let outs = if self.outputs.len() >= 2 { self.outputs.clone() } else { Vec::new() };
                w = 288.0 * s;
                h = if outs.is_empty() { 44.0 * s } else { (46.0 + outs.len() as f32 * 37.0 - 2.0 + 10.0) * s };
                solid(&c, &bg, MATERIAL, w, h, 20.0 * s)?;
                let ic = c.CreateSpriteVisual()?;
                ic.SetSize(v2(17.0 * s, 17.0 * s))?;
                ic.SetOffset(v3(16.0 * s, 15.0 * s))?;
                vis.Children()?.InsertAtTop(&ic)?;
                let (tx, tw) = (43.0 * s, w - 43.0 * s - 52.0 * s);
                let track = c.CreateSpriteVisual()?;
                solid(&c, &track, Rgba(255, 255, 255, 0.16), tw, 6.0 * s, 3.0 * s)?;
                track.SetOffset(v3(tx, 21.0 * s))?;
                vis.Children()?.InsertAtTop(&track)?;
                let fill = c.CreateSpriteVisual()?;
                fill.SetBrush(&c.CreateColorBrushWithColor(TEXT.ui())?)?;
                fill.SetOffset(v3(tx, 21.0 * s))?;
                vis.Children()?.InsertAtTop(&fill)?;
                let thumb = c.CreateSpriteVisual()?;
                solid(&c, &thumb, Rgba(255, 255, 255, 1.0), 16.0 * s, 16.0 * s, 8.0 * s)?;
                vis.Children()?.InsertAtTop(&thumb)?;
                let value = c.CreateSpriteVisual()?;
                value.SetOffset(v3(w - 42.0 * s, 15.0 * s))?;
                vis.Children()?.InsertAtTop(&value)?;
                hits.push(((tx - 8.0 * s, 8.0 * s, tw + 16.0 * s, 30.0 * s), PanelHit::Slider, None));
                sound = Some(SoundParts { speaker: ic, fill, thumb, value, track_x: tx, track_w: tw });
                let cur = self.audio.as_ref().map(|a| a.default_id.clone()).unwrap_or_default();
                for (n, o) in outs.iter().enumerate() {
                    let y = (46.0 + n as f32 * 37.0) * s;
                    let (rx, rw, rh) = (12.0 * s, w - 24.0 * s, 35.0 * s);
                    let hover = c.CreateSpriteVisual()?;
                    solid(&c, &hover, Rgba(255, 255, 255, 0.07), rw, rh, 12.0 * s)?;
                    hover.SetOffset(v3(rx, y))?;
                    hover.SetOpacity(0.0)?;
                    vis.Children()?.InsertAtTop(&hover)?;
                    if let Some(b) = self.svg(icons::out_icon(&o.name), 16.0, TEXT2) {
                        let sp = c.CreateSpriteVisual()?;
                        sp.SetBrush(&b)?;
                        sp.SetSize(v2(16.0 * s, 16.0 * s))?;
                        sp.SetOffset(v3(rx + 10.0 * s, y + 9.5 * s))?;
                        vis.Children()?.InsertAtTop(&sp)?;
                    }
                    let name_w = rw - 72.0 * s;
                    if let Ok(b) = self.gfx.text_brush(&c, name_w as u32, (20.0 * s) as u32, s, -1, &[Line { text: &icons::out_name(&o.name), size: 13.0, bold: false, color: TEXT, top: 1.0 }]) {
                        let sp = c.CreateSpriteVisual()?;
                        sp.SetBrush(&b)?;
                        sp.SetSize(v2(name_w, 20.0 * s))?;
                        sp.SetOffset(v3(rx + 36.0 * s, y + 8.0 * s))?;
                        vis.Children()?.InsertAtTop(&sp)?;
                    }
                    if o.id == cur {
                        if let Some(b) = self.svg("check", 16.0, BLUE) {
                            let sp = c.CreateSpriteVisual()?;
                            sp.SetBrush(&b)?;
                            sp.SetSize(v2(16.0 * s, 16.0 * s))?;
                            sp.SetOffset(v3(rx + rw - 26.0 * s, y + 9.5 * s))?;
                            vis.Children()?.InsertAtTop(&sp)?;
                        }
                    }
                    hits.push(((rx, y, rw, rh), PanelHit::Output(o.id.clone()), Some(hover)));
                }
                self.panel = Some(Panel { kind: k, vis: vis.clone(), rect: (0.0, 0.0, w, h), hits, t, sound });
                let x = (self.lay.pill_x + self.lay.pill_w - w).max(4.0 * s);
                let y = self.lay.pill_y - 8.0 * s - h;
                if let Some(p) = &mut self.panel { p.rect = (x, y, w, h); }
                vis.SetSize(v2(w, h))?;
                vis.SetCenterPoint(Vector3 { X: w, Y: h, Z: 0.0 })?;
                vis.SetOffset(v3(x, y))?;
                vis.SetOpacity(t.x)?;
                self.root.Children()?.InsertAtTop(&vis)?;
                return self.update_sound_panel();
            }
        }
        let x = (self.lay.pill_x + self.lay.pill_w - w).max(4.0 * s);
        let y = self.lay.pill_y - 8.0 * s - h;
        vis.SetSize(v2(w, h))?;
        vis.SetCenterPoint(Vector3 { X: w, Y: h, Z: 0.0 })?;
        vis.SetOffset(v3(x, y))?;
        vis.SetOpacity(t.x)?;
        self.root.Children()?.InsertAtTop(&vis)?;
        self.panel = Some(Panel { kind: k, vis, rect: (x, y, w, h), hits, t, sound });
        Ok(())
    }

    /// The sound panel's live parts: speaker icon, slider, value.
    fn update_sound_panel(&mut self) -> Result<()> {
        let (v, muted) = self.vol.unwrap_or((0, true));
        let shown = if muted { 0 } else { v };
        let s = self.s;
        let icon = self.svg(if muted || v == 0 { "mute" } else { "volume" }, 17.0, TEXT2);
        let value = self.gfx.text_brush(&self.c, (26.0 * s) as u32, (18.0 * s) as u32, s, 1, &[Line { text: &shown.to_string(), size: 12.0, bold: true, color: TEXT, top: 0.0 }]).ok();
        let Some(sp) = self.panel.as_ref().and_then(|p| p.sound.as_ref()) else { return Ok(()) };
        if let Some(b) = icon { sp.speaker.SetBrush(&b)?; }
        let fw = sp.track_w * shown as f32 / 100.0;
        sp.fill.SetSize(v2(fw, 6.0 * s))?;
        sp.fill.SetClip(&rounded_clip(&self.c, fw.max(0.1), 6.0 * s, 3.0 * s)?)?;
        sp.thumb.SetOffset(v3(sp.track_x + fw - 8.0 * s, 16.0 * s))?;
        if let Some(b) = value {
            sp.value.SetBrush(&b)?;
            sp.value.SetSize(v2(26.0 * s, 18.0 * s))?;
        }
        Ok(())
    }

    fn slider_to(&mut self, x: f32) {
        let Some(p) = &self.panel else { return };
        let Some(sp) = &p.sound else { return };
        let v = (((x - p.rect.0 - sp.track_x) / sp.track_w) * 100.0).round().clamp(0.0, 100.0) as u8;
        if let Some(a) = &self.audio { a.set_volume(v); }
        self.vol = Some((v, false));
        let _ = self.update_sound_panel();
    }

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
            if let (true, PanelHit::Icon(id)) = (on, hit) {
                label = self.tray_icons.iter().find(|i| &i.id == id).map(|i| (i.tip.lines().next().unwrap_or_default().to_owned(), p.rect.0 + hx + hw / 2.0, p.rect.1 - 6.0 * self.s));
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
            PanelHit::Slider => {}
        }
    }

    // ---------- file drops ----------

    pub fn drop_over(&mut self, x: f32) -> bool {
        let i = slot_at(&self.hit, x).filter(|&i| matches!(self.items[i].kind, Kind::App(_) | Kind::Trash));
        if i != self.lit {
            if let Some(it) = self.lit.and_then(|j| self.items.get(j)) { let _ = it.hover.SetOpacity(0.0); }
            if let Some(j) = i {
                let it = &self.items[j];
                let s = self.s;
                let _ = solid(&self.c, &it.hover, Rgba(255, 255, 255, 0.14), 44.0 * s, 44.0 * s, 12.0 * s); // .app.drop
                let _ = it.hover.SetOffset(v3(0.0, 0.0));
                let _ = it.hover.SetOpacity(1.0);
                self.items[j].sig.clear(); // its own hover tile is repainted after the drag
            }
            self.lit = i;
        }
        i.is_some()
    }

    pub fn drop_files(&mut self, x: f32, files: Vec<String>) {
        let Some(i) = slot_at(&self.hit, x) else { return };
        match self.items[i].kind.clone() {
            Kind::Trash => { for f in files.iter().take(50) { self.send(&format!("trash {f}")); } }
            Kind::App(key) => { if let Some(f) = files.first() { self.send(&format!("dropopen {key}\t{f}")); self.bounce(i); } }
            _ => {}
        }
    }

    pub fn drop_leave(&mut self) {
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
        self.send("preview -");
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
        for it in &mut self.items { it.sig.clear(); }
        self.x = Spring::new(X_SPRING, 0.2 * s);
        let _ = self.relayout();
        self.refresh();
    }
}

/// Zebar shows its pill again on its own (reveal, re-layout): hide it again the moment it does.
unsafe extern "system" fn on_show(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, _: i32, _: u32, _: u32) {
    if obj == 0 && crate::dock_ref().and_then(|d| d.zebar_window()) == Some(h) { unsafe { let _ = ShowWindow(h, SW_HIDE); } }
}
