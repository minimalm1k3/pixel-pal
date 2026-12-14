use crate::{
    events::{AppEvent, EventBus},
    storage::AppSettings,
};
use serde::Serialize;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
include!("../beat_detector.rs");

extern "C" {
    fn pal_audio_start(on: bool);
    fn pal_audio_read(dest: *mut f32, len: usize) -> usize;
}
pub fn spawn_audio_beat_monitor(bus: EventBus, settings: Arc<Mutex<AppSettings>>) {
    std::thread::spawn(move || {
        let mut running = false;
        let mut analyze = beat_detector(&bus, 48000.);
        let mut data = [0.; 4096];
        loop {
            let enabled = {
                let s = settings.lock().unwrap();
                s.audio_reactive && !s.dnd
            };
            if enabled != running {
                running = enabled;
                unsafe { pal_audio_start(enabled) }
            }
            if running {
                let n = unsafe { pal_audio_read(data.as_mut_ptr(), data.len()) };
                analyze(&data[..n]);
            }
            std::thread::sleep(Duration::from_millis(if running { 33 } else { 400 }));
        }
    });
}
