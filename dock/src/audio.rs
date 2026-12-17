//! Sound, through Core Audio: the default output's volume and mute, the list of outputs, and change events (volume keys,
//! another app, a headset plugging in) that wake the UI. Switching the output goes through the agent's "audioout <id>"
//! (it owns the undocumented policy-config call); ids are Core Audio endpoint ids, as Zebar's audio provider sent them.

use windows::{
    core::*,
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
            if let Ok(id) = dev.GetId() { self.default_id = id.to_string().unwrap_or_default(); CoTaskMemFree(Some(id.0 as _)); }
            self.meter = dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok();
            if let Ok(v) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                let _ = v.RegisterControlChangeNotify(&self.callback);
                self.volume = Some(v);
            }
        }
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
                let Ok(id) = dev.GetId() else { continue };
                let id_s = id.to_string().unwrap_or_default();
                CoTaskMemFree(Some(id.0 as _));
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
        if flow == eRender { crate::agent_sys::DEFAULT_OUT_CHANGED.store(true, std::sync::atomic::Ordering::Relaxed); (self.0)(); }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> { Ok(()) } // fires constantly; names rarely change
}
