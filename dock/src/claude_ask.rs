//! Claude asking you, on the deck (2026-12-21: "quando o claude pede alguma coisa... deve aparecer no deck, ele se
//! expande, mostra o que ele ta pedindo e te deixa clicar e decidir por ali mesmo"). A capsule of the dock's glass grows
//! out of it, like the deck's own questions (alerta.rs): what Claude wants (the command, the file, the page, its question
//! or its plan) and one button per answer. Unlike those it never takes the keyboard (you may be typing) and a click
//! elsewhere doesn't answer: it stays until answered here or in Claude (claude.rs then drops it), or hidden with its X.
//! Several waiting: the oldest first, "1 de 3".
use super::*;
use crate::claude::Ask;
use serde_json::Value;

const W: f32 = 620.0;
const PAD: f32 = 18.0;
const BTN_H: f32 = 36.0;
const GROW: (f32, f32) = (0.44, 0.7);
const SHRINK: (f32, f32) = (0.24, 1.0);
const CLAY: Rgba = Rgba(0xD9, 0x77, 0x57, 1.0);

#[derive(Clone, Debug, PartialEq)]
enum Btn { Allow, Always, Deny, Opt(usize), Send, Hide }

pub(super) struct AskUi {
    name: String,
    ev: Value,
    root: ContainerVisual,
    /// window px
    rect: (f32, f32, f32, f32),
    btns: Vec<((f32, f32, f32, f32), Btn, SpriteVisual)>,
    t: Spring,
    /// AskUserQuestion: the question shown, the answers so far, the options picked (several allowed)
    step: usize,
    answers: Vec<(String, String)>,
    picked: Vec<usize>,
}

fn s_of<'a>(v: &'a Value, k: &str) -> &'a str { v.get(k).and_then(Value::as_str).unwrap_or("") }

/// What it is, in words: title, the line under it, and the text in the box.
fn words(ev: &Value, step: usize) -> (String, String, String) {
    let tool = s_of(ev, "tool_name");
    let inp = ev.get("tool_input").cloned().unwrap_or(Value::Null);
    let project = std::path::Path::new(s_of(ev, "cwd")).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let file = std::path::Path::new(s_of(&inp, "file_path")).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let compact = || serde_json::to_string(&inp).unwrap_or_default();
    match tool {
        "Bash" | "PowerShell" => ("Claude quer executar um comando".into(), if s_of(&inp, "description").is_empty() { project } else { s_of(&inp, "description").into() }, s_of(&inp, "command").into()),
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => (format!("Claude quer {} {file}", if tool == "Write" { "criar" } else { "editar" }), project, s_of(&inp, "file_path").into()),
        "Read" | "NotebookRead" => (format!("Claude quer ler {file}"), project, s_of(&inp, "file_path").into()),
        "WebFetch" => ("Claude quer abrir uma página".into(), project, s_of(&inp, "url").into()),
        "WebSearch" => ("Claude quer pesquisar na web".into(), project, s_of(&inp, "query").into()),
        "ExitPlanMode" => ("Claude terminou o plano".into(), format!("{project} · aprove para ele começar"), s_of(&inp, "plan").into()),
        "AskUserQuestion" => {
            let qs = inp.get("questions").and_then(Value::as_array).cloned().unwrap_or_default();
            let q = qs.get(step).cloned().unwrap_or(Value::Null);
            let n = if qs.len() > 1 { format!(" · {} de {}", step + 1, qs.len()) } else { String::new() };
            (if s_of(&q, "header").is_empty() { "Claude tem uma pergunta".into() } else { format!("Claude pergunta: {}", s_of(&q, "header")) }, format!("{project}{n}"), s_of(&q, "question").into())
        }
        t if t.starts_with("mcp__") => (format!("Claude quer usar {}", t.trim_start_matches("mcp__").replace("__", " · ")), project, compact()),
        t => (format!("Claude pede permissão: {t}"), project, compact()),
    }
}

impl Dock {
    /// The questions waiting changed (claude.rs).
    pub(super) fn on_claude_asks(&mut self, v: Vec<Ask>) {
        self.asks = v;
        self.asks_hidden.retain(|n| self.asks.iter().any(|a| &a.name == n));
        let shown = self.ask_ui.as_ref().map(|u| u.name.clone());
        let next = self.asks.iter().find(|a| !self.asks_hidden.contains(&a.name)).cloned();
        match (shown, next) {
            (Some(s), _) if self.asks.iter().any(|a| a.name == s) => { let _ = self.ask_relabel(); }
            (Some(_), _) => self.ask_close(), // answered in Claude
            (None, Some(a)) => self.ask_show(a),
            (None, None) => {}
        }
    }

    fn ask_show(&mut self, a: Ask) {
        if let Some(u) = self.ask_ui.take() { let _ = self.root.Children().map(|ch| ch.Remove(&u.root)); }
        match self.ask_build(a.name, a.ev, 0, vec![], vec![], Spring::new(GROW, 0.001)) {
            Ok(u) => self.ask_ui = Some(u),
            Err(e) => { log(&format!("claude ask: {e}")); return; }
        }
        if let Some(u) = &mut self.ask_ui { u.t.set(1.0, false); }
        self.set_region();
        self.sync_reveal();
        self.kick();
        self.last = Instant::now();
    }

    /// "1 de 3" changed, or the next question of the same call: built again in place.
    fn ask_relabel(&mut self) -> Result<()> {
        let Some(u) = self.ask_ui.take() else { return Ok(()) };
        let _ = self.root.Children().map(|ch| ch.Remove(&u.root));
        let nu = self.ask_build(u.name, u.ev, u.step, u.answers, u.picked, u.t)?;
        self.ask_ui = Some(nu);
        self.set_region();
        self.kick();
        Ok(())
    }

    fn ask_build(&mut self, name: String, ev: Value, step: usize, answers: Vec<(String, String)>, picked: Vec<usize>, t: Spring) -> Result<AskUi> {
        let (s, c) = (self.s, self.c.clone());
        let tool = s_of(&ev, "tool_name").to_owned();
        let (title, sub, body) = words(&ev, step);
        let pos = self.asks.iter().position(|a| a.name == name).map_or(String::new(), |i| if self.asks.len() > 1 { format!("{} de {}", i + 1, self.asks.len()) } else { String::new() });
        let w = (W * s).min(self.lay.win_w as f32 - 16.0 * s);
        let (pad, isz) = (PAD * s, 40.0 * s);
        // the answers
        let mut labels: Vec<(String, Btn, bool)> = vec![];
        match tool.as_str() {
            "AskUserQuestion" => {
                let q = ev.pointer(&format!("/tool_input/questions/{step}")).cloned().unwrap_or(Value::Null);
                let multi = q.get("multiSelect").and_then(Value::as_bool).unwrap_or(false);
                for (i, o) in q.get("options").and_then(Value::as_array).into_iter().flatten().enumerate() {
                    labels.push((s_of(o, "label").to_owned(), Btn::Opt(i), !multi || picked.contains(&i)));
                }
                if multi { labels.push(("Enviar".into(), Btn::Send, true)); }
            }
            "ExitPlanMode" => { labels.push(("Continuar planejando".into(), Btn::Deny, false)); labels.push(("Aprovar o plano".into(), Btn::Allow, true)); }
            _ => {
                labels.push(("Negar".into(), Btn::Deny, false));
                if ev.get("permission_suggestions").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) { labels.push(("Sempre permitir".into(), Btn::Always, false)); }
                labels.push(("Permitir".into(), Btn::Allow, true));
            }
        }
        // the box: the command / question / plan, up to 4 lines
        let bw = w - 2.0 * pad;
        let body_lines = if tool == "ExitPlanMode" { 4 } else { 3 };
        let (bb, bh) = if body.trim().is_empty() { (None, 0.0) } else {
            let (b, h) = self.gfx.para(&c, bw - 24.0 * s, s, &body, 12.5, TEXT, body_lines)?;
            (Some(b), h)
        };
        let box_h = if bb.is_some() { bh + 20.0 * s } else { 0.0 };
        let by = pad + isz + 12.0 * s;
        // buttons, right-aligned, wrapping
        let widths: Vec<f32> = labels.iter().map(|(l, ..)| self.gfx.measure(l, 13.0 * s, true) + 34.0 * s).collect();
        let mut rows: Vec<Vec<usize>> = vec![vec![]];
        let mut used = 0.0;
        for (i, bw_i) in widths.iter().enumerate() {
            if used + bw_i > bw && !rows.last().unwrap().is_empty() { rows.push(vec![]); used = 0.0; }
            rows.last_mut().unwrap().push(i);
            used += bw_i + 8.0 * s;
        }
        let btn_y = by + box_h + if box_h > 0.0 { 14.0 * s } else { 0.0 };
        let h = btn_y + rows.len() as f32 * (BTN_H * s + 8.0 * s) - 8.0 * s + pad;
        let (x, y) = ((self.lay.pill_x + self.lay.pill_w / 2.0 - w / 2.0).round(), (self.lay.pill_y - h - 12.0 * s).round());

        let root = c.CreateContainerVisual()?;
        root.SetSize(v2(w, h))?;
        root.SetOffset(v3(x, y))?;
        self.glass(&root, w, h, 26.0 * s)?;
        let add = super::ajustes::Put(&root);
        // Claude: its app's icon, or its colour
        let icon = self.app_icons.iter().find(|(k, _)| k.to_lowercase().contains("claude")).map(|(_, b)| b.clone());
        match icon {
            Some(b) => { let sp = c.CreateSpriteVisual()?; sp.SetBrush(&b)?; sp.SetSize(v2(isz, isz))?; add.at(&sp, pad, pad)?; }
            None => { let d = c.CreateSpriteVisual()?; solid(&c, &d, CLAY, isz, isz, 11.0 * s)?; add.at(&d, pad, pad)?; }
        }
        let tx = pad + isz + 14.0 * s;
        let tw = w - tx - pad - 70.0 * s;
        let t1 = c.CreateSpriteVisual()?;
        t1.SetBrush(&self.gfx.text_brush(&c, tw as u32, (22.0 * s) as u32, s, -1, &[Line { text: &title, size: 15.0, bold: true, color: TEXT, top: 0.0 }])?)?;
        t1.SetSize(v2(tw, 22.0 * s))?;
        add.at(&t1, tx, pad)?;
        let t2 = c.CreateSpriteVisual()?;
        t2.SetBrush(&self.gfx.text_brush(&c, tw as u32, (18.0 * s) as u32, s, -1, &[Line { text: &sub, size: 12.0, bold: false, color: TEXT2, top: 0.0 }])?)?;
        t2.SetSize(v2(tw, 18.0 * s))?;
        add.at(&t2, tx, pad + 22.0 * s)?;
        let mut btns = vec![];
        // "1 de 3" and the X (hide here: it is still answerable in Claude)
        if !pos.is_empty() {
            let pw = 50.0 * s;
            let p = c.CreateSpriteVisual()?;
            p.SetBrush(&self.gfx.text_brush(&c, pw as u32, (18.0 * s) as u32, s, 1, &[Line { text: &pos, size: 11.5, bold: false, color: gfx::TEXT3, top: 0.0 }])?)?;
            p.SetSize(v2(pw, 18.0 * s))?;
            add.at(&p, w - pad - 30.0 * s - pw, pad + 6.0 * s)?;
        }
        let xd = 26.0 * s;
        let xh = c.CreateSpriteVisual()?;
        solid(&c, &xh, Rgba(255, 255, 255, 0.12), xd, xd, xd / 2.0)?;
        xh.SetOpacity(0.0)?;
        add.at(&xh, w - pad - xd + 4.0 * s, pad - 2.0 * s)?;
        if let Some(b) = self.svg("close", 10.0, TEXT2) {
            let sp = c.CreateSpriteVisual()?;
            sp.SetBrush(&b)?;
            sp.SetSize(v2(10.0 * s, 10.0 * s))?;
            add.at(&sp, w - pad - xd + 4.0 * s + (xd - 10.0 * s) / 2.0, pad - 2.0 * s + (xd - 10.0 * s) / 2.0)?;
        }
        btns.push(((w - pad - xd + 4.0 * s, pad - 2.0 * s, xd, xd), Btn::Hide, xh));
        if let Some(b) = bb {
            let bx = c.CreateSpriteVisual()?;
            solid(&c, &bx, Rgba(0, 0, 0, 0.30), bw, box_h, 12.0 * s)?;
            add.at(&bx, pad, by)?;
            let tb = c.CreateSpriteVisual()?;
            tb.SetBrush(&b)?;
            tb.SetSize(v2(bw - 24.0 * s, bh))?;
            add.at(&tb, pad + 12.0 * s, by + 10.0 * s)?;
        }
        for (r, row) in rows.iter().enumerate() {
            let row_w: f32 = row.iter().map(|&i| widths[i]).sum::<f32>() + (row.len().saturating_sub(1)) as f32 * 8.0 * s;
            let mut bx = w - pad - row_w;
            let yy = btn_y + r as f32 * (BTN_H * s + 8.0 * s);
            for &i in row {
                let (label, kind, strong) = &labels[i];
                let (bw_i, bh) = (widths[i], BTN_H * s);
                let primary = *strong && matches!(kind, Btn::Allow | Btn::Send) || (*strong && matches!(kind, Btn::Opt(_)) && labels.iter().any(|l| l.1 == Btn::Send));
                let back = c.CreateSpriteVisual()?;
                solid(&c, &back, if primary { CLAY } else { Rgba(255, 255, 255, 0.11) }, bw_i, bh, bh / 2.0)?;
                add.at(&back, bx, yy)?;
                let hover = c.CreateSpriteVisual()?;
                solid(&c, &hover, Rgba(255, 255, 255, 0.14), bw_i, bh, bh / 2.0)?;
                hover.SetOpacity(0.0)?;
                add.at(&hover, bx, yy)?;
                let tl = c.CreateSpriteVisual()?;
                tl.SetBrush(&self.gfx.text_brush(&c, bw_i as u32, bh as u32, s, 0, &[Line { text: label, size: 13.0, bold: true, color: TEXT, top: 9.0 }])?)?;
                tl.SetSize(v2(bw_i, bh))?;
                add.at(&tl, bx, yy)?;
                btns.push(((bx, yy, bw_i, bh), kind.clone(), hover));
                bx += bw_i + 8.0 * s;
            }
        }
        root.SetCenterPoint(Vector3 { X: w / 2.0, Y: h + 12.0 * s, Z: 0.0 })?; // out of the dock under it
        self.menu_close(); // the question covers it: a click on an answer must not reach a menu's row
        self.root.Children()?.InsertAtTop(&root)?;
        Ok(AskUi { name, ev, root, rect: (x, y, w, h), btns, t, step, answers, picked })
    }

    pub(super) fn ask_rect(&self) -> Option<(f32, f32, f32, f32)> { self.ask_ui.as_ref().map(|u| u.rect) }
    pub(super) fn ask_at(&self, x: f32, y: f32) -> bool {
        self.ask_rect().is_some_and(|(rx, ry, rw, rh)| x >= rx && x <= rx + rw && y >= ry && y <= ry + rh)
    }
    fn ask_btn(&self, x: f32, y: f32) -> Option<usize> {
        let u = self.ask_ui.as_ref()?;
        let (lx, ly) = (x - u.rect.0, y - u.rect.1);
        u.btns.iter().position(|((bx, by, bw, bh), ..)| lx >= *bx && lx <= bx + bw && ly >= *by && ly <= by + bh)
    }
    pub(super) fn ask_hover(&self, x: f32, y: f32) {
        let on = self.ask_btn(x, y);
        if let Some(u) = &self.ask_ui { for (i, b) in u.btns.iter().enumerate() { let _ = b.2.SetOpacity(if on == Some(i) { 1.0 } else { 0.0 }); } }
    }

    /// A click on one of its buttons (the user's own: nothing else answers for them). True when it was on the capsule.
    pub(super) fn ask_click(&mut self, x: f32, y: f32) -> bool {
        if !self.ask_at(x, y) { return false; }
        let Some(i) = self.ask_btn(x, y) else { return true };
        let Some(u) = &mut self.ask_ui else { return true };
        let btn = u.btns[i].1.clone();
        let q = u.ev.pointer(&format!("/tool_input/questions/{}", u.step)).cloned().unwrap_or(Value::Null);
        let label = |k: usize| q.pointer(&format!("/options/{k}/label")).and_then(Value::as_str).unwrap_or("").to_owned();
        let pick = match btn {
            Btn::Hide => { self.asks_hidden.push(u.name.clone()); self.ask_close(); return true; }
            Btn::Opt(k) if q.get("multiSelect").and_then(Value::as_bool).unwrap_or(false) => {
                if let Some(p) = u.picked.iter().position(|&o| o == k) { u.picked.remove(p); } else { u.picked.push(k); }
                let _ = self.ask_relabel();
                return true;
            }
            Btn::Opt(k) => { u.answers.push((s_of(&q, "question").to_owned(), label(k))); "allow" }
            Btn::Send => {
                if u.picked.is_empty() { return true; }
                let mut p = u.picked.clone();
                p.sort();
                u.answers.push((s_of(&q, "question").to_owned(), p.into_iter().map(label).collect::<Vec<_>>().join(", ")));
                "allow"
            }
            Btn::Allow => "allow",
            Btn::Always => "always",
            Btn::Deny => "deny",
        };
        // more questions in the same call: the next one, in place
        let total = u.ev.pointer("/tool_input/questions").and_then(Value::as_array).map_or(0, |a| a.len());
        if s_of(&u.ev, "tool_name") == "AskUserQuestion" && pick == "allow" && u.step + 1 < total {
            u.step += 1;
            u.picked.clear();
            let _ = self.ask_relabel();
            return true;
        }
        crate::claude::ask_answer(&u.name, &crate::claude::decision(&u.ev, pick, &u.answers));
        self.ask_close();
        true
    }

    fn ask_close(&mut self) {
        if let Some(u) = &mut self.ask_ui { u.t.tune(SHRINK); u.t.set(0.0, false); }
        self.kick();
    }

    pub(super) fn ask_tick(&mut self, dt: f32) -> bool {
        let Some(u) = &mut self.ask_ui else { return false };
        let moving = u.t.step(dt);
        if u.t.to == 0.0 && u.t.resting() {
            if let Some(u) = self.ask_ui.take() { let _ = self.root.Children().map(|ch| ch.Remove(&u.root)); }
            // the next one waiting
            let next = self.asks.iter().find(|a| !self.asks_hidden.contains(&a.name) && crate::claude::ask_dir().join(format!("{}.json", a.name)).exists()
                && !crate::claude::ask_dir().join(format!("{}.answer", a.name)).exists()).cloned();
            // the next one grows in from here: the loop keeps going for it
            match next { Some(a) => { self.ask_show(a); return true; } None => { self.set_region(); self.sync_reveal(); } }
            return false;
        }
        moving
    }

    pub(super) fn ask_draw(&self) -> Result<()> {
        let Some(u) = &self.ask_ui else { return Ok(()) };
        let t = u.t.x;
        u.root.SetScale(Vector3 { X: 0.55 + 0.45 * t, Y: 0.4 + 0.6 * t, Z: 1.0 })?;
        u.root.SetOpacity((t * 1.6).clamp(0.0, 1.0))?;
        u.root.SetOffset(v3(u.rect.0, u.rect.1 + (1.0 - t) * 18.0 * self.s))
    }
    pub(super) fn ask_snap(&mut self) { if let Some(u) = &mut self.ask_ui { u.t.set(u.t.to, true); } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn says_what_it_wants() {
        let ev = json!({"tool_name": "Bash", "cwd": "D:\\x\\Omega-Win", "tool_input": {"command": "cargo build", "description": "Compila"}});
        assert_eq!(words(&ev, 0), ("Claude quer executar um comando".into(), "Compila".into(), "cargo build".into()));
        let q = json!({"tool_name": "AskUserQuestion", "cwd": "C:\\p", "tool_input": {"questions": [{"question": "Qual?", "header": "Lib", "options": [{"label": "A"}]}, {"question": "E?", "options": []}]}});
        assert_eq!(words(&q, 1).1, "p · 2 de 2");
    }
    #[test]
    fn answers_are_claude_codes_decisions() {
        let ev = json!({"tool_name": "AskUserQuestion", "tool_input": {"questions": [{"question": "Qual?"}]}, "permission_suggestions": [{"type": "addRules"}]});
        let d: Value = serde_json::from_str(&crate::claude::decision(&ev, "allow", &[("Qual?".into(), "A".into())])).unwrap();
        assert_eq!(d["hookSpecificOutput"]["hookEventName"], "PermissionRequest");
        assert_eq!(d["hookSpecificOutput"]["decision"]["behavior"], "allow");
        assert_eq!(d["hookSpecificOutput"]["decision"]["updatedInput"]["answers"]["Qual?"], "A");
        let bash = json!({"tool_name": "Bash", "tool_input": {}, "permission_suggestions": [{"type": "addRules"}]});
        let d: Value = serde_json::from_str(&crate::claude::decision(&bash, "always", &[])).unwrap();
        assert_eq!(d["hookSpecificOutput"]["decision"]["updatedPermissions"][0]["type"], "addRules");
        let d: Value = serde_json::from_str(&crate::claude::decision(&bash, "deny", &[])).unwrap();
        assert_eq!(d["hookSpecificOutput"]["decision"]["behavior"], "deny");
    }
}
