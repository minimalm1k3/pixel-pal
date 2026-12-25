//! Cross-platform system master volume & mute control (Windows WASAPI + macOS CoreAudio).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VolumeState {
    pub level: u8,
    pub muted: bool,
}

#[cfg(windows)]
mod platform {
    use super::VolumeState;
    use windows::Win32::Foundation::{S_FALSE, S_OK};
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    unsafe fn with_endpoint<T>(f: impl FnOnce(&IAudioEndpointVolume) -> windows::core::Result<T>) -> Result<T, String> {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let com_owned = hr == S_OK || hr == S_FALSE;
        struct ComGuard(bool);
        impl Drop for ComGuard {
            fn drop(&mut self) {
                if self.0 {
                    unsafe {
                        CoUninitialize();
                    }
                }
            }
        }
        // Guard declared BEFORE COM interfaces so interfaces drop first, then CoUninitialize runs.
        let _com = ComGuard(com_owned);

        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            .map_err(|e| format!("MMDeviceEnumerator failed: {e}"))?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| format!("Default audio endpoint unavailable: {e}"))?;
        let endpoint: IAudioEndpointVolume = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("IAudioEndpointVolume unavailable: {e}"))?;
        f(&endpoint).map_err(|e| format!("Volume operation failed: {e}"))
    }

    pub fn get() -> Option<VolumeState> {
        unsafe {
            with_endpoint(|ep| {
                let scalar = ep.GetMasterVolumeLevelScalar()?;
                let muted = ep.GetMute()?.as_bool();
                let level = (scalar.clamp(0.0, 1.0) * 100.0).round() as u8;
                Ok(VolumeState { level, muted })
            })
            .ok()
        }
    }

    pub fn set(level: u8) -> Result<VolumeState, String> {
        let clamped = level.min(100);
        let scalar = clamped as f32 / 100.0;
        unsafe {
            with_endpoint(|ep| {
                ep.SetMasterVolumeLevelScalar(scalar, std::ptr::null())?;
                if clamped > 0 && ep.GetMute().map(|m| m.as_bool()).unwrap_or(false) {
                    let _ = ep.SetMute(false, std::ptr::null());
                }
                let actual = ep
                    .GetMasterVolumeLevelScalar()
                    .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u8)
                    .unwrap_or(clamped);
                let muted = ep.GetMute().map(|m| m.as_bool()).unwrap_or(false);
                Ok(VolumeState {
                    level: actual,
                    muted,
                })
            })
        }
    }

    pub fn toggle_mute() -> Result<VolumeState, String> {
        unsafe {
            with_endpoint(|ep| {
                let was_muted = ep.GetMute()?.as_bool();
                let next_muted = !was_muted;
                ep.SetMute(next_muted, std::ptr::null())?;
                let level = ep
                    .GetMasterVolumeLevelScalar()
                    .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u8)
                    .unwrap_or(0);
                Ok(VolumeState {
                    level,
                    muted: next_muted,
                })
            })
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::VolumeState;

    extern "C" {
        fn pal_volume_get() -> i32;
        fn pal_volume_set(level: i32) -> i32;
        fn pal_volume_toggle_mute() -> i32;
    }

    fn decode(raw: i32) -> Option<VolumeState> {
        if raw < 0 {
            return None;
        }
        let level = (raw & 0xFF).min(100) as u8;
        let muted = (raw & 0x100) != 0;
        Some(VolumeState { level, muted })
    }

    pub fn get() -> Option<VolumeState> {
        if cfg!(test) {
            return None;
        }
        decode(unsafe { pal_volume_get() })
    }

    pub fn set(level: u8) -> Result<VolumeState, String> {
        let clamped = level.min(100);
        if cfg!(test) {
            return Ok(VolumeState {
                level: clamped,
                muted: false,
            });
        }
        decode(unsafe { pal_volume_set(clamped as i32) })
            .ok_or_else(|| "System audio volume unavailable".to_string())
    }

    pub fn toggle_mute() -> Result<VolumeState, String> {
        if cfg!(test) {
            return Ok(VolumeState {
                level: 50,
                muted: true,
            });
        }
        decode(unsafe { pal_volume_toggle_mute() })
            .ok_or_else(|| "System audio mute unavailable".to_string())
    }
}

pub fn get_system_volume() -> Option<VolumeState> {
    platform::get()
}

pub fn set_system_volume(level: u8) -> Result<VolumeState, String> {
    platform::set(level)
}

pub fn toggle_system_mute() -> Result<VolumeState, String> {
    platform::toggle_mute()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_query_does_not_panic() {
        if let Some(v) = get_system_volume() {
            assert!(v.level <= 100);
        }
    }
}
