//! The Omega Start panel (2026-12-10). The Start button stretches the dock itself upward into a rounded rectangle: one
//! continuous material (the pill's blur and tint, its clip morphing from capsule to panel on a spring), the dock's row
//! staying at its bottom. Inside, revealed by that growing shape (occlusion): a search field that has the keyboard at
//! once, suggestions (the apps opened most from here), every app of Start's "All apps", and a footer (user, Settings,
//! Explorer, power).
//! Motion in the iOS manner: springs that keep their velocity, the panel overshooting once, the cells popping in a
//! cascade row by row, one highlight gliding under the cursor and the arrow keys, results gliding to their new places
//! as the search narrows, smooth scrolling. Typing filters live; Enter opens; Esc clears, then closes.
use super::*;
use crate::answers;

pub(super) const LW: f32 = 660.0; // width (DIP), or the dock's own when wider
pub(super) const LH: f32 = 500.0; // height above the dock's row (DIP)
const PAD: f32 = 22.0;
const SEARCH_H: f32 = 42.0;
const CELL_H: f32 = 98.0;
const HEAD_H: f32 = 34.0;
const LINE_H: f32 = 18.0; // a line of a command's output ("o|...")
const FOOT_H: f32 = 56.0;
const ICON: f32 = 50.0;
const MIN_CELL: f32 = 100.0;
const OPEN: (f32, f32) = (0.5, 0.78); // the dock stretching up into the panel: one soft overshoot
const CLOSE: (f32, f32) = (0.28, 1.0);
const CELL_IN: (f32, f32) = (0.5, 0.66);
const CELL_OUT: (f32, f32) = (0.16, 1.0);
const GLIDE: (f32, f32) = (0.42, 0.84); // a cell moving to its new place (search)
const SCROLLING: (f32, f32) = (0.34, 1.0);
const SEL_GLIDE: (f32, f32) = (0.26, 0.82); // the highlight following the cursor / the arrow keys

/// characters in the search field
const MOST: usize = 200;

/// The path of a file a search found (the recent ones are Windows' shortcuts to them).
fn found_path(val: &str) -> Option<&str> { val.strip_prefix("file:").filter(|p| !p.to_lowercase().ends_with(".lnk")) }

fn pins_file() -> std::path::PathBuf { std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".omega\start-pins.txt") }
/// the apps pinned to the top of the panel ("Fixados"), in order: one parsing name per line
pub(super) fn load_pins() -> Vec<String> { std::fs::read_to_string(pins_file()).map(|t| t.lines().filter(|l| !l.trim().is_empty()).map(str::to_owned).collect()).unwrap_or_default() }
fn save_pins(p: &[String]) { let _ = std::fs::write(pins_file(), p.join("\n")); }

/// Windows' recently opened files (its Recent folder's shortcuts, newest first): (name, the shortcut's path). Only
/// files: a shortcut whose name has no extension is a folder.
pub(super) fn recent_files(n: usize) -> Vec<(String, String)> {
    let dir = std::path::PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Recent");
    let mut v: Vec<(std::time::SystemTime, String, String)> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        let stem = name.strip_suffix(".lnk")?.to_owned();
        let ext = std::path::Path::new(&stem).extension()?.to_string_lossy().to_lowercase();
        (ext.len() <= 5 && !ext.is_empty() && ext.chars().all(|c| c.is_ascii_alphanumeric())).then_some(())?; // "187. Polo" is a folder
        Some((e.metadata().ok()?.modified().ok()?, stem, e.path().to_string_lossy().into_owned()))
    }).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().take(n).map(|(_, n, p)| (n, p)).collect()
}

/// Windows Settings pages found by name in the search, like Start's: (name, ms-settings URI, more words)
const SETTINGS: &[(&str, &str, &str)] = &[
    ("Wi-Fi", "ms-settings:network-wifi", "rede internet sem fio wireless"), ("Bluetooth e dispositivos", "ms-settings:bluetooth", "fone mouse teclado parear"),
    ("Som", "ms-settings:sound", "audio volume alto-falante microfone saida"), ("Tela", "ms-settings:display", "monitor resolucao brilho escala hdr"),
    ("Windows Update", "ms-settings:windowsupdate", "atualizar atualizacao update"), ("Aplicativos instalados", "ms-settings:appsfeatures", "apps desinstalar programas remover"),
    ("Aplicativos padrão", "ms-settings:defaultapps", "padrao navegador abrir com"), ("Inicialização", "ms-settings:startupapps", "iniciar com o windows startup"),
    ("Contas", "ms-settings:accounts", "conta usuario perfil senha"), ("Opções de entrada", "ms-settings:signinoptions", "senha pin hello biometria"),
    ("Privacidade e segurança", "ms-settings:privacy", "permissoes camera localizacao"), ("Segurança do Windows", "windowsdefender:", "antivirus defender firewall virus"),
    ("Energia e bateria", "ms-settings:powersleep", "energia bateria suspender desligar tela modo"), ("Armazenamento", "ms-settings:storagesense", "disco espaco limpeza"),
    ("Personalização", "ms-settings:personalization", "tema cores aparencia"), ("Tela de fundo", "ms-settings:personalization-background", "papel de parede wallpaper fundo"),
    ("Cores", "ms-settings:colors", "modo escuro claro dark tema cor de destaque"), ("Notificações", "ms-settings:notifications", "avisos alertas nao perturbe"),
    ("Data e hora", "ms-settings:dateandtime", "relogio fuso horario"), ("Idioma e região", "ms-settings:regionlanguage", "idioma lingua teclado regiao"),
    ("Teclado", "ms-settings:keyboard", "digitacao layout"), ("Mouse", "ms-settings:mousetouchpad", "ponteiro cursor sensibilidade touchpad"),
    ("Impressoras e scanners", "ms-settings:printers", "impressora imprimir scanner"), ("Rede e internet", "ms-settings:network", "ethernet cabo ip proxy"),
    ("VPN", "ms-settings:network-vpn", "vpn"), ("Jogos", "ms-settings:gaming-gamemode", "modo de jogo game bar xbox"),
    ("Acessibilidade", "ms-settings:easeofaccess", "lupa narrador contraste legendas"), ("Sobre o PC", "ms-settings:about", "sistema especificacoes nome do computador"),
    ("Área de transferência", "ms-settings:clipboard", "copiar colar historico"), ("Multitarefas", "ms-settings:multitasking", "ajustar janelas snap alt tab"),
];

fn uses_file() -> std::path::PathBuf { std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".omega\start-usage.txt") }
/// how often each app was opened from the panel ("count\tparsing name" per line)
pub(super) fn load_uses() -> HashMap<String, u32> {
    std::fs::read_to_string(uses_file()).map(|t| t.lines().filter_map(|l| l.split_once('\t')).filter_map(|(n, id)| Some((id.to_owned(), n.parse().ok()?))).collect()).unwrap_or_default()
}
fn save_uses(u: &HashMap<String, u32>) {
    let _ = std::fs::write(uses_file(), u.iter().map(|(id, n)| format!("{n}\t{id}\n")).collect::<String>());
}

/// lower case, accents off: "Configurações" is found by "configuracoes"
pub fn fold(s: &str) -> String {
    s.to_lowercase().chars().map(|c| match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a', 'é' | 'è' | 'ê' | 'ë' => 'e', 'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o', 'ú' | 'ù' | 'û' | 'ü' => 'u', 'ç' => 'c', c => c,
    }).collect()
}
/// How well app `name` answers the search `q`: the start of the name, of a word, anywhere, the initials ("vsc"), or
/// its letters in order. None = not at all.
pub(super) fn score(name: &str, q: &str) -> Option<u32> {
    let (n, q) = (fold(name), fold(q.trim()));
    if q.is_empty() { return Some(0); }
    let words = || n.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    if n.starts_with(&q) { return Some(500); }
    if words().any(|w| w.starts_with(&q)) { return Some(400); }
    if n.contains(&q) { return Some(300); }
    if words().filter_map(|w| w.chars().next()).collect::<String>().starts_with(&q) { return Some(200); }
    let mut rest = n.chars();
    q.chars().filter(|c| !c.is_whitespace()).all(|c| rest.any(|d| d == c)).then_some(100)
}

struct Cell { vis: ContainerVisual, tile: SpriteVisual, icon: SpriteVisual, x: Spring, y: Spring, pop: Spring, due: Instant, live: bool }

#[derive(Clone)]
struct Place { key: String, head: bool, val: String, x: f32, y: f32 }

#[derive(Clone, Copy)]
enum Foot { Settings, Files, Power, Omega, User }

pub(super) struct Launcher {
    /// 0 = the dock, 1 = the panel (overshoots once)
    pub t: Spring,
    /// the panel above the dock's row, window px (x, y, w, h)
    pub rect: (f32, f32, f32, f32),
    pub root: ContainerVisual,
    clip: CompositionRoundedRectangleGeometry,
    body: ContainerVisual,
    grid: ContainerVisual,
    text: SpriteVisual,
    caret: SpriteVisual,
    hl: SpriteVisual,
    hl_x: Spring,
    hl_y: Spring,
    hl_a: Spring,
    cells: HashMap<String, Cell>,
    places: Vec<Place>,
    query: String,
    /// files whose name has the query (answers.rs): (path, is a folder); `listing`: not known yet, the first time
    files: Vec<(String, bool)>,
    listing: bool,
    sel: Option<String>,
    scroll: Spring,
    max_scroll: f32,
    /// the grid's viewport: top, height (panel px)
    view: (f32, f32),
    cols: usize,
    cell_w: f32,
    opened: Instant,
    asked: HashSet<String>,
    foot: Vec<((f32, f32, f32, f32), Foot, SpriteVisual)>,
}

impl Launcher {
    fn place(&self, key: &str) -> Option<&Place> { self.places.iter().find(|p| p.key == key) }
    /// the app cell under panel point (lx, ly)
    fn cell_at(&self, lx: f32, ly: f32, s: f32) -> Option<String> {
        if ly < self.view.0 || ly > self.view.0 + self.view.1 { return None; }
        let gy = ly - self.view.0 + self.scroll.x;
        self.places.iter().find(|p| !p.head && lx >= p.x && lx < p.x + self.cell_w && gy >= p.y && gy < p.y + CELL_H * s).map(|p| p.key.clone())
    }
}

pub(super) fn smooth(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

impl Dock {
    pub(super) fn toggle_launcher(&mut self) {
        if self.launcher.as_ref().is_some_and(|lc| lc.t.to == 1.0) { self.close_launcher(); } else { self.open_launcher(); }
    }

    fn open_launcher(&mut self) {
        self.menu_close();
        if let Some(lc) = &mut self.launcher {
            // closing: it turns around, keeping its motion
            lc.t.tune(OPEN);
            lc.t.set(1.0, false);
        } else {
            // the pendências stretch is the same glass, lower: the Start panel takes it from there, no drop to the pill
            let seed = self.panel.as_ref().filter(|p| p.kind.stretch()).map(|p| (p.t.x * p.rect.3 / (LH * self.s), p.t.v * p.rect.3 / (LH * self.s)));
            self.close_panel_now();
            self.hide_tip();
            match self.build_launcher() {
                Ok(lc) => self.launcher = Some(lc),
                Err(e) => { log(&format!("start panel: {e}")); return; }
            }
            self.send("apps"); // apps installed since the last look glide in when the list comes back
            self.recent = recent_files(8);
            self.launcher_layout(true);
            self.set_search();
            if let Some(lc) = &mut self.launcher {
                if let Some((x, v)) = seed { lc.t.x = x; lc.t.v = v; }
                lc.t.set(1.0, false);
            }
            // its starting state (closed: clipped to the dock's row, content transparent) before the compositor shows
            // anything: else the first frame flashed the whole panel's content above the dock (2026-12-11)
            let _ = self.draw();
            self.set_region();
            self.publish_area();
        }
        unsafe { let _ = SetForegroundWindow(self.hwnd); } // the search field types at once
        self.sync_reveal();
        self.kick();
        self.last = Instant::now(); // building the panel took a frame or two: the morph starts now, not with a jump
    }

    pub(super) fn close_launcher(&mut self) {
        let Some(lc) = &mut self.launcher else { return };
        if lc.t.to == 0.0 { return; }
        lc.t.tune(CLOSE);
        lc.t.set(0.0, false);
        self.kick();
    }

    fn build_launcher(&mut self) -> Result<Launcher> {
        let (s, c) = (self.s, self.c.clone());
        let l = &self.lay;
        let w = (LW * s).max(l.pill_w).floor();
        let (x0, y0) = ((l.pill_x + l.pill_w / 2.0 - w / 2.0).round(), (l.pill_y - LH * s).round());
        let htot = LH * s + PILL_H * s;
        let root = c.CreateContainerVisual()?;
        root.SetOffset(v3(x0, y0))?;
        root.SetSize(v2(w, htot))?;
        let clip = c.CreateRoundedRectangleGeometry()?;
        clip.SetCornerRadius(v2(PILL_H * s / 2.0, PILL_H * s / 2.0))?;
        root.SetClip(&c.CreateGeometricClipWithGeometry(&clip)?)?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(v2(w, htot))?;
        root.Children()?.InsertAtTop(&body)?;
        let add = |parent: &ContainerVisual, sp: &SpriteVisual, x: f32, y: f32| -> Result<()> { sp.SetOffset(v3(x.round(), y.round()))?; parent.Children()?.InsertAtTop(sp) };

        // search field
        let field = c.CreateSpriteVisual()?;
        solid(&c, &field, Rgba(255, 255, 255, 0.09), w - 2.0 * PAD * s, SEARCH_H * s, 14.0 * s)?;
        add(&body, &field, PAD * s, PAD * s)?;
        if let Some(b) = self.svg("search", 17.0, TEXT2) {
            let ic = c.CreateSpriteVisual()?;
            ic.SetBrush(&b)?;
            ic.SetSize(v2(17.0 * s, 17.0 * s))?;
            add(&body, &ic, (PAD + 15.0) * s, (PAD + (SEARCH_H - 17.0) / 2.0) * s)?;
        }
        let text = c.CreateSpriteVisual()?;
        add(&body, &text, (PAD + 42.0) * s, (PAD + (SEARCH_H - 22.0) / 2.0) * s)?;
        let caret = c.CreateSpriteVisual()?;
        solid(&c, &caret, BLUE, 2.0 * s, 20.0 * s, 1.0 * s)?;
        add(&body, &caret, (PAD + 42.0) * s, (PAD + (SEARCH_H - 20.0) / 2.0) * s)?;
        let blink = c.CreateScalarKeyFrameAnimation()?;
        for (at, v) in [(0.0, 1.0), (0.45, 1.0), (0.55, 0.0), (0.95, 0.0), (1.0, 1.0)] { blink.InsertKeyFrame(at, v)?; }
        blink.SetDuration(ms(1060))?;
        blink.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        caret.StartAnimation(h!("Opacity"), &blink)?;

        // the grid's viewport (scrolls inside its own clip)
        let vt = (PAD + SEARCH_H + 10.0) * s;
        let vh = LH * s - vt - FOOT_H * s;
        let grid = c.CreateContainerVisual()?;
        grid.SetOffset(v3(0.0, vt))?;
        grid.SetSize(v2(w, vh))?;
        grid.SetClip(&c.CreateInsetClip()?)?;
        root.Children()?.InsertAtTop(&grid)?;
        let cols = ((w - 2.0 * PAD * s) / (MIN_CELL * s)).floor().clamp(4.0, 8.0) as usize;
        let cell_w = (w - 2.0 * PAD * s) / cols as f32;
        let hl = c.CreateSpriteVisual()?;
        solid(&c, &hl, Rgba(255, 255, 255, 0.1), cell_w - 8.0 * s, CELL_H * s - 6.0 * s, 18.0 * s)?;
        hl.SetOpacity(0.0)?;
        grid.Children()?.InsertAtTop(&hl)?;

        // footer: the user, then Settings, Explorer and power on the right
        let fy = LH * s - FOOT_H * s;
        let line = c.CreateSpriteVisual()?;
        solid(&c, &line, Rgba(255, 255, 255, 0.08), w - 2.0 * PAD * s, 1.0, 0.0)?;
        add(&body, &line, PAD * s, fy)?;
        let user = std::env::var("USERNAME").unwrap_or_default();
        let initial: String = user.chars().take(1).collect::<String>().to_uppercase();
        let avatar = c.CreateSpriteVisual()?;
        solid(&c, &avatar, BLUE, 30.0 * s, 30.0 * s, 15.0 * s)?;
        add(&body, &avatar, PAD * s, fy + 13.0 * s)?;
        let px = (30.0 * s).ceil() as u32;
        let letter = c.CreateSpriteVisual()?;
        letter.SetBrush(&self.gfx.text_brush(&c, px, px, s, 0, &[Line { text: &initial, size: 14.0, bold: true, color: TEXT, top: 5.5 }])?)?;
        letter.SetSize(v2(30.0 * s, 30.0 * s))?;
        add(&body, &letter, PAD * s, fy + 13.0 * s)?;
        let name: String = user.chars().take(1).flat_map(char::to_uppercase).chain(user.chars().skip(1)).collect();
        let nw = (260.0 * s).ceil() as u32;
        let label = c.CreateSpriteVisual()?;
        label.SetBrush(&self.gfx.text_brush(&c, nw, (20.0 * s).ceil() as u32, s, -1, &[Line { text: &name, size: 13.5, bold: true, color: TEXT, top: 1.0 }])?)?;
        label.SetSize(v2(nw as f32, 20.0 * s))?;
        add(&body, &label, (PAD + 42.0) * s, fy + 18.0 * s)?;
        let mut foot = Vec::new();
        // the user: its account menu (like Start's)
        let uh = c.CreateSpriteVisual()?;
        solid(&c, &uh, HOVER, 230.0 * s, 40.0 * s, 12.0 * s)?;
        uh.SetOpacity(0.0)?;
        add(&body, &uh, (PAD - 6.0) * s, fy + 8.0 * s)?;
        foot.push((((PAD - 6.0) * s, fy + 8.0 * s, 230.0 * s, 40.0 * s), Foot::User, uh));
        for (i, (icon, what)) in [("power", Foot::Power), ("folder", Foot::Files), ("gear", Foot::Settings), ("omega", Foot::Omega)].into_iter().enumerate() {
            let (bx, by, b) = (w - PAD * s - 36.0 * s * (i + 1) as f32 - 6.0 * s * i as f32, fy + 10.0 * s, 36.0 * s);
            let hover = c.CreateSpriteVisual()?;
            solid(&c, &hover, HOVER, b, b, 11.0 * s)?;
            hover.SetOpacity(0.0)?;
            add(&body, &hover, bx, by)?;
            if let Some(br) = self.svg(icon, 18.0, TEXT2) {
                let sp = c.CreateSpriteVisual()?;
                sp.SetBrush(&br)?;
                sp.SetSize(v2(18.0 * s, 18.0 * s))?;
                add(&body, &sp, bx + 9.0 * s, by + 9.0 * s)?;
            }
            foot.push(((bx, by, b, b), what, hover));
        }
        self.root.Children()?.InsertAtTop(&root)?;
        Ok(Launcher {
            t: Spring::new(OPEN, 0.001), rect: (x0, y0, w, LH * s), root, clip, body, grid, text, caret, hl,
            hl_x: Spring::new(SEL_GLIDE, 0.2 * s), hl_y: Spring::new(SEL_GLIDE, 0.2 * s), hl_a: Spring::new(SEL_GLIDE, 0.002),
            cells: HashMap::new(), places: Vec::new(), query: self.run.as_ref().filter(|r| r.code.is_none()).map_or_else(String::new, |r| format!("> {}", r.cmd)), files: Vec::new(), listing: false, sel: None, scroll: Spring::new(SCROLLING, 0.2 * s), max_scroll: 0.0,
            view: (vt, vh), cols, cell_w, opened: Instant::now(), asked: HashSet::new(), foot,
        })
    }

    /// The dock moved or changed width: the panel stays centred on it.
    pub(super) fn launcher_relayout(&mut self) {
        let (l, s) = (&self.lay, self.s);
        let Some(lc) = &mut self.launcher else { return };
        let x0 = (l.pill_x + l.pill_w / 2.0 - lc.rect.2 / 2.0).round();
        lc.rect = (x0, (l.pill_y - LH * s).round(), lc.rect.2, lc.rect.3);
        let _ = lc.root.SetOffset(v3(lc.rect.0, lc.rect.1));
    }

    /// The query, or the placeholder, and the caret after it.
    fn set_search(&mut self) {
        let (s, c) = (self.s, self.c.clone());
        let Some(lc) = &self.launcher else { return };
        let tw = lc.rect.2 - (2.0 * PAD + 42.0 + 16.0) * s;
        let (text, color) = if lc.query.is_empty() { ("Pesquisar, fazer uma conta ou > para rodar um comando", gfx::TEXT3) } else { (lc.query.as_str(), TEXT) };
        let Ok(b) = self.gfx.text_brush(&c, tw.ceil() as u32, (22.0 * s).ceil() as u32, s, -1, &[Line { text, size: 15.0, bold: false, color, top: 1.5 }]) else { return };
        let _ = lc.text.SetBrush(&b);
        let _ = lc.text.SetSize(v2(tw.ceil(), 22.0 * s));
        let after = if lc.query.is_empty() { 0.0 } else { self.gfx.measure(&lc.query, 15.0 * s, false).min(tw) + 1.0 * s };
        let _ = lc.caret.SetOffset(v3(((PAD + 42.0) * s + after).round(), ((PAD + (SEARCH_H - 20.0) / 2.0) * s).round()));
    }

    /// What the grid lists, in order: (key, is a header, header text or the app's parsing name).
    fn launcher_rows(&self) -> Vec<(String, bool, String)> {
        let Some(lc) = &self.launcher else { return vec![] };
        let q = lc.query.trim();
        if let Some(cmd) = q.strip_prefix('>') { return self.command_rows(cmd.trim()); }
        if self.all_apps.is_empty() { return vec![("h|load".into(), true, "Carregando apps…".into())]; }
        let uses = |id: &str| self.uses.get(id).copied().unwrap_or(0);
        let mut rows = Vec::new();
        if q.is_empty() {
            let pins: Vec<&String> = self.start_pins.iter().filter(|id| self.all_apps.iter().any(|(_, a)| a == *id)).collect();
            if !pins.is_empty() {
                rows.push(("h|pin".into(), true, "Fixados".into()));
                rows.extend(pins.into_iter().map(|id| (format!("p|{id}"), false, id.clone())));
            }
            if !self.recent.is_empty() {
                rows.push(("h|rec".into(), true, "Recomendados".into()));
                rows.extend(self.recent.iter().take(lc.cols).map(|(_, path)| (format!("r|{path}"), false, format!("file:{path}"))));
            }
            let mut sug: Vec<&(String, String)> = self.all_apps.iter().filter(|(_, id)| uses(id) > 0).collect();
            sug.sort_by_key(|(_, id)| std::cmp::Reverse(uses(id)));
            if !sug.is_empty() {
                rows.push(("h|sug".into(), true, "Sugeridos".into()));
                rows.extend(sug.into_iter().take(lc.cols).map(|(_, id)| (format!("s|{id}"), false, id.clone())));
            }
            rows.push(("h|all".into(), true, "Todos os apps".into()));
            rows.extend(self.all_apps.iter().map(|(_, id)| (format!("a|{id}"), false, id.clone())));
        } else {
            let mut hits: Vec<(u32, &String, &String)> = self.all_apps.iter().filter_map(|(n, id)| Some((score(n, q)? * 1000 + uses(id).min(999), n, id))).collect();
            hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
            // letters merely in order ("bnts") only when nothing answers better
            if !lc.files.is_empty() || hits.first().is_some_and(|h| h.0 >= 200_000) { hits.retain(|h| h.0 >= 200_000); }
            if let Some(v) = answers::calc(q) {
                rows.push((String::new(), true, format!("= {}", answers::number(v, true))));
                rows.push((format!("=|{q}"), false, format!("copy:{}", answers::number(v, false))));
            }
            // the same key as in "All apps": a result glides there from where it was
            if !hits.is_empty() || rows.is_empty() && lc.files.is_empty() { rows.push(("h|all".into(), true, if hits.is_empty() { "Nenhum app encontrado".into() } else { "Resultados".into() })); }
            rows.extend(hits.into_iter().map(|(_, _, id)| (format!("a|{id}"), false, id.clone())));
            let notes = self.notes_find(&fold(q).split_whitespace().map(str::to_owned).collect::<Vec<_>>());
            if !notes.is_empty() && q.chars().count() > 1 {
                rows.push(("h|note".into(), true, "Notas".into()));
                rows.extend(notes.into_iter().take(lc.cols).map(|v| (format!("n|{v}"), false, v)));
            }
            if !lc.files.is_empty() {
                rows.push(("h|file".into(), true, "Arquivos".into()));
                rows.extend(lc.files.iter().take(lc.cols * 2).map(|(p, _)| (format!("r|{p}"), false, format!("file:{p}"))));
            } else if lc.listing { rows.push(("h|file".into(), true, "Listando seus arquivos pela primeira vez…".into())); }
            // like Start: Windows Settings pages, then the Explorer's search and the web
            // a Settings page only when one of its words starts with what was typed (the apps' forgiving match found
            // "som" in Bluetooth and Storage)
            let fq = fold(q);
            let word = |t: &str| fold(t).split(|c: char| !c.is_alphanumeric()).any(|w| !w.is_empty() && w.starts_with(&fq));
            let mut set: Vec<(u32, &(&str, &str, &str))> = SETTINGS.iter().filter_map(|e| if word(e.0) { Some((2, e)) } else if word(e.2) { Some((1, e)) } else { None }).collect();
            set.sort_by(|a, b| b.0.cmp(&a.0));
            if !set.is_empty() {
                rows.push(("h|set".into(), true, "Configurações".into()));
                rows.extend(set.into_iter().take(lc.cols).map(|(_, e)| (format!("c|{}", e.1), false, format!("set:{}|{}", e.1, e.0))));
            }
            rows.push(("h|more".into(), true, "Mais".into()));
            rows.push((format!("f|{q}"), false, format!("find:{q}")));
            rows.push((format!("w|{q}"), false, format!("web:{q}")));
            rows.push((format!("x|{q}"), false, format!("run:{q}")));
        }
        for r in rows.iter_mut().filter(|r| r.1) { r.0 = format!("h|{}", r.2); } // a header with other words is another one
        rows
    }

    /// "> command": what it said, then how it stands.
    fn command_rows(&self, cmd: &str) -> Vec<(String, bool, String)> {
        let head = |t: String| (format!("h|{t}"), true, t);
        match &self.run {
            Some(r) if r.cmd == cmd => {
                let mut rows: Vec<_> = r.lines.iter().enumerate().map(|(i, l)| (format!("o|{}|{}", r.id, r.gone + i), true, l.clone())).collect();
                rows.push(head(match r.code {
                    None => "Rodando… Esc para".into(),
                    Some(_) if r.stopped => "Parado".into(),
                    Some(0) if r.lines.is_empty() => "Pronto, sem nada a dizer".into(),
                    Some(0) => "Pronto".into(),
                    Some(c) => format!("Terminou com o código {c}"),
                }));
                rows
            }
            Some(r) if r.code.is_none() => vec![head(format!("Ainda rodando: {}. Esc para", r.cmd))],
            _ if cmd.is_empty() => vec![head("Digite um comando e tecle Enter. Por exemplo: > ipconfig".into())],
            _ => vec![head("Enter para rodar".into())],
        }
    }
    /// Enter on "> command".
    fn command_run(&mut self) {
        let Some(cmd) = self.launcher.as_ref().and_then(|lc| lc.query.trim().strip_prefix('>')).map(|c| c.trim().to_owned()) else { return };
        if cmd.is_empty() || self.run.as_ref().is_some_and(|r| r.code.is_none()) { return; }
        match answers::run(&cmd) {
            Ok(r) => { self.run = Some(r); self.launcher_layout(false); }
            Err(Ok((file, args))) => {
                self.send(&format!("openwith {file}\t{args}"));
                self.close_launcher();
            }
            Err(Err(e)) => self.send(&format!("toast Iniciar\tNão consegui rodar: {e}")),
        }
    }
    pub(super) fn launcher_ran(&mut self, id: u32, lines: Vec<String>, code: Option<i32>) {
        let Some(r) = self.run.as_mut().filter(|r| r.id == id) else { return };
        r.add(lines);
        r.code = code;
        let cmd = r.cmd.clone();
        if self.launcher.as_ref().is_some_and(|lc| lc.query.trim_start().starts_with('>')) {
            self.launcher_layout(false);
            if let Some(lc) = &mut self.launcher { lc.scroll.set(lc.max_scroll, false); } // the end, as a console shows it
            self.launcher_cells(false);
        } else if code.is_some() && self.launcher.is_none() { self.send(&format!("toast Comando terminado\t{cmd}")); }
    }

    /// Asks for the files with the query's words in their names.
    pub(super) fn launcher_find(&mut self) {
        let Some(lc) = &mut self.launcher else { return };
        let q = lc.query.trim();
        if q.chars().count() < 2 || q.starts_with('>') { lc.files.clear(); answers::forget(); return; }
        // meanwhile, those already found that still answer
        let words: Vec<String> = fold(q).split_whitespace().map(str::to_owned).collect();
        lc.files.retain(|(p, _)| { let n = fold(p.rsplit('\\').next().unwrap_or("")); words.iter().all(|w| n.contains(w)) });
        answers::find(q.to_owned());
    }
    pub(super) fn launcher_files(&mut self, q: &str, found: Vec<(String, bool)>, listing: bool) {
        let Some(lc) = self.launcher.as_mut().filter(|lc| lc.query.trim() == q) else { return };
        if lc.files == found && lc.listing == listing { return; }
        // not chosen by the user, only the first one: the first one of the new list, then
        if lc.sel.as_ref() == lc.places.iter().find(|p| !p.head).map(|p| &p.key) { lc.sel = None; }
        (lc.files, lc.listing) = (found, listing);
        self.launcher_layout(false);
    }

    /// Lays the grid out from scratch (cells keep their visuals and glide to their new places). `fresh`: the panel is
    /// opening, the cells cascade in row by row.
    pub(super) fn launcher_layout(&mut self, fresh: bool) {
        let rows = self.launcher_rows();
        let s = self.s;
        let Some(lc) = &mut self.launcher else { return };
        let (cols, cw) = (lc.cols, lc.cell_w);
        let (mut col, mut y) = (0usize, 6.0 * s);
        let mut places = Vec::with_capacity(rows.len());
        for (key, head, val) in rows {
            if head {
                if col != 0 { col = 0; y += CELL_H * s; }
                let h = if key.starts_with("o|") { LINE_H } else { HEAD_H };
                places.push(Place { key, head, val, x: PAD * s, y });
                y += h * s;
            } else {
                places.push(Place { key, head, val, x: PAD * s + col as f32 * cw, y });
                col += 1;
                if col == cols { col = 0; y += CELL_H * s; }
            }
        }
        if col != 0 { y += CELL_H * s; }
        lc.max_scroll = (y + 8.0 * s - lc.view.1).max(0.0);
        let to = lc.scroll.to.clamp(0.0, lc.max_scroll);
        lc.scroll.set(to, false);
        // cells no longer listed shrink away
        for (k, c) in lc.cells.iter_mut() {
            if c.live && !places.iter().any(|p| &p.key == k) { c.live = false; c.pop.tune(CELL_OUT); c.pop.set(0.0, false); }
        }
        lc.places = places;
        if lc.sel.as_ref().is_some_and(|k| lc.place(k).is_none()) { lc.sel = None; }
        if lc.sel.is_none() && !lc.query.trim().is_empty() { lc.sel = lc.places.iter().find(|p| !p.head).map(|p| p.key.clone()); }
        if fresh { lc.opened = Instant::now(); }
        self.launcher_cells(fresh);
        self.launcher_sel_moved(false);
        self.kick();
    }

    /// Cells for what is (or is about to be) in the viewport; the others get theirs when scrolled to.
    fn launcher_cells(&mut self, fresh: bool) {
        let s = self.s;
        let Some(mut lc) = self.launcher.take() else { return };
        let (top, h) = (lc.scroll.to, lc.view.1);
        let mut todo = Vec::new();
        for p in &lc.places {
            match lc.cells.get_mut(&p.key) {
                Some(c) => {
                    c.x.set(p.x, false);
                    c.y.set(p.y, false);
                    if !c.live { c.live = true; c.pop.tune(CELL_IN); c.pop.set(1.0, false); } // listed again
                }
                None if p.y + CELL_H * s >= top - CELL_H * s && p.y <= top + h + CELL_H * s => todo.push(p.clone()),
                None => {}
            }
        }
        let now = Instant::now();
        for p in todo {
            let Ok(mut cell) = self.make_cell(&lc, &p) else { continue };
            cell.x.set(p.x, true);
            cell.y.set(p.y, true);
            // the cascade: row by row from the top of the viewport, a little later along each row
            let (row, col) = (((p.y - top) / (CELL_H * s)).max(0.0), ((p.x - PAD * s) / lc.cell_w).max(0.0));
            let base = if fresh { lc.opened + Duration::from_millis(80) } else { now };
            cell.due = base + Duration::from_millis((row * 38.0 + col * 16.0) as u64);
            if let Ok(ch) = lc.grid.Children() { let _ = ch.InsertAtTop(&cell.vis); }
            if !p.head && !self.app_icons.contains_key(&format!("@{}", p.val)) && lc.asked.insert(p.val.clone()) {
                if let Some(path) = p.val.strip_prefix("file:") { self.send(&format!("fileicon {path}")); }
                else if !["set:", "find:", "web:", "copy:", "run:", "note:"].iter().any(|k| p.val.starts_with(k)) { self.send(&format!("appicon {}", p.val)); }
            }
            lc.cells.insert(p.key.clone(), cell);
        }
        self.launcher = Some(lc);
    }

    fn make_cell(&mut self, lc: &Launcher, p: &Place) -> Result<Cell> {
        let (s, c) = (self.s, self.c.clone());
        let vis = c.CreateContainerVisual()?;
        let (tile, icon, label) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        for v in [&tile, &icon, &label] { vis.Children()?.InsertAtTop(v)?; }
        if p.key.starts_with("o|") {
            let (w, h) = ((lc.rect.2 - 2.0 * PAD * s).ceil(), (LINE_H * s).ceil());
            label.SetBrush(&self.gfx.console(&c, w as u32, h as u32, s, &p.val, TEXT)?)?;
            label.SetSize(v2(w, h))?;
            label.SetOffset(v3(6.0 * s, 0.0))?;
        } else if p.head && p.val.starts_with("= ") {
            let (w, h) = ((lc.rect.2 - 2.0 * PAD * s).ceil(), (HEAD_H * s).ceil());
            label.SetBrush(&self.gfx.text_brush(&c, w as u32, h as u32, s, -1, &[Line { text: &p.val, size: 22.0, bold: true, color: TEXT, top: 1.0 }])?)?;
            label.SetSize(v2(w, h))?;
            label.SetOffset(v3(6.0 * s, 0.0))?;
        } else if p.head {
            let w = lc.rect.2 - 2.0 * PAD * s;
            vis.SetSize(v2(w, HEAD_H * s))?;
            label.SetBrush(&self.gfx.text_brush(&c, w.ceil() as u32, (20.0 * s).ceil() as u32, s, -1, &[Line { text: &p.val, size: 13.0, bold: true, color: TEXT2, top: 1.0 }])?)?;
            label.SetSize(v2(w.ceil(), 20.0 * s))?;
            label.SetOffset(v3(6.0 * s, 9.0 * s))?;
        } else {
            let cw = lc.cell_w;
            let name = self.cell_name(&p.val);
            vis.SetSize(v2(cw, CELL_H * s))?;
            vis.SetCenterPoint(Vector3 { X: cw / 2.0, Y: (12.0 + ICON / 2.0) * s, Z: 0.0 })?;
            let (ix, iy, isz) = (((cw - ICON * s) / 2.0).round(), (12.0 * s).round(), ICON * s);
            icon.SetSize(v2(isz, isz))?;
            icon.SetOffset(v3(ix, iy))?;
            let glyph = if p.val.starts_with("set:") { Some("gear") } else if p.val.starts_with("copy:") { Some("copy") } else if p.val.starts_with("run:") { Some("play") } else if p.val.starts_with("note:") { Some("note") } else if p.val.starts_with("find:") || p.val.starts_with("web:") { Some("search") } else { None };
            if let Some(g) = glyph {
                // Settings, files and web: the mark on the same soft tile as a letter
                solid(&c, &tile, Rgba(255, 255, 255, 0.1), isz, isz, 14.0 * s)?;
                tile.SetOffset(v3(ix, iy))?;
                let gs = 24.0 * s;
                if let Some(b) = self.svg(g, 24.0, if p.val.starts_with("web:") { BLUE } else { TEXT }) { icon.SetBrush(&b)?; }
                icon.SetSize(v2(gs, gs))?;
                icon.SetOffset(v3(ix + (isz - gs) / 2.0, iy + (isz - gs) / 2.0))?;
            } else { match self.app_icons.get(&format!("@{}", p.val)) {
                Some(b) => icon.SetBrush(b)?,
                None => {
                    // until its icon comes: the first letter on a soft tile (the dock's own placeholder)
                    solid(&c, &tile, Rgba(255, 255, 255, 0.1), isz, isz, 14.0 * s)?;
                    tile.SetOffset(v3(ix, iy))?;
                    let letter: String = name.chars().take(1).collect::<String>().to_uppercase();
                    icon.SetBrush(&self.gfx.text_brush(&c, isz.ceil() as u32, isz.ceil() as u32, s, 0, &[Line { text: &letter, size: 21.0, bold: true, color: TEXT, top: 12.0 }])?)?;
                }
            } }
            let lw = (cw - 10.0 * s).ceil();
            // a file found: the folder it is in, below
            let within = found_path(&p.val).and_then(|p| std::path::Path::new(p).parent()).map(|d| d.file_name().map_or_else(|| d.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned()));
            let (h, up) = if within.is_some() { (32.0, 6.0) } else { (18.0, 0.0) };
            let mut lines = vec![Line { text: &name, size: 12.0, bold: false, color: TEXT, top: 1.0 }];
            if let Some(d) = &within { lines.push(Line { text: d, size: 10.5, bold: false, color: gfx::TEXT3, top: 16.5 }); }
            label.SetBrush(&self.gfx.text_brush(&c, lw as u32, (h * s).ceil() as u32, s, 0, &lines)?)?;
            label.SetSize(v2(lw, (h * s).ceil()))?;
            label.SetOffset(v3((5.0 * s).round(), ((12.0 + ICON + 9.0 - up) * s).round()))?;
        }
        vis.SetOpacity(0.0)?;
        Ok(Cell { vis, tile, icon, x: Spring::new(GLIDE, 0.2 * s), y: Spring::new(GLIDE, 0.2 * s), pop: Spring::new(CELL_IN, 0.002), due: Instant::now(), live: true })
    }

    /// An app's icon arrived ("@<parsing name>"): its cells show it, fading in over the letter.
    pub(super) fn launcher_icon(&mut self, key: &str) {
        let (Some(lc), Some(b)) = (&self.launcher, self.app_icons.get(key)) else { return };
        let id = &key[1..];
        for k in lc.places.iter().filter(|p| p.val == id).map(|p| p.key.clone()).collect::<Vec<_>>() {
            let Some(cell) = lc.cells.get(&k) else { continue };
            let _ = cell.tile.SetSize(v2(0.0, 0.0));
            let _ = cell.icon.SetBrush(b);
            let _ = cell.icon.SetOpacity(0.0);
            let _ = fade(&self.c, &cell.icon, h!("Opacity"), 1.0, 180);
        }
    }

    /// The highlight glides to the selection (it appears in place); `reveal`: scroll so the selection is in view.
    fn launcher_sel_moved(&mut self, reveal: bool) {
        let s = self.s;
        let Some(lc) = &mut self.launcher else { return };
        let Some(p) = lc.sel.as_ref().and_then(|k| lc.place(k)).cloned() else { lc.hl_a.set(0.0, false); return };
        let appear = lc.hl_a.x < 0.05;
        lc.hl_x.set(p.x, appear);
        lc.hl_y.set(p.y, appear);
        lc.hl_a.set(1.0, false);
        if reveal {
            let (top, h) = (lc.scroll.to, lc.view.1);
            let to = if p.y < top { p.y - 6.0 * s } else if p.y + CELL_H * s > top + h { p.y + CELL_H * s - h + 6.0 * s } else { top };
            lc.scroll.set(to.clamp(0.0, lc.max_scroll), false);
            self.launcher_cells(false);
        }
        self.kick();
    }

    pub(super) fn launcher_draw(&self) -> Result<()> {
        let Some(lc) = &self.launcher else { return Ok(()) };
        let s = self.s;
        let t = lc.t.x;
        let (w, htot) = (lc.rect.2, lc.rect.3 + PILL_H * s);
        // the same shape as the material's (draw): the clip reveals the content as the panel grows
        let (ww, hh) = (self.lay.pill_w + (w - self.lay.pill_w) * t, PILL_H * s + LH * s * t);
        lc.clip.SetOffset(v2((w - ww) / 2.0, htot - hh))?;
        lc.clip.SetSize(v2(ww.max(0.0), hh.max(0.0)))?;
        // the content fades in once the panel is well on its way, riding up with it
        let (fade_in, rise) = (smooth((t - 0.3) / 0.7), (1.0 - t.clamp(0.0, 1.0)) * 28.0 * s);
        // the Ajustes coming in: the apps recede to the left and fade (ajustes.rs)
        let m = self.ajustes.as_ref().map_or(0.0, |a| a.t.x.clamp(0.0, 1.0));
        let (away, apps) = (-m * w * 0.25, fade_in); // they recede under the Ajustes, which cover them
        lc.body.SetOpacity(apps)?;
        lc.body.SetOffset(v3(away, rise))?;
        lc.grid.SetOpacity(apps)?;
        lc.grid.SetOffset(v3(away, lc.view.0 + rise))?;
        self.ajustes_draw(fade_in, rise)?;
        let sc = lc.scroll.x;
        for c in lc.cells.values() {
            let p = c.pop.x;
            let k = 0.8 + 0.2 * p;
            c.vis.SetScale(Vector3 { X: k, Y: k, Z: 1.0 })?;
            c.vis.SetOffset(v3(c.x.x.round(), (c.y.x - sc + (1.0 - p) * 16.0 * s).round()))?;
            c.vis.SetOpacity(p.clamp(0.0, 1.0))?;
        }
        lc.hl.SetOffset(v3(lc.hl_x.x + 4.0 * s, lc.hl_y.x - sc + 3.0 * s))?;
        lc.hl.SetOpacity(lc.hl_a.x.clamp(0.0, 1.0))?;
        Ok(())
    }

    /// One frame; false once everything rests. Closed all the way: the panel's visuals go.
    pub(super) fn launcher_tick(&mut self, dt: f32) -> bool {
        let now = Instant::now();
        let Some(lc) = &mut self.launcher else { return false };
        let mut moving = lc.t.step(dt) | lc.scroll.step(dt) | lc.hl_x.step(dt) | lc.hl_y.step(dt) | lc.hl_a.step(dt);
        for c in lc.cells.values_mut() {
            if c.live && c.pop.to == 0.0 {
                if now >= c.due { c.pop.tune(CELL_IN); c.pop.set(1.0, false); } else { moving = true; }
            }
            moving |= c.x.step(dt) | c.y.step(dt) | c.pop.step(dt);
        }
        let gone: Vec<String> = lc.cells.iter().filter(|(_, c)| !c.live && c.pop.resting()).map(|(k, _)| k.clone()).collect();
        for k in gone {
            if let Some(c) = lc.cells.remove(&k) { if let Ok(ch) = lc.grid.Children() { let _ = ch.Remove(&c.vis); } }
        }
        if lc.t.to == 0.0 && lc.t.resting() {
            if let Some(lc) = &self.launcher { // the icons of what was searched go too
                for k in lc.asked.iter().filter(|k| found_path(k).is_some_and(|p| !self.shelf.files.iter().any(|e| e.path == p))) { self.app_icons.remove(&format!("@{k}")); }
            }
            answers::forget();
            if let Some(lc) = self.launcher.take() { if let Ok(ch) = self.root.Children() { let _ = ch.Remove(&lc.root); } }
            if self.ajustes.take().is_some() { self.ajustes_flush(); } // its visuals went with the panel's; a pending save goes now
            self.set_region();
            self.publish_area();
            self.sync_reveal();
        }
        moving
    }

    /// performance mode: no motion, everything where it goes
    pub(super) fn launcher_snap(&mut self) {
        let Some(lc) = &mut self.launcher else { return };
        for sp in [&mut lc.t, &mut lc.scroll, &mut lc.hl_x, &mut lc.hl_y, &mut lc.hl_a] { sp.set(sp.to, true); }
        for c in lc.cells.values_mut() {
            c.x.set(c.x.to, true);
            c.y.set(c.y.to, true);
            c.pop.set(if c.live { 1.0 } else { 0.0 }, true);
        }
    }

    /// The panel (open) is under window point (x, y).
    pub(super) fn launcher_at(&self, x: f32, y: f32) -> bool {
        self.launcher.as_ref().is_some_and(|lc| { let (rx, ry, rw, rh) = lc.rect; lc.t.to == 1.0 && x >= rx && x <= rx + rw && y >= ry && y < ry + rh })
    }

    /// The cursor over the panel (x < 0: gone): the footer buttons light up, the highlight follows it over the apps.
    pub(super) fn launcher_move(&mut self, x: f32, y: f32) {
        let s = self.s;
        if self.ajustes_active() { self.ajustes_move(x, y); return; }
        let Some(lc) = &mut self.launcher else { return };
        let (lx, ly) = (x - lc.rect.0, y - lc.rect.1);
        for ((bx, by, bw, bh), _, hover) in &lc.foot {
            let on = lx >= *bx && lx <= bx + bw && ly >= *by && ly <= by + bh;
            let _ = hover.SetOpacity(if on { 1.0 } else { 0.0 });
        }
        let at = if x < 0.0 { None } else { lc.cell_at(lx, ly, s) };
        if at != lc.sel && (at.is_some() || lc.query.trim().is_empty()) {
            lc.sel = at;
            self.launcher_sel_moved(false);
        }
    }

    pub(super) fn launcher_click(&mut self, x: f32, y: f32) {
        if self.ajustes_active() { self.ajustes_click(x, y); return; }
        let s = self.s;
        let Some(lc) = &self.launcher else { return };
        let (lx, ly) = (x - lc.rect.0, y - lc.rect.1);
        let foot = lc.foot.iter().find(|((bx, by, bw, bh), ..)| lx >= *bx && lx <= bx + bw && ly >= *by && ly <= by + bh).map(|(_, f, _)| *f);
        let app = lc.cell_at(lx, ly, s).and_then(|k| lc.place(&k).map(|p| p.val.clone()));
        if let Some(f) = foot {
            match f {
                // the gear: Windows' own settings, in the deck; the Omega mark: the Omega's (ajustes.rs)
                Foot::Settings => self.ajustes_open(super::ajustes::Sec::WRoot),
                Foot::Omega => self.ajustes_open(super::ajustes::Sec::Root),
                // Start's folders beside power: Explorer and the user's own folders
                Foot::Files => {
                    let open = |icon, name: &str, to: &'static str| row(icon, name, move |d| { d.send(&format!("shellopen {to}")); d.close_launcher(); });
                    self.menu_show(None, vec![
                        open("folder", "Explorador de Arquivos", "explorer.exe"), None, open("note", "Documentos", "shell:Personal"), open("download", "Downloads", "shell:Downloads"),
                        open("image", "Imagens", "shell:My Pictures"), open("music", "Músicas", "shell:My Music"), open("play", "Vídeos", "shell:My Video"), None,
                        open("screen", "Este Computador", "shell:MyComputerFolder")]);
                }
                Foot::User => {
                    self.menu_show(None, vec![
                        row("w-user", "Configurações da conta", |d| { d.send("shellopen ms-settings:accounts"); d.close_launcher(); }), None,
                        power("lock", "Bloquear", "lock"), power("exit", "Sair da conta", "signout")]);
                }
                Foot::Power => {
                    self.menu_show(None, vec![
                        power("lock", "Bloquear", "lock"), power("moon", "Suspender", "sleep"), None, power("w-update", "Reiniciar", "restart"),
                        power("power", "Desligar", "shutdown"), None, power("exit", "Sair da conta", "signout")]);
                }
            }
            return;
        }
        if let Some(id) = app { self.launch(&id); }
    }

    pub(super) fn launcher_wheel(&mut self, delta: i16) {
        if self.ajustes_active() { self.ajustes_wheel(delta); return; }
        let s = self.s;
        let Some(lc) = &mut self.launcher else { return };
        let to = (lc.scroll.to - delta as f32 / 120.0 * CELL_H * s * 0.8).clamp(0.0, lc.max_scroll);
        lc.scroll.set(to, false);
        self.launcher_cells(false);
        self.kick();
    }

    /// a cell's label: an app's name, a file's, a Settings page's, or what the search does
    fn cell_name(&self, val: &str) -> String {
        if let Some(path) = val.strip_prefix("file:") { return self.recent.iter().find(|r| r.1 == path).map_or_else(|| path.rsplit('\\').next().unwrap_or(path).to_owned(), |r| r.0.clone()); }
        if let Some(rest) = val.strip_prefix("set:") { return rest.split_once('|').map_or(rest, |x| x.1).to_owned(); }
        if let Some(q) = val.strip_prefix("find:") { return format!("Explorer: {q}"); }
        if val.starts_with("copy:") { return "Copiar".into(); }
        if let Some(h) = val.strip_prefix("note:") { return self.note_name(h); }
        if let Some(q) = val.strip_prefix("run:") { return format!("Rodar: {q}"); }
        if let Some(q) = val.strip_prefix("web:") { return format!("Web: {q}"); }
        self.all_apps.iter().find(|(_, id)| id == val).map(|(n, _)| n.clone()).unwrap_or_default()
    }

    fn launch(&mut self, id: &str) {
        let enc = |q: &str| q.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
        if let Some(q) = id.strip_prefix("run:") {
            if let Some(lc) = &mut self.launcher { lc.query = format!("> {q}"); }
            self.query_changed();
            return self.command_run();
        }
        if let Some(h) = id.strip_prefix("note:") { self.close_launcher(); return self.note_go(h.parse().unwrap_or(0)); }
        if let Some(v) = id.strip_prefix("copy:") { super::notes::clip_set(&v.encode_utf16().collect::<Vec<_>>()); }
        else if let Some(path) = id.strip_prefix("file:") { self.send(&format!("shellopen {path}")); }
        else if let Some(rest) = id.strip_prefix("set:") { self.send(&format!("shellopen {}", rest.split('|').next().unwrap_or(rest))); }
        else if let Some(q) = id.strip_prefix("find:") { self.send(&format!("shellopen search-ms:query={}&crumb=location:{}", enc(q), enc(&std::env::var("USERPROFILE").unwrap_or_default()))); }
        else if let Some(q) = id.strip_prefix("web:") { self.send(&format!("shellopen https://www.google.com/search?q={}", enc(q))); }
        else {
            *self.uses.entry(id.to_owned()).or_insert(0) += 1;
            save_uses(&self.uses);
            self.send(&format!("openapp {id}"));
        }
        self.close_launcher();
    }

    /// Right-click on a cell: Start's menu for it (pin to the top, run as administrator, uninstall)
    pub(super) fn launcher_right_click(&mut self, x: f32, y: f32) {
        if self.ajustes_active() { return; }
        let s = self.s;
        let Some(lc) = &self.launcher else { return };
        let Some(id) = lc.cell_at(x - lc.rect.0, y - lc.rect.1, s).and_then(|k| lc.place(&k).map(|p| p.val.clone())) else { return };
        if let Some(p) = found_path(&id).map(str::to_owned) {
            let (open, show, keep) = (id.clone(), p.clone(), p);
            self.menu_show(None, vec![
                row("window", "Abrir", move |d| d.launch(&open)),
                row("folder", "Mostrar na pasta", move |d| { d.send(&format!("showfile {show}")); d.close_launcher(); }),
                row("shelf", "Pôr na prateleira", move |d| d.shelf_add(vec![keep]))]);
            return;
        }
        if !self.all_apps.iter().any(|(_, a)| *a == id) { return; } // files, Settings, search: nothing to pin
        let pinned = self.start_pins.contains(&id);
        let app = id.clone();
        self.menu_show(None, vec![
            row(if pinned { "unpin" } else { "pin" }, if pinned { "Desafixar do Iniciar" } else { "Fixar no Iniciar" }, move |d| {
                if pinned { d.start_pins.retain(|p| *p != id); } else { d.start_pins.push(id); }
                save_pins(&d.start_pins);
                d.launcher_layout(false);
            }),
            row("w-shield", "Executar como administrador", move |d| { d.send(&format!("runapp {app}")); d.close_launcher(); }),
            None,
            row("trash", "Desinstalar", |d| { d.send("shellopen ms-settings:appsfeatures"); d.close_launcher(); })]);
    }

    fn query_changed(&mut self) {
        if let Some(lc) = &mut self.launcher { lc.scroll.set(0.0, false); lc.sel = None; }
        self.set_search();
        self.launcher_find();
        self.launcher_layout(false);
    }

    /// A key while the panel has the keyboard; false = not ours.
    pub fn key_down(&mut self, vk: u32) -> bool {
        if self.alert_key(vk) || self.menu_key(vk) { return true; }
        if self.ajustes_active() { return self.ajustes_key(vk); }
        let Some(lc) = &mut self.launcher else { return false };
        if lc.t.to != 1.0 { return false; }
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        match vk {
            0x1B if self.run.as_ref().is_some_and(|r| r.code.is_none()) && lc.query.trim_start().starts_with('>') => { if let Some(r) = &mut self.run { r.stop(); } } // Esc: the command first
            0x1B => { if lc.query.is_empty() { self.close_launcher(); } else { lc.query.clear(); self.query_changed(); } } // Esc
            0x0D if lc.query.trim_start().starts_with('>') => self.command_run(),
            0x56 if ctrl => { // Ctrl+V: the first line of what was copied
                let t = String::from_utf16_lossy(&super::notes::clip_get().unwrap_or_default());
                let room = MOST - lc.query.chars().count().min(MOST);
                lc.query.extend(t.trim_start().lines().next().unwrap_or("").chars().filter(|c| !c.is_control()).take(room));
                self.query_changed();
            }
            0x0D => {
                // Enter: the selection, else the first app listed
                let id = lc.sel.as_ref().and_then(|k| lc.place(k)).or_else(|| lc.places.iter().find(|p| !p.head)).map(|p| p.val.clone());
                if let Some(id) = id { self.launch(&id); }
            }
            0x08 => { if ctrl { lc.query.clear(); } else { lc.query.pop(); } self.query_changed(); } // Backspace
            0x21 | 0x22 => { // Page Up / Down
                let to = (lc.scroll.to + if vk == 0x22 { lc.view.1 } else { -lc.view.1 }).clamp(0.0, lc.max_scroll);
                lc.scroll.set(to, false);
                self.launcher_cells(false);
                self.kick();
            }
            0x25..=0x28 => {
                let apps: Vec<&Place> = lc.places.iter().filter(|p| !p.head).collect();
                if apps.is_empty() { return true; }
                let cur = lc.sel.as_ref().and_then(|k| apps.iter().position(|p| &p.key == k));
                let next = match (cur, vk) {
                    (None, _) => Some(0),
                    (Some(i), 0x25) => Some(i.saturating_sub(1)),
                    (Some(i), 0x27) => Some((i + 1).min(apps.len() - 1)),
                    (Some(i), _) => {
                        // up / down: the nearest app on the row above / below
                        let (x, y) = (apps[i].x, apps[i].y);
                        let row = apps.iter().filter(|p| if vk == 0x26 { p.y < y - 1.0 } else { p.y > y + 1.0 }).map(|p| p.y)
                            .reduce(|a, b| if vk == 0x26 { a.max(b) } else { a.min(b) });
                        row.and_then(|ry| apps.iter().enumerate().filter(|(_, p)| (p.y - ry).abs() < 1.0).min_by(|a, b| (a.1.x - x).abs().total_cmp(&(b.1.x - x).abs())).map(|(j, _)| j)).or(Some(i))
                    }
                };
                lc.sel = next.map(|j| apps[j].key.clone());
                self.launcher_sel_moved(true);
            }
            _ => return false,
        }
        true
    }

    /// A typed character: the search narrows as you type.
    pub fn char_in(&mut self, ch: u32) {
        if ch < 0x20 || ch == 0x7F || self.menu_open() { return; }
        let Some(c) = char::from_u32(ch) else { return };
        if self.ajustes_active() { self.ajustes_char(c); return; }
        let Some(lc) = &mut self.launcher else { return };
        if lc.t.to != 1.0 { return; }
        if lc.query.chars().count() >= MOST { return; }
        lc.query.push(c);
        self.query_changed();
    }

    /// The dock lost the keyboard (another window came to the front, Start, a click elsewhere): the panel closes.
    pub fn on_activate(&mut self, active: bool) {
        if !active { self.menu_fold(); self.close_launcher(); self.alert_lost_focus(); }
    }
}

#[cfg(test)]
mod tests {
    use super::score;
    #[test]
    fn search_ranks_like_spotlight() {
        assert!(score("Visual Studio Code", "vis").unwrap() > score("Visual Studio Code", "stu").unwrap(), "start of the name first");
        assert!(score("Visual Studio Code", "stu").unwrap() > score("Visual Studio Code", "dio").unwrap(), "then the start of a word");
        assert_eq!(score("Visual Studio Code", "vsc"), Some(200), "initials");
        assert_eq!(score("Configurações", "configuracoes"), Some(500), "accents don't matter");
        assert_eq!(score("Bloco de Notas", "bnts"), Some(100), "letters in order");
        assert_eq!(score("Calculadora", "xyz"), None);
        assert_eq!(score("Paint", ""), Some(0));
    }
}

/// A row of the power menus. Restarting, shutting down, signing out: the deck asks first, hold to confirm (alerta.rs).
fn power(icon: &'static str, name: &str, what: &'static str) -> Option<menu_ui::Row> {
    row(icon, name, move |d| {
        if matches!(what, "restart" | "shutdown" | "signout") { d.alert_open(super::alerta::Ask::Power(what)); return; }
        d.close_launcher();
        d.send(&format!("power {what}"));
    })
}

/// The stress test's view of the panel (dock.rs probe).
pub(super) fn probe_line(lc: &Launcher) -> String {
    let first: Vec<&str> = lc.places.iter().filter(|p| !p.head).take(8).map(|p| p.key.as_str()).collect();
    let last = lc.places.iter().rev().find(|p| p.head).map(|p| p.val.as_str());
    format!("launcher t {} rect {:?} query {:?} sel {:?} scroll {} max {} places {} first {:?} last {last:?} files {}", lc.t.x, lc.rect, lc.query, lc.sel, lc.scroll.x, lc.max_scroll, lc.places.len(), first, lc.files.len())
}
