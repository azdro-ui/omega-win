//! The sound panel's other sliders (2026-12-22): each app that has sound open, and the microphone. Read as the panel
//! opens and twice a second while it is open; nothing runs with it closed.
use super::*;
use crate::audio::Knob;

pub(super) const ROW: f32 = 46.0;
const TICK_MS: u32 = 500;
const MIC: &str = "mic";

/// One row: an app (all its streams together) or the microphone.
pub(super) struct Mix {
    /// the exe, or `MIC`
    key: String,
    name: String,
    /// its icon in `app_icons`; "" = drawn by the dock
    icon: String,
    knobs: Vec<Knob>,
    level: u8,
    muted: bool,
    active: bool,
}

/// The rows' order: those already shown stay where they are (nothing moves under the cursor), new ones follow, what is
/// playing first. At most `cap`: the silent ones go first.
fn arrange(shown: &[String], rows: &mut Vec<Mix>, cap: usize) {
    rows.sort_by_key(|m| (shown.iter().position(|k| *k == m.key).unwrap_or(usize::MAX), !m.active, m.name.to_lowercase()));
    // shortcut: what doesn't fit isn't listed, scroll the panel if anyone keeps that many apps with sound open
    while rows.len() > cap { let i = rows.iter().rposition(|m| !m.active).unwrap_or(rows.len() - 1); rows.remove(i); }
}

impl Dock {
    /// The panel is opening: what has sound now.
    pub(super) fn mix_open(&mut self) {
        self.mix.clear();
        self.mix_who.clear(); // process ids are reused
        self.mix_read();
        unsafe { SetTimer(self.hwnd, T_MIX, TICK_MS, None); }
    }
    pub(super) fn mix_tick(&mut self) {
        if !self.panel_is(PanelKind::Sound) { return; }
        if !self.slider_drag {
            let old: Vec<_> = self.mix.iter().map(|m| (m.key.clone(), m.level, m.muted, m.knobs.len())).collect();
            self.mix_read();
            if old.len() != self.mix.len() || old.iter().zip(&self.mix).any(|(o, m)| o.0 != m.key) { self.panel_rebuild(PanelKind::Sound); }
            else { for i in 0..self.mix.len() { if (old[i].1, old[i].2) != (self.mix[i].level, self.mix[i].muted) { let _ = self.mix_paint(i); } } }
        }
        unsafe { SetTimer(self.hwnd, T_MIX, TICK_MS, None); }
    }

    fn mix_read(&mut self) {
        let Some(a) = &self.audio else { return };
        let (sessions, mic) = (a.sessions(), a.mic());
        let mut rows: Vec<Mix> = Vec::new();
        for x in sessions {
            let (key, name, icon) = if x.system { ("system".to_owned(), "Sons do sistema".to_owned(), String::new()) }
                else { self.mix_who.entry(x.pid).or_insert_with(|| crate::agent_win::sound_app(x.pid)).clone() };
            if key.is_empty() { continue; } // gone meanwhile
            match rows.iter_mut().find(|r| r.key == key) {
                Some(r) => { r.active |= x.active; r.knobs.push(x.knob); }
                None => rows.push(Mix { key, name, icon, knobs: vec![x.knob], level: 0, muted: false, active: x.active }),
            }
        }
        let shown: Vec<String> = self.mix.iter().map(|m| m.key.clone()).collect();
        let below = if self.outputs.len() >= 2 { self.outputs.len() as f32 * 37.0 + 10.0 } else { 6.0 };
        let room = self.lay.pill_y / self.s - 16.0 - 44.0 - below - if mic.is_empty() { 0.0 } else { ROW };
        arrange(&shown, &mut rows, (room / ROW).max(0.0) as usize);
        if !mic.is_empty() { rows.push(Mix { key: MIC.into(), name: "Microfone".into(), icon: String::new(), knobs: mic, level: 0, muted: false, active: true }); }
        for r in &mut rows {
            r.level = r.knobs.first().and_then(Knob::level).unwrap_or(0);
            r.muted = r.knobs.iter().all(Knob::muted);
        }
        let ask: Vec<String> = rows.iter().filter(|r| !r.icon.is_empty() && !shown.contains(&r.key) && !self.app_icons.contains_key(&r.icon)).map(|r| r.icon.clone()).collect();
        for i in ask { match i.strip_prefix("@file:") { Some(p) => self.send(&format!("fileicon {p}")), None => self.send(&format!("appicon {}", &i[1..])) } }
        self.mix = rows;
    }

    /// Its rows into the sound panel from `y` (DIP) down.
    pub(super) fn mix_build(&mut self, vis: &ContainerVisual, hits: &mut Vec<PanelHits>, y: f32, w: f32) -> Result<Vec<SliderParts>> {
        let (s, c) = (self.s, self.c.clone());
        let add = ajustes::Put(vis);
        let (tx, tw) = (54.0 * s, w - (54.0 + 52.0) * s);
        let mut out = Vec::new();
        for i in 0..self.mix.len() {
            let top = y + i as f32 * ROW;
            let hover = c.CreateSpriteVisual()?;
            solid(&c, &hover, HOVER, 34.0 * s, 34.0 * s, 11.0 * s)?;
            hover.SetOpacity(0.0)?;
            add.at(&hover, 10.0 * s, (top + 6.0) * s)?;
            let lead = c.CreateSpriteVisual()?;
            lead.SetSize(v2(22.0 * s, 22.0 * s))?;
            add.at(&lead, 16.0 * s, (top + 12.0) * s)?;
            let text = self.gfx.text_brush(&c, tw as u32, (18.0 * s) as u32, s, -1, &[Line { text: &self.mix[i].name, size: 12.0, bold: false, color: TEXT2, top: 0.0 }])?;
            let name = c.CreateSpriteVisual()?;
            name.SetBrush(&text)?;
            name.SetSize(v2(tw, 18.0 * s))?;
            add.at(&name, tx, (top + 5.0) * s)?;
            let bar = (top + 30.0) * s;
            let (fill, thumb) = self.slider(vis, tx, bar, tw)?;
            let tail = c.CreateSpriteVisual()?;
            add.at(&tail, w - 42.0 * s, (top + 24.0) * s)?;
            hits.push(((8.0 * s, (top + 4.0) * s, 38.0 * s, 38.0 * s), PanelHit::Mute(Some(i)), Some(hover)));
            hits.push(((tx - 8.0 * s, (top + 18.0) * s, tw + 16.0 * s, 27.0 * s), PanelHit::Knob(i), None));
            out.push(SliderParts { lead, fill, thumb, tail, track_x: tx, track_y: bar, track_w: tw });
        }
        Ok(out)
    }

    /// Row `i` as it is now. Muted, it dims but keeps its level.
    pub(super) fn mix_paint(&mut self, i: usize) -> Result<()> {
        let s = self.s;
        let Some(m) = self.mix.get(i) else { return Ok(()) };
        let (level, muted, mic) = (m.level, m.muted, m.key == MIC);
        let own = match m.key.as_str() { MIC if muted => "mic-off", MIC => "mic", "system" => "aj-bell", _ => "aj-audio" };
        let icon: Option<CompositionBrush> = self.app_icons.get(&m.icon).and_then(|b| b.cast().ok());
        let icon = match icon { Some(b) => Some(b), None => self.svg(own, 22.0, if mic && muted { gfx::RED } else { TEXT2 }) };
        let (tail, size) = if muted { (self.svg(if mic { "mic-off" } else { "mute" }, 16.0, if mic { gfx::RED } else { TEXT2 }), v2(16.0 * s, 16.0 * s)) } else {
            let b = self.gfx.text_brush(&self.c, (26.0 * s) as u32, (18.0 * s) as u32, s, 1, &[Line { text: &level.to_string(), size: 12.0, bold: true, color: TEXT, top: 0.0 }])?;
            (b.cast().ok(), v2(26.0 * s, 18.0 * s))
        };
        let Some(sp) = self.panel.as_ref().and_then(|p| p.knobs.get(i)) else { return Ok(()) };
        if let Some(b) = icon { sp.lead.SetBrush(&b)?; }
        if let Some(b) = tail { sp.tail.SetBrush(&b)?; }
        sp.tail.SetSize(size)?;
        sp.lead.SetOpacity(if muted && !mic { 0.4 } else { 1.0 })?;
        for v in [&sp.fill, &sp.thumb] { v.SetOpacity(if muted { 0.35 } else { 1.0 })?; }
        self.slider_set(sp, level as f32 / 100.0)
    }
    /// An icon asked for as the panel opened has come.
    pub(super) fn mix_icon(&mut self, key: &str) {
        if !self.panel_is(PanelKind::Sound) { return; }
        for i in 0..self.mix.len() { if self.mix[i].icon == key { let _ = self.mix_paint(i); } }
    }

    /// Moving an app's level lets it be heard; the microphone opens only by its own button, never by its slider.
    pub(super) fn mix_set(&mut self, i: usize, level: u8) {
        let Some(m) = self.mix.get_mut(i) else { return };
        m.level = level.min(100);
        if m.key == MIC { if let Some(k) = m.knobs.first() { k.set(m.level); } }
        else {
            for k in &m.knobs { k.set(m.level); }
            if m.muted && level > 0 { for k in &m.knobs { k.mute(false); } m.muted = false; }
        }
        let _ = self.mix_paint(i);
    }
    pub(super) fn mix_mute(&mut self, i: usize) {
        let Some(m) = self.mix.get_mut(i) else { return };
        let to = !m.muted;
        for k in &m.knobs { k.mute(to); }
        m.muted = m.knobs.iter().all(Knob::muted); // what Windows says, not what was asked
        let _ = self.mix_paint(i);
    }
    pub(super) fn mix_wheel(&mut self, i: usize, up: bool) {
        let Some(l) = self.mix.get(i).map(|m| m.level) else { return };
        self.mix_set(i, if up { l.saturating_add(2) } else { l.saturating_sub(2) });
    }

    pub(super) fn mix_probe(&self) -> String {
        self.mix.iter().map(|m| format!("{}={}{}{}x{} icon {}", m.name, m.level, if m.muted { " mudo" } else { "" }, if m.active { " tocando " } else { " " }, m.knobs.len(), self.app_icons.contains_key(&m.icon))).collect::<Vec<_>>().join(" | ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rows_stay_put_and_the_silent_ones_give_way() {
        let run = |shown: &[&str], rows: &[(&str, bool)], cap| {
            let mut v: Vec<Mix> = rows.iter().map(|(k, a)| Mix { key: k.to_string(), name: k.to_string(), icon: String::new(), knobs: vec![], level: 0, muted: false, active: *a }).collect();
            arrange(&shown.iter().map(|k| k.to_string()).collect::<Vec<_>>(), &mut v, cap);
            v.into_iter().map(|m| m.key).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(run(&[], &[("b", false), ("z", true), ("a", false)], 9), "z a b", "playing first");
        assert_eq!(run(&["a", "b"], &[("b", true), ("a", false), ("c", true)], 9), "a b c", "nothing moves while open");
        assert_eq!(run(&["a", "b"], &[("b", false), ("a", false), ("c", true)], 2), "a c", "a new sound takes a silent one's place");
        assert_eq!(run(&[], &[("a", true), ("b", true)], 0), "");
    }
}
