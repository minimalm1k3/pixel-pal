//! Numbered plain-text slots. Only shortcut preferences enter settings.json.
use crate::i18n::{tr, Lang};
use std::cell::{Cell, RefCell};

pub const COUNT: usize = 9;
pub const MENU: i32 = 1005;
pub const STORE: i32 = MENU + 1;
pub const COPY: i32 = STORE + COUNT as i32;
pub const LAST: i32 = COPY + COUNT as i32 - 1;
const CLEAR: i32 = LAST + 1;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Keys {
    pub menu: String,
    pub store: [String; COUNT],
    pub copy: [String; COUNT],
}
impl Default for Keys {
    fn default() -> Self {
        Self {
            menu: "Ctrl+Alt+Shift+V".into(),
            store: Default::default(),
            copy: Default::default(),
        }
    }
}
impl Keys {
    pub fn get(&self, id: i32) -> &str {
        match id {
            MENU => &self.menu,
            STORE..COPY => &self.store[(id - STORE) as usize],
            COPY..=LAST => &self.copy[(id - COPY) as usize],
            _ => "",
        }
    }
    pub fn get_mut(&mut self, id: i32) -> &mut String {
        match id {
            MENU => &mut self.menu,
            STORE..COPY => &mut self.store[(id - STORE) as usize],
            COPY..=LAST => &mut self.copy[(id - COPY) as usize],
            _ => unreachable!(),
        }
    }
}
#[derive(Default)]
struct Slots([Option<String>; COUNT]);
thread_local! {
    static SLOTS: RefCell<Slots> = Default::default();
    static OPEN: Cell<bool> = const { Cell::new(false) };
}
pub fn menu_open() -> bool {
    OPEN.get()
}

struct Menu {
    copy: Vec<String>,
    store: Vec<String>,
    clear: Vec<String>,
    store_title: &'static str,
    clear_title: &'static str,
    mask: u32,
}
impl Slots {
    fn menu(&self, l: Lang, keys: &Keys) -> Menu {
        let mut menu = Menu {
            copy: vec![],
            store: vec![],
            clear: vec![],
            mask: 0,
            store_title: tr(l, "Записать из буфера", "Save from clipboard"),
            clear_title: tr(l, "Очистить слот", "Clear slot"),
        };
        for (i, s) in self.0.iter().enumerate() {
            let n = i + 1;
            let name = format!("{} {n}", tr(l, "Слот", "Slot"));
            let title = if let Some(text) = s {
                menu.mask |= 1 << i;
                let mut chars = text.chars();
                let mut t: String = chars
                    .by_ref()
                    .take(42)
                    .map(|c| {
                        if c.is_control()
                            || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                        {
                            ' '
                        } else {
                            c
                        }
                    })
                    .collect();
                if chars.next().is_some() {
                    t.push('…')
                }
                if t.trim().is_empty() {
                    tr(l, "Пробелы", "Whitespace").into()
                } else {
                    t
                }
            } else {
                tr(l, "Пусто", "Empty").into()
            };
            let hint = |key: &str| {
                if key.is_empty() {
                    String::new()
                } else {
                    format!("    {}", crate::settings_ui::format_hotkey_display(key))
                }
            };
            menu.copy
                .push(format!("{n}   {title}{}", hint(&keys.copy[i])));
            menu.store.push(format!("{name}{}", hint(&keys.store[i])));
            menu.clear.push(name);
        }
        menu
    }
    fn apply(
        &mut self,
        id: i32,
        l: Lang,
        read: impl FnOnce() -> Option<String>,
        write: impl FnOnce(&str) -> bool,
    ) -> String {
        let (base, label) = if (STORE..COPY).contains(&id) {
            let Some(text) = read().filter(|s| !s.is_empty()) else {
                return tr(
                    l,
                    "В буфере нет доступного текста",
                    "No clipboard text available",
                )
                .into();
            };
            self.0[(id - STORE) as usize] = Some(text);
            (STORE, tr(l, "Записано в слот", "Saved to slot"))
        } else if (COPY..=LAST).contains(&id) {
            let Some(s) = self.0[(id - COPY) as usize].as_deref() else {
                return format!("{} {}", tr(l, "Пустой слот", "Empty slot"), id - COPY + 1);
            };
            if !write(s) {
                return tr(l, "Не удалось скопировать текст", "Could not copy text").into();
            }
            (COPY, tr(l, "Скопировано из слота", "Copied from slot"))
        } else if (CLEAR..CLEAR + COUNT as i32).contains(&id) {
            self.0[(id - CLEAR) as usize] = None;
            (CLEAR, tr(l, "Очищен слот", "Cleared slot"))
        } else {
            return String::new();
        };
        format!("{label} {}", id - base + 1)
    }
}

#[cfg(windows)]
type Window = windows::Win32::Foundation::HWND;
#[cfg(target_os = "macos")]
type Window = ();

/// Run without borrowing APP or SLOTS across the native tracking loop.
pub fn run(id: i32, l: Lang, keys: &Keys, window: Window) -> Option<String> {
    if menu_open() {
        return None;
    }
    let id = if id == MENU {
        let model = SLOTS.with_borrow(|s| s.menu(l, keys));
        OPEN.set(true);
        let picked = popup(&model, window);
        OPEN.set(false);
        picked?
    } else {
        id
    };
    let msg = SLOTS.with_borrow_mut(|s| {
        s.apply(
            id,
            l,
            || {
                #[cfg(windows)]
                {
                    crate::settings_ui::read_clipboard_text_simple()
                }
                #[cfg(target_os = "macos")]
                {
                    Some(crate::macos::string(1))
                }
            },
            |text| crate::watcher::set_clipboard_text(text).is_ok(),
        )
    });
    (!msg.is_empty()).then_some(msg)
}
impl crate::companion::CompanionState {
    pub fn slot_notice(&mut self, msg: String) {
        if self.settings.dnd || self.sleeping || self.hub_open {
            return;
        }
        let mut bubble = crate::companion::BubbleState::personal(msg);
        bubble.expires_at =
            Some(std::time::Instant::now() + std::time::Duration::from_millis(1700));
        self.show_bubble(bubble);
    }
}

#[cfg(windows)]
fn popup(m: &Menu, hwnd: Window) -> Option<i32> {
    use windows::core::PCWSTR;
    use windows::Win32::{
        Foundation::{LPARAM, POINT, WPARAM},
        UI::WindowsAndMessaging::*,
    };
    unsafe {
        let root = CreatePopupMenu().ok()?;
        let add = |menu, flags, id, label: &str| {
            let mut text = label.replace('&', "&&");
            if flags == MF_STRING && text.starts_with(|c: char| c.is_ascii_digit()) {
                text.insert(0, '&');
            }
            let wide: Vec<_> = text.encode_utf16().chain([0]).collect();
            AppendMenuW(menu, flags, id, PCWSTR(wide.as_ptr())).is_ok()
        };
        let enabled = |i: usize| {
            if m.mask & (1 << i) != 0 {
                MF_STRING
            } else {
                MF_GRAYED
            }
        };
        for (i, row) in m.copy.iter().enumerate() {
            add(root, enabled(i), COPY as usize + i, row);
        }
        let _ = AppendMenuW(root, MF_SEPARATOR, 0, PCWSTR::null());
        for (title, rows, base) in [
            (m.store_title, &m.store, STORE),
            (m.clear_title, &m.clear, CLEAR),
        ] {
            if let Ok(child) = CreatePopupMenu() {
                for (i, row) in rows.iter().enumerate() {
                    add(
                        child,
                        if base == CLEAR { enabled(i) } else { MF_STRING },
                        base as usize + i,
                        row,
                    );
                }
                if !add(root, MF_POPUP, child.0 as usize, title) {
                    let _ = DestroyMenu(child);
                }
            }
        }
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let previous = GetForegroundWindow();
        let _ = SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            root,
            TPM_LEFTALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        )
        .0;
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(root);
        // Keep Ctrl+V directed at the original editor unless the user switched windows.
        if !previous.0.is_null() && previous != hwnd && GetForegroundWindow() == hwnd {
            let _ = SetForegroundWindow(previous);
        }
        (choice != 0).then_some(choice)
    }
}

#[cfg(target_os = "macos")]
fn popup(m: &Menu, _: Window) -> Option<i32> {
    use std::ffi::{c_char, CString};
    extern "C" {
        fn pal_slots(labels: *const *const c_char, n: i32, mask: u32) -> i32;
    }
    let labels: Vec<_> = m
        .copy
        .iter()
        .chain(&m.store)
        .chain(&m.clear)
        .map(String::as_str)
        .chain([m.store_title, m.clear_title])
        .map(|s| CString::new(s).unwrap_or_default())
        .collect();
    let ptrs: Vec<_> = labels.iter().map(|s| s.as_ptr()).collect();
    let choice = unsafe { pal_slots(ptrs.as_ptr(), COUNT as i32, m.mask) };
    if choice < 0 || choice >= 3 * COUNT as i32 {
        return None;
    }
    Some([COPY, STORE, CLEAR][choice as usize / COUNT] + choice % COUNT as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nine_independent_slots_preserve_whitespace_and_unicode() {
        let mut data = Slots::default();
        let text = |i| format!("   {i} &\t🌻\r\n{}  ", "д".repeat(9000));
        for i in 0..COUNT as i32 {
            data.apply(STORE + i, Lang::Ru, || Some(text(i)), |_| panic!());
            data.apply(STORE + i, Lang::Ru, || None, |_| panic!());
        }
        let menu = data.menu(Lang::Ru, &Keys::default());
        assert_eq!(menu.mask, (1 << COUNT) - 1);
        assert!(menu
            .copy
            .iter()
            .all(|v| v.chars().count() < 60 && !v.contains('\t') && !v.contains('\r')));
        for i in 0..COUNT as i32 {
            let mut out = String::new();
            data.apply(COPY + i, Lang::En, || panic!(), |_| false);
            let status = data.apply(
                COPY + i,
                Lang::En,
                || panic!(),
                |s| {
                    out = s.into();
                    true
                },
            );
            assert_eq!(out, text(i));
            assert_eq!(status, format!("Copied from slot {}", i + 1));
            data.apply(CLEAR + i, Lang::En, || panic!(), |_| panic!());
            assert!(data
                .apply(COPY + i, Lang::En, || panic!(), |_| panic!())
                .contains("Empty"));
        }
        assert_eq!(data.menu(Lang::En, &Keys::default()).mask, 0);
    }
    #[test]
    fn shortcut_round_trip_and_old_settings() {
        let mut old = serde_json::to_value(crate::storage::AppSettings::default()).unwrap();
        old.as_object_mut().unwrap().remove("clipSlots");
        let mut settings: crate::storage::AppSettings = serde_json::from_value(old).unwrap();
        assert_eq!(settings.clip_slots.menu, "Ctrl+Alt+Shift+V");
        for id in MENU..=LAST {
            let key = format!("Ctrl+Shift+F{}", id - MENU + 1);
            assert!(crate::screenshot::parse_hotkey(&key).is_some());
            *settings.clip_slots.get_mut(id) = key;
        }
        let saved = serde_json::to_string(&settings).unwrap();
        let restored: crate::storage::AppSettings = serde_json::from_str(&saved).unwrap();
        for id in MENU..=LAST {
            assert_eq!(
                restored.clip_slots.get(id),
                format!("Ctrl+Shift+F{}", id - MENU + 1)
            );
        }
    }
    #[cfg(windows)]
    #[test]
    fn slot_keys_share_global_conflict_checks() {
        use crate::screenshot::{bind_shortcut, registered};
        let hwnd = windows::Win32::Foundation::HWND::default();
        let mut candidates = (13..=23).map(|i| format!("Ctrl+Shift+F{i}"));
        let key = candidates.find(|s| bind_shortcut(hwnd, STORE, s)).unwrap();
        let other = candidates.find(|s| bind_shortcut(hwnd, LAST, s)).unwrap();
        assert!(!bind_shortcut(hwnd, LAST, &key));
        assert!(!bind_shortcut(hwnd, MENU, &other));
        assert!(registered(LAST) && registered(STORE));
        assert!(bind_shortcut(hwnd, LAST, ""));
        assert!(bind_shortcut(hwnd, MENU, &other));
        assert!(bind_shortcut(hwnd, MENU, ""));
        assert!(bind_shortcut(hwnd, STORE, ""));
    }
}
