//! The media panel, over the album art (2026-12-22): the track, a time bar to drag, previous / play / next and, with
//! more than one app playing, which one the dock follows. Only while it is open does the time move (twice a second).
use super::*;
use crate::media::{Cmd, Player, Timeline};

const W: f32 = 320.0;
const TICK_MS: u32 = 500;

/// 100 ns units -> "1:05", "1:02:03"
fn clock(t: i64) -> String {
    let s = (t / 10_000_000).max(0);
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// an app id without the shell's list to name it: "Spotify.exe", "c:\x\vlc.exe", "Some.App_abc!Player"
fn bare_name(id: &str) -> String {
    let n = id.rsplit(['\\', '/', '!']).next().unwrap_or(id);
    let n = n.strip_suffix(".exe").unwrap_or(n);
    let mut c = n.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

impl Dock {
    pub(super) fn media_panel(&mut self) {
        self.toggle_panel(PanelKind::Media);
        self.sync_reveal();
        let on = self.panel_is(PanelKind::Media);
        self.media_send(Cmd::Watch(on));
        if !on { return; }
        for p in self.now.as_ref().map(|n| n.players.clone()).unwrap_or_default() {
            if !self.app_icons.contains_key(&format!("@{}", p.app)) { self.send(&format!("appicon {}", p.app)); }
        }
        unsafe { SetTimer(self.hwnd, T_MEDIA, TICK_MS, None); }
    }

    pub(super) fn media_send(&self, c: Cmd) { if let Some(m) = &self.media { m.send(c); } }

    /// T_MEDIA: the bar moves on; the panel gone, the media thread stops reporting the time
    pub(super) fn media_tick(&mut self) {
        if !self.panel_is(PanelKind::Media) { self.seek = None; self.media_send(Cmd::Watch(false)); return; }
        if !self.slider_drag { let _ = self.media_slider(); }
        unsafe { SetTimer(self.hwnd, T_MEDIA, TICK_MS, None); }
    }

    /// a new track, state or list of players rebuilds the panel; a new time only moves the bar
    pub(super) fn media_changed(&mut self, old: Option<NowPlaying>) {
        let track = |n: &NowPlaying| (n.title.clone(), n.artist.clone(), n.app.clone());
        if self.now.as_ref().map(track) != old.as_ref().map(track) { self.seek = None; }
        if !self.panel_is(PanelKind::Media) { return; }
        let still = |n: &Option<NowPlaying>| n.clone().map(|n| (n.time.is_some(), NowPlaying { time: None, ..n }));
        if self.now.is_none() { self.close_panel(); }
        else if still(&self.now) != still(&old) { self.panel_rebuild(PanelKind::Media); }
        else if !self.slider_drag { let _ = self.media_slider(); }
    }

    /// The time shown: where the bar was dropped until the app says something newer.
    pub(super) fn media_time(&self) -> Option<Timeline> {
        let t = self.now.as_ref()?.time?;
        Some(self.seek.filter(|s| s.at > t.at).unwrap_or(t))
    }

    pub(super) fn media_slider(&mut self) -> Result<()> {
        let (Some(t), Some(playing)) = (self.media_time(), self.now.as_ref().map(|n| n.playing)) else { return Ok(()) };
        let at = t.now(playing && !self.slider_drag, now_filetime());
        let s = self.s;
        let text = self.gfx.text_brush(&self.c, (60.0 * s) as u32, (16.0 * s) as u32, s, -1, &[Line { text: &clock(at - t.start), size: 11.0, bold: false, color: TEXT2, top: 0.0 }])?;
        let Some(sp) = self.panel.as_ref().and_then(|p| p.slider.as_ref()) else { return Ok(()) };
        sp.lead.SetBrush(&text)?;
        self.slider_set(sp, (at - t.start) as f32 / (t.end - t.start) as f32)
    }

    /// Dragging the time bar: only the panel moves; the app jumps once, when it is let go (media_drop).
    pub(super) fn media_drag(&mut self, k: f32) {
        let Some(t) = self.media_time() else { return };
        self.seek = Some(Timeline { pos: t.start + ((t.end - t.start) as f64 * k as f64) as i64, at: now_filetime(), ..t });
        let _ = self.media_slider();
    }
    pub(super) fn media_drop(&mut self) {
        if !self.panel_is(PanelKind::Media) { return; }
        if let Some(t) = &mut self.seek { t.at = now_filetime(); let pos = t.pos; self.media_send(Cmd::Seek(pos)); }
    }

    fn player_name(&self, id: &str) -> String {
        self.all_apps.iter().find(|(_, a)| a.eq_ignore_ascii_case(id)).map(|(n, _)| n.clone()).unwrap_or_else(|| bare_name(id))
    }

    /// The panel's contents into `vis`: its size and the time bar (none for a live stream).
    pub(super) fn media_build(&mut self, vis: &ContainerVisual, hits: &mut Vec<PanelHits>) -> Result<(f32, f32, Option<SliderParts>)> {
        let (s, c) = (self.s, self.c.clone());
        let n = self.now.clone().unwrap_or_default();
        let w = W * s;
        let put = |v: &SpriteVisual, x: f32, y: f32| -> Result<()> { v.SetOffset(v3((x * s).round(), (y * s).round()))?; vis.Children()?.InsertAtTop(v) };
        let light = |x: f32, y: f32, bw: f32, bh: f32, r: f32| -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            solid(&c, &v, HOVER, bw * s, bh * s, r * s)?;
            v.SetOpacity(0.0)?;
            put(&v, x, y)?;
            Ok(v)
        };
        let area = |x: f32, y: f32, bw: f32, bh: f32| (x * s, y * s, bw * s, bh * s);

        // the track: its app comes to the front on a click
        hits.push((area(6.0, 6.0, W - 12.0, 70.0), PanelHit::MediaApp(n.app.clone()), Some(light(6.0, 6.0, W - 12.0, 70.0, 18.0)?)));
        let art = c.CreateSpriteVisual()?;
        match &self.art {
            Some((key, b)) if *key == n.art_key() => {
                art.SetBrush(b)?;
                art.SetSize(v2(54.0 * s, 54.0 * s))?;
                art.SetClip(&rounded_clip(&c, 54.0 * s, 54.0 * s, 11.0 * s)?)?;
                put(&art, 14.0, 14.0)?;
            }
            _ => {
                solid(&c, &art, Rgba(255, 255, 255, 0.12), 54.0 * s, 54.0 * s, 11.0 * s)?;
                put(&art, 14.0, 14.0)?;
                if let Some(b) = self.svg("music", 24.0, TEXT) { let v = c.CreateSpriteVisual()?; v.SetBrush(&b)?; v.SetSize(v2(24.0 * s, 24.0 * s))?; put(&v, 29.0, 29.0)?; }
            }
        }
        let tw = (W - 80.0 - 16.0) * s;
        let name = self.player_name(&n.app);
        let b = self.gfx.text_brush(&c, tw as u32, (56.0 * s) as u32, s, -1, &[
            Line { text: &n.title, size: 14.0, bold: true, color: TEXT, top: 0.0 },
            Line { text: if n.artist.is_empty() { &name } else { &n.artist }, size: 12.5, bold: false, color: TEXT2, top: 20.0 },
            Line { text: if n.artist.is_empty() { "" } else { &name }, size: 11.0, bold: false, color: gfx::TEXT3, top: 38.0 },
        ])?;
        let v = c.CreateSpriteVisual()?;
        v.SetBrush(&b)?;
        v.SetSize(v2(tw, 56.0 * s))?;
        put(&v, 80.0, 14.0)?;

        // the time bar, its two times on the buttons' row
        let mut y = 80.0;
        let mut bar = None;
        if let Some(t) = n.time {
            let (fill, thumb) = self.slider(vis, 16.0 * s, 84.0 * s, w - 32.0 * s)?;
            if n.seek { hits.push((area(8.0, 74.0, W - 16.0, 24.0), PanelHit::Slider, None)); } else { thumb.SetSize(v2(0.0, 0.0))?; }
            let (lead, tail) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
            for v in [&lead, &tail] { v.SetSize(v2(60.0 * s, 16.0 * s))?; }
            tail.SetBrush(&self.gfx.text_brush(&c, (60.0 * s) as u32, (16.0 * s) as u32, s, 1, &[Line { text: &clock(t.end - t.start), size: 11.0, bold: false, color: TEXT2, top: 0.0 }])?)?;
            put(&lead, 16.0, 98.0)?;
            put(&tail, W - 76.0, 98.0)?;
            bar = Some(SliderParts { lead, fill, thumb, tail, track_x: 16.0 * s, track_y: 84.0 * s, track_w: w - 32.0 * s });
            y = 98.0;
        }
        for (dx, d, icon, px, on, cmd) in [(-52.0, 36.0, "prev", 18.0, n.prev, Cmd::Prev), (0.0, 42.0, if n.playing { "pause" } else { "play" }, 20.0, true, Cmd::Toggle), (52.0, 36.0, "next", 18.0, n.next, Cmd::Next)] {
            let (cx, cy) = (W / 2.0 + dx, y + 21.0);
            let (bx, by) = (cx - d / 2.0, cy - d / 2.0);
            if dx == 0.0 { let v = c.CreateSpriteVisual()?; solid(&c, &v, Rgba(255, 255, 255, 0.12), d * s, d * s, d * s / 2.0)?; put(&v, bx, by)?; }
            let hover = light(bx, by, d, d, d / 2.0)?;
            if let Some(b) = self.svg(icon, px, TEXT) {
                let v = c.CreateSpriteVisual()?;
                v.SetBrush(&b)?;
                v.SetSize(v2(px * s, px * s))?;
                v.SetOpacity(if on { 1.0 } else { 0.3 })?;
                put(&v, cx - px / 2.0, cy - px / 2.0)?;
            }
            if on { hits.push((area(bx, by, d, d), PanelHit::Media(cmd), Some(hover))); }
        }
        y += 42.0 + 12.0;

        // which app: only with a choice to make
        if n.players.len() > 1 {
            for Player { app, title, .. } in &n.players {
                let icon = match self.app_icons.get(&format!("@{app}")) { Some(b) => b.cast().ok(), None => self.svg("music", 16.0, TEXT2) };
                let hit = self.panel_row(vis, y * s, w, icon, &format!("{} · {title}", self.player_name(app)), *app == n.app)?;
                hits.push((hit.0, PanelHit::Media(Cmd::Pick(app.clone())), Some(hit.1)));
                y += 37.0;
            }
            y += 8.0;
        }
        Ok((w, y * s, bar))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times_and_names_read_well() {
        assert_eq!(clock(65 * 10_000_000), "1:05");
        assert_eq!(clock(3723 * 10_000_000), "1:02:03");
        assert_eq!(clock(-1), "0:00");
        assert_eq!(bare_name("Spotify.exe"), "Spotify");
        assert_eq!(bare_name(r"c:\apps\vlc.exe"), "Vlc");
        assert_eq!(bare_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
    }
}
