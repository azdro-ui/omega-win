//! Ajustes (2026-12-11): every choice of the old customization page (ram/settings.html, retired) inside the Start
//! panel's rectangle, in the iOS Settings manner. A list of screens with coloured icons; each pushes in from the right
//! while the one under it recedes and dims; back slides it away again (the back button, Esc, the mouse's back button).
//! Switches with a springy knob, sliders dragged in place, lists of names as chips with a box to type in and a picker
//! of the open apps, a text box per device. Everything saves by itself and holds at once, through omega-ram's local
//! API (the same checks the page had: prefs.rs validates every key, type, range and name before writing).
//! Every text of the page is here, the same words, the long explanations wrapped under each option.
use super::*;
use serde_json::{json, Value};

/// The dock's glass (the blurred desktop and its tint) as the background of `v`: a screen sliding in covers the one under it.
fn material(c: &Compositor, v: &ContainerVisual) -> Result<()> {
    // inserted under everything: the tint first, then the blur under it
    for brush in [c.CreateColorBrushWithColor(PILL_TINT.ui())?.cast::<CompositionBrush>()?, c.CreateHostBackdropBrush()?.cast()?] {
        let sp = c.CreateSpriteVisual()?;
        sp.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        sp.SetBrush(&brush)?;
        v.Children()?.InsertAtBottom(&sp)?;
    }
    Ok(())
}

/// puts a visual at (x, y) in a container (one call for every kind of visual)
pub(super) struct Put<'a>(pub &'a ContainerVisual);
impl Put<'_> {
    pub(super) fn at<T: Interface>(&self, v: &T, x: f32, y: f32) -> Result<()> {
        let v: Visual = v.cast()?;
        v.SetOffset(v3(x.round(), y.round()))?;
        self.0.Children()?.InsertAtTop(&v)
    }
}

const NAV_H: f32 = 50.0;
const SIDE: f32 = 18.0; // cards inset from the panel's sides
const PADX: f32 = 16.0; // inside a card
const ROW_MIN: f32 = 46.0;
const SW_W: f32 = 44.0;
const SW_H: f32 = 26.0;
const MODE: (f32, f32) = (0.46, 0.88); // the apps sliding away, the Ajustes coming in
const PUSH: (f32, f32) = (0.42, 0.9); // a screen pushed in from the right / popped
const KNOB: (f32, f32) = (0.3, 0.7); // a switch's knob: one small overshoot
const SCROLLING: (f32, f32) = (0.34, 1.0);
const CARD: Rgba = Rgba(255, 255, 255, 0.065);
const SEP: Rgba = Rgba(255, 255, 255, 0.08);
const ON: Rgba = Rgba(52, 199, 89, 1.0);
const OFF: Rgba = Rgba(120, 120, 128, 0.36);
const RED: Rgba = Rgba(255, 105, 97, 1.0);
const WASH: Rgba = Rgba(56, 132, 252, 0.2);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Sec {
    Root, Perfil, Dock, Baterias, Memoria, Console, Jogos, Audio, Avisos, Sobre,
    // the deck's Configurações: Windows' own settings (the Start panel's gear)
    WRoot, WSistema, WTela, WSom, WNotif, WEnergia, WBluetooth, WRede, WPersonal, WApps, WContas, WHora, WJogos, WAcess, WPriv, WUpdate,
}
impl Sec { fn windows(self) -> bool { self as u8 >= Sec::WRoot as u8 } }

#[derive(Clone, Debug, PartialEq)]
enum Field { List(&'static str), Alias(String) }

#[derive(Clone, Debug, PartialEq)]
enum Hit {
    Nav(Sec), Toggle(&'static str), Policy(&'static str), Gpu(&'static str), Adv,
    Slider(usize), ChipX(&'static str, String), Freeze(String), Focus(Field), Add(Field), Picker(&'static str),
    Pick(&'static str, String), Forget(usize), Act(&'static str), Profile(usize), Disclose(&'static str),
    /// Windows: a page of its Settings (ms-settings:...), a switch (what), a choice (what, value)
    Uri(&'static str), WinToggle(&'static str), WinSet(&'static str, String),
}

/// what a row is: built from the settings (spec), drawn by build_screen
enum Spec {
    Nav { sec: Sec, title: &'static str, icon: &'static str, color: Rgba, sub: String },
    Toggle { key: &'static str, title: &'static str, hint: Option<&'static str> },
    Policy { p: &'static str, title: &'static str, hint: &'static str },
    Gpu { r: &'static str, title: &'static str, hint: &'static str },
    Adv,
    Slider { key: &'static str, title: &'static str, hint: Option<&'static str>, unit: &'static str, step: i64 },
    List { key: &'static str, title: Option<&'static str>, hint: Option<&'static str>, picker: bool, folder: bool, exclude: Vec<String> },
    Disclose { id: &'static str, title: &'static str, names: Vec<String> },
    Freeze { names: Vec<String> },
    Alias { id: String, name: String, sub: String },
    Habit { i: usize, app: String, out: String, n: i64 },
    Button { title: &'static str, hint: String, label: &'static str, act: &'static str, danger: bool },
    Profiles,
    Text(String),
    /// a page of Windows' Settings, opened as it is
    Link { title: &'static str, hint: Option<&'static str>, uri: &'static str },
    WinToggle { what: &'static str, title: &'static str, hint: Option<&'static str>, on: bool },
    Choice { title: String, hint: Option<String>, on: bool, hit: Hit },
}
struct Group { head: Option<&'static str>, rows: Vec<Spec> }

struct Switch { on: SpriteVisual, knob: SpriteVisual, x: f32, t: Spring, hit: Hit }
struct Slide { key: &'static str, fill: SpriteVisual, thumb: SpriteVisual, label: SpriteVisual, x0: f32, x1: f32, y: f32, lo: i64, hi: i64, step: i64, unit: &'static str, lw: f32 }
struct Input { field: Field, text: SpriteVisual, caret: SpriteVisual, x: f32, y: f32, w: f32, placeholder: String }

struct Screen {
    sec: Sec,
    title: &'static str,
    vis: ContainerVisual,
    content: ContainerVisual,
    hl: SpriteVisual,
    hits: Vec<((f32, f32, f32, f32), Hit)>,
    switches: Vec<Switch>,
    slides: Vec<Slide>,
    inputs: Vec<Input>,
    /// 0 = in place, 1 = off to the right (coming / going), negative = pushed under the next one
    x: Spring,
    scroll: Spring,
    max_scroll: f32,
}

pub(super) struct Ajustes {
    root: ContainerVisual,
    nav: ContainerVisual,
    back: SpriteVisual,
    title: SpriteVisual,
    status: SpriteVisual,
    stack: Vec<Screen>,
    leaving: Vec<Screen>,
    /// 0 = the apps, 1 = the Ajustes
    pub t: Spring,
    p: Value,
    running: Vec<(String, f64, String)>,
    update: Value,
    adv: bool,
    focus: Option<(Field, String)>,
    picker: Option<&'static str>,
    open: HashSet<&'static str>,
    drag: Option<usize>,
    w: f32,
    h: f32,
    pending: Option<Sec>,
    status_text: String,
    /// what the Windows screens show: the agent's reading (theme, power, radios...) and the dock's own (sound, light, network)
    win: Value,
}

fn adv_file() -> std::path::PathBuf { std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".omega\ajustes-avancado") }
const DASHBOARD: &str = "http://127.0.0.1:47820/";

/// "26 %", "550 ms", "3 aparelhos": a slider's value as the page wrote it
fn fmt(v: i64, unit: &str) -> String {
    match unit {
        "aparelhos" => format!("{v} {}", if v == 1 { "aparelho" } else { "aparelhos" }),
        "%" => format!("{v}%"),
        u => format!("{v} {u}"),
    }
}

/// A list entry as the page cleaned it: a program name without ".exe", or a folder without its drive between
/// backslashes (omega-ram checks it again before writing).
fn clean(raw: &str, folder: bool) -> Option<String> {
    let mut n = raw.trim().to_lowercase();
    if n.is_empty() { return None; }
    if folder {
        n = n.replace('/', "\\");
        if n.len() >= 2 && n.as_bytes()[1] == b':' { n = n[2..].to_string(); }
        return Some(format!("\\{}\\", n.trim_matches('\\')));
    }
    if n.ends_with(".exe") { n.truncate(n.len() - 4); }
    (n.chars().count() <= 64 && n.chars().all(|c| c.is_alphanumeric() || " ._-".contains(c))).then_some(n)
}

/// The three profiles: what each sets (values, memory policies, GPU rules); only those are compared and changed.
const PROFILES: [(&str, &str, Option<&str>, &str); 3] = [
    ("max", "Jogo muito", None, "O Omega age mais cedo e com mais força para o jogo ter o PC só para ele."),
    ("bal", "Um pouco de tudo", Some("Recomendado"), "Ajuda nos jogos sem atrapalhar o resto. É o jeito padrão do Omega."),
    ("calm", "Não jogo", None, "Só o visual e o dock. O Omega não mexe na memória nem pausa programas."),
];
fn profile_values(i: usize) -> (Value, Value, Value) {
    match i {
        0 => (json!({"/games/perf_mode": true, "/games/perf_animations": true, "/games/perf_transparency": true, "/ram/console_delay_s": 5, "/ram/p1_idle_min": 5, "/ram/p6_idle_min": 5, "/turbo/enabled": true}),
              json!({"p1": true, "p2": true, "p4": true, "p5": true, "p6": true, "p8": true}), json!({"gamebar-presence": true})),
        1 => (json!({"/games/perf_mode": true, "/games/perf_animations": true, "/games/perf_transparency": true, "/ram/console_delay_s": 10, "/ram/p1_idle_min": 15, "/ram/p6_idle_min": 10, "/turbo/enabled": true}),
              json!({"p1": true, "p2": true, "p4": true, "p5": true, "p6": true, "p8": true}), json!({"gamebar-presence": true})),
        _ => (json!({"/games/perf_mode": false, "/ram/console_delay_s": 10, "/ram/p1_idle_min": 15, "/ram/p6_idle_min": 10, "/turbo/enabled": false}),
              json!({"p1": false, "p2": false, "p4": false, "p5": false, "p6": false, "p8": false}), json!({"gamebar-presence": false})),
    }
}

/// The profile whose every choice is what `p` (/api/prefs) has now, if any.
fn profile_match(p: &Value) -> Option<usize> {
    let all = |want: &Value, part: &str| want.as_object().is_some_and(|m| m.iter().all(|(k, x)| p.get(part).and_then(|h| h.get(k)) == Some(x)));
    (0..3).find(|&i| {
        let (v, pol, gpu) = profile_values(i);
        all(&v, "values") && all(&pol, "policies") && all(&gpu, "gpu")
    })
}

impl Ajustes {
    fn v(&self, key: &str) -> &Value { self.p.get("values").and_then(|v| v.get(key)).unwrap_or(&Value::Null) }
    fn b(&self, key: &str) -> bool { self.v(key).as_bool().unwrap_or(false) }
    fn i(&self, key: &str) -> i64 { self.v(key).as_i64().unwrap_or(0) }
    fn list(&self, key: &str) -> Vec<String> { self.v(key).as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() }
    fn limits(&self, key: &str) -> (i64, i64) {
        let l = self.p.get("limits").and_then(|l| l.get(key));
        (l.and_then(|l| l.get(0)).and_then(Value::as_i64).unwrap_or(0), l.and_then(|l| l.get(1)).and_then(Value::as_i64).unwrap_or(100))
    }
    fn pol(&self, p: &str) -> bool { self.p.pointer(&format!("/policies/{p}")).and_then(Value::as_bool).unwrap_or(false) }
    fn gpu(&self, r: &str) -> bool { self.p.get("gpu").and_then(|g| g.get(r)).and_then(Value::as_bool).unwrap_or(false) }
    fn builtins(&self, k: &str) -> Vec<String> { self.p.pointer(&format!("/builtins/{k}")).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() }
    fn profile_on(&self) -> Option<usize> { profile_match(&self.p) }
    fn set(&mut self, key: &str, v: Value) {
        if let Some(m) = self.p.get_mut("values").and_then(Value::as_object_mut) { m.insert(key.to_string(), v); }
    }
    fn version_text(&self) -> String {
        let u = &self.update;
        let s = |k: &str| u.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        if s("installed").is_empty() { return "Instalado sem o instalador: atualize pelo repositório (git pull e build).".into(); }
        let st = match s("state").as_str() {
            "current" => "em dia".to_string(), "downloading" => format!("baixando a {}…", s("latest")), "installing" => format!("instalando a {}…", s("latest")),
            "error" => "a última verificação falhou".into(), "dev" => "instalado sem o instalador".into(), _ => String::new(),
        };
        let mut t = format!("Versão {}", s("installed"));
        if !st.is_empty() { t += &format!(" · {st}"); }
        if !s("checked").is_empty() { t += &format!(" · verificado em {}", s("checked")); }
        t
    }

    /// Windows' settings, the same sections and pages as its Settings app: what is used most works here, the rest opens
    /// its page.
    fn spec_win(&self, sec: Sec) -> (&'static str, String, Vec<Group>) {
        let w = &self.win;
        let flag = |k: &str| w.get(k).and_then(Value::as_bool);
        let g = |head: Option<&'static str>, rows: Vec<Spec>| Group { head, rows };
        let l = |title, uri| Spec::Link { title, hint: None, uri };
        let lh = |title, hint, uri| Spec::Link { title, hint: Some(hint), uri };
        let nav = |sec, title, icon, color| Spec::Nav { sec, title, icon, color, sub: String::new() };
        match sec {
            Sec::WRoot => ("Configurações", "As configurações do Windows, no deck. O que mais se usa muda aqui mesmo; o resto abre a página certa do Windows.".into(), vec![
                g(None, vec![nav(Sec::WSistema, "Sistema", "w-system", Rgba(10, 132, 255, 1.0)), nav(Sec::WBluetooth, "Bluetooth e dispositivos", "w-bt", Rgba(10, 132, 255, 1.0)),
                    nav(Sec::WRede, "Rede e Internet", "w-wifi", Rgba(10, 132, 255, 1.0)), nav(Sec::WPersonal, "Personalização", "w-brush", Rgba(255, 159, 10, 1.0)),
                    nav(Sec::WApps, "Apps", "w-apps", Rgba(142, 142, 147, 1.0)), nav(Sec::WContas, "Contas", "w-user", Rgba(48, 209, 88, 1.0)),
                    nav(Sec::WHora, "Hora e idioma", "w-clock", Rgba(100, 210, 255, 1.0)), nav(Sec::WJogos, "Jogos", "aj-console", Rgba(142, 142, 147, 1.0)),
                    nav(Sec::WAcess, "Acessibilidade", "w-access", Rgba(10, 132, 255, 1.0)), nav(Sec::WPriv, "Privacidade e segurança", "w-shield", Rgba(142, 142, 147, 1.0)),
                    nav(Sec::WUpdate, "Windows Update", "w-update", Rgba(10, 132, 255, 1.0))]),
                g(None, vec![lh("Abrir as Configurações do Windows", "O aplicativo Configurações completo.", "ms-settings:")]),
            ]),
            Sec::WSistema => ("Sistema", "Tela, som, notificações, energia e o resto do básico do PC.".into(), vec![
                g(None, vec![nav(Sec::WTela, "Tela", "w-system", Rgba(10, 132, 255, 1.0)), nav(Sec::WSom, "Som", "aj-audio", Rgba(255, 55, 95, 1.0)),
                    nav(Sec::WNotif, "Notificações", "aj-bell", Rgba(255, 69, 58, 1.0)), nav(Sec::WEnergia, "Energia e bateria", "aj-battery", Rgba(48, 209, 88, 1.0))]),
                g(None, vec![l("Armazenamento", "ms-settings:storagesense"), l("Dispositivos próximos", "ms-settings:crossdevice"), l("Multitarefas", "ms-settings:multitasking"),
                    l("Ativação", "ms-settings:activation"), l("Solução de problemas", "ms-settings:troubleshoot"), l("Recuperação", "ms-settings:recovery"),
                    l("Projeção para este PC", "ms-settings:project"), l("Área de Trabalho Remota", "ms-settings:remotedesktop"), l("Área de transferência", "ms-settings:clipboard"),
                    l("Recursos opcionais", "ms-settings:optionalfeatures"), l("Sobre", "ms-settings:about")]),
            ]),
            Sec::WTela => {
                let mut first = vec![];
                if w.get("brightness").is_some_and(|b| !b.is_null()) {
                    first.push(Spec::Slider { key: "#brightness", title: "Brilho", hint: Some("Ajusta o brilho da tela."), unit: "%", step: 1 });
                } else {
                    first.push(Spec::Text("Este monitor não deixa ajustar o brilho por aqui: use os botões do próprio monitor.".into()));
                }
                first.push(Spec::WinToggle { what: "night", title: "Luz noturna", hint: Some("Cores mais quentes para cansar menos os olhos à noite."), on: flag("night").unwrap_or(false) });
                ("Tela", "Brilho, cor e a imagem nos seus monitores.".into(), vec![g(None, first),
                    g(None, vec![l("Configurações da luz noturna", "ms-settings:nightlight"), lh("Escala e layout", "Tamanho de texto e apps, resolução, orientação, vários monitores.", "ms-settings:display"),
                        l("HDR", "ms-settings:display-hdr"), l("Gráficos", "ms-settings:display-advancedgraphics")])])
            }
            Sec::WSom => {
                let outs = w.get("outputs").and_then(Value::as_array).cloned().unwrap_or_default();
                let cur = w.get("output").and_then(Value::as_str).unwrap_or("");
                let mut choose: Vec<Spec> = outs.iter().map(|o| {
                    let (id, name) = (o.get("id").and_then(Value::as_str).unwrap_or(""), o.get("name").and_then(Value::as_str).unwrap_or(""));
                    Spec::Choice { title: name.to_string(), hint: None, on: id == cur, hit: Hit::WinSet("out", id.to_string()) }
                }).collect();
                if choose.is_empty() { choose.push(Spec::Text("Nenhuma saída de som encontrada.".into())); }
                let mut vol = vec![];
                if w.get("volume").is_some_and(|v| !v.is_null()) {
                    vol.push(Spec::Slider { key: "#volume", title: "Volume", hint: None, unit: "%", step: 1 });
                    vol.push(Spec::WinToggle { what: "mute", title: "Sem som", hint: None, on: flag("muted").unwrap_or(false) });
                }
                ("Som", "Volume, mudo e por onde o som sai.".into(), vec![g(None, vol), g(Some("Saída"), choose),
                    g(None, vec![l("Mixer de volume", "ms-settings:apps-volume"), l("Mais configurações de som", "ms-settings:sound")])])
            }
            Sec::WNotif => ("Notificações", "Os avisos dos apps e do sistema.".into(), vec![
                g(None, vec![Spec::WinToggle { what: "notif", title: "Notificações", hint: Some("Desligado, nenhum app mostra avisos."), on: flag("notif").unwrap_or(true) }]),
                g(None, vec![lh("Não perturbe e notificações por app", "Horários, prioridade e o que cada app pode avisar.", "ms-settings:notifications"), l("Foco", "ms-settings:focus")]),
            ]),
            Sec::WEnergia => {
                let cur = w.get("power").and_then(Value::as_str).unwrap_or("");
                let mode = |title: &str, v: &str| Spec::Choice { title: title.into(), hint: None, on: cur == v, hit: Hit::WinSet("power", v.into()) };
                ("Energia e bateria", "Quanto o PC rende e quanto gasta.".into(), vec![
                    g(Some("Modo de energia"), vec![mode("Melhor eficiência de energia", "eff"), mode("Balanceado", "bal"), mode("Melhor desempenho", "perf")]),
                    g(None, vec![l("Tela e suspensão", "ms-settings:powersleep"), l("Economia de bateria", "ms-settings:batterysaver")]),
                ])
            }
            Sec::WBluetooth => {
                let devs = w.get("devices").and_then(Value::as_array).cloned().unwrap_or_default();
                let mut mine: Vec<Spec> = devs.iter().map(|d| {
                    let name = d.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                    let lv = d.get("level").and_then(Value::as_i64).map(|l| format!("bateria {l}%")).unwrap_or_else(|| "conectado".into());
                    Spec::Choice { title: name, hint: Some(lv), on: false, hit: Hit::Uri("ms-settings:bluetooth") }
                }).collect();
                if mine.is_empty() { mine.push(Spec::Text("Nenhum aparelho sem fio conectado agora.".into())); }
                ("Bluetooth e dispositivos", "Fones, mouses, teclados, controles e tudo o que conecta no PC.".into(), vec![
                    g(None, vec![Spec::WinToggle { what: "bt", title: "Bluetooth", hint: None, on: flag("bt").unwrap_or(false) }]),
                    g(Some("Conectados"), mine),
                    g(None, vec![lh("Dispositivos", "Adicionar um aparelho, parear, remover.", "ms-settings:bluetooth"), l("Impressoras e scanners", "ms-settings:printers"), l("Dispositivos móveis", "ms-settings:mobile-devices"),
                        l("Câmeras", "ms-settings:camera"), l("Mouse", "ms-settings:mousetouchpad"), l("Touchpad", "ms-settings:devices-touchpad"), l("Caneta e Windows Ink", "ms-settings:pen"),
                        l("Reprodução Automática", "ms-settings:autoplay"), l("USB", "ms-settings:usb")]),
                ])
            }
            Sec::WRede => {
                let status = w.get("net").and_then(Value::as_str).unwrap_or("Sem conexão").to_string();
                ("Rede e Internet", "Wi-Fi, cabo, VPN e o que liga o PC à Internet.".into(), vec![
                    g(None, vec![Spec::Text(status), Spec::WinToggle { what: "wifi", title: "Wi-Fi", hint: None, on: flag("wifi").unwrap_or(false) },
                        lh("Mostrar redes disponíveis", "As redes por perto, para conectar.", "ms-availablenetworks:")]),
                    g(None, vec![l("Wi-Fi", "ms-settings:network-wifi"), l("Ethernet", "ms-settings:network-ethernet"), l("VPN", "ms-settings:network-vpn"), l("Hotspot móvel", "ms-settings:network-mobilehotspot"),
                        l("Modo avião", "ms-settings:network-airplanemode"), l("Proxy", "ms-settings:network-proxy"), l("Discagem", "ms-settings:network-dialup"), l("Configurações de rede avançadas", "ms-settings:network-advancedsettings")]),
                ])
            }
            Sec::WPersonal => {
                let dark = flag("dark").unwrap_or(true);
                ("Personalização", "As cores, a tela de fundo e o jeito do Windows.".into(), vec![
                    g(Some("Modo"), vec![Spec::Choice { title: "Escuro".into(), hint: None, on: dark, hit: Hit::WinSet("dark", "1".into()) }, Spec::Choice { title: "Claro".into(), hint: None, on: !dark, hit: Hit::WinSet("dark", "0".into()) }]),
                    g(None, vec![l("Tela de fundo", "ms-settings:personalization-background"), l("Cores", "ms-settings:colors"), l("Temas", "ms-settings:themes"), l("Tela de bloqueio", "ms-settings:lockscreen"),
                        l("Entrada de texto", "ms-settings:personalization-textinput"), l("Iniciar", "ms-settings:personalization-start"), l("Barra de Tarefas", "ms-settings:taskbar"), l("Fontes", "ms-settings:fonts"), l("Uso do dispositivo", "ms-settings:deviceusage")]),
                ])
            }
            Sec::WApps => ("Apps", "Os aplicativos instalados e os que abrem cada tipo de arquivo.".into(), vec![g(None, vec![
                l("Aplicativos instalados", "ms-settings:appsfeatures"), l("Aplicativos padrão", "ms-settings:defaultapps"), l("Mapas offline", "ms-settings:maps"),
                l("Recursos opcionais", "ms-settings:optionalfeatures"), l("Aplicativos para sites", "ms-settings:appsforwebsites"), l("Reprodução de vídeo", "ms-settings:videoplayback"), l("Inicialização", "ms-settings:startupapps")])]),
            Sec::WContas => ("Contas", "Sua conta, como você entra no PC e as outras pessoas que usam ele.".into(), vec![g(None, vec![
                l("Suas informações", "ms-settings:yourinfo"), l("Contas de email e aplicativos", "ms-settings:emailandaccounts"), l("Opções de entrada", "ms-settings:signinoptions"),
                l("Família", "ms-settings:family-group"), l("Outros usuários", "ms-settings:otherusers"), l("Backup do Windows", "ms-settings:backup"), l("Acessar trabalho ou escola", "ms-settings:workplace")])]),
            Sec::WHora => ("Hora e idioma", "Relógio, fuso, idioma, teclado e voz.".into(), vec![g(None, vec![
                l("Data e hora", "ms-settings:dateandtime"), l("Idioma e região", "ms-settings:regionlanguage"), l("Digitação", "ms-settings:typing"), l("Fala", "ms-settings:speech")])]),
            Sec::WJogos => ("Jogos", "Os recursos de jogo do próprio Windows.".into(), vec![g(None, vec![
                l("Game Bar", "ms-settings:gaming-gamebar"), l("Capturas", "ms-settings:gaming-gamedvr"), l("Modo de Jogo", "ms-settings:gaming-gamemode")])]),
            Sec::WAcess => ("Acessibilidade", "Ver, ouvir e usar o PC do jeito que for melhor para você.".into(), vec![
                g(Some("Visão"), vec![l("Tamanho do texto", "ms-settings:easeofaccess-display"), l("Efeitos visuais", "ms-settings:easeofaccess-visualeffects"), l("Ponteiro do mouse e toque", "ms-settings:easeofaccess-mousepointer"),
                    l("Cursor de texto", "ms-settings:easeofaccess-cursor"), l("Lupa", "ms-settings:easeofaccess-magnifier"), l("Filtros de cores", "ms-settings:easeofaccess-colorfilter"),
                    l("Temas de contraste", "ms-settings:easeofaccess-highcontrast"), l("Narrador", "ms-settings:easeofaccess-narrator")]),
                g(Some("Audição"), vec![l("Áudio", "ms-settings:easeofaccess-audio"), l("Legendas", "ms-settings:easeofaccess-closedcaptioning")]),
                g(Some("Interação"), vec![l("Fala", "ms-settings:easeofaccess-speechrecognition"), l("Teclado", "ms-settings:easeofaccess-keyboard"), l("Mouse", "ms-settings:easeofaccess-mouse"), l("Controle com os olhos", "ms-settings:easeofaccess-eyecontrol")]),
            ]),
            Sec::WPriv => ("Privacidade e segurança", "Segurança do PC e o que os apps podem ver e usar.".into(), vec![
                g(Some("Segurança"), vec![l("Segurança do Windows", "ms-settings:windowsdefender"), l("Encontrar meu dispositivo", "ms-settings:findmydevice"), l("Para desenvolvedores", "ms-settings:developers")]),
                g(Some("Permissões do Windows"), vec![l("Geral", "ms-settings:privacy-general"), l("Fala", "ms-settings:privacy-speech"), l("Escrita à tinta e digitação personalizadas", "ms-settings:privacy-speechtyping"),
                    l("Diagnóstico e comentários", "ms-settings:privacy-feedback"), l("Histórico de atividades", "ms-settings:privacy-activityhistory"), l("Permissões de pesquisa", "ms-settings:search-permissions"), l("Pesquisando no Windows", "ms-settings:cortana-windowssearch")]),
                g(Some("Permissões de aplicativos"), vec![l("Localização", "ms-settings:privacy-location"), l("Câmera", "ms-settings:privacy-webcam"), l("Microfone", "ms-settings:privacy-microphone"),
                    l("Notificações", "ms-settings:privacy-notifications"), lh("Todas as permissões", "Contatos, calendário, arquivos, telefone e o resto.", "ms-settings:privacy")]),
            ]),
            Sec::WUpdate => ("Windows Update", "As atualizações do Windows.".into(), vec![
                g(None, vec![Spec::Link { title: "Verificar atualizações", hint: Some("Procura agora e mostra o que há para instalar."), uri: "ms-settings:windowsupdate-action" }]),
                g(None, vec![l("Pausar ou retomar atualizações", "ms-settings:windowsupdate"), l("Histórico de atualizações", "ms-settings:windowsupdate-history"),
                    l("Opções avançadas", "ms-settings:windowsupdate-options"), l("Programa Windows Insider", "ms-settings:windowsinsider")]),
            ]),
            _ => self.spec(Sec::Root),
        }
    }

    /// The screens' contents, in the page's words.
    fn spec(&self, sec: Sec) -> (&'static str, String, Vec<Group>) {
        let adv = self.adv;
        let g = |head: Option<&'static str>, rows: Vec<Spec>| Group { head, rows };
        let t = |key, title, hint| Spec::Toggle { key, title, hint };
        let sl = |key, title, hint, unit, step| Spec::Slider { key, title, hint, unit, step };
        match sec {
            Sec::Root => {
                let prof = self.profile_on().map_or("Ajustes próprios".to_string(), |i| PROFILES[i].1.to_string());
                let nav = |sec, title, icon, color| Spec::Nav { sec, title, icon, color, sub: String::new() };
                // installed as "só o deck": only the dock's own screens (no memory engine, Console, games or Turbo here)
                if self.p.get("dockonly").and_then(Value::as_bool) == Some(true) {
                    return ("Do seu jeito.", "Tudo salva sozinho e vale na hora.".into(), vec![
                        g(None, vec![
                            nav(Sec::Dock, "Dock", "aj-dock", Rgba(10, 132, 255, 1.0)),
                            nav(Sec::Baterias, "Baterias", "aj-battery", Rgba(48, 209, 88, 1.0)),
                        ]),
                        g(None, vec![Spec::Text("Instalado só o deck: memória, Modo Console, jogos e Turbo ficaram de fora. Para tê-los, rode o instalador do Omega de novo e escolha o Omega completo.".into())]),
                        g(None, vec![Spec::Button { title: "Configurações do Windows", hint: "As configurações do próprio Windows.".into(), label: "Abrir", act: "windows", danger: false }]),
                    ]);
                }
                ("Do seu jeito.", "Tudo salva sozinho e vale na hora. Se não souber o que mexer, escolha um perfil e pronto: o resto já vem ajustado.".into(), vec![
                    g(None, vec![Spec::Nav { sec: Sec::Perfil, title: "Perfil", icon: "aj-star", color: Rgba(175, 82, 222, 1.0), sub: prof }]),
                    g(None, vec![
                        nav(Sec::Dock, "Dock", "aj-dock", Rgba(10, 132, 255, 1.0)),
                        nav(Sec::Baterias, "Baterias", "aj-battery", Rgba(48, 209, 88, 1.0)),
                        nav(Sec::Memoria, "Memória", "aj-memory", Rgba(100, 210, 255, 1.0)),
                        nav(Sec::Console, "Modo Console", "aj-console", Rgba(255, 159, 10, 1.0)),
                        nav(Sec::Jogos, "Jogos e desempenho", "aj-games", Rgba(255, 69, 58, 1.0)),
                        nav(Sec::Audio, "Áudio", "aj-audio", Rgba(255, 55, 95, 1.0)),
                        nav(Sec::Avisos, "Notificações", "aj-bell", Rgba(255, 99, 71, 1.0)),
                    ]),
                    g(None, vec![nav(Sec::Sobre, "Sobre e restaurar", "omega", Rgba(142, 142, 147, 1.0))]),
                    g(None, vec![Spec::Adv,
                        Spec::Button { title: "Painel ao vivo", hint: "Gráficos do que o Omega está fazendo agora com a memória e nos seus jogos.".into(), label: "Abrir", act: "live", danger: false },
                        Spec::Button { title: "Configurações do Windows", hint: "As configurações do próprio Windows.".into(), label: "Abrir", act: "windows", danger: false }]),
                ])
            }
            Sec::Perfil => {
                let mut rows = vec![Spec::Profiles];
                if self.profile_on().is_none() { rows.push(Spec::Text("Agora você está com ajustes próprios. Toque num perfil para voltar a um deles.".into())); }
                ("Como você usa o PC?", "Um clique ajusta tudo de uma vez. Você pode mudar qualquer detalhe depois, nas outras telas.".into(), vec![g(None, rows)])
            }
            Sec::Dock => {
                let slots = [("/dock/show_trash", "Lixeira"), ("/dock/show_media", "Música tocando"), ("/dock/show_tray", "Ícones ocultos (^)"), ("/dock/show_net", "Rede"),
                    ("/dock/show_volume", "Som"), ("/dock/show_brightness", "Brilho"), ("/dock/show_drives", "Pen drives e discos"), ("/dock/show_capture", "Ferramenta de Captura"),
                    ("/dock/show_clock", "Relógio"), ("/dock/show_batteries", "Baterias"), ("/dock/show_claude", "Claude trabalhando"), ("/dock/show_desktop", "Mostrar área de trabalho"),
                    ("/dock/show_shelf", "Prateleira de arquivos"), ("/dock/show_notes", "Notas na tela")];
                let mut beh = vec![sl("/dock/magnify", "Ícones crescem sob o mouse", Some("0% deixa os ícones sempre do mesmo tamanho."), "%", 1),
                    t("/dock/autohide", "Sair da frente de janelas maximizadas", Some("O dock se esconde e volta quando você encosta o mouse no pé da tela. Em jogos e vídeos em tela cheia ele sempre se esconde."))];
                if adv { beh.push(sl("/dock/hot_zone", "Largura da área que traz o dock de volta", Some("Medida do centro da tela para cada lado, no pé da tela."), "px", 10)); }
                beh.push(t("/dock/previews", "Miniaturas das janelas", Some("Pare o mouse sobre um programa aberto para ver as janelas dele, com um X para fechar.")));
                if adv { beh.push(sl("/dock/preview_ms", "Tempo até a miniatura aparecer", None, "ms", 50)); }
                beh.push(t("/dock/badges", "Número de mensagens não lidas", Some("Aparece sobre o ícone do WhatsApp, Discord, Teams, Outlook…")));
                beh.push(t("/dock/win_start", "Tecla Windows abre o menu do Omega", Some("Win sozinha abre o nosso Iniciar; Win+E, Win+D e as outras combinações continuam do Windows")));
                beh.push(t("/dock/pendencias", "Pendências dos apps", Some("Um ponto azul enquanto algo baixa, âmbar quando uma notificação espera você; passe o mouse para ver a lista")));
                beh.push(t("/dock/win_numbers", "Atalho Win + 1 a 9", Some("Abre o programa na posição correspondente do dock. Fica desligado durante jogos.")));
                ("Dock", "A barra no pé da tela: o que aparece nela, como ela reage ao mouse e quando sai da frente.".into(), vec![
                    g(Some("O que aparece no dock"), slots.iter().map(|&(k, n)| t(k, n, None)).collect()),
                    g(Some("Como ele se comporta"), beh),
                    g(Some("Animações"), vec![t("/dock/omega_pill", "Omeguinha ao abrir um jogo", Some("Ele aparece pequeno no canto da tela, gerando quadros e apertando a memória, para você saber que o Omega está ajudando.")),
                        Spec::Button { title: "Ver a animação agora", hint: "Mostra o Omeguinha no canto da tela sem precisar abrir um jogo.".into(), label: "Tocar", act: "demo", danger: false }]),
                ])
            }
            Sec::Baterias => {
                let devs = self.p.pointer("/dock/batteries").and_then(Value::as_array).cloned().unwrap_or_default();
                let names: Vec<Spec> = if devs.is_empty() {
                    vec![Spec::Text("Nenhum aparelho sem fio encontrado ainda. Ligue o fone, mouse ou controle e ele aparece aqui.".into())]
                } else {
                    devs.iter().map(|d| {
                        let s = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                        let mut sub = s("kind");
                        if let Some(l) = d.get("level").and_then(Value::as_i64) { sub += &format!(" · {l}%"); }
                        if adv { sub += &format!(" · {}", s("id")); }
                        Spec::Alias { id: s("id"), name: s("name"), sub }
                    }).collect()
                };
                ("Baterias", "Os círculos coloridos no dock mostram a bateria dos seus fones, mouses e controles sem fio.".into(), vec![
                    g(None, vec![sl("/dock/battery_slots", "Quantos aparecem no dock", Some("Os outros ficam juntos num “+N”."), "aparelhos", 1),
                        sl("/dock/low_battery", "Avisar quando a bateria baixar de", Some("O círculo fica vermelho e chega um aviso."), "%", 1),
                        t("/notify/low_battery", "Notificar bateria baixa", None)]),
                    g(Some("Dar um nome a cada aparelho"), names),
                ])
            }
            Sec::Memoria => {
                let fab: Vec<String> = [self.builtins("protected"), self.builtins("untouchable")].concat();
                let mut prot = vec![Spec::List { key: "/ram/protected", title: Some("Deixar estes programas em paz"), hint: Some("O Omega nunca tira memória deles nem os pausa. Escolha entre os programas abertos ou digite o nome."), picker: true, folder: false, exclude: fab.clone() }];
                if adv { prot.push(Spec::Disclose { id: "fab", title: "Já protegidos de fábrica (Windows, anti-cheat, chamadas de voz, overlays)", names: fab }); }
                let pol = [("p1", "Liberar memória quando um jogo abre", "Programas parados há muito tempo (um navegador esquecido, por exemplo) cedem a memória deles para o jogo ou programa pesado que acabou de abrir."),
                    ("p2", "O jogo passa na frente", "Enquanto você joga, os programas de fundo ficam em segundo lugar na hora de usar a memória."),
                    ("p3", "Avisar quando a memória estiver acabando", "Um aviso antes que o PC comece a travar por falta de memória, da RAM ou da placa de vídeo."),
                    ("p4", "Deixar tudo pronto depois do jogo", "Ao sair do jogo, os programas que cederam memória voltam a ficar rápidos antes de você abri-los."),
                    ("p5", "Modo Console", "Pausa os programas de fundo enquanto você joga (escolha quais na tela Modo Console)."),
                    ("p6", "Limpeza contínua", "Libera aos poucos, o tempo todo, a memória que os programas parados não estão usando."),
                    ("p7", "Limite para programas gulosos", "Experimental: segura a memória de programas parados que crescem demais.")];
                let mut groups = vec![g(Some("Programas que o Omega não mexe"), prot),
                    g(Some("O que o Omega faz com a memória"), pol.iter().filter(|(p, ..)| adv || *p != "p7").map(|&(p, title, hint)| Spec::Policy { p, title, hint }).collect())];
                if adv {
                    groups.push(g(Some("Ajustes finos"), vec![sl("/ram/p1_idle_min", "P1 · Programa parado há pelo menos", Some("Só libera a memória de programas sem uso há este tempo."), "min", 1),
                        sl("/ram/p6_idle_min", "P6 · Limpeza contínua: parado há pelo menos", None, "min", 1),
                        sl("/ram/p7_pct", "P7 · Fração da memória mantida", Some("O quanto da memória de um programa parado continua na RAM quando o limite é aplicado."), "%", 1),
                        sl("/ram/p7_min_mb", "P7 · Nunca abaixo de", None, "MB", 16)]));
                }
                ("Memória", "O Omega tira memória dos programas que você não está usando e entrega para o que está na sua frente, como um jogo. Não precisa mexer em nada aqui: só use a lista abaixo se algum programa ficar lento quando você volta para ele.".into(), groups)
            }
            Sec::Console => {
                let mut first = vec![Spec::Policy { p: "p5", title: "Modo Console", hint: "Pausar programas de fundo enquanto você joga." }];
                if adv { first.push(sl("/ram/console_delay_s", "Esperar o jogo carregar", Some("Tempo com o jogo na frente antes de pausar os programas (na volta de um Alt+Tab são 3 s)."), "s", 1)); }
                ("Modo Console", "Enquanto você joga, o Omega pausa programas de fundo (navegador, OneDrive, Adobe…) para o jogo ter o PC só para ele. Tudo volta sozinho quando você sai do jogo ou dá Alt+Tab. Se algo travar, Ctrl+Alt+Shift+End solta tudo na hora.".into(), vec![
                    g(None, first),
                    g(Some("Programas que podem ser pausados"), vec![Spec::Text("Toque num nome para tirá-lo da lista (riscado = não será pausado). Para pausar outro programa, adicione abaixo.".into()),
                        Spec::Freeze { names: self.builtins("freezable") },
                        Spec::List { key: "/ram/freeze_add", title: None, hint: None, picker: true, folder: false, exclude: vec![] }]),
                    g(None, vec![Spec::Button { title: "Soltar tudo agora", hint: "Se um programa ficou parado depois do jogo, isto faz todos voltarem ao normal.".into(), label: "Soltar tudo", act: "thaw", danger: true }]),
                ])
            }
            Sec::Jogos => {
                let mut rec = vec![];
                if adv { rec.push(Spec::List { key: "/games/folders", title: Some("Pastas de jogos"), hint: Some("Tudo dentro destas pastas conta como jogo, em qualquer disco. Steam, Epic, Riot, Xbox, GOG, Ubisoft, EA e qualquer pasta chamada “Games” já contam."), picker: false, folder: true, exclude: vec![] }); }
                rec.push(Spec::List { key: "/games/exes", title: Some("Um jogo não foi reconhecido?"), hint: Some("Escolha o jogo aberto na lista ou digite o nome dele. Jogos da Steam, Epic, Riot, Xbox, GOG, Ubisoft e EA já são reconhecidos."), picker: true, folder: false, exclude: vec![] });
                if adv { rec.push(Spec::List { key: "/games/not_games", title: Some("Programas que não são jogos"), hint: Some("Para apps que ficam numa pasta de jogos mas não devem ligar o modo jogo (um launcher, um editor de mods)."), picker: true, folder: false, exclude: vec![] }); }
                let mut turbo = vec![t("/turbo/enabled", "Omega Turbo (experimental)", Some("Liga sozinho quando um jogo abre: mostra mais quadros por segundo e faz a mira responder mais rápido ao mouse, sem mexer no jogo. Ele aprende cada jogo uma vez e lembra nas próximas. Some sozinho em menus e quando o jogo já está rápido.")),
                    t("/turbo/upscale", "Ampliação para PCs fracos", Some("Coloque o jogo em janela numa resolução menor (por exemplo 1280×720): ele roda bem mais rápido, e o Turbo amplia a imagem para a tela inteira com nitidez.")),
                    Spec::List { key: "/turbo/off", title: Some("Jogos sem o Turbo"), hint: Some("Ele nunca liga nestes jogos."), picker: true, folder: false, exclude: vec![] }];
                if adv { turbo.push(Spec::List { key: "/turbo/allow", title: Some("Liberar em jogos com anti-cheat"), hint: Some("Em jogos com anti-cheat (Valorant, Fortnite, Apex, CS2, Rainbow Six…) o Turbo só liga se você adicionar o jogo aqui. Ele não mexe no jogo, mas nenhum fabricante de anti-cheat confirmou que é permitido: use por sua conta."), picker: true, folder: false, exclude: vec![] }); }
                ("Jogos e desempenho", "O Omega percebe sozinho quando um jogo abre e deixa o Windows mais leve enquanto você joga.".into(), vec![
                    g(Some("Reconhecer jogos"), rec),
                    g(Some("Omega Turbo"), turbo),
                    g(Some("Enquanto você joga"), vec![Spec::Policy { p: "p8", title: "O disco atende o jogo primeiro", hint: "Navegador, launchers e downloads esperam a vez deles no disco enquanto o jogo carrega dados. Volta ao normal na hora em que você sai do jogo." },
                        t("/games/perf_mode", "Deixar o Windows mais leve durante o jogo", Some("Desliga efeitos visuais do Windows enquanto o jogo está aberto; tudo volta ao sair.")),
                        t("/games/perf_animations", "Desligar as animações das janelas e menus", None)]),
                    g(Some("Placa de vídeo (NVIDIA)"), vec![Spec::Gpu { r: "gamebar-presence", title: "Fechar um processo da Xbox que causa travadas", hint: "Medido no The Last of Us: 8% mais FPS e 35% menos travadas. Volta sozinho depois do jogo." },
                        Spec::Gpu { r: "vrr-sync", title: "Imagem sem rasgos em monitores G-Sync / FreeSync", hint: "Se o seu monitor suporta, ajusta a placa de vídeo para a imagem não rasgar nem atrasar. Dá para desfazer a qualquer momento." }]),
                ])
            }
            Sec::Audio => {
                let outs = self.p.pointer("/dock/outputs").and_then(Value::as_array).cloned().unwrap_or_default();
                let out_name = |id: &str| outs.iter().find(|o| o.get("id").and_then(Value::as_str) == Some(id)).and_then(|o| o.get("name")?.as_str().map(String::from))
                    .unwrap_or_else(|| format!("saída {}", id.chars().rev().skip(1).take(5).collect::<String>().chars().rev().collect::<String>()));
                let habits = self.p.get("habits").and_then(Value::as_array).cloned().unwrap_or_default();
                let rows: Vec<Spec> = if habits.is_empty() { vec![Spec::Text("Nada aprendido ainda.".into())] } else {
                    habits.iter().enumerate().map(|(i, h)| Spec::Habit { i, app: h.get(0).and_then(Value::as_str).unwrap_or("").into(), out: out_name(h.get(1).and_then(Value::as_str).unwrap_or("")), n: h.get(2).and_then(Value::as_i64).unwrap_or(0) }).collect()
                };
                ("Áudio", "Se você sempre usa o fone no jogo e a caixa de som no Spotify, o Omega aprende e passa a trocar sozinho. Aqui você vê o que ele aprendeu e apaga o que não quiser.".into(), vec![
                    g(None, vec![t("/audio/habits", "Trocar o som sozinho", Some("Depois de ver você escolher a mesma saída 3 vezes num programa, o Omega passa a trocar sozinho quando ele vem para a frente."))]),
                    g(Some("O que ele aprendeu"), rows),
                ])
            }
            Sec::Avisos => ("Notificações", "Os avisos que o Omega mostra como notificações do Windows.".into(), vec![g(None, vec![
                t("/notify/engine_alerts", "Avisos de memória e da placa de vídeo", Some("Memória quase cheia, placa de vídeo no limite, driver atualizado…")),
                t("/notify/low_battery", "Bateria baixa", Some("Quando um fone, mouse ou controle está quase descarregando.")),
                t("/notify/updates", "Atualizações do Omega", Some("Quando uma versão nova é instalada."))])]),
            Sec::Sobre => ("Sobre e restaurar", "Versão, atualizações e como voltar atrás. Suas escolhas ficam salvas em %USERPROFILE%\\.omega.".into(), vec![
                g(Some("Atualizações"), vec![t("/updates/auto", "Atualizar automaticamente", Some("Procura uma versão nova no GitHub ao ligar o PC e a cada 6 horas, e instala sozinho.")),
                    Spec::Button { title: "Versão", hint: self.version_text(), label: "Verificar agora", act: "update", danger: false }]),
                g(None, vec![Spec::Button { title: "Painel ao vivo", hint: "Gráficos do que o Omega está fazendo agora com a memória e nos seus jogos.".into(), label: "Abrir", act: "live", danger: false },
                    Spec::Button { title: "Restaurar os padrões", hint: "Volta os ajustes do dock, das baterias e dos jogos ao padrão. Os interruptores de memória e da placa de vídeo e o que o Omega aprendeu do som ficam como estão.".into(), label: "Restaurar", act: "defaults", danger: true },
                    Spec::Button { title: "Desinstalar o Omega-Win", hint: "Abre o desinstalador: o dock sai, a barra do Windows volta e tudo o que o Omega mudou é desfeito. Ele pergunta antes de remover qualquer coisa.".into(), label: "Desinstalar…", act: "uninstall", danger: true }]),
            ]),
            _ => self.spec_win(sec),
        }
    }
}

impl Dock {
    // ---------- opening and closing ----------

    /// From the Start panel's gear or "Personalizar o Omega…": the panel turns into the Ajustes (opening it first if
    /// needed), on `sec` (the list unless a screen is named).
    pub(super) fn ajustes_open(&mut self, sec: Sec) {
        if self.launcher.as_ref().is_none_or(|lc| lc.t.to != 1.0) { self.toggle_launcher(); }
        let root = if sec.windows() { Sec::WRoot } else { Sec::Root };
        // the other world open: it goes, this one comes
        if self.ajustes.as_ref().is_some_and(|a| a.stack.first().map(|sc| sc.sec) != Some(root)) {
            if let (Some(a), Some(lc)) = (self.ajustes.take(), &self.launcher) { let _ = lc.root.Children().map(|ch| ch.Remove(&a.root)); }
        }
        if self.ajustes.is_none() {
            match self.ajustes_build(root) {
                Ok(a) => self.ajustes = Some(a),
                Err(e) => { log(&format!("ajustes: {e}")); return; }
            }
            self.send(if root == Sec::WRoot { "winstate" } else { "prefsget" });
        }
        if let Some(a) = &mut self.ajustes {
            a.t.tune(MODE);
            a.t.set(1.0, false);
            if sec != root { a.pending = Some(sec); }
        }
        self.kick();
        self.last = Instant::now();
    }

    /// Back to the apps (from the list's back button / Esc): the Ajustes slide away to the right.
    fn ajustes_leave(&mut self) {
        if let Some(a) = &mut self.ajustes { a.t.tune(MODE); a.t.set(0.0, false); a.focus = None; }
        self.kick();
    }

    /// WM_AJUSTES: from outside the dock (the installer)
    pub fn open_ajustes(&mut self) {
        unsafe { let _ = SetForegroundWindow(self.hwnd); }
        self.reveal_now();
        self.ajustes_open(Sec::Root);
    }

    pub(super) fn ajustes_active(&self) -> bool { self.ajustes.as_ref().is_some_and(|a| a.t.to == 1.0) }

    fn ajustes_build(&mut self, first: Sec) -> Result<Ajustes> {
        let (s, c) = (self.s, self.c.clone());
        let Some(lc) = &self.launcher else { return Err(Error::from(E_FAIL)) };
        let (w, h) = (lc.rect.2, lc.rect.3);
        let root = c.CreateContainerVisual()?;
        root.SetSize(v2(w, h))?; // the panel only: the dock's row under it stays visible
        material(&c, &root)?;
        lc.root.Children()?.InsertAtTop(&root)?;
        let nav = c.CreateContainerVisual()?;
        nav.SetSize(v2(w, NAV_H * s))?;
        let (back, back_icon, title, status) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        for v in [&back, &back_icon, &title, &status] { nav.Children()?.InsertAtTop(v)?; }
        if let Some(b) = self.svg("chevron-left", 18.0, BLUE) { back_icon.SetBrush(&b)?; back_icon.SetSize(v2(18.0 * s, 18.0 * s))?; back_icon.SetOffset(v3(12.0 * s, (NAV_H - 18.0) / 2.0 * s))?; }
        let line = c.CreateSpriteVisual()?;
        solid(&c, &line, SEP, w, 1.0, 0.0)?;
        line.SetOffset(v3(0.0, NAV_H * s - 1.0))?;
        nav.Children()?.InsertAtTop(&line)?;
        root.Children()?.InsertAtTop(&nav)?;
        let adv = adv_file().exists();
        let mut a = Ajustes {
            root, nav, back, title, status, stack: vec![], leaving: vec![], t: Spring::new(MODE, 0.001), p: Value::Null, running: vec![], update: Value::Null,
            adv, focus: None, picker: None, open: HashSet::new(), drag: None, w, h, pending: None,
            status_text: if first.windows() { String::new() } else { "Carregando…".into() }, win: Value::Null,
        };
        let first = self.build_screen(&mut a, first, true)?;
        a.stack.push(first);
        self.nav_text(&mut a)?;
        Ok(a)
    }

    // ---------- data ----------

    /// omega-ram answered: the screens are rebuilt with the real values (where they were).
    pub(super) fn ajustes_data(&mut self, prefs: String, state: String, update: String) {
        let Some(mut a) = self.ajustes.take() else { return };
        if let Ok(p) = serde_json::from_str::<Value>(&prefs) { a.p = p; a.status_text = "Tudo salvo".into(); } else { a.status_text = "O motor de memória não respondeu".into(); }
        a.update = serde_json::from_str(&update).unwrap_or(Value::Null);
        if let Ok(st) = serde_json::from_str::<Value>(&state) {
            let mut r: Vec<(String, f64, String)> = st.get("groups").and_then(Value::as_array).map(|g| g.iter().filter_map(|x| {
                let name = x.get("name")?.as_str()?.to_string();
                let kind = x.get("kind").and_then(Value::as_str).unwrap_or("").to_string();
                (kind != "sistema" && !name.is_empty()).then(|| (name, x.get("private").and_then(Value::as_f64).unwrap_or(0.0), kind))
            }).collect()).unwrap_or_default();
            r.sort_by(|x, y| y.1.total_cmp(&x.1));
            a.running = r;
        }
        let _ = self.rebuild_all(&mut a);
        if let Some(sec) = a.pending.take() { let _ = self.push(&mut a, sec); }
        let _ = self.nav_text(&mut a);
        self.ajustes = Some(a);
        self.kick();
    }

    /// The agent read Windows' own settings: the Configurações show them.
    pub(super) fn ajustes_win(&mut self, state: String) {
        let Some(mut a) = self.ajustes.take() else { return };
        if let (Ok(Value::Object(st)), Some(m)) = (serde_json::from_str::<Value>(&state), a.win.as_object_mut()) { for (k, v) in st { m.insert(k, v); } }
        else if let Ok(v) = serde_json::from_str::<Value>(&state) { a.win = v; }
        if a.stack.first().is_some_and(|sc| sc.sec.windows()) {
            let _ = self.rebuild_all(&mut a);
            if let Some(sec) = a.pending.take() { let _ = self.push(&mut a, sec); }
        }
        self.ajustes = Some(a);
        self.kick();
    }

    /// What the Windows screens show: the agent's last reading, with what the dock itself knows now (sound, light,
    /// network, devices).
    fn win_snapshot(&self, agent: &Value) -> Value {
        let mut m = agent.as_object().cloned().unwrap_or_default();
        m.insert("brightness".into(), json!(self.bright));
        m.insert("volume".into(), json!(self.vol.map(|v| v.0)));
        m.insert("muted".into(), json!(self.vol.map(|v| v.1)));
        m.insert("outputs".into(), Value::Array(self.outputs.iter().map(|o| json!({"id": o.id, "name": o.name})).collect()));
        m.insert("output".into(), json!(self.audio.as_ref().map(|a| a.default_id.clone())));
        m.insert("devices".into(), Value::Array(self.devices.iter().filter(|d| d.online).map(|d| json!({"name": d.name, "level": d.level})).collect()));
        let net = match &self.net { net::Net::Wifi(_, ssid) => format!("Conectado a {ssid} (Wi-Fi)"), net::Net::Ethernet(n) => format!("Conectado por cabo ({n})"), net::Net::Off => "Sem conexão".into(), n => n.tip() };
        m.insert("net".into(), json!(net));
        Value::Object(m)
    }

    /// A Windows slider moved: brightness through the agent (as the dock's own wheel does, a step at most every 60 ms),
    /// volume at once.
    fn win_slider(&mut self, what: &str, v: i64) {
        match what {
            "brightness" => { self.bright = Some(v as u8); self.bright_at = Instant::now(); unsafe { SetTimer(self.hwnd, T_BRIGHT, 60, None); } }
            "volume" => { if let Some(au) = &self.audio { au.set_volume(v as u8); } }
            _ => {}
        }
    }

    /// A write came back.
    pub(super) fn ajustes_saved(&mut self, what: &str, ok: bool) {
        let Some(mut a) = self.ajustes.take() else { return };
        a.status_text = if ok { "Salvo".into() } else { "Não foi possível salvar".into() };
        if ok && what == "defaults" { self.send("prefsget"); }
        if ok && what == "update" { a.status_text = "Procurando atualizações…".into(); }
        let _ = self.nav_text(&mut a);
        self.ajustes = Some(a);
    }

    fn save_values(&mut self) {
        let Some(a) = &mut self.ajustes else { return };
        a.status_text = "Salvando…".into();
        unsafe { SetTimer(self.hwnd, T_AJ_SAVE, 350, None); }
        let mut a = self.ajustes.take().unwrap();
        let _ = self.nav_text(&mut a);
        self.ajustes = Some(a);
    }
    /// the save timer: every value at once (absent keys go back to their default, as the page did)
    pub(super) fn ajustes_flush(&mut self) {
        unsafe { let _ = KillTimer(self.hwnd, T_AJ_SAVE); }
        let Some(a) = &self.ajustes else { return };
        let body = json!({ "values": a.p.get("values").cloned().unwrap_or(json!({})) }).to_string();
        self.send(&format!("prefspost prefs /api/prefs\n{body}"));
    }
    fn post(&mut self, what: &str, path: &str, body: &str) { self.send(&format!("prefspost {what} {path}\n{body}")); }

    // ---------- building screens ----------

    fn label(&self, text: &str, size: f32, bold: bool, color: Rgba, w: f32) -> Result<(SpriteVisual, f32)> {
        let s = self.s;
        let h = (size * 1.45 * s).ceil();
        let sp = self.c.CreateSpriteVisual()?;
        sp.SetBrush(&self.gfx.text_brush(&self.c, w.max(1.0).ceil() as u32, h as u32, s, -1, &[Line { text, size, bold, color, top: 0.0 }])?)?;
        sp.SetSize(v2(w.max(1.0).ceil(), h))?;
        Ok((sp, h))
    }
    fn para(&self, text: &str, size: f32, color: Rgba, w: f32) -> Result<(SpriteVisual, f32)> {
        let sp = self.c.CreateSpriteVisual()?;
        let (b, h) = self.gfx.wrapped(&self.c, w, self.s, text, size, false, color)?;
        sp.SetBrush(&b)?;
        sp.SetSize(v2(w.ceil(), h))?;
        Ok((sp, h))
    }

    /// One screen, laid out from its spec. `top`: the list (it sits in place); others start off to the right.
    fn build_screen(&mut self, a: &mut Ajustes, sec: Sec, top: bool) -> Result<Screen> {
        let (s, c) = (self.s, self.c.clone());
        let (w, h) = (a.w, a.h);
        if sec.windows() { a.win = self.win_snapshot(&a.win); }
        let (title, lead, groups) = a.spec(sec);
        let vis = c.CreateContainerVisual()?;
        vis.SetSize(v2(w, h - NAV_H * s))?;
        vis.SetOffset(v3(0.0, NAV_H * s))?;
        vis.SetClip(&c.CreateInsetClip()?)?;
        material(&c, &vis)?;
        let content = c.CreateContainerVisual()?;
        vis.Children()?.InsertAtTop(&content)?;
        let hl = c.CreateSpriteVisual()?;
        hl.SetOpacity(0.0)?;
        content.Children()?.InsertAtTop(&hl)?;
        let add = Put(&content);
        let mut sc = Screen { sec, title, vis: vis.clone(), content: content.clone(), hl, hits: vec![], switches: vec![], slides: vec![], inputs: vec![],
            x: Spring::new(PUSH, 0.001), scroll: Spring::new(SCROLLING, 0.2 * s), max_scroll: 0.0 };
        sc.x.set(if top { 0.0 } else { 1.0 }, true);
        let (cx, cw) = (SIDE * s, w - 2.0 * SIDE * s);
        let tw = cw - 2.0 * PADX * s;
        let mut y = 14.0 * s;
        // the screen's big title and its explanation (the page's section heading and lead)
        let (t1, th) = self.label(title, 25.0, true, TEXT, cw)?;
        add.at(&t1, cx + 4.0 * s, y)?;
        y += th + 2.0 * s;
        let (t2, lh) = self.para(&lead, 13.0, TEXT2, cw - 8.0 * s)?;
        add.at(&t2, cx + 4.0 * s, y)?;
        y += lh + 16.0 * s;
        for g in &groups {
            if let Some(hd) = g.head {
                let (l, lh) = self.label(&hd.to_uppercase(), 11.5, true, gfx::TEXT3, cw)?;
                add.at(&l, cx + PADX * s, y)?;
                y += lh + 4.0 * s;
            }
            let card = c.CreateSpriteVisual()?;
            add.at(&card, cx, y)?;
            let top_y = y;
            for (ri, row) in g.rows.iter().enumerate() {
                if ri > 0 {
                    let sep = c.CreateSpriteVisual()?;
                    solid(&c, &sep, SEP, cw - PADX * s, 1.0, 0.0)?;
                    add.at(&sep, cx + PADX * s, y)?;
                }
                y = self.build_row(a, &mut sc, row, cx, cw, tw, y, &add)?;
            }
            solid(&c, &card, CARD, cw, (y - top_y).max(1.0), 14.0 * s)?;
            y += 22.0 * s;
        }
        sc.max_scroll = (y - (h - NAV_H * s)).max(0.0);
        a.root.Children()?.InsertBelow(&vis, &a.nav)?;
        Ok(sc)
    }

    /// One row at `y`; returns where the next starts.
    #[allow(clippy::too_many_arguments)]
    fn build_row(&mut self, a: &Ajustes, sc: &mut Screen, row: &Spec, cx: f32, cw: f32, tw: f32, y: f32, add: &Put) -> Result<f32> {
        let (s, c) = (self.s, self.c.clone());
        let pad = PADX * s;
        // title + wrapped hint on the left, `right` px kept for a control; returns the text block's height
        let text_block = |me: &Self, title: &str, hint: Option<&str>, right: f32, top: f32| -> Result<f32> {
            let w = tw - right;
            let (t, th) = me.label(title, 14.0, true, TEXT, w)?;
            add.at(&t, cx + pad, top)?;
            let mut hh = th;
            if let Some(hn) = hint.filter(|h| !h.is_empty()) {
                let (p, ph) = me.para(hn, 12.5, TEXT2, w)?;
                add.at(&p, cx + pad, top + th)?;
                hh += ph;
            }
            Ok(hh)
        };
        let switch_at = |sc: &mut Screen, on: bool, hit: Hit, yy: f32, rh: f32| -> Result<()> {
            let (sx, sy) = (cx + cw - pad - SW_W * s, yy + (rh - SW_H * s) / 2.0);
            let off = c.CreateSpriteVisual()?;
            solid(&c, &off, OFF, SW_W * s, SW_H * s, SW_H * s / 2.0)?;
            add.at(&off, sx, sy)?;
            let onv = c.CreateSpriteVisual()?;
            solid(&c, &onv, ON, SW_W * s, SW_H * s, SW_H * s / 2.0)?;
            add.at(&onv, sx, sy)?;
            let knob = c.CreateSpriteVisual()?;
            solid(&c, &knob, Rgba(255, 255, 255, 1.0), (SW_H - 4.0) * s, (SW_H - 4.0) * s, (SW_H - 4.0) * s / 2.0)?;
            add.at(&knob, sx + 2.0 * s, sy + 2.0 * s)?;
            let mut t = Spring::new(KNOB, 0.002);
            t.set(if on { 1.0 } else { 0.0 }, true);
            onv.SetOpacity(t.x)?;
            knob.SetOffset(v3(sx + 2.0 * s + t.x * (SW_W - SW_H) * s, sy + 2.0 * s))?;
            sc.hits.push(((cx, yy, cw, rh), hit.clone()));
            sc.switches.push(Switch { on: onv, knob, x: sx, t, hit });
            Ok(())
        };
        let button_at = |me: &mut Self, sc: &mut Screen, label: &str, danger: bool, hit: Hit, yy: f32, rh: f32| -> Result<f32> {
            let lw = me.gfx.measure(label, 13.0 * s, true) + 24.0 * s;
            let (bx, by, bh) = (cx + cw - pad - lw, yy + (rh - 30.0 * s) / 2.0, 30.0 * s);
            let bg = c.CreateSpriteVisual()?;
            solid(&c, &bg, Rgba(255, 255, 255, 0.1), lw, bh, bh / 2.0)?;
            add.at(&bg, bx, by)?;
            let (t, th) = me.label(label, 13.0, true, if danger { RED } else { BLUE }, lw)?;
            add.at(&t, bx + 12.0 * s, by + (bh - th) / 2.0)?;
            sc.hits.push(((bx, by, lw, bh), hit));
            Ok(lw)
        };
        let vpad = 11.0 * s;
        Ok(match row {
            Spec::Nav { sec, title, icon, color, sub } => {
                let rh = ROW_MIN * s;
                let tile = c.CreateSpriteVisual()?;
                solid(&c, &tile, *color, 30.0 * s, 30.0 * s, 8.0 * s)?;
                add.at(&tile, cx + pad, y + (rh - 30.0 * s) / 2.0)?;
                if let Some(b) = self.svg(icon, 18.0, Rgba(255, 255, 255, 1.0)) {
                    let ic = c.CreateSpriteVisual()?;
                    ic.SetBrush(&b)?;
                    ic.SetSize(v2(18.0 * s, 18.0 * s))?;
                    add.at(&ic, cx + pad + 6.0 * s, y + (rh - 18.0 * s) / 2.0)?;
                }
                let (t, th) = self.label(title, 14.5, false, TEXT, tw - 160.0 * s)?;
                add.at(&t, cx + pad + 42.0 * s, y + (rh - th) / 2.0)?;
                if !sub.is_empty() {
                    let sw = self.gfx.measure(sub, 13.0 * s, false) + 2.0 * s;
                    let (st, sh) = self.label(sub, 13.0, false, TEXT2, sw)?;
                    add.at(&st, cx + cw - pad - 20.0 * s - sw, y + (rh - sh) / 2.0)?;
                }
                if let Some(b) = self.svg("chevron", 14.0, gfx::TEXT3) {
                    let ch = c.CreateSpriteVisual()?;
                    ch.SetBrush(&b)?;
                    ch.SetSize(v2(14.0 * s, 14.0 * s))?;
                    add.at(&ch, cx + cw - pad - 14.0 * s, y + (rh - 14.0 * s) / 2.0)?;
                }
                sc.hits.push(((cx, y, cw, rh), Hit::Nav(*sec)));
                y + rh
            }
            Spec::Toggle { key, title, hint } => {
                let th = text_block(self, title, *hint, SW_W * s + 16.0 * s, y + vpad)?;
                let rh = (th + 2.0 * vpad).max(ROW_MIN * s);
                switch_at(sc, a.b(key), Hit::Toggle(key), y, rh)?;
                y + rh
            }
            Spec::Policy { p, title, hint } => {
                let title = if a.adv { format!("{} · {title}", p.to_uppercase()) } else { title.to_string() };
                let th = text_block(self, &title, Some(hint), SW_W * s + 16.0 * s, y + vpad)?;
                let rh = (th + 2.0 * vpad).max(ROW_MIN * s);
                switch_at(sc, a.pol(p), Hit::Policy(p), y, rh)?;
                y + rh
            }
            Spec::Gpu { r, title, hint } => {
                let th = text_block(self, title, Some(hint), SW_W * s + 16.0 * s, y + vpad)?;
                let rh = (th + 2.0 * vpad).max(ROW_MIN * s);
                switch_at(sc, a.gpu(r), Hit::Gpu(r), y, rh)?;
                y + rh
            }
            Spec::Adv => {
                let th = text_block(self, "Mostrar opções avançadas", Some("Ajustes finos para quem quer mexer em tudo."), SW_W * s + 16.0 * s, y + vpad)?;
                let rh = (th + 2.0 * vpad).max(ROW_MIN * s);
                switch_at(sc, a.adv, Hit::Adv, y, rh)?;
                y + rh
            }
            Spec::Slider { key, title, hint, unit, step } => {
                let th = text_block(self, title, *hint, 0.0, y + vpad)?;
                let (lo, hi) = if key.starts_with('#') { (0, 100) } else { a.limits(key) };
                let v = if key.starts_with('#') { a.win.get(&key[1..]).and_then(Value::as_i64).unwrap_or(0) } else { a.i(key) }.clamp(lo, hi);
                let lw = 84.0 * s;
                let (x0, x1, ty) = (cx + pad + 11.0 * s, cx + cw - pad - lw - 11.0 * s, y + vpad + th + 16.0 * s);
                let track = c.CreateSpriteVisual()?;
                solid(&c, &track, Rgba(255, 255, 255, 0.16), x1 - x0 + 22.0 * s, 4.0 * s, 2.0 * s)?;
                add.at(&track, x0 - 11.0 * s, ty - 2.0 * s)?;
                let fill = c.CreateSpriteVisual()?;
                add.at(&fill, x0 - 11.0 * s, ty - 2.0 * s)?;
                let thumb = c.CreateSpriteVisual()?;
                solid(&c, &thumb, Rgba(255, 255, 255, 1.0), 22.0 * s, 22.0 * s, 11.0 * s)?;
                add.at(&thumb, x0, ty - 11.0 * s)?;
                let label = c.CreateSpriteVisual()?;
                add.at(&label, x1 + 18.0 * s, ty - 10.0 * s)?;
                let i = sc.slides.len();
                sc.slides.push(Slide { key, fill, thumb, label, x0, x1, y: ty, lo, hi, step: *step, unit, lw });
                self.slide_draw(sc, i, v)?;
                sc.hits.push(((cx, ty - 16.0 * s, cw - lw, 32.0 * s), Hit::Slider(i)));
                ty + 22.0 * s
            }
            Spec::List { key, title, hint, picker, folder, exclude } => {
                let mut yy = y + vpad;
                if let Some(t) = title { yy += text_block(self, t, *hint, 0.0, yy)? + 8.0 * s; }
                // the names, as chips that wrap; × takes one away
                let list = a.list(key);
                let (mut x, maxx) = (cx + pad, cx + cw - pad);
                if list.is_empty() {
                    let (e, eh) = self.label("Nenhum ainda.", 12.5, false, gfx::TEXT3, 200.0 * s)?;
                    add.at(&e, x, yy)?;
                    yy += eh + 6.0 * s;
                } else {
                    let ch = 28.0 * s;
                    for n in &list {
                        let w = self.gfx.measure(n, 12.5 * s, false) + 40.0 * s;
                        if x + w > maxx && x > cx + pad { x = cx + pad; yy += ch + 6.0 * s; }
                        let bg = c.CreateSpriteVisual()?;
                        solid(&c, &bg, WASH, w, ch, ch / 2.0)?;
                        add.at(&bg, x, yy)?;
                        let (t, th) = self.label(n, 12.5, false, Rgba(143, 188, 255, 1.0), w - 30.0 * s)?;
                        add.at(&t, x + 11.0 * s, yy + (ch - th) / 2.0)?;
                        let (xx, xh) = self.label("×", 15.0, false, Rgba(143, 188, 255, 0.85), 14.0 * s)?;
                        add.at(&xx, x + w - 22.0 * s, yy + (ch - xh) / 2.0 - 1.0 * s)?;
                        sc.hits.push(((x + w - 28.0 * s, yy, 28.0 * s, ch), Hit::ChipX(key, n.clone())));
                        x += w + 6.0 * s;
                    }
                    yy += ch + 10.0 * s;
                }
                // a box to type a name (or folder) in, Add, and the open apps to pick from
                let fh = 32.0 * s;
                let bw = if *picker { 130.0 * s } else { 0.0 };
                let addw = 92.0 * s;
                let fw = cw - 2.0 * pad - addw - bw - (if *picker { 16.0 } else { 8.0 }) * s;
                let field = Field::List(key);
                let fx = cx + pad;
                let fbg = c.CreateSpriteVisual()?;
                solid(&c, &fbg, Rgba(255, 255, 255, 0.08), fw, fh, 9.0 * s)?;
                add.at(&fbg, fx, yy)?;
                let text = c.CreateSpriteVisual()?;
                add.at(&text, fx + 10.0 * s, yy + 6.0 * s)?;
                let caret = c.CreateSpriteVisual()?;
                solid(&c, &caret, BLUE, 2.0 * s, 18.0 * s, 1.0 * s)?;
                caret.SetOpacity(0.0)?;
                add.at(&caret, fx + 10.0 * s, yy + 7.0 * s)?;
                let placeholder = if *folder { "ex.: D:\\Jogos".to_string() } else { "nome do programa, sem .exe".to_string() };
                sc.inputs.push(Input { field: field.clone(), text, caret, x: fx + 10.0 * s, y: yy + 6.0 * s, w: fw - 20.0 * s, placeholder });
                let ii = sc.inputs.len() - 1;
                self.input_draw(a, sc, ii)?;
                sc.hits.push(((fx, yy, fw, fh), Hit::Focus(field.clone())));
                let mut bx = fx + fw + 8.0 * s;
                for (lab, hit, w) in [("Adicionar", Hit::Add(field), addw)].into_iter().chain(picker.then_some(("Abertos agora", Hit::Picker(key), bw))) {
                    let bg = c.CreateSpriteVisual()?;
                    solid(&c, &bg, if matches!(hit, Hit::Add(_)) { BLUE } else { Rgba(255, 255, 255, 0.1) }, w, fh, 9.0 * s)?;
                    add.at(&bg, bx, yy)?;
                    let tw = self.gfx.measure(lab, 13.0 * s, true);
                    let (t, th) = self.label(lab, 13.0, true, TEXT, tw + 2.0 * s)?;
                    add.at(&t, bx + (w - tw) / 2.0, yy + (fh - th) / 2.0)?;
                    sc.hits.push(((bx, yy, w, fh), hit));
                    bx += w + 8.0 * s;
                }
                yy += fh + 10.0 * s;
                // the picker, open under the box: the open apps, biggest first
                if a.picker == Some(*key) {
                    let shown: Vec<&(String, f64, String)> = a.running.iter().filter(|(n, ..)| { let n = n.to_lowercase(); !list.contains(&n) && !exclude.contains(&n) }).take(14).collect();
                    if shown.is_empty() {
                        let (e, eh) = self.label("Nenhum outro programa aberto.", 12.5, false, gfx::TEXT3, 260.0 * s)?;
                        add.at(&e, cx + pad, yy)?;
                        yy += eh + 8.0 * s;
                    }
                    for (n, mbytes, kind) in shown {
                        let rh = 30.0 * s;
                        let bg = c.CreateSpriteVisual()?;
                        solid(&c, &bg, Rgba(255, 255, 255, 0.05), cw - 2.0 * pad, rh - 2.0 * s, 8.0 * s)?;
                        add.at(&bg, cx + pad, yy)?;
                        let text = format!("{n}  ·  {} MB  ·  {kind}", (mbytes / 1_048_576.0).round());
                        let (t, th) = self.label(&text, 12.5, false, TEXT, cw - 4.0 * pad)?;
                        add.at(&t, cx + pad + 10.0 * s, yy + (rh - 2.0 * s - th) / 2.0)?;
                        sc.hits.push(((cx + pad, yy, cw - 2.0 * pad, rh - 2.0 * s), Hit::Pick(key, n.clone())));
                        yy += rh;
                    }
                    yy += 6.0 * s;
                }
                yy + 2.0 * s
            }
            Spec::Disclose { id, title, names } => {
                let open = a.open.contains(id);
                let mut yy = y + vpad;
                let (t, th) = self.label(&format!("{} {title}", if open { "▾" } else { "▸" }), 13.0, false, TEXT2, tw)?;
                add.at(&t, cx + pad, yy)?;
                sc.hits.push(((cx, y, cw, th + 2.0 * vpad), Hit::Disclose(id)));
                yy += th + 8.0 * s;
                if open {
                    let (mut x, maxx, ch) = (cx + pad, cx + cw - pad, 26.0 * s);
                    for n in names {
                        let w = self.gfx.measure(n, 12.0 * s, false) + 22.0 * s;
                        if x + w > maxx && x > cx + pad { x = cx + pad; yy += ch + 6.0 * s; }
                        let bg = c.CreateSpriteVisual()?;
                        solid(&c, &bg, Rgba(255, 255, 255, 0.07), w, ch, ch / 2.0)?;
                        add.at(&bg, x, yy)?;
                        let (l, lh) = self.label(n, 12.0, false, TEXT2, w - 18.0 * s)?;
                        add.at(&l, x + 11.0 * s, yy + (ch - lh) / 2.0)?;
                        x += w + 6.0 * s;
                    }
                    yy += ch + 8.0 * s;
                }
                yy + 2.0 * s
            }
            Spec::Freeze { names } => {
                let off = a.list("/ram/freeze_remove");
                let (mut x, maxx, ch) = (cx + pad, cx + cw - pad, 28.0 * s);
                let mut yy = y + 8.0 * s;
                for n in names {
                    let out = off.contains(n);
                    let w = self.gfx.measure(n, 12.5 * s, false) + 24.0 * s;
                    if x + w > maxx && x > cx + pad { x = cx + pad; yy += ch + 6.0 * s; }
                    let bg = c.CreateSpriteVisual()?;
                    solid(&c, &bg, if out { Rgba(255, 255, 255, 0.04) } else { WASH }, w, ch, ch / 2.0)?;
                    add.at(&bg, x, yy)?;
                    let (l, lh) = self.label(n, 12.5, false, if out { gfx::TEXT3 } else { Rgba(143, 188, 255, 1.0) }, w - 20.0 * s)?;
                    add.at(&l, x + 12.0 * s, yy + (ch - lh) / 2.0)?;
                    if out {
                        let strike = c.CreateSpriteVisual()?;
                        solid(&c, &strike, gfx::TEXT3, w - 22.0 * s, 1.0 * s, 0.0)?;
                        add.at(&strike, x + 11.0 * s, yy + ch / 2.0)?;
                    }
                    sc.hits.push(((x, yy, w, ch), Hit::Freeze(n.clone())));
                    x += w + 6.0 * s;
                }
                yy + ch + 10.0 * s
            }
            Spec::Alias { id, name, sub } => {
                let fw = 190.0 * s;
                let th = text_block(self, name, Some(sub), fw + 16.0 * s, y + vpad)?;
                let rh = (th + 2.0 * vpad).max(ROW_MIN * s);
                let (fx, fy, fh) = (cx + cw - pad - fw, y + (rh - 32.0 * s) / 2.0, 32.0 * s);
                let fbg = c.CreateSpriteVisual()?;
                solid(&c, &fbg, Rgba(255, 255, 255, 0.08), fw, fh, 9.0 * s)?;
                add.at(&fbg, fx, fy)?;
                let text = c.CreateSpriteVisual()?;
                add.at(&text, fx + 10.0 * s, fy + 6.0 * s)?;
                let caret = c.CreateSpriteVisual()?;
                solid(&c, &caret, BLUE, 2.0 * s, 18.0 * s, 1.0 * s)?;
                caret.SetOpacity(0.0)?;
                add.at(&caret, fx + 10.0 * s, fy + 7.0 * s)?;
                let field = Field::Alias(id.clone());
                sc.inputs.push(Input { field: field.clone(), text, caret, x: fx + 10.0 * s, y: fy + 6.0 * s, w: fw - 20.0 * s, placeholder: name.clone() });
                let ii = sc.inputs.len() - 1;
                self.input_draw(a, sc, ii)?;
                sc.hits.push(((fx, fy, fw, fh), Hit::Focus(field)));
                y + rh
            }
            Spec::Habit { i, app, out, n } => {
                let rh = ROW_MIN * s + 6.0 * s;
                let bw = button_at(self, sc, "Esquecer", true, Hit::Forget(*i), y, rh)?;
                text_block(self, app, Some(&format!("Sai no {out} · {n} {}", if *n == 1 { "vez" } else { "vezes" })), bw + 16.0 * s, y + 8.0 * s)?;
                y + rh
            }
            Spec::Button { title, hint, label, act, danger } => {
                let lw = self.gfx.measure(label, 13.0 * s, true) + 24.0 * s;
                let th = text_block(self, title, Some(hint), lw + 16.0 * s, y + vpad)?;
                let rh = (th + 2.0 * vpad).max(ROW_MIN * s);
                button_at(self, sc, label, *danger, Hit::Act(act), y, rh)?;
                y + rh
            }
            Spec::Profiles => {
                let on = a.profile_on();
                let (gap, n) = (10.0 * s, 3.0);
                let pw = (cw - 2.0 * pad - gap * (n - 1.0)) / n;
                let mut hmax: f32 = 0.0;
                let mut cards = vec![];
                for (i, (_, title, tag, text)) in PROFILES.iter().enumerate() {
                    let (p, ph) = self.para(text, 12.0, TEXT2, pw - 24.0 * s)?;
                    hmax = hmax.max(ph);
                    cards.push((i, *title, *tag, p, ph));
                }
                let ch = hmax + 84.0 * s;
                let yy = y + 12.0 * s;
                for (i, title, tag, p, _) in cards {
                    let x = cx + pad + i as f32 * (pw + gap);
                    let sel = on == Some(i);
                    if sel {
                        let ring = c.CreateSpriteVisual()?;
                        solid(&c, &ring, BLUE, pw + 4.0 * s, ch + 4.0 * s, 16.0 * s)?;
                        add.at(&ring, x - 2.0 * s, yy - 2.0 * s)?;
                    }
                    let bg = c.CreateSpriteVisual()?;
                    solid(&c, &bg, Rgba(44, 44, 48, 1.0), pw, ch, 14.0 * s)?;
                    add.at(&bg, x, yy)?;
                    let (t, th) = self.label(title, 14.5, true, TEXT, pw - 24.0 * s)?;
                    add.at(&t, x + 12.0 * s, yy + 12.0 * s)?;
                    let mut ty = yy + 12.0 * s + th;
                    if let Some(tag) = tag {
                        let (tg, tgh) = self.label(&tag.to_uppercase(), 10.5, true, ON, pw - 24.0 * s)?;
                        add.at(&tg, x + 12.0 * s, ty)?;
                        ty += tgh;
                    }
                    add.at(&p, x + 12.0 * s, ty + 4.0 * s)?;
                    if sel {
                        let (u, _) = self.label("✓ Em uso", 12.0, true, Rgba(143, 188, 255, 1.0), pw - 24.0 * s)?;
                        add.at(&u, x + 12.0 * s, yy + ch - 26.0 * s)?;
                    }
                    sc.hits.push(((x, yy, pw, ch), Hit::Profile(i)));
                }
                yy + ch + 14.0 * s
            }
            Spec::Link { title, hint, uri } => {
                let th = text_block(self, title, *hint, 30.0 * s, y + vpad)?;
                let rh = (th + 2.0 * vpad).max(ROW_MIN * s);
                if let Some(b) = self.svg("chevron", 14.0, gfx::TEXT3) {
                    let ch = c.CreateSpriteVisual()?;
                    ch.SetBrush(&b)?;
                    ch.SetSize(v2(14.0 * s, 14.0 * s))?;
                    add.at(&ch, cx + cw - pad - 14.0 * s, y + (rh - 14.0 * s) / 2.0)?;
                }
                sc.hits.push(((cx, y, cw, rh), Hit::Uri(uri)));
                y + rh
            }
            Spec::WinToggle { what, title, hint, on } => {
                let th = text_block(self, title, *hint, SW_W * s + 16.0 * s, y + vpad)?;
                let rh = (th + 2.0 * vpad).max(ROW_MIN * s);
                switch_at(sc, *on, Hit::WinToggle(what), y, rh)?;
                y + rh
            }
            Spec::Choice { title, hint, on, hit } => {
                let th = text_block(self, title, hint.as_deref(), 30.0 * s, y + vpad)?;
                let rh = (th + 2.0 * vpad).max(ROW_MIN * s);
                if *on {
                    let (ck, chh) = self.label("✓", 16.0, true, BLUE, 20.0 * s)?;
                    add.at(&ck, cx + cw - pad - 16.0 * s, y + (rh - chh) / 2.0)?;
                }
                sc.hits.push(((cx, y, cw, rh), hit.clone()));
                y + rh
            }
            Spec::Text(t) => {
                let (p, ph) = self.para(t, 12.5, TEXT2, tw)?;
                add.at(&p, cx + pad, y + vpad)?;
                y + ph + 2.0 * vpad
            }
        })
    }

    fn slide_draw(&self, sc: &Screen, i: usize, v: i64) -> Result<()> {
        let s = self.s;
        let sl = &sc.slides[i];
        let f = if sl.hi > sl.lo { (v - sl.lo) as f32 / (sl.hi - sl.lo) as f32 } else { 0.0 };
        let x = sl.x0 + (sl.x1 - sl.x0) * f;
        solid(&self.c, &sl.fill, BLUE, (x - sl.x0 + 11.0 * s).max(4.0 * s), 4.0 * s, 2.0 * s)?;
        sl.thumb.SetOffset(v3((x - 11.0 * s).round(), (sl.y - 11.0 * s).round()))?;
        sl.label.SetBrush(&self.gfx.text_brush(&self.c, sl.lw.ceil() as u32, (20.0 * s).ceil() as u32, s, 1, &[Line { text: &fmt(v, sl.unit), size: 13.5, bold: true, color: TEXT, top: 0.0 }])?)?;
        sl.label.SetSize(v2(sl.lw.ceil(), 20.0 * s))?;
        Ok(())
    }

    fn input_draw(&self, a: &Ajustes, sc: &Screen, i: usize) -> Result<()> {
        let s = self.s;
        let inp = &sc.inputs[i];
        let focused = a.focus.as_ref().is_some_and(|(f, _)| *f == inp.field);
        let typed = match (&a.focus, &inp.field) {
            (Some((f, t)), _) if *f == inp.field => t.clone(),
            (_, Field::Alias(id)) => a.v("/dock/aliases").get(id).and_then(Value::as_str).unwrap_or("").to_string(),
            _ => String::new(),
        };
        let (text, color) = if typed.is_empty() { (inp.placeholder.as_str(), gfx::TEXT3) } else { (typed.as_str(), TEXT) };
        inp.text.SetBrush(&self.gfx.text_brush(&self.c, inp.w.ceil() as u32, (20.0 * s).ceil() as u32, s, -1, &[Line { text, size: 13.5, bold: false, color, top: 0.0 }])?)?;
        inp.text.SetSize(v2(inp.w.ceil(), 20.0 * s))?;
        let after = if typed.is_empty() { 0.0 } else { self.gfx.measure(&typed, 13.5 * s, false).min(inp.w) + 1.0 * s };
        inp.caret.SetOffset(v3((inp.x + after).round(), (inp.y + 1.0 * s).round()))?;
        inp.caret.SetOpacity(if focused { 1.0 } else { 0.0 })?;
        Ok(())
    }

    /// The back button's word, the screen's small title, the save status.
    fn nav_text(&self, a: &mut Ajustes) -> Result<()> {
        let s = self.s;
        let top = a.stack.last().map_or(Sec::Root, |sc| sc.sec);
        let world = if top.windows() { "Configurações" } else { "Ajustes" };
        let back = if matches!(top, Sec::Root | Sec::WRoot) { "Apps" } else { world };
        let bw = 120.0 * s;
        a.back.SetBrush(&self.gfx.text_brush(&self.c, bw as u32, (22.0 * s).ceil() as u32, s, -1, &[Line { text: back, size: 14.5, bold: false, color: BLUE, top: 0.0 }])?)?;
        a.back.SetSize(v2(bw, 22.0 * s))?;
        a.back.SetOffset(v3(32.0 * s, (NAV_H - 21.0) / 2.0 * s))?;
        let title = a.stack.last().map_or(world, |sc| if matches!(sc.sec, Sec::Root | Sec::WRoot) { world } else { sc.title });
        let tw = a.w - 2.0 * 160.0 * s;
        a.title.SetBrush(&self.gfx.text_brush(&self.c, tw.max(1.0) as u32, (22.0 * s).ceil() as u32, s, 0, &[Line { text: title, size: 14.5, bold: true, color: TEXT, top: 0.0 }])?)?;
        a.title.SetSize(v2(tw.max(1.0), 22.0 * s))?;
        a.title.SetOffset(v3(160.0 * s, (NAV_H - 21.0) / 2.0 * s))?;
        let sw = 150.0 * s;
        let ok = a.status_text == "Salvo" || a.status_text == "Tudo salvo";
        let col = if ok { ON } else if a.status_text.starts_with("Não") || a.status_text.starts_with("O motor") { RED } else { TEXT2 };
        let st = if ok { format!("✓ {}", a.status_text) } else { a.status_text.clone() };
        a.status.SetBrush(&self.gfx.text_brush(&self.c, sw as u32, (20.0 * s).ceil() as u32, s, 1, &[Line { text: &st, size: 12.5, bold: false, color: col, top: 0.0 }])?)?;
        a.status.SetSize(v2(sw, 20.0 * s))?;
        a.status.SetOffset(v3(a.w - sw - 16.0 * s, (NAV_H - 19.0) / 2.0 * s))?;
        Ok(())
    }

    /// Every screen of the stack drawn again from the current values (data came, advanced switched, a list changed),
    /// each keeping its scroll.
    fn rebuild_all(&mut self, a: &mut Ajustes) -> Result<()> {
        let old: Vec<Screen> = std::mem::take(&mut a.stack);
        for o in old {
            let mut n = self.build_screen(a, o.sec, true)?;
            n.x.set(o.x.to, true);
            n.x.x = o.x.x;
            n.scroll.set(o.scroll.to.min(n.max_scroll), true);
            let _ = a.root.Children().map(|ch| ch.Remove(&o.vis));
            a.stack.push(n);
        }
        Ok(())
    }
    fn rebuild_top(&mut self, a: &mut Ajustes) -> Result<()> {
        let Some(o) = a.stack.pop() else { return Ok(()) };
        let mut n = self.build_screen(a, o.sec, true)?;
        n.scroll.set(o.scroll.to.min(n.max_scroll), true);
        let _ = a.root.Children().map(|ch| ch.Remove(&o.vis));
        a.stack.push(n);
        self.kick();
        Ok(())
    }

    fn push(&mut self, a: &mut Ajustes, sec: Sec) -> Result<()> {
        let mut n = self.build_screen(a, sec, false)?;
        n.x.set(0.0, false);
        if let Some(under) = a.stack.last_mut() { under.x.tune(PUSH); under.x.set(-0.3, false); }
        a.stack.push(n);
        a.focus = None;
        a.picker = None;
        self.nav_text(a)?;
        self.kick();
        self.last = Instant::now();
        Ok(())
    }
    fn pop(&mut self, a: &mut Ajustes) {
        if a.stack.len() <= 1 { return; }
        let mut gone = a.stack.pop().unwrap();
        gone.x.tune(PUSH);
        gone.x.set(1.0, false);
        a.leaving.push(gone);
        if let Some(under) = a.stack.last_mut() { under.x.set(0.0, false); }
        a.focus = None;
        a.picker = None;
        let _ = self.nav_text(a);
        self.kick();
    }

    // ---------- frames ----------

    pub(super) fn ajustes_draw(&self, fade_in: f32, rise: f32) -> Result<()> {
        let Some(a) = &self.ajustes else { return Ok(()) };
        // slides in over the apps from the right, whole: no fading on the way (the panel's own opening fade only)
        let m = a.t.x;
        a.root.SetOffset(v3(((1.0 - m) * a.w).round(), rise))?;
        a.root.SetOpacity(fade_in)?;
        a.root.SetIsVisible(m > 0.001)?;
        for sc in a.stack.iter().chain(a.leaving.iter()) {
            let x = sc.x.x;
            sc.vis.SetOffset(v3((x * a.w).round(), NAV_H * self.s))?;

            sc.content.SetOffset(v3(0.0, -sc.scroll.x.round()))?;
            for sw in &sc.switches {
                let t = sw.t.x;
                sw.on.SetOpacity(t.clamp(0.0, 1.0))?;
                let s = self.s;
                let (_, y) = sc.hits.iter().find(|(_, h)| *h == sw.hit).map(|(r, _)| (r.0, r.1 + (r.3 - SW_H * s) / 2.0)).unwrap_or((0.0, 0.0));
                sw.knob.SetOffset(v3(sw.x + 2.0 * s + t * (SW_W - SW_H) * s, y + 2.0 * s))?;
            }
        }
        Ok(())
    }

    pub(super) fn ajustes_tick(&mut self, dt: f32) -> bool {
        let Some(a) = &mut self.ajustes else { return false };
        let mut moving = a.t.step(dt);
        for sc in a.stack.iter_mut().chain(a.leaving.iter_mut()) {
            moving |= sc.x.step(dt) | sc.scroll.step(dt);
            for sw in &mut sc.switches { moving |= sw.t.step(dt); }
        }
        let done: Vec<usize> = a.leaving.iter().enumerate().filter(|(_, sc)| sc.x.resting()).map(|(i, _)| i).collect();
        for i in done.into_iter().rev() { let sc = a.leaving.remove(i); let _ = a.root.Children().map(|ch| ch.Remove(&sc.vis)); }
        // back to the apps all the way: the Ajustes' visuals go
        if a.t.to == 0.0 && a.t.resting() {
            let a = self.ajustes.take().unwrap();
            if let Ok(ch) = self.launcher.as_ref().map(|lc| lc.root.Children()).transpose() { if let Some(ch) = ch { let _ = ch.Remove(&a.root); } }
            if a.p.is_object() { unsafe { let _ = KillTimer(self.hwnd, T_AJ_SAVE); } }
        }
        moving
    }

    pub(super) fn ajustes_snap(&mut self) {
        let Some(a) = &mut self.ajustes else { return };
        a.t.set(a.t.to, true);
        for sc in a.stack.iter_mut().chain(a.leaving.iter_mut()) {
            sc.x.set(sc.x.to, true);
            sc.scroll.set(sc.scroll.to, true);
            for sw in &mut sc.switches { sw.t.set(sw.t.to, true); }
        }
    }

    // ---------- input ----------

    fn local(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let (lc, a) = (self.launcher.as_ref()?, self.ajustes.as_ref()?);
        let (lx, ly) = (x - lc.rect.0, y - lc.rect.1);
        let sc = a.stack.last()?;
        Some((lx, ly - NAV_H * self.s + sc.scroll.x))
    }
    fn hit_at(&self, x: f32, y: f32) -> Option<Hit> {
        let (lc, a) = (self.launcher.as_ref()?, self.ajustes.as_ref()?);
        if y - lc.rect.1 < NAV_H * self.s { return None; }
        let (lx, cy) = self.local(x, y)?;
        a.stack.last()?.hits.iter().rev().find(|((hx, hy, hw, hh), _)| lx >= *hx && lx <= hx + hw && cy >= *hy && cy <= hy + hh).map(|(_, h)| h.clone())
    }

    pub(super) fn ajustes_move(&mut self, x: f32, y: f32) {
        if let Some(i) = self.ajustes.as_ref().and_then(|a| a.drag) {
            let Some((lx, _)) = self.local(x, y) else { return };
            let Some(mut a) = self.ajustes.take() else { return };
            let picked = a.stack.last().map(|sc| {
                let sl = &sc.slides[i];
                let f = ((lx - sl.x0) / (sl.x1 - sl.x0)).clamp(0.0, 1.0);
                let raw = sl.lo as f32 + f * (sl.hi - sl.lo) as f32;
                (sl.key, ((raw / sl.step as f32).round() as i64 * sl.step).clamp(sl.lo, sl.hi))
            });
            if let Some((key, v)) = picked {
                if let Some(k) = key.strip_prefix('#') {
                    if let Some(m) = a.win.as_object_mut() { m.insert(k.into(), json!(v)); }
                    self.win_slider(k, v);
                } else {
                    a.set(key, json!(v));
                }
                if let Some(sc) = a.stack.last() { let _ = self.slide_draw(sc, i, v); }
            }
            self.ajustes = Some(a);
            return;
        }
        // the tappable rows light up under the cursor (the screens' links, the buttons, the chips)
        let hit = self.hit_at(x, y);
        let s = self.s;
        let Some(a) = &self.ajustes else { return };
        let Some(sc) = a.stack.last() else { return };
        let rect = hit.as_ref().and_then(|h| sc.hits.iter().find(|(_, hh)| hh == h).map(|(r, _)| *r)).filter(|_| matches!(hit, Some(Hit::Nav(_) | Hit::Profile(_) | Hit::Pick(..))));
        match rect {
            Some((hx, hy, hw, hh)) => {
                let _ = solid(&self.c, &sc.hl, Rgba(255, 255, 255, 0.06), hw, hh, 10.0 * s);
                let _ = sc.hl.SetOffset(v3(hx, hy));
                let _ = sc.hl.SetOpacity(1.0);
            }
            None => { let _ = sc.hl.SetOpacity(0.0); }
        }
    }

    pub(super) fn ajustes_down(&mut self, x: f32, y: f32) -> bool {
        if let Some(Hit::Slider(i)) = self.hit_at(x, y) {
            if let Some(a) = &mut self.ajustes { a.drag = Some(i); }
            unsafe { SetCapture(self.hwnd); }
            self.ajustes_move(x, y);
            return true;
        }
        false
    }

    /// A click (button up) in the Ajustes.
    pub(super) fn ajustes_click(&mut self, x: f32, y: f32) {
        // a slider let go: saved
        if let Some(i) = self.ajustes.as_ref().and_then(|a| a.drag) {
            let windows = self.ajustes.as_ref().and_then(|a| a.stack.last()).is_some_and(|sc| sc.slides.get(i).is_some_and(|sl| sl.key.starts_with('#')));
            if let Some(a) = &mut self.ajustes { a.drag = None; }
            unsafe { let _ = ReleaseCapture(); }
            if !windows { self.save_values(); }
            return;
        }
        let Some(lc) = &self.launcher else { return };
        let (lx, ly) = (x - lc.rect.0, y - lc.rect.1);
        if ly < NAV_H * self.s {
            if lx < 160.0 * self.s { self.ajustes_back(); }
            return;
        }
        let Some(hit) = self.hit_at(x, y) else {
            // a click elsewhere takes the focus off a text box
            if let Some(mut a) = self.ajustes.take() { if a.focus.take().is_some() { self.redraw_inputs(&a); } self.ajustes = Some(a); }
            return;
        };
        let Some(mut a) = self.ajustes.take() else { return };
        let refocus = matches!(hit, Hit::Focus(_));
        if !refocus { self.commit_focus(&mut a); }
        match hit {
            Hit::Nav(sec) => { let _ = self.push(&mut a, sec); }
            Hit::Toggle(key) => {
                let on = !a.b(key);
                a.set(key, json!(on));
                self.flip(&mut a, &Hit::Toggle(key), on);
                self.ajustes = Some(a);
                self.save_values();
                return;
            }
            Hit::Policy(p) => {
                let on = !a.pol(p);
                if let Some(m) = a.p.get_mut("policies").and_then(Value::as_object_mut) { m.insert(p.into(), json!(on)); }
                self.flip(&mut a, &Hit::Policy(p), on);
                self.post("policy", &format!("/api/policy?p={p}&on={}", on as u8), "");
            }
            Hit::Gpu(r) => {
                let on = !a.gpu(r);
                if let Some(m) = a.p.get_mut("gpu").and_then(Value::as_object_mut) { m.insert(r.into(), json!(on)); }
                self.flip(&mut a, &Hit::Gpu(r), on);
                self.post("gpu", &format!("/api/gpu?r={r}&on={}", on as u8), "");
            }
            Hit::Adv => {
                a.adv = !a.adv;
                if a.adv { let _ = std::fs::write(adv_file(), "1"); } else { let _ = std::fs::remove_file(adv_file()); }
                let on = a.adv;
                self.flip(&mut a, &Hit::Adv, on);
            }
            Hit::ChipX(key, n) => {
                let l: Vec<String> = a.list(key).into_iter().filter(|x| *x != n).collect();
                a.set(key, json!(l));
                let _ = self.rebuild_top(&mut a);
                self.ajustes = Some(a);
                self.save_values();
                return;
            }
            Hit::Freeze(n) => {
                let mut l = a.list("/ram/freeze_remove");
                if l.contains(&n) { l.retain(|x| *x != n); } else { l.push(n); }
                a.set("/ram/freeze_remove", json!(l));
                let _ = self.rebuild_top(&mut a);
                self.ajustes = Some(a);
                self.save_values();
                return;
            }
            Hit::Focus(f) => {
                if a.focus.as_ref().is_none_or(|(g, _)| *g != f) {
                    self.commit_focus(&mut a);
                    let start = match &f { Field::Alias(id) => a.v("/dock/aliases").get(id).and_then(Value::as_str).unwrap_or("").to_string(), _ => String::new() };
                    a.focus = Some((f, start));
                    self.redraw_inputs(&a);
                }
            }
            Hit::Add(f) => {
                if let Some((g, text)) = a.focus.take() { if g == f { a.focus = Some((g, text)); } }
                let added = self.commit_focus(&mut a);
                if added { let _ = self.rebuild_top(&mut a); self.ajustes = Some(a); self.save_values(); return; }
            }
            Hit::Picker(key) => {
                a.picker = if a.picker == Some(key) { None } else { Some(key) };
                if a.picker.is_some() { self.send("prefsget"); } // the open apps of right now
                let _ = self.rebuild_top(&mut a);
            }
            Hit::Pick(key, n) => {
                let mut l = a.list(key);
                let n = n.to_lowercase();
                if !l.contains(&n) { l.push(n); }
                a.set(key, json!(l));
                a.picker = None;
                let _ = self.rebuild_top(&mut a);
                self.ajustes = Some(a);
                self.save_values();
                return;
            }
            Hit::Forget(i) => {
                let mut h = a.p.get("habits").and_then(Value::as_array).cloned().unwrap_or_default();
                if i < h.len() { h.remove(i); }
                self.post("habits", "/api/habits", &Value::Array(h.clone()).to_string());
                if let Some(m) = a.p.as_object_mut() { m.insert("habits".into(), Value::Array(h)); }
                let _ = self.rebuild_top(&mut a);
            }
            Hit::Profile(i) => {
                let (v, p, g) = profile_values(i);
                for (k, x) in v.as_object().into_iter().flatten() { a.set(k, x.clone()); }
                for (k, x) in p.as_object().into_iter().flatten() {
                    if Some(a.pol(k)) != x.as_bool() {
                        self.post("policy", &format!("/api/policy?p={k}&on={}", x.as_bool().unwrap_or(false) as u8), "");
                        if let Some(m) = a.p.get_mut("policies").and_then(Value::as_object_mut) { m.insert(k.clone(), x.clone()); }
                    }
                }
                for (k, x) in g.as_object().into_iter().flatten() {
                    if Some(a.gpu(k)) != x.as_bool() {
                        self.post("gpu", &format!("/api/gpu?r={k}&on={}", x.as_bool().unwrap_or(false) as u8), "");
                        if let Some(m) = a.p.get_mut("gpu").and_then(Value::as_object_mut) { m.insert(k.clone(), x.clone()); }
                    }
                }
                let _ = self.rebuild_all(&mut a);
                self.ajustes = Some(a);
                self.save_values();
                return;
            }
            Hit::Disclose(id) => {
                if !a.open.remove(id) { a.open.insert(id); }
                let _ = self.rebuild_top(&mut a);
            }
            Hit::Act(act) => {
                self.ajustes = Some(a);
                self.ajustes_act(act);
                return;
            }
            Hit::Slider(_) => {}
            Hit::Uri(uri) => {
                self.ajustes = Some(a);
                unsafe { ShellExecuteW(self.hwnd, w!("open"), &HSTRING::from(uri), None, None, SW_SHOWNORMAL); }
                self.close_launcher();
                return;
            }
            Hit::WinToggle(what) => {
                let on = !a.win.get(if what == "mute" { "muted" } else { what }).and_then(Value::as_bool).unwrap_or(false);
                if let Some(m) = a.win.as_object_mut() { m.insert((if what == "mute" { "muted" } else { what }).into(), json!(on)); }
                self.flip(&mut a, &Hit::WinToggle(what), on);
                if what == "mute" { if let Some(au) = &self.audio { au.toggle_mute(); } } else { self.send(&format!("winset {what} {}", on as u8)); }
            }
            Hit::WinSet(what, v) => {
                match what {
                    "out" => { self.send(&format!("audioout {v}")); if let Some(m) = a.win.as_object_mut() { m.insert("output".into(), json!(v)); } }
                    _ => { self.send(&format!("winset {what} {v}")); if let Some(m) = a.win.as_object_mut() { m.insert(what.into(), if what == "dark" { json!(v == "1") } else { json!(v) }); } }
                }
                let _ = self.rebuild_top(&mut a);
            }
        }
        if matches!(self.ajustes, None) { self.ajustes = Some(a); }
        self.kick();
    }

    fn ajustes_act(&mut self, act: &str) {
        match act {
            "live" => unsafe { ShellExecuteW(self.hwnd, w!("open"), &HSTRING::from(DASHBOARD), None, None, SW_SHOWNORMAL); },
            "windows" => unsafe { ShellExecuteW(self.hwnd, w!("open"), w!("ms-settings:"), None, None, SW_SHOWNORMAL); },
            // these two can't be taken back: the deck asks first (alerta.rs), holding to confirm
            "defaults" => self.alert_open(super::alerta::Ask::Defaults),
            "uninstall" => self.alert_open(super::alerta::Ask::Uninstall),
            a => self.post(a, &format!("/api/action?a={a}"), ""),
        }
    }

    /// After a deck confirmation (alerta.rs).
    pub(super) fn ajustes_confirmed(&mut self, act: &str) { self.post(act, &format!("/api/action?a={act}"), ""); }

    pub(super) fn ajustes_back(&mut self) {
        let Some(mut a) = self.ajustes.take() else { return };
        self.commit_focus(&mut a);
        if a.stack.len() > 1 { self.pop(&mut a); self.ajustes = Some(a); } else { self.ajustes = Some(a); self.ajustes_leave(); }
    }

    fn flip(&mut self, a: &mut Ajustes, hit: &Hit, on: bool) {
        if let Some(sc) = a.stack.last_mut() {
            for sw in sc.switches.iter_mut().filter(|sw| sw.hit == *hit) { sw.t.set(if on { 1.0 } else { 0.0 }, false); }
        }
        self.kick();
    }

    /// The text in a focused box goes in (a list gets the name, a device its name); true if a list changed.
    fn commit_focus(&mut self, a: &mut Ajustes) -> bool {
        let Some((f, text)) = a.focus.take() else { return false };
        match f {
            Field::List(key) => {
                let folder = key == "/games/folders";
                let Some(n) = clean(&text, folder) else { return false };
                let mut l = a.list(key);
                if l.contains(&n) { return false; }
                l.push(n);
                a.set(key, json!(l));
                true
            }
            Field::Alias(id) => {
                let mut m = a.v("/dock/aliases").as_object().cloned().unwrap_or_default();
                let t: String = text.trim().chars().take(40).collect();
                if t.is_empty() { m.remove(&id); } else { m.insert(id, json!(t)); }
                a.set("/dock/aliases", Value::Object(m));
                self.redraw_inputs(a);
                self.save_values();
                false
            }
        }
    }
    fn redraw_inputs(&self, a: &Ajustes) {
        if let Some(sc) = a.stack.last() { for i in 0..sc.inputs.len() { let _ = self.input_draw(a, sc, i); } }
    }

    pub(super) fn ajustes_wheel(&mut self, delta: i16) {
        let s = self.s;
        let Some(a) = &mut self.ajustes else { return };
        let Some(sc) = a.stack.last_mut() else { return };
        let to = (sc.scroll.to - delta as f32 / 120.0 * 90.0 * s).clamp(0.0, sc.max_scroll);
        sc.scroll.set(to, false);
        self.kick();
    }

    /// Keys: typing in a box, Enter adds, Esc leaves the box, then goes back a screen, then back to the apps.
    pub(super) fn ajustes_key(&mut self, vk: u32) -> bool {
        let Some(mut a) = self.ajustes.take() else { return false };
        let typing = a.focus.is_some();
        match vk {
            0x1B => {
                if typing { a.focus = None; self.redraw_inputs(&a); self.ajustes = Some(a); } else { self.ajustes = Some(a); self.ajustes_back(); }
            }
            0x0D if typing => {
                let list = matches!(a.focus, Some((Field::List(_), _)));
                let changed = self.commit_focus(&mut a);
                if changed { let _ = self.rebuild_top(&mut a); self.ajustes = Some(a); self.save_values(); } else { if !list { self.redraw_inputs(&a); } self.ajustes = Some(a); }
            }
            0x08 if typing => {
                if let Some((_, t)) = &mut a.focus { t.pop(); }
                self.redraw_inputs(&a);
                self.ajustes = Some(a);
            }
            0x21 | 0x22 | 0x26 | 0x28 if !typing => {
                self.ajustes = Some(a);
                let d: i16 = match vk { 0x21 => 480, 0x22 => -480, 0x26 => 120, _ => -120 };
                self.ajustes_wheel(d);
            }
            _ => { self.ajustes = Some(a); return typing || vk == 0x0D; }
        }
        true
    }
    pub(super) fn ajustes_char(&mut self, ch: char) -> bool {
        let Some(mut a) = self.ajustes.take() else { return false };
        let used = if let Some((_, t)) = &mut a.focus { if t.chars().count() < 64 { t.push(ch); } true } else { false };
        if used { self.redraw_inputs(&a); }
        self.ajustes = Some(a);
        used
    }
}

/// The stress test's view (dock.rs probe).
pub(super) fn probe_line(a: &Ajustes) -> String {
    let top = a.stack.last().map(|sc| format!("{:?} scroll {:.0}/{:.0} hits {}", sc.sec, sc.scroll.x, sc.max_scroll, sc.hits.len())).unwrap_or_default();
    format!("ajustes t {:.3} depth {} top {} loaded {} adv {} status {:?}", a.t.x, a.stack.len(), top, a.p.is_object(), a.adv as u8, a.status_text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_folders_are_cleaned_like_the_page() {
        assert_eq!(clean("OBS64.exe", false), Some("obs64".into()));
        assert_eq!(clean("c:\\evil\\x.exe", false), None, "no paths");
        assert_eq!(clean("  ", false), None);
        assert_eq!(clean("D:/Jogos/", true), Some("\\jogos\\".into()), "drive dropped, between backslashes");
        assert_eq!(fmt(1, "aparelhos"), "1 aparelho");
        assert_eq!(fmt(26, "%"), "26%");
        assert_eq!(fmt(550, "ms"), "550 ms");
    }
    #[test]
    fn a_profile_is_on_only_when_all_it_sets_matches() {
        let (v, p, g) = profile_values(1);
        let mut vals = v.as_object().unwrap().clone();
        vals.insert("/dock/magnify".into(), json!(40)); // a choice the profile doesn't name doesn't matter
        let mut a_p = json!({"values": vals, "policies": p, "gpu": g});
        assert_eq!(profile_match(&a_p), Some(1));
        a_p["policies"]["p5"] = json!(false);
        assert_eq!(profile_match(&a_p), None);
    }
}
