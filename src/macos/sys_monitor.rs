use serde::Serialize;
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiskSpaceMetric {
    pub letter: String,
    pub used_pct: Option<f32>,
    pub free_gb: Option<f32>,
    pub total_gb: Option<f32>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SysMetricsPayload {
    pub cpu_pct: f32,
    pub ram_pct: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub gpu_pct: Option<f32>,
    pub vram_pct: Option<f32>,
    pub vram_used_gb: Option<f32>,
    pub vram_total_gb: Option<f32>,
    pub disk_read_mbs: f32,
    pub disk_write_mbs: f32,
    pub disk_letter: String,
    pub disk_used_pct: Option<f32>,
    pub disk_free_gb: Option<f32>,
    pub disk_total_gb: Option<f32>,
    pub disks: Vec<DiskSpaceMetric>,
    pub net_down_kbs: f32,
    pub net_up_kbs: f32,
    pub battery_pct: Option<u8>,
    pub battery_charging: bool,
    pub uptime_sec: u64,
}
pub fn list_local_drives() -> Vec<String> {
    let mut drives = vec!["/".to_owned()];
    if let Ok(entries) = std::fs::read_dir("/Volumes") {
        drives.extend(
            entries
                .flatten()
                .filter(|e| !e.path().is_symlink())
                .map(|e| e.path().display().to_string()),
        );
    }
    drives
}
use crate::{
    events::{AppEvent, EventBus},
    storage::AppSettings,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};
extern "C" {
    fn pal_metrics(values: *mut u64);
    fn pal_power() -> i32;
    fn pal_disk(path: *const u8, n: usize, values: *mut u64) -> bool;
}
pub fn spawn(
    bus: EventBus,
    settings: Arc<Mutex<AppSettings>>,
    preview: Arc<AtomicBool>,
    force: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        let mut prev = [0u64; 12];
        let mut last = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let s = settings.lock().unwrap().clone();
            if !force.swap(false, Ordering::Relaxed)
                && (!s.sys_monitor_enabled && !preview.load(Ordering::Relaxed)
                    || last.elapsed().as_secs() < s.sys_monitor_interval_sec as u64)
            {
                continue;
            }
            let mut v = [0u64; 12];
            unsafe { pal_metrics(v.as_mut_ptr()) }
            let elapsed = last.elapsed().as_secs_f32();
            last = Instant::now();
            let rate = |i: usize| {
                if prev[1] == 0 {
                    0.
                } else {
                    v[i].saturating_sub(prev[i]) as f32 / elapsed
                }
            };
            let gb = |n: u64| n as f32 / 1073741824.;
            let disks = s
                .effective_sys_monitor_disks()
                .into_iter()
                .map(|letter| {
                    let mut bytes = [0; 2];
                    let ok = unsafe { pal_disk(letter.as_ptr(), letter.len(), bytes.as_mut_ptr()) }
                        && bytes[1] > 0;
                    DiskSpaceMetric {
                        letter,
                        used_pct: ok.then(|| 100. * (1. - bytes[0] as f32 / bytes[1] as f32)),
                        free_gb: ok.then(|| gb(bytes[0])),
                        total_gb: ok.then(|| gb(bytes[1])),
                    }
                })
                .collect::<Vec<_>>();
            let d = &disks[0];
            let power = unsafe { pal_power() };
            let vram = v[10].saturating_add(v[11]);
            let has_vram = v[10] > 0 && v[11] > 0;
            bus.send(AppEvent::SysMetrics(SysMetricsPayload {
                cpu_pct: (100. * rate(0) / rate(1).max(1.)).clamp(0., 100.),
                ram_pct: 100. * v[2] as f32 / v[3].max(1) as f32,
                ram_used_gb: gb(v[2]),
                ram_total_gb: gb(v[3]),
                gpu_pct: v[9].checked_sub(1).map(|p| p as f32 / 100.),
                vram_pct: has_vram.then(|| 100. * v[10] as f32 / vram as f32),
                vram_used_gb: has_vram.then(|| gb(v[10])),
                vram_total_gb: has_vram.then(|| gb(vram)),
                disk_read_mbs: rate(7) / 1048576.,
                disk_write_mbs: rate(8) / 1048576.,
                disk_letter: d.letter.clone(),
                disk_used_pct: d.used_pct,
                disk_free_gb: d.free_gb,
                disk_total_gb: d.total_gb,
                disks,
                net_down_kbs: rate(4) / 1024.,
                net_up_kbs: rate(5) / 1024.,
                battery_pct: (power >= 0).then_some(power as u8),
                battery_charging: power >= 256,
                uptime_sec: v[6],
            }));
            prev = v;
        }
    });
}
