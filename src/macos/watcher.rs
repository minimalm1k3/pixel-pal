extern "C" {
    #[link_name = "pal_clip_seq"]
    fn GetClipboardSequenceNumber() -> u32;
    fn pal_copy(p: *const u8, n: usize) -> bool;
    fn pal_clip_image(size: *mut u32) -> bool;
    fn pal_power() -> i32;
    fn pal_devices(audio: bool) -> u32;
}
pub fn set_clipboard_text(text: &str) -> Result<(), String> {
    unsafe {
        if !pal_copy(text.as_ptr(), text.len()) {
            return Err("Pasteboard unavailable".into());
        }
        mark_self_clipboard_change(GetClipboardSequenceNumber())
    }
    Ok(())
}
fn read_clipboard_snapshot() -> Option<ClipboardSnapshot> {
    let text = crate::macos::string(1);
    if text.is_empty() {
        let mut size = [0; 2];
        return unsafe { pal_clip_image(size.as_mut_ptr()) }.then_some(ClipboardSnapshot::Image {
            width: size[0],
            height: size[1],
            bgra: None,
        });
    }
    Some(ClipboardSnapshot::Text {
        total_chars: text.chars().count(),
        word_count: text.split_whitespace().count(),
        text,
    })
}
fn match_watched_processes(raw: &str) -> HashSet<String> {
    let names: Vec<String> = raw
        .lines()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let mut found = HashSet::new();
    for (k, label) in WATCHED_PROCESSES {
        let stem = k.trim_end_matches(".exe");
        if names.iter().any(|a| a == stem) {
            found.insert((*label).to_string());
        }
    }
    const MAC_EXTRAS: &[(&str, &str)] = &[
        ("7zz", "7-Zip"),
        ("davinci resolve", "DaVinci Resolve"),
        ("adobe premiere pro", "Premiere Pro"),
        ("premiere pro", "Premiere Pro"),
        ("adobe after effects", "After Effects"),
        ("after effects", "After Effects"),
        ("xcodebuild", "Xcode"),
    ];
    for (needle, label) in MAC_EXTRAS {
        if names.iter().any(|a| a == needle || a.starts_with(needle)) {
            found.insert((*label).to_string());
        }
    }
    found
}
fn scan_watched_processes() -> HashSet<String> {
    match_watched_processes(&crate::macos::string(9))
}

#[test]
fn mac_watched_process_matching() {
    let found = match_watched_processes("ffmpeg\ncargo\nDaVinci Resolve\nAdobe After Effects 2025\n7zz\nSafari\n");
    assert!(found.contains("FFmpeg"));
    assert!(found.contains("Cargo"));
    assert!(found.contains("DaVinci Resolve"));
    assert!(found.contains("After Effects"));
    assert!(found.contains("7-Zip"));
    assert!(!found.contains("Blender"));
}
fn query_removable_drives() -> HashSet<String> {
    std::fs::read_dir("/Volumes")
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.file_name().to_string_lossy().to_string())
        .collect()
}
fn query_hid_device_count() -> u32 {
    unsafe { pal_devices(false) }
}
fn query_audio_endpoint_count(_state: &mut AudioEnumState) -> Option<u32> {
    Some(unsafe { pal_devices(true) })
}
#[allow(non_camel_case_types, non_snake_case)]
#[derive(Default)]
struct SYSTEM_POWER_STATUS {
    BatteryFlag: u8,
    BatteryLifePercent: u8,
    ACLineStatus: u8,
}
#[allow(non_snake_case)]
unsafe fn GetSystemPowerStatus(status: &mut SYSTEM_POWER_STATUS) -> Result<(), ()> {
    let v = pal_power();
    if v < 0 {
        return Err(());
    }
    status.BatteryLifePercent = v as u8;
    status.ACLineStatus = (v >> 8) as u8;
    Ok(())
}
