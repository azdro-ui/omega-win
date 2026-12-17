//! Now playing, through Windows' media session manager (GSMTC, what Zebar's media provider read): title, artist, playing
//! state, and play/pause. Its own thread: WinRT calls there may wait on the playing app, never on the dock's UI thread.
//! Event-driven: session changes, playback and track changes wake it; nothing polls.
//! Album art too (2026-12-04): read here once per track — the omega-battery agent used to fetch it every 2 s through
//! .NET's WinRT interop (its "noart" turns that off). A thumbnail published after the title fires MediaPropertiesChanged again.

use std::sync::mpsc::{channel, Sender};
use windows::{
    Foundation::{EventRegistrationToken, TypedEventHandler},
    Media::Control::*,
    Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED},
};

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
}

impl NowPlaying {
    /// The agent's album-art key for this track (OmegaBattery.cs CheckArt).
    pub fn art_key(&self) -> String { format!("{}|{}", self.title, self.artist) }
}

enum Cmd {
    Refresh,
    Toggle,
}

pub struct Media(Sender<Cmd>);

impl Media {
    /// `report` gets every change (None = nothing playing), on the media thread.
    pub fn start(report: impl Fn(Option<NowPlaying>) + Send + 'static) -> Media {
        let (tx, rx) = channel();
        let tx2 = tx.clone();
        std::thread::spawn(move || {
            unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }
            let Ok(mgr) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|op| op.get()) else { return };
            let poke = {
                let tx = tx2.clone();
                move || { let _ = tx.send(Cmd::Refresh); }
            };
            let p = poke.clone();
            let _ = mgr.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| { p(); Ok(()) }));
            let mut hooked: Option<(GlobalSystemMediaTransportControlsSession, EventRegistrationToken, EventRegistrationToken)> = None;
            let mut last: Option<Option<NowPlaying>> = None;
            let _ = tx2.send(Cmd::Refresh);
            // every 2 s too: a session that isn't the current one sends us no events (Spotify behind a browser tab)
            loop {
                let cmd = match rx.recv_timeout(std::time::Duration::from_secs(2)) {
                    Ok(c) => c,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Cmd::Refresh,
                    Err(_) => break,
                };
                let session = mgr.GetCurrentSession().ok();
                // follow the current session: its track and playback events wake us
                let same = matches!((&hooked, &session), (Some((h, ..)), Some(s)) if h == s);
                if !same {
                    if let Some((h, a, b)) = hooked.take() {
                        let _ = h.RemovePlaybackInfoChanged(a);
                        let _ = h.RemoveMediaPropertiesChanged(b);
                    }
                    if let Some(s) = &session {
                        let (p1, p2) = (poke.clone(), poke.clone());
                        let a = s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { p1(); Ok(()) })).unwrap_or_default();
                        let b = s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| { p2(); Ok(()) })).unwrap_or_default();
                        hooked = Some((s.clone(), a, b));
                    }
                }
                if let (Cmd::Toggle, Some(s)) = (&cmd, &session) {
                    let _ = s.TryTogglePlayPauseAsync().and_then(|op| op.get());
                }
                let mut now = session.as_ref().and_then(read);
                if let Some(n) = now.as_mut() { n.spotify = spotify(&mgr); }
                // the art: fetched only for a new track, or while the app has not published it yet
                if let (Some(n), Some(s)) = (now.as_mut(), &session) {
                    let prev = last.as_ref().and_then(|l| l.as_ref()).filter(|l| l.title == n.title && l.artist == n.artist).and_then(|l| l.art.clone());
                    n.art = prev.or_else(|| thumbnail(s).map(std::sync::Arc::new));
                }
                if last.as_ref() != Some(&now) {
                    last = Some(now.clone());
                    report(now);
                }
            }
        });
        Media(tx)
    }

    pub fn toggle(&self) { let _ = self.0.send(Cmd::Toggle); }
}

fn read(s: &GlobalSystemMediaTransportControlsSession) -> Option<NowPlaying> {
    let props = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = props.Title().ok()?.to_string();
    if title.is_empty() { return None; } // tray.js: no title, no media section
    let playing = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
    let app = s.SourceAppUserModelId().map(|a| a.to_string()).unwrap_or_default();
    Some(NowPlaying { title, artist: props.Artist().map(|a| a.to_string()).unwrap_or_default(), playing, app, spotify: None, art: None })
}

/// Spotify's session among all of them: (title, artist, playing)
fn spotify(mgr: &GlobalSystemMediaTransportControlsSessionManager) -> Option<(String, String, bool)> {
    let all = mgr.GetSessions().ok()?;
    let s = (0..all.Size().ok()?).filter_map(|i| all.GetAt(i).ok()).find(|s| s.SourceAppUserModelId().is_ok_and(|a| a.to_string().to_lowercase().contains("spotify")))?;
    let n = read(&s)?;
    Some((n.title, n.artist, n.playing))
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
