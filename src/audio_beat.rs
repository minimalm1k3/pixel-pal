use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
};

use crate::events::{AppEvent, EventBus};
use crate::storage::AppSettings;

include!("beat_detector.rs");

const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

// KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: 00000003-0000-0010-8000-00aa00389b71
fn is_ieee_float_format(fmt: *const WAVEFORMATEX) -> bool {
    unsafe {
        let tag = (*fmt).wFormatTag;
        if tag == WAVE_FORMAT_IEEE_FLOAT {
            return true;
        }
        if tag == WAVE_FORMAT_EXTENSIBLE && (*fmt).cbSize >= 22 {
            let ext = &*(fmt as *const WAVEFORMATEXTENSIBLE);
            let sub = ext.SubFormat;
            return sub.data1 == 3 && sub.data2 == 0 && sub.data3 == 0x10;
        }
        false
    }
}

pub fn spawn_audio_beat_monitor(bus: EventBus, settings: Arc<Mutex<AppSettings>>) {
    std::thread::spawn(move || unsafe {
        let _com_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        loop {
            let enabled = {
                let s = settings.lock().unwrap();
                s.audio_reactive && !s.dnd
            };
            if !enabled {
                std::thread::sleep(Duration::from_millis(400));
                continue;
            }

            if let Err(_) = run_loopback_session(&bus, &settings) {
                // Audio device changed or unavailable — retry cleanly after a short pause
                std::thread::sleep(Duration::from_millis(1500));
            }
        }
    });
}

unsafe fn run_loopback_session(
    bus: &EventBus,
    settings: &Arc<Mutex<AppSettings>>,
) -> windows::core::Result<()> {
    let enumerator: IMMDeviceEnumerator =
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let audio_client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;

    let mix_fmt = audio_client.GetMixFormat()?;
    if mix_fmt.is_null() {
        return Ok(());
    }

    let channels = (*mix_fmt).nChannels.max(1) as usize;
    let sample_rate = (*mix_fmt).nSamplesPerSec.max(8000) as f32;
    let bits_per_sample = (*mix_fmt).wBitsPerSample;
    let is_float = is_ieee_float_format(mix_fmt);
    let is_pcm16 = !is_float && ((*mix_fmt).wFormatTag == WAVE_FORMAT_PCM || bits_per_sample == 16);

    // 50ms buffer duration in 100-nanosecond units
    let hns_duration: i64 = 500_000;
    let init_res = audio_client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK,
        hns_duration,
        0,
        mix_fmt,
        None,
    );
    CoTaskMemFree(Some(mix_fmt as *const _));
    init_res?;

    let capture: IAudioCaptureClient = audio_client.GetService()?;
    audio_client.Start()?;

    let mut mono_buf: Vec<f32> = Vec::with_capacity(2048);
    let mut analyze = beat_detector(bus,sample_rate);
    loop {
        std::thread::sleep(Duration::from_millis(33));

        let enabled = {
            let s = settings.lock().unwrap();
            s.audio_reactive && !s.dnd
        };
        if !enabled {
            let _ = audio_client.Stop();
            return Ok(());
        }

        mono_buf.clear();

        loop {
            let packet_len = capture.GetNextPacketSize()?;
            if packet_len == 0 {
                break;
            }
            let mut data_ptr: *mut u8 = std::ptr::null_mut();
            let mut frames: u32 = 0;
            let mut flags: u32 = 0;
            capture.GetBuffer(&mut data_ptr, &mut frames, &mut flags, None, None)?;

            let silent = (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;
            if !silent && !data_ptr.is_null() && frames > 0 {
                let frame_count = frames as usize;
                if is_float {
                    let slice = std::slice::from_raw_parts(
                        data_ptr as *const f32,
                        frame_count * channels,
                    );
                    for f in 0..frame_count {
                        let mut sum = 0.0f32;
                        for c in 0..channels {
                            sum += slice[f * channels + c];
                        }
                        mono_buf.push(sum / (channels as f32));
                    }
                } else if is_pcm16 && bits_per_sample == 16 {
                    let slice = std::slice::from_raw_parts(
                        data_ptr as *const i16,
                        frame_count * channels,
                    );
                    for f in 0..frame_count {
                        let mut sum = 0.0f32;
                        for c in 0..channels {
                            sum += (slice[f * channels + c] as f32) / 32768.0;
                        }
                        mono_buf.push(sum / (channels as f32));
                    }
                }
            }

            capture.ReleaseBuffer(frames)?;
        }

        analyze(&mono_buf);
    }
}
