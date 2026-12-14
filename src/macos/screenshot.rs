use crate::events::{AppEvent, EventBus};
pub fn capture(bus: EventBus, full: bool) {
    std::thread::spawn(move || {
        let mut cmd = std::process::Command::new("/usr/sbin/screencapture");
        cmd.arg("-c");
        if !full {
            cmd.arg("-i");
        }
        if cmd.status().is_ok_and(|s| s.success()) {
            bus.send(AppEvent::ScreenshotDone { saved: false });
        }
    });
}
pub const REMINDER: i32 = 1003;
pub const FINDER: i32 = 1004;
pub const HOTKEY_ID_REGION: i32 = 1001;
pub const HOTKEY_ID_FULL: i32 = 1002;
#[allow(non_camel_case_types)]
type HOT_KEY_MODIFIERS = u32;
const MOD_NOREPEAT: u32 = 0;
const MOD_CONTROL: u32 = 4096;
const MOD_ALT: u32 = 2048;
const MOD_SHIFT: u32 = 512;
const MOD_WIN: u32 = 256;
include!("../hotkeys.rs");
pub fn bind_shortcut(_: (), id: i32, combo: &str) -> bool {
    extern "C" {
        fn pal_bind(id: i32, mods: u32, vk: u32) -> bool;
    }
    let binding = if combo.is_empty() {
        Some((0, 0))
    } else {
        parse_hotkey(combo)
    };
    let Some((mods, vk)) = binding else {
        return false;
    };
    BINDINGS.with_borrow_mut(|map| {
        if map.get(&id).and_then(|s| parse_hotkey(s)) == binding {
            return true;
        }
        if map.values().any(|s| parse_hotkey(s) == binding) || !unsafe { pal_bind(id, mods, vk) } {
            return false;
        }
        if combo.is_empty() {
            map.remove(&id);
        } else {
            map.insert(id, combo.to_owned());
        }
        true
    })
}
