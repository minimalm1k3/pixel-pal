//! Lightweight in-memory PCM chime synthesizer played via Win32 PlaySoundW.
//! Zero background audio threads and zero idle RAM.

use std::f32::consts::TAU;
use std::sync::Mutex;
#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

const SAMPLE_RATE: u32 = 22050;

static LAST_WAV: Mutex<Vec<u8>> = Mutex::new(Vec::new());

#[derive(Clone, Copy)]
enum Wave {
    Sine,
    Triangle,
    Noise,
}

struct Tone {
    freq: f32,
    freq_end: f32,
    start_sec: f32,
    dur_sec: f32,
    attack_sec: f32,
    wave: Wave,
    gain: f32,
}

impl Tone {
    const fn fixed(freq: f32, start_sec: f32, dur_sec: f32, wave: Wave, gain: f32) -> Self {
        Self {
            freq,
            freq_end: freq,
            start_sec,
            dur_sec,
            attack_sec: 0.015,
            wave,
            gain,
        }
    }

    const fn sweep(
        freq: f32,
        freq_end: f32,
        start_sec: f32,
        dur_sec: f32,
        attack_sec: f32,
        wave: Wave,
        gain: f32,
    ) -> Self {
        Self {
            freq,
            freq_end,
            start_sec,
            dur_sec,
            attack_sec,
            wave,
            gain,
        }
    }
}

fn build_wav(tones: &[Tone], volume: u32) -> Vec<u8> {
    let total_sec = tones
        .iter()
        .map(|t| t.start_sec + t.dur_sec + 0.03)
        .fold(0.1f32, f32::max);
    let num_samples = (total_sec * SAMPLE_RATE as f32).ceil() as usize;
    let mut mix = vec![0.0f32; num_samples];

    for t in tones {
        let start_i = (t.start_sec * SAMPLE_RATE as f32) as usize;
        let len_i = ((t.dur_sec + 0.02) * SAMPLE_RATE as f32) as usize;
        let attack_sec = t.attack_sec.max(0.0005);
        let attack_i = (attack_sec * SAMPLE_RATE as f32).max(1.0);
        let mut phase = 0.0f32;
        let mut lfsr: u32 = 0xACE1_1337;
        for k in 0..len_i {
            let idx = start_i + k;
            if idx >= num_samples {
                break;
            }
            let local_t = k as f32 / SAMPLE_RATE as f32;
            let env = if (k as f32) < attack_i {
                k as f32 / attack_i
            } else {
                let decay_t = (local_t - attack_sec).max(0.0) / t.dur_sec.max(0.01);
                (1.0 - decay_t).clamp(0.0, 1.0).powf(2.2)
            };
            let raw = match t.wave {
                Wave::Noise => {
                    lfsr ^= lfsr << 13;
                    lfsr ^= lfsr >> 17;
                    lfsr ^= lfsr << 5;
                    (lfsr as f32 / u32::MAX as f32) * 2.0 - 1.0
                }
                Wave::Sine | Wave::Triangle => {
                    let frac = (local_t / t.dur_sec.max(0.001)).clamp(0.0, 1.0);
                    let inst_freq = t.freq + (t.freq_end - t.freq) * frac;
                    let sample = match t.wave {
                        Wave::Sine => (phase * TAU).sin(),
                        Wave::Triangle => 4.0 * (phase - 0.5).abs() - 1.0,
                        Wave::Noise => 0.0,
                    };
                    phase = (phase + inst_freq / SAMPLE_RATE as f32).fract();
                    sample
                }
            };
            mix[idx] += raw * env * t.gain;
        }
    }

    let data_bytes = (num_samples * 2) as u32;
    let file_size = 36 + data_bytes;
    let mut wav = Vec::with_capacity((44 + data_bytes) as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&file_size.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    let gain = volume.min(100) as f32 / 100.0;
    for s in mix {
        let clamped = (s.clamp(-0.98, 0.98) * 32767.0 * gain) as i16;
        wav.extend_from_slice(&clamped.to_le_bytes());
    }
    wav
}

#[cfg(windows)]
fn play_tones(volume: u32, tones: &[Tone]) {
    let wav = build_wav(tones, volume);
    if let Ok(mut slot) = LAST_WAV.lock() {
        // Stop any previous async memory sound before dropping its buffer.
        unsafe {
            let _ = PlaySoundW(PCWSTR::null(), None, SND_ASYNC);
        }
        *slot = wav;
        let ptr = slot.as_ptr() as *const u16;
        unsafe {
            let _ = PlaySoundW(PCWSTR(ptr), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum SoundKind {
    Click,
    Notify,
    Reminder,
    BreakSoft,
    BreakEscalated,
    BounceSoft,
    BounceHard,
    SlimeStick,
    SlimePeel,
}

impl SoundKind {
    pub fn volume(self, settings: &crate::storage::AppSettings) -> u32 {
        if !settings.sound_enabled || settings.dnd {
            return 0;
        }
        match self {
            Self::Click => settings.click_volume,
            Self::Notify | Self::Reminder | Self::BreakSoft | Self::BreakEscalated => {
                settings.notification_volume
            }
            Self::BounceSoft | Self::BounceHard | Self::SlimeStick | Self::SlimePeel => {
                settings.impact_volume
            }
        }
        .min(100)
    }
}

pub fn play_sound(kind: SoundKind, volume: u32) {
    match kind {
        SoundKind::Click => play_pet_chirp(volume),
        SoundKind::Notify => play_notification_pop(volume),
        SoundKind::Reminder => play_tones(volume, &[0., 0.12, 0.28].map(|start_sec| {
            Tone::fixed(
                if start_sec > 0.2 { 1174.66 } else { 880. },
                start_sec,
                0.09,
                Wave::Triangle,
                0.29,
            )
        })),
        SoundKind::BreakSoft => play_break_chime(volume, false),
        SoundKind::BreakEscalated => play_break_chime(volume, true),
        SoundKind::BounceSoft => play_bounce_impact(volume, false),
        SoundKind::BounceHard => play_bounce_impact(volume, true),
        SoundKind::SlimeStick => play_slime_stick(volume),
        SoundKind::SlimePeel => play_slime_peel(volume),
    }
}

fn play_slime_stick(volume: u32) {
    play_tones(volume, &[
        Tone::sweep(320.0, 95.0, 0.0, 0.085, 0.002, Wave::Sine, 0.28),
        Tone::sweep(130.0, 260.0, 0.045, 0.075, 0.004, Wave::Sine, 0.20),
        Tone::sweep(0.0, 0.0, 0.0, 0.055, 0.002, Wave::Noise, 0.15),
    ]);
}

fn play_slime_peel(volume: u32) {
    play_tones(volume, &[
        Tone::sweep(170.0, 560.0, 0.0, 0.09, 0.003, Wave::Sine, 0.26),
        Tone::sweep(480.0, 740.0, 0.055, 0.055, 0.002, Wave::Triangle, 0.16),
    ]);
}

fn play_bounce_impact(volume: u32, hard: bool) {
    if hard {
        play_tones(volume, &[
            Tone::sweep(260.0, 68.0, 0.0, 0.11, 0.002, Wave::Triangle, 0.34),
            Tone::sweep(420.0, 165.0, 0.0, 0.048, 0.001, Wave::Sine, 0.16),
            Tone::sweep(0.0, 0.0, 0.0, 0.028, 0.001, Wave::Noise, 0.14),
        ]);
    } else {
        play_tones(volume, &[
            Tone::sweep(210.0, 92.0, 0.0, 0.075, 0.003, Wave::Sine, 0.22),
            Tone::sweep(330.0, 175.0, 0.0, 0.032, 0.002, Wave::Triangle, 0.10),
        ]);
    }
}

fn play_break_chime(volume: u32, escalated: bool) {
    if !escalated {
        play_tones(volume, &[
            Tone::fixed(523.25, 0.0, 0.25, Wave::Sine, 0.28),
            Tone::fixed(659.25, 0.14, 0.35, Wave::Sine, 0.28),
        ]);
    } else {
        play_tones(volume, &[
            Tone::fixed(587.33, 0.0, 0.16, Wave::Triangle, 0.30),
            Tone::fixed(783.99, 0.16, 0.16, Wave::Triangle, 0.30),
            Tone::fixed(587.33, 0.34, 0.22, Wave::Triangle, 0.30),
        ]);
    }
}

fn play_notification_pop(volume: u32) {
    play_tones(volume, &[
        Tone::fixed(740.0, 0.0, 0.11, Wave::Sine, 0.18),
        Tone::fixed(987.77, 0.07, 0.14, Wave::Sine, 0.18),
    ]);
}

fn play_pet_chirp(volume: u32) {
    play_tones(volume, &[
        Tone::fixed(660.0, 0.0, 0.08, Wave::Sine, 0.16),
        Tone::fixed(880.0, 0.06, 0.12, Wave::Sine, 0.16),
    ]);
}

#[cfg(target_os = "macos")]
fn play_tones(volume: u32, tones: &[Tone]) {
    let wav = build_wav(tones, volume);
    unsafe { extern "C" { fn pal_sound(data: *const u8, len: usize); }
        pal_sound(wav.as_ptr(), wav.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::AppSettings;

    #[test]
    fn independent_levels_survive_save_and_obey_mute() {
        let settings = AppSettings {
            impact_volume: 0,
            notification_volume: 42,
            click_volume: 120,
            ..AppSettings::default()
        };
        let mut saved: AppSettings =
            serde_json::from_value(serde_json::to_value(settings).unwrap()).unwrap();
        saved.clamp_fields();
        assert_eq!(saved.click_volume, 100);
        use SoundKind::*;
        for (kind, expected) in [
            (BounceSoft, 0), (BounceHard, 0), (SlimeStick, 0), (SlimePeel, 0),
            (Notify, 42), (Reminder, 42), (BreakSoft, 42), (BreakEscalated, 42),
            (Click, 100),
        ] {
            saved.sound_enabled = true;
            saved.dnd = false;
            assert_eq!(kind.volume(&saved), expected);
            saved.dnd = true;
            assert_eq!(kind.volume(&saved), 0);
            saved.dnd = false;
            saved.sound_enabled = false;
            assert_eq!(kind.volume(&saved), 0);
        }
    }

    #[test]
    fn wav_gain_scales_the_final_samples() {
        let tone = [Tone::fixed(440., 0., 0.1, Wave::Sine, 0.6)];
        let peak = |volume| {
            build_wav(&tone, volume)[44..].chunks_exact(2)
                .map(|pair| i16::from_le_bytes([pair[0], pair[1]]).unsigned_abs())
                .max().unwrap()
        };
        assert!(peak(100) > 0);
        assert_eq!(peak(50), peak(100) / 2);
        assert_eq!(peak(0), 0);
    }
}
