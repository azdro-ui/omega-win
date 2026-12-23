//! Now playing, through Windows' media session manager (GSMTC, what Zebar's media provider read): title, artist, playing
//! state, time, and its controls (play, next, previous, jump), for the app the user picked or the one Windows calls
//! current. Its own thread: WinRT calls there may wait on the playing app, never on the dock's UI thread.
//! Event-driven: session changes, playback and track changes wake it; nothing polls.
//! Album art too (2026-12-04): read here once per track — the omega-battery agent used to fetch it every 2 s through
//! .NET's WinRT interop (its "noart" turns that off). A thumbnail published after the title fires MediaPropertiesChanged again.

use std::sync::mpsc::{channel, Sender};
use windows::{
    Foundation::{EventRegistrationToken, TypedEventHandler},
    Media::Control::*,
    Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED},
};

/// Where the track is, in 100 ns units; `at` = when the app said so (FILETIME), `rate` = its playback speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timeline { pub start: i64, pub end: i64, pub pos: i64, pub at: i64, pub rate: f64 }
impl Timeline {
    /// apps report it only now and then: while playing it has moved on since
    pub fn now(&self, playing: bool, now: i64) -> i64 {
        let run = if playing && self.at > 0 { ((now - self.at).max(0) as f64 * self.rate) as i64 } else { 0 };
        self.pos.saturating_add(run).clamp(self.start, self.end)
    }
}

/// What the last look saw: the app's own timeline, the one shown for it, the track, playing or not.
struct Seen { raw: Timeline, shown: Timeline, track: String, playing: bool }

/// The time to show. Some apps say where they are only every few seconds, and nothing on a pause or a new track: until
/// they do, the time stops where it was, goes on from there, or starts over with the track.
fn follow(prev: Option<&Seen>, raw: Timeline, track: &str, playing: bool, now: i64) -> Timeline {
    let Some(p) = prev.filter(|p| (p.raw.pos, p.raw.at) == (raw.pos, raw.at)) else { return raw };
    if p.track != track { Timeline { pos: raw.start, at: now, ..raw } }
    else if (p.playing, p.raw.rate) != (playing, raw.rate) { Timeline { pos: p.shown.now(p.playing, now), at: now, ..raw } }
    else { Timeline { pos: p.shown.pos, at: p.shown.at, ..raw } }
}

/// The app the user chose, or last pressed a button for, stays the one followed: pausing it makes Windows call another one
/// current, and the next press would go there. Until it closes, or is quiet when another starts (`was`, `playing`: the
/// apps playing at the last look and now).
fn let_go(held: &str, playing: &[String], was: &[String]) -> bool {
    !playing.iter().any(|a| a == held) && playing.iter().any(|a| !was.contains(a))
}

/// one app with something to play
#[derive(Clone, Debug, PartialEq)]
pub struct Player { pub app: String, pub title: String }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// the app playing it (its AUMID: "Spotify.exe", a browser's...)
    pub app: String,
    /// Spotify's own session (title, artist, playing), whichever session Windows calls current: a browser tab or a
    /// game taking "current" must not hide it (the mascot's dance, clawd_dance.rs)
    pub spotify: Option<(String, String, bool)>,
    /// the track's thumbnail as the app published it (any format WIC decodes); None until the app provides one
    pub art: Option<std::sync::Arc<Vec<u8>>>,
    /// what this app lets us do
    pub next: bool,
    pub prev: bool,
    pub seek: bool,
    /// None: no length (a live stream)
    pub time: Option<Timeline>,
    pub players: Vec<Player>,
}

impl NowPlaying {
    /// The agent's album-art key for this track (OmegaBattery.cs CheckArt).
    pub fn art_key(&self) -> String { format!("{}|{}", self.title, self.artist) }
}

#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    /// an app started or stopped having something to play
    Sessions,
    Toggle,
    Next,
    Prev,
    /// to a position of the timeline (100 ns units)
    Seek(i64),
    /// follow this app (its AUMID) instead of the one Windows calls current (let_go says until when)
    Pick(String),
    /// the media panel is open: a new time is worth a report too
    Watch(bool),
}

pub struct Media(Sender<Cmd>);

impl Media {
    /// `report` gets every change (None = nothing playing), on the media thread.
    pub fn start(report: impl Fn(Option<NowPlaying>) + Send + 'static) -> Media {
        let (tx, rx) = channel();
        let tx2 = tx.clone();
        crate::agent::spawn("media", move || {
            unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }
            let Ok(mgr) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|op| op.get()) else { return };
            let poke = {
                let tx = tx2.clone();
                move || { let _ = tx.send(Cmd::Refresh); }
            };
            let p = poke.clone();
            let _ = mgr.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| { p(); Ok(()) }));
            let tx = tx2.clone();
            let _ = mgr.SessionsChanged(&TypedEventHandler::new(move |_, _| { let _ = tx.send(Cmd::Sessions); Ok(()) }));
            let mut hooked: Vec<(GlobalSystemMediaTransportControlsSession, EventRegistrationToken, EventRegistrationToken)> = vec![];
            let mut last: Option<Option<NowPlaying>> = None;
            let (mut watch, mut pick, mut seen, mut was) = (false, None::<String>, None::<Seen>, Vec::<String>::new());
            let mut next = Some(Cmd::Sessions);
            // every session tells its own changes; the look every 20 s is for an app that forgets to (every 2 s it was the
            // deck's largest idle cost). With the panel open its time is on show: every 2 s
            loop {
                let mut cmd = match next.take().map(Ok).unwrap_or_else(|| rx.recv_timeout(std::time::Duration::from_secs(if watch { 2 } else { 20 }))) {
                    Ok(c) => c,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Cmd::Sessions,
                    Err(_) => break,
                };
                // a new track says so three or four times in a row: one look for all
                if matches!(cmd, Cmd::Refresh | Cmd::Sessions) {
                    std::thread::sleep(std::time::Duration::from_millis(40));
                    while next.is_none() {
                        match rx.try_recv() { Ok(Cmd::Refresh) => {}, Ok(Cmd::Sessions) => cmd = Cmd::Sessions, Ok(c) => next = Some(c), Err(_) => break }
                    }
                }
                match &cmd { Cmd::Watch(on) => watch = *on, Cmd::Pick(app) => pick = Some(app.clone()), _ => {} }
                if matches!(cmd, Cmd::Sessions) {
                    let now = sessions(&mgr);
                    if now.len() != hooked.len() || !now.iter().zip(&hooked).all(|(a, b)| *a == b.0) {
                        for (h, a, b) in hooked.drain(..) {
                            let _ = h.RemovePlaybackInfoChanged(a);
                            let _ = h.RemoveMediaPropertiesChanged(b);
                        }
                        hooked = now.into_iter().map(|s| {
                            let (p1, p2) = (poke.clone(), poke.clone());
                            let a = s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { p1(); Ok(()) })).unwrap_or_default();
                            let b = s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| { p2(); Ok(()) })).unwrap_or_default();
                            (s, a, b)
                        }).collect();
                    }
                }
                let all: Vec<_> = hooked.iter().map(|h| h.0.clone()).collect();
                let picked = pick.as_ref().and_then(|p| all.iter().find(|s| app_of(s) == *p).cloned());
                if picked.is_none() { pick = None; }
                let session = picked.or_else(|| mgr.GetCurrentSession().ok());
                if let Some(s) = &session {
                    let op = match &cmd {
                        Cmd::Toggle => Some(s.TryTogglePlayPauseAsync()),
                        Cmd::Next => Some(s.TrySkipNextAsync()),
                        Cmd::Prev => Some(s.TrySkipPreviousAsync()),
                        Cmd::Seek(pos) => Some(s.TryChangePlaybackPositionAsync(*pos)),
                        _ => None,
                    };
                    if op.is_some() { pick = Some(app_of(s)); }
                    let done = op.is_some_and(|op| op.and_then(|op| op.get()).unwrap_or(false));
                    // a jump: from there, or on as before if the app refused (the panel waits for a time newer than its own)
                    if let (Cmd::Seek(pos), Some(p)) = (&cmd, &mut seen) {
                        let at = filetime();
                        p.shown = Timeline { pos: if done { *pos } else { p.shown.now(p.playing, at) }, at, ..p.shown };
                    }
                }
                let others: Vec<NowPlaying> = all.iter().filter_map(read).collect();
                let playing: Vec<String> = others.iter().filter(|o| o.playing).map(|o| o.app.clone()).collect();
                if pick.as_ref().is_some_and(|p| let_go(p, &playing, &was)) { pick = None; poke(); }
                was = playing;
                let mut now = session.as_ref().and_then(read);
                seen = now.as_mut().and_then(|n| {
                    let (raw, track) = (n.time?, format!("{}|{}", n.app, n.art_key()));
                    let shown = follow(seen.as_ref(), raw, &track, n.playing, filetime());
                    n.time = Some(shown);
                    Some(Seen { raw, shown, track, playing: n.playing })
                });
                if let Some(n) = now.as_mut() {
                    n.spotify = others.iter().find(|o| o.app.to_lowercase().contains("spotify")).map(|o| (o.title.clone(), o.artist.clone(), o.playing));
                    n.players = others.into_iter().map(|o| Player { app: o.app, title: o.title }).collect();
                }
                // the art: fetched only for a new track, or while the app has not published it yet
                if let (Some(n), Some(s)) = (now.as_mut(), &session) {
                    let prev = last.as_ref().and_then(|l| l.as_ref()).filter(|l| l.title == n.title && l.artist == n.artist).and_then(|l| l.art.clone());
                    n.art = prev.or_else(|| thumbnail(s).map(std::sync::Arc::new));
                }
                let news = now.clone().map(|n| NowPlaying { time: n.time.filter(|_| watch), ..n });
                if last.as_ref() != Some(&news) {
                    last = Some(news);
                    report(now);
                }
            }
        });
        Media(tx)
    }

    pub fn send(&self, c: Cmd) { let _ = self.0.send(c); }
}

fn read(s: &GlobalSystemMediaTransportControlsSession) -> Option<NowPlaying> {
    let props = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = props.Title().ok()?.to_string();
    if title.is_empty() { return None; } // tray.js: no title, no media section
    let info = s.GetPlaybackInfo().ok();
    let playing = info.as_ref().and_then(|i| i.PlaybackStatus().ok()).is_some_and(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
    let can = info.as_ref().and_then(|i| i.Controls().ok());
    let can = |f: fn(&GlobalSystemMediaTransportControlsSessionPlaybackControls) -> windows::core::Result<bool>| can.as_ref().is_some_and(|c| f(c).unwrap_or(false));
    let rate = info.as_ref().and_then(|i| i.PlaybackRate().ok()?.Value().ok()).unwrap_or(1.0);
    Some(NowPlaying {
        title, artist: props.Artist().map(|a| a.to_string()).unwrap_or_default(), playing, app: app_of(s),
        next: can(|c| c.IsNextEnabled()), prev: can(|c| c.IsPreviousEnabled()), seek: can(|c| c.IsPlaybackPositionEnabled()),
        time: timeline(s, rate), ..Default::default()
    })
}

pub fn filetime() -> i64 {
    let ft = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64
}

fn timeline(s: &GlobalSystemMediaTransportControlsSession, rate: f64) -> Option<Timeline> {
    let t = s.GetTimelineProperties().ok()?;
    let t = Timeline { start: t.StartTime().ok()?.Duration, end: t.EndTime().ok()?.Duration, pos: t.Position().ok()?.Duration, at: t.LastUpdatedTime().ok()?.UniversalTime, rate };
    (t.end > t.start).then_some(t)
}

fn app_of(s: &GlobalSystemMediaTransportControlsSession) -> String { s.SourceAppUserModelId().map(|a| a.to_string()).unwrap_or_default() }

fn sessions(mgr: &GlobalSystemMediaTransportControlsSessionManager) -> Vec<GlobalSystemMediaTransportControlsSession> {
    let Ok(all) = mgr.GetSessions() else { return vec![] };
    (0..all.Size().unwrap_or(0)).filter_map(|i| all.GetAt(i).ok()).collect()
}

/// the current track's thumbnail bytes (capped at 8 MB, as the agent did)
fn thumbnail(s: &GlobalSystemMediaTransportControlsSession) -> Option<Vec<u8>> {
    use windows::Storage::Streams::DataReader;
    let props = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let stream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?.min(8 << 20) as u32;
    if size == 0 { return None; }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    let n = reader.LoadAsync(size).ok()?.get().ok()?;
    let mut buf = vec![0u8; n as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_time_moves_on_only_while_playing_and_stays_in_the_track() {
        let t = Timeline { start: 0, end: 1000, pos: 100, at: 5000, rate: 2.0 };
        assert_eq!(t.now(true, 5100), 300);
        assert_eq!(t.now(false, 5100), 100);
        assert_eq!(t.now(true, 9999), 1000);
        assert_eq!(t.now(true, 4000), 100); // a clock set back
        assert_eq!(Timeline { at: 0, ..t }.now(true, 9999), 100); // an app that doesn't say when
    }
    #[test]
    fn the_app_last_controlled_is_kept() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(!let_go("spotify", &v(&["opera"]), &v(&["spotify", "opera"]))); // paused here, the other was on already
        assert!(!let_go("spotify", &v(&["opera"]), &v(&["opera"])));
        assert!(let_go("spotify", &v(&["opera"]), &v(&[]))); // quiet, and another starts
        assert!(!let_go("spotify", &v(&["spotify", "opera"]), &v(&["spotify"]))); // still playing
    }
    #[test]
    fn an_app_that_says_nothing_on_a_pause_or_a_new_track() {
        let raw = Timeline { start: 0, end: 1000, pos: 0, at: 5000, rate: 1.0 };
        let see = |prev: Option<&Seen>, raw: Timeline, track: &str, playing, now| Seen { raw, shown: follow(prev, raw, track, playing, now), track: track.into(), playing };
        let a = see(None, raw, "a", true, 5000);
        let b = see(Some(&a), raw, "a", false, 5050); // paused 50 in: stays there
        assert_eq!(b.shown.now(false, 9000), 50);
        let c = see(Some(&b), raw, "a", true, 5500); // goes on: the pause doesn't count
        assert_eq!(c.shown.now(true, 5510), 60);
        let d = see(Some(&c), raw, "b", true, 5600); // the next track starts over
        assert_eq!(d.shown.now(true, 5607), 7);
        let e = see(Some(&d), Timeline { pos: 300, at: 5700, ..raw }, "b", true, 5700); // the app's word wins
        assert_eq!(e.shown.now(true, 5701), 301);
    }
}
