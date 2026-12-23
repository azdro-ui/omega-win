//! Sound, through Core Audio: the default output's volume and mute, the list of outputs, and change events (volume keys,
//! another app, a headset plugging in) that wake the UI. Switching the output goes through the agent's "audioout <id>"
//! (it owns the undocumented policy-config call); ids are Core Audio endpoint ids, as Zebar's audio provider sent them.

use windows::{
    core::*,
    Win32::Foundation::S_OK,
    Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
    Win32::Media::Audio::Endpoints::*,
    Win32::Media::Audio::*,
    Win32::System::Com::*,
    Win32::UI::Shell::PropertiesSystem::PROPERTYKEY,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub id: String,
    pub name: String,
}

/// One volume that isn't the output's: an app's stream, or a microphone.
pub enum Knob { App(ISimpleAudioVolume), Mic(IAudioEndpointVolume) }
impl Knob {
    /// 0..100
    pub fn level(&self) -> Option<u8> {
        let v = unsafe { match self { Knob::App(v) => v.GetMasterVolume(), Knob::Mic(v) => v.GetMasterVolumeLevelScalar() } };
        v.ok().map(|v| (v * 100.0).round().clamp(0.0, 100.0) as u8)
    }
    pub fn muted(&self) -> bool { unsafe { match self { Knob::App(v) => v.GetMute(), Knob::Mic(v) => v.GetMute() } }.is_ok_and(|m| m.as_bool()) }
    pub fn set(&self, level: u8) {
        let v = level.min(100) as f32 / 100.0;
        let _ = unsafe { match self { Knob::App(k) => k.SetMasterVolume(v, std::ptr::null()), Knob::Mic(k) => k.SetMasterVolumeLevelScalar(v, std::ptr::null()) } };
    }
    pub fn mute(&self, on: bool) { let _ = unsafe { match self { Knob::App(k) => k.SetMute(on, std::ptr::null()), Knob::Mic(k) => k.SetMute(on, std::ptr::null()) } }; }
}

/// An app's sound stream, on any output.
pub struct Session { pub pid: u32, pub system: bool, pub active: bool, pub knob: Knob }

unsafe fn dev_id(dev: &IMMDevice) -> String {
    let Ok(id) = (unsafe { dev.GetId() }) else { return String::new() };
    let s = unsafe { id.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(id.0 as _)); }
    s
}

pub struct Audio {
    devices: IMMDeviceEnumerator,
    client: IMMNotificationClient,
    callback: IAudioEndpointVolumeCallback,
    volume: Option<IAudioEndpointVolume>,
    /// the output's level meter (the beat the Claude mascot dances to, clawd.rs)
    meter: Option<IAudioMeterInformation>,
    pub default_id: String,
}

impl Audio {
    /// `wake` runs (on an audio thread) whenever volume, mute or the set of outputs changes.
    pub fn new(wake: fn()) -> Result<Audio> {
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IMMNotificationClient = Client(wake).into();
            devices.RegisterEndpointNotificationCallback(&client)?;
            let mut a = Audio { devices, client, callback: VolumeChanged(wake).into(), volume: None, meter: None, default_id: String::new() };
            a.bind();
            Ok(a)
        }
    }

    /// (Re)attaches to the current default output; call after the outputs changed.
    pub fn bind(&mut self) {
        unsafe {
            if let Some(v) = self.volume.take() { let _ = v.UnregisterControlChangeNotify(&self.callback); }
            self.default_id.clear();
            let Ok(dev) = self.devices.GetDefaultAudioEndpoint(eRender, eMultimedia) else { return };
            self.default_id = dev_id(&dev);
            self.meter = dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok();
            if let Ok(v) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                let _ = v.RegisterControlChangeNotify(&self.callback);
                self.volume = Some(v);
            }
        }
    }

    /// Another output became the default one since `bind`.
    pub fn moved(&self) -> bool {
        unsafe { self.devices.GetDefaultAudioEndpoint(eRender, eMultimedia).map(|d| dev_id(&d)).unwrap_or_default() != self.default_id }
    }

    /// Every app's streams, on every output (an app can play on a headset while the rest is on the monitor).
    pub fn sessions(&self) -> Vec<Session> {
        let mut out = Vec::new();
        unsafe {
            let Ok(list) = self.devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return out };
            for i in 0..list.GetCount().unwrap_or(0) {
                let Ok(all) = list.Item(i).and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)).and_then(|m| m.GetSessionEnumerator()) else { continue };
                for j in 0..all.GetCount().unwrap_or(0) {
                    let Ok(c) = all.GetSession(j).and_then(|c| c.cast::<IAudioSessionControl2>()) else { continue };
                    let Ok(state) = c.GetState() else { continue };
                    let Ok(knob) = c.cast::<ISimpleAudioVolume>() else { continue };
                    if state == AudioSessionStateExpired { continue; }
                    out.push(Session { pid: c.GetProcessId().unwrap_or(0), system: c.IsSystemSoundsSession() == S_OK, active: state == AudioSessionStateActive, knob: Knob::App(knob) });
                }
            }
        }
        out
    }

    /// The microphone, and the one Windows gives to calls when it is another: both have to go silent.
    pub fn mic(&self) -> Vec<Knob> {
        let (mut ids, mut out) = (Vec::new(), Vec::new());
        for role in [eMultimedia, eCommunications] {
            unsafe {
                let Ok(dev) = self.devices.GetDefaultAudioEndpoint(eCapture, role) else { continue };
                let id = dev_id(&dev);
                if ids.contains(&id) { continue; }
                if let Ok(v) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) { ids.push(id); out.push(Knob::Mic(v)); }
            }
        }
        out
    }

    /// the loudest sample of what is playing right now, 0..1 (before the volume knob)
    pub fn peak(&self) -> f32 { self.meter.as_ref().and_then(|m| unsafe { m.GetPeakValue().ok() }).unwrap_or(0.0) }

    /// (volume 0..100, muted) of the default output.
    pub fn state(&self) -> Option<(u8, bool)> {
        let v = self.volume.as_ref()?;
        unsafe { Some(((v.GetMasterVolumeLevelScalar().ok()? * 100.0).round().clamp(0.0, 100.0) as u8, v.GetMute().ok()?.as_bool())) }
    }

    pub fn set_volume(&self, level: u8) {
        if let Some(v) = &self.volume {
            unsafe {
                let _ = v.SetMasterVolumeLevelScalar(level.min(100) as f32 / 100.0, std::ptr::null());
                if level > 0 { let _ = v.SetMute(false, std::ptr::null()); }
            }
        }
    }

    pub fn toggle_mute(&self) {
        if let (Some(v), Some((_, muted))) = (&self.volume, self.state()) { unsafe { let _ = v.SetMute(!muted, std::ptr::null()); } }
    }

    /// Active outputs with their friendly names.
    pub fn outputs(&self) -> Vec<Output> {
        let mut out = Vec::new();
        unsafe {
            let Ok(list) = self.devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return out };
            for i in 0..list.GetCount().unwrap_or(0) {
                let Ok(dev) = list.Item(i) else { continue };
                let id_s = dev_id(&dev);
                let name = dev.OpenPropertyStore(STGM_READ).and_then(|p| p.GetValue(&PKEY_Device_FriendlyName as *const PROPERTYKEY)).map(|v| v.to_string()).unwrap_or_default();
                if !id_s.is_empty() { out.push(Output { id: id_s, name }); }
            }
        }
        out
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        unsafe {
            if let Some(v) = self.volume.take() { let _ = v.UnregisterControlChangeNotify(&self.callback); }
            let _ = self.devices.UnregisterEndpointNotificationCallback(&self.client);
        }
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeChanged(fn());
impl IAudioEndpointVolumeCallback_Impl for VolumeChanged_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> { (self.0)(); Ok(()) }
}

#[implement(IMMNotificationClient)]
struct Client(fn());
impl IMMNotificationClient_Impl for Client_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> { (self.0)(); Ok(()) }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> { (self.0)(); Ok(()) }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> { (self.0)(); Ok(()) }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender { crate::agent_sys::DEFAULT_OUT_CHANGED.store(true, std::sync::atomic::Ordering::Relaxed); crate::agent::poke(); (self.0)(); }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> { Ok(()) } // fires constantly; names rarely change
}
