#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![allow(dead_code)]

mod accessory_sprites;
mod achievements;
mod activity;
mod activity_sprites;
#[cfg_attr(target_os = "macos", path = "macos/audio_beat.rs")]
mod audio_beat;
mod companion;
mod clip_slots;
mod motion;
mod parachute;
mod cursor_finder;
#[cfg_attr(target_os = "macos", path = "macos/d2d.rs")]
mod d2d;
mod daily_stats;
mod desktop_runtime;
mod events;
mod file_actions;
mod i18n;
mod memory;
#[cfg_attr(target_os = "macos", path = "macos/notifications.rs")]
mod notifications;
mod pointer;
mod radial_menu;
mod reminders;
mod remote_display;
#[cfg_attr(target_os = "macos", path = "macos/screenshot.rs")]
mod screenshot;
mod screenshot_ui;
mod settings_ui;
mod skin_engine;
mod skins;
mod smoke_timer;
mod sound;
mod storage;
#[cfg_attr(target_os = "macos", path = "macos/sys_monitor.rs")]
mod sys_monitor;
mod sys_monitor_fmt;
mod sys_volume;
mod updater;
mod viral_cards;
mod watcher;
#[cfg_attr(target_os = "macos", path = "macos/win_monitor.rs")]
mod win_monitor;

fn format_panic_report(info: &std::panic::PanicHookInfo<'_>) -> String {
    let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic payload>".to_string()
    };
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_else(|| "<unknown>".to_string());
    let thread = std::thread::current()
        .name()
        .unwrap_or("<unnamed>")
        .to_string();
    let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    let bt = std::backtrace::Backtrace::force_capture();
    format!(
        "=== Pixel Pal v{} ({}/{}) crash at {} ===\nthread: {}\nlocation: {}\nmessage: {}\nbacktrace:\n{}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        ts,
        thread,
        location,
        payload,
        bt,
    )
}

fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Ok(dir) = storage::data_dir() {
            let path = dir.join("crash.log");
            let truncate = std::fs::metadata(&path)
                .map(|m| m.len() > 256 * 1024)
                .unwrap_or(false);
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .append(!truncate)
                .truncate(truncate)
                .open(&path)
            {
                use std::io::Write;
                let report = format_panic_report(info);
                let _ = f.write_all(report.as_bytes());
                let _ = f.flush();
            }
        }
        prev(info);
    }));
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
fn main() {
    install_panic_hook();
    macos::run();
}

#[cfg(windows)]
fn main() {
    install_panic_hook();
    desktop::run();
}

#[cfg(windows)]
mod desktop {
use super::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::{implement, w};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, POINTL, WPARAM};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, OleInitialize, OleUninitialize, RegisterDragDrop,
    ReleaseStgMedium, RevokeDragDrop, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_CONTROL, VK_ESCAPE,
};
const WM_MOUSELEAVE: u32 = 0x02A3;
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, Shell_NotifyIconW, HDROP, NIF_ICON, NIF_MESSAGE,
    NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DispatchMessageW, GetCursorPos, GetMessageW, KillTimer, LoadCursorW, LoadIconW,
    PostMessageW, PostQuitMessage, RegisterClassW, SetCursor, SetForegroundWindow, SetTimer,
    ShowWindow, TrackPopupMenu, TranslateMessage, CS_DBLCLKS, IDC_ARROW, IDC_HAND, IDC_SIZENESW,
    IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG,
    SW_HIDE, SW_SHOWNOACTIVATE, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, WM_DESTROY,
    WM_DROPFILES, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NULL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER,
    WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use companion::{compute_main_window_size, CompanionState, HitAction, HubResizeDir};
use d2d::{D2dContext, LayeredSurface};
use events::{AppEvent, EventBus, WM_APP_EVENT, WM_APP_TRAY};
use radial_menu::RadialMenuState;
use remote_display::{RemoteCommand, RemoteServerHandle};

const MAIN_CLASS: windows::core::PCWSTR = w!("PixelPalNativeMain");
const HUD_CLASS: windows::core::PCWSTR = w!("PixelPalNativeHud");
const RADIAL_CLASS: windows::core::PCWSTR = w!("PixelPalNativeRadial");
const ANIM_TIMER_ID: usize = 1;

const TRAY_REMINDER: u32 = 1012;
const TRAY_CMD_SHOW: u32 = 1001;
const TRAY_CMD_SETTINGS: u32 = 1002;
const TRAY_CMD_SYS_MONITOR: u32 = 1003;
const TRAY_CMD_DND: u32 = 1004;
const TRAY_CMD_SCREENSHOT: u32 = 1005;
const TRAY_CMD_TEST_BREAK: u32 = 1006;
const TRAY_CMD_RESET_TIMER: u32 = 1007;
const TRAY_CMD_RESET_POS: u32 = 1008;
const TRAY_CMD_QUIT: u32 = 1009;
const TRAY_CMD_AWAY_BREAK: u32 = 1010;
const TRAY_CMD_REMOTE_DISPLAY: u32 = 1011;

struct AppRuntime {
    finder: cursor_finder::Finder,
    main_hwnd: HWND,
    hud_hwnd: HWND,
    radial_hwnd: HWND,
    d2d: D2dContext,
    main_surf: LayeredSurface,
    hud_surf: LayeredSurface,
    radial_surf: LayeredSurface,
    hud_visible: bool,
    hud_below: bool,
    radial_visible: bool,
    radial_mouse_tracked: bool,
    radial: RadialMenuState,
    radial_last_step: Instant,
    companion: CompanionState,
    rx: mpsc::Receiver<AppEvent>,
    shared_settings: Arc<Mutex<storage::AppSettings>>,
    sys_preview_flag: Arc<AtomicBool>,
    sys_force_flag: Arc<AtomicBool>,
    remote: RemoteServerHandle,
    last_remote_hub_push: Instant,
    last_fs_check: Instant,
    mouse_tracked: bool,
    last_hovered_action: Option<HitAction>,
    timer_ms: u32,
}

thread_local! {
    static APP: RefCell<Option<AppRuntime>> = const { RefCell::new(None) };
}

fn hdrop_formatetc() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn data_object_has_files(obj: &IDataObject) -> bool {
    unsafe { obj.QueryGetData(&hdrop_formatetc()).is_ok() }
}

fn extract_dropped_paths(obj: &IDataObject) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let Ok(mut stg) = (unsafe { obj.GetData(&hdrop_formatetc()) }) else {
        return paths;
    };
    unsafe {
        let hglobal = stg.u.hGlobal;
        if !hglobal.is_invalid() {
            let hdrop = HDROP(hglobal.0);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    let got = DragQueryFileW(hdrop, i, Some(&mut buf));
                    if got > 0 {
                        paths.push(PathBuf::from(String::from_utf16_lossy(&buf[..got as usize])));
                    }
                }
            }
        }
        ReleaseStgMedium(&mut stg);
    }
    paths
}

#[implement(IDropTarget)]
struct CompanionDropTarget {
    hwnd: HWND,
    has_files: Cell<bool>,
}

use std::cell::Cell;

impl IDropTarget_Impl for CompanionDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Option<&IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let ok = pdataobj.map(data_object_has_files).unwrap_or(false);
        self.has_files.set(ok);
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
            }
        }
        if ok {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.companion.set_file_drag_over(true);
                        app.adjust_timer_rate();
                        app.present_main();
                    }
                }
            });
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let ok = self.has_files.get();
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
            }
        }
        if ok {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        if !app.companion.file_drag_over {
                            app.companion.set_file_drag_over(true);
                            app.adjust_timer_rate();
                            app.present_main();
                        }
                    }
                }
            });
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        self.has_files.set(false);
        APP.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(app) = guard.as_mut() {
                    app.companion.set_file_drag_over(false);
                    app.adjust_timer_rate();
                    app.present_main();
                }
            }
        });
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Option<&IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        self.has_files.set(false);
        let paths = pdataobj.map(extract_dropped_paths).unwrap_or_default();
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = if paths.is_empty() { DROPEFFECT_NONE } else { DROPEFFECT_COPY };
            }
        }
        APP.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(app) = guard.as_mut() {
                    app.companion.set_file_drag_over(false);
                    app.adjust_timer_rate();
                    if !paths.is_empty() {
                        app.companion.bus.send(AppEvent::FilesDropped(paths));
                    }
                    app.present_main();
                    app.update_hud();
                }
            }
        });
        Ok(())
    }
}

pub(super) fn run() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
    }

    let mut settings = storage::load_settings();
    settings.autostart = win_monitor::get_autostart();
    if settings.remote_display_token.trim().is_empty() {
        settings.remote_display_token = remote_display::generate_token();
        let _ = storage::save_settings(&settings);
    }
    if std::env::args().any(|a| a == "--show-hud") {
        settings.sys_monitor_enabled = true;
    }
    let achievements = storage::load_achievements();

    if settings.replace_windows_toasts {
        let _ = win_monitor::set_windows_toasts_suppressed(true);
    }

    let (bus, rx) = EventBus::new();
    let shared_settings = Arc::new(Mutex::new(settings.clone()));
    let sys_preview_flag = Arc::new(AtomicBool::new(false));
    let sys_force_flag = Arc::new(AtomicBool::new(false));

    unsafe {
        let Ok(hmod) = GetModuleHandleW(None) else {
            return;
        };
        let hinst: HINSTANCE = hmod.into();

        let hicon = LoadIconW(hinst, windows::core::PCWSTR(1 as *const u16)).unwrap_or_default();
        let wc_main = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(main_wnd_proc),
            hInstance: hinst,
            hIcon: hicon,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: MAIN_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc_main);

        let wc_hud = WNDCLASSW {
            lpfnWndProc: Some(hud_wnd_proc),
            hInstance: hinst,
            lpszClassName: HUD_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc_hud);

        let wc_radial = WNDCLASSW {
            lpfnWndProc: Some(radial_wnd_proc),
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: RADIAL_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc_radial);

        let Ok(main_hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            MAIN_CLASS,
            w!("Pixel Pal"),
            WS_POPUP,
            100,
            100,
            480,
            460,
            None,
            None,
            hinst,
            None,
        ) else {
            return;
        };

        // Owned click-through layered HUD window
        let Ok(hud_hwnd) = CreateWindowExW(
            WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE,
            HUD_CLASS,
            w!("Pixel Pal HUD"),
            WS_POPUP,
            0,
            0,
            220,
            120,
            main_hwnd,
            None,
            hinst,
            None,
        ) else {
            return;
        };

        // Owned interactive layered semi-radial hover menu (alpha == 0 pixels are click-through!)
        let Ok(radial_hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            RADIAL_CLASS,
            w!("Pixel Pal Radial"),
            WS_POPUP,
            0,
            0,
            260,
            260,
            main_hwnd,
            None,
            hinst,
            None,
        ) else {
            return;
        };

        let drop_target: IDropTarget = CompanionDropTarget {
            hwnd: main_hwnd,
            has_files: Cell::new(false),
        }
        .into();
        if RegisterDragDrop(main_hwnd, &drop_target).is_err() {
            DragAcceptFiles(main_hwnd, true);
        }
        bus.bind_hwnd(main_hwnd);

        let dpi = GetDpiForWindow(main_hwnd);
        let dpi_scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };

        let Ok(d2d) = D2dContext::new() else {
            return;
        };
        let mut companion = CompanionState::new(bus.clone(), settings.clone(), achievements, dpi_scale);
        let remote = RemoteServerHandle::start(
            bus.clone(),
            settings.remote_display_enabled,
            settings.remote_display_port,
            settings.remote_display_token.clone(),
            companion.compiled_skin.skin.name.clone(),
        );
        companion.remote_handle = Some(remote.clone());
        companion.remote_hidden = settings.remote_display_mode == "phone_only";

        // Initial position (clamped to current monitor work area so pet & overlays never start off-screen)
        let wa = win_monitor::get_monitor_work_area_for_hwnd(main_hwnd);
        companion.last_wa = wa;
        if let (Some(px), Some(py)) = (settings.pos_x, settings.pos_y) {
            let (min_x, max_x, min_y, max_y) = companion.drag_bounds(wa);
            companion.win_x = px.clamp(min_x, max_x);
            companion.win_y = py.clamp(min_y, max_y);
        } else {
            companion.win_x = wa.work.x + wa.work.w - companion.win_w - 28;
            companion.win_y = wa.work.y + wa.work.h - companion.win_h - 10;
        }
        if settings.dock_to_taskbar {
            companion.snap_to_taskbar(wa);
        }
        if let Some(tab) = desktop_runtime::parse_cli_hub_arg() {
            companion.bubbles.clear();
            companion.hub_open = true;
            companion.hub_tab = tab;
        }

        let Ok(main_surf) = LayeredSurface::new(&d2d, companion.win_w, companion.win_h) else {
            return;
        };
        let Ok(hud_surf) = LayeredSurface::new(&d2d, 220, 120) else {
            return;
        };
        let Ok(radial_surf) = LayeredSurface::new(&d2d, 260, 260) else {
            return;
        };

        // Register global hotkeys & system tray icon
        if screenshot::register_startup(main_hwnd, &mut settings) {
            companion.settings.reminder_hotkey = settings.reminder_hotkey.clone();
            *shared_settings.lock().unwrap() = settings.clone();
            let _ = storage::save_settings_file(&settings);
            if !settings.dnd {
                let text = i18n::tr(
                    companion.lang(),
                    "Alt + Shift + R занято. Напоминания открываются по",
                    "Alt + Shift + R is busy. Open reminders with",
                );
                companion.show_bubble(companion::BubbleState::personal(
                    format!("{text} {}", settings.reminder_hotkey.replace('+', " + "))));
            }
        }
        add_tray_icon(main_hwnd, hicon);

        let mut runtime = AppRuntime {
            finder: Default::default(),
            main_hwnd,
            hud_hwnd,
            radial_hwnd,
            d2d,
            main_surf,
            hud_surf,
            radial_surf,
            hud_visible: false,
            hud_below: false,
            radial_visible: false,
            radial_mouse_tracked: false,
            radial: RadialMenuState::default(),
            radial_last_step: Instant::now(),
            companion,
            rx,
            shared_settings: shared_settings.clone(),
            sys_preview_flag: sys_preview_flag.clone(),
            sys_force_flag: sys_force_flag.clone(),
            remote: remote.clone(),
            last_remote_hub_push: Instant::now() - Duration::from_secs(10),
            last_fs_check: Instant::now() - Duration::from_secs(2),
            mouse_tracked: false,
            last_hovered_action: None,
            timer_ms: 40,
        };
        runtime.present_main();
        runtime.update_hud();
        let init_visible = !runtime.companion.is_desktop_hidden();

        APP.with(|cell| {
            *cell.borrow_mut() = Some(runtime);
        });

        if init_visible {
            let _ = ShowWindow(main_hwnd, SW_SHOWNOACTIVATE);
        }
        let _ = SetTimer(main_hwnd, ANIM_TIMER_ID, 40, None);

        // Spawn lightweight background monitors
        desktop_runtime::spawn_activity_monitor(bus.clone());
        audio_beat::spawn_audio_beat_monitor(bus.clone(), shared_settings.clone());
        notifications::spawn_notification_watcher(bus.clone(), shared_settings.clone());
        watcher::spawn_watcher(bus.clone(), shared_settings.clone());
        sys_monitor::spawn_sys_metrics_monitor(
            bus.clone(),
            shared_settings.clone(),
            sys_preview_flag.clone(),
            sys_force_flag.clone(),
        );

        if settings.auto_check_updates {
            let ubus = bus.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(6));
                if let Ok(info) = updater::check_for_updates() {
                    if info.has_update {
                        ubus.send(AppEvent::UpdateAvailable(info));
                    }
                }
            });
        }

        desktop_runtime::dispatch_cli(&bus);

        // Main Win32 message loop
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Clean shutdown
        let _ = RevokeDragDrop(main_hwnd);
        remove_tray_icon(main_hwnd);
        APP.with(|cell| {
            if let Some(mut app) = cell.borrow_mut().take() {
                app.companion.daily_stats.save();
                memory::STORE.with_borrow_mut(|m| m.save());
                let _ = storage::save_achievements(&app.companion.achievements);
                if app.companion.settings.replace_windows_toasts {
                    let _ = win_monitor::set_windows_toasts_suppressed(false);
                }
            }
        });
        OleUninitialize();
    }
}

fn add_tray_icon(hwnd: HWND, hicon: windows::Win32::UI::WindowsAndMessaging::HICON) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_APP_TRAY,
        hIcon: hicon,
        ..Default::default()
    };
    let tip = "Pixel Pal";
    for (i, u) in tip.encode_utf16().enumerate().take(nid.szTip.len() - 1) {
        nid.szTip[i] = u;
    }
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

fn remove_tray_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

impl AppRuntime {
    fn present_main(&mut self) {
        if self.companion.hub_open || settings_ui::popup_open() {
            self.companion.hovered_pet = false;
            self.companion.hover_leave_at = None;
            self.hide_radial_immediate();
        }
        if self.companion.is_desktop_hidden() {
            if self.remote.is_connected() {
                let is_asleep = self.companion.render_skin_stage();
                self.remote.push_frame(
                    &self.companion.skin_stage.pixels,
                    skin_engine::STAGE_W as u16,
                    skin_engine::STAGE_H as u16,
                    is_asleep,
                );
                self.remote
                    .push_state_json(self.companion.build_remote_state_json(), false);
            }
            self.companion.needs_redraw = false;
            return;
        }
        // Invariant: NEVER leave the owned topmost PC Monitor HUD visible on top of any bubble, Hub, or Mini-Player!
        if self.hud_visible && !self.companion.should_show_hud() {
            unsafe {
                let _ = ShowWindow(self.hud_hwnd, SW_HIDE);
            }
            self.hud_visible = false;
            self.companion.hud_needs_redraw = false;
        }
        self.companion.last_wa = self.companion.pet_work_area();
        if self
            .main_surf
            .resize_if_needed(&self.d2d, self.companion.win_w, self.companion.main_surface_height())
            .is_err()
        {
            return;
        }
        self.companion.render_main(&self.d2d, &mut self.main_surf);
        let alpha = (self.companion.settings.opacity.clamp(0.25, 1.0) * 255.0).round() as u8;
        let _ = self.main_surf.present_layered(
            self.main_hwnd,
            self.companion.main_surface_x(),
            self.companion.win_y,
            alpha,
        );
        if self.remote.is_connected() {
            let is_asleep = self.companion.sleeping || self.companion.settings.dnd;
            self.remote.push_frame(
                &self.companion.skin_stage.pixels,
                skin_engine::STAGE_W as u16,
                skin_engine::STAGE_H as u16,
                is_asleep,
            );
            self.remote
                .push_state_json(self.companion.build_remote_state_json(), false);
        }
    }

    fn sync_remote_visibility(&mut self) {
        let should_hide = match self.companion.settings.remote_display_mode.as_str() {
            "phone_only" => true,
            "both" => false,
            _ => self.remote.is_connected(),
        };
        if self.companion.remote_hidden != should_hide {
            self.companion.remote_hidden = should_hide;
            self.sync_visibility();
        }
    }

    fn push_remote_snapshot(&mut self, force_state: bool, force_hub: bool) {
        if !self.remote.is_connected() {
            return;
        }
        if self.companion.is_desktop_hidden() {
            let is_asleep = self.companion.render_skin_stage();
            self.remote.push_frame(
                &self.companion.skin_stage.pixels,
                skin_engine::STAGE_W as u16,
                skin_engine::STAGE_H as u16,
                is_asleep,
            );
        }
        self.remote
            .push_state_json(self.companion.build_remote_state_json(), force_state);
        if force_hub || self.last_remote_hub_push.elapsed() >= Duration::from_secs(2) {
            self.last_remote_hub_push = Instant::now();
            self.remote
                .push_hub_json(self.companion.build_remote_hub_json());
        }
    }

    fn update_hud(&mut self) {
        let show = self.companion.should_show_hud();
        if !show {
            if self.hud_visible {
                unsafe {
                    let _ = ShowWindow(self.hud_hwnd, SW_HIDE);
                }
                self.hud_visible = false;
            }
            self.companion.hud_needs_redraw = false;
            return;
        }

        let wa = self.companion.pet_work_area();
        // First render with previous below flag to know exact dimensions
        if let Ok((hw, hh)) =
            self.companion
                .render_hud(&self.d2d, &mut self.hud_surf, self.hud_below)
        {
            let (hx, hy, below) = self.companion.compute_hud_pos(hw, hh, wa);
            if below != self.hud_below {
                self.hud_below = below;
                let _ = self
                    .companion
                    .render_hud(&self.d2d, &mut self.hud_surf, self.hud_below);
            }
            let alpha = (self.companion.settings.opacity.clamp(0.25, 1.0) * 255.0).round() as u8;
            let _ = self.hud_surf.present_layered(self.hud_hwnd, hx, hy, alpha);
            if !self.hud_visible {
                unsafe {
                    let _ = ShowWindow(self.hud_hwnd, SW_SHOWNOACTIVATE);
                }
                self.hud_visible = true;
            }
        }
        self.companion.hud_needs_redraw = false;
    }

    fn hide_radial_immediate(&mut self) {
        self.radial_mouse_tracked = false;
        self.companion.hovered_radial = false;
        self.companion.radial_bridge = false;
        self.radial.reset();
        if self.radial_visible {
            unsafe {
                let _ = ShowWindow(self.radial_hwnd, SW_HIDE);
            }
            self.radial_visible = false;
        }
    }

    fn update_radial(&mut self) {
        if self.companion.hub_open || settings_ui::popup_open() {
            self.hide_radial_immediate();
            return;
        }
        let visible_now = !self.companion.is_desktop_hidden() && self.radial.progress > 0.001;
        if !visible_now {
            if self.radial_visible {
                unsafe {
                    let _ = ShowWindow(self.radial_hwnd, SW_HIDE);
                }
                self.radial_visible = false;
            }
            return;
        }

        let bounds = self.companion.pet_screen_bounds();
        let wa = win_monitor::get_monitor_work_area_for_point(bounds.0, bounds.1);
        let top_occupied = self.companion.overlay_occupies_top();
        let bottom_occupied = self.companion.overlay_occupies_bottom();
        let overlay_bottom_y = self.companion.overlay_bottom_screen_y();
        if self
            .radial
            .render(
                &self.d2d,
                &mut self.radial_surf,
                bounds,
                wa,
                self.companion.dpi_scale,
                self.companion.lang(),
                self.companion.settings.sys_monitor_enabled,
                self.companion.settings.dock_to_taskbar,
                self.companion.away_started_at.is_some(),
                top_occupied,
                bottom_occupied,
                overlay_bottom_y,
            )
            .is_ok()
        {
            let _ = self.radial_surf.present_layered(
                self.radial_hwnd,
                self.radial.win_x,
                self.radial.win_y,
                255,
            );
            if !self.radial_visible {
                unsafe {
                    let _ = ShowWindow(self.radial_hwnd, SW_SHOWNOACTIVATE);
                }
                self.radial_visible = true;
            }
        }
    }

    fn sync_visibility(&mut self) {
        let visible = !self.companion.is_desktop_hidden();
        unsafe {
            let _ = ShowWindow(
                self.main_hwnd,
                if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
            );
        }
        if !visible {
            self.hide_radial_immediate();
        }
        if visible {
            self.present_main();
        }
        self.update_hud();
    }

    fn adjust_timer_rate(&mut self) {
        let desired_ms = self.companion.frame_interval(self.finder.fast(), &self.radial);
        if desired_ms != self.timer_ms {
            self.timer_ms = desired_ms;
            unsafe {
                let _ = SetTimer(self.main_hwnd, ANIM_TIMER_ID, desired_ms, None);
            }
        }
    }

    fn start_screenshot(&mut self, full: bool) {
        self.finder.hide();
        if screenshot_ui::is_open() {
            return;
        }
        self.hide_radial_immediate();
        let was_visible = !self.companion.is_desktop_hidden();
        unsafe {
            if was_visible {
                let _ = ShowWindow(self.main_hwnd, SW_HIDE);
            }
            if self.hud_visible {
                let _ = ShowWindow(self.hud_hwnd, SW_HIDE);
            }
        }
        std::thread::sleep(Duration::from_millis(80));
        let cap = screenshot::capture_virtual_screen();
        unsafe {
            if was_visible {
                let _ = ShowWindow(self.main_hwnd, SW_SHOWNOACTIVATE);
            }
            if self.hud_visible && self.companion.should_show_hud() {
                let _ = ShowWindow(self.hud_hwnd, SW_SHOWNOACTIVATE);
            } else {
                self.hud_visible = false;
            }
        }
        if let Ok(capture) = cap {
            let _ = screenshot_ui::open_editor(
                self.main_hwnd,
                self.companion.bus.clone(),
                self.companion.lang(),
                capture,
                full,
            );
        }
    }

    fn handle_tray_cmd(&mut self, cmd: u32) {
        match cmd {
            TRAY_CMD_SHOW => {
                self.companion.user_hidden = !self.companion.user_hidden;
                self.sync_visibility();
            }
            TRAY_REMINDER => self.open_settings(Some("quick")),
            TRAY_CMD_SETTINGS => {
                self.open_settings(None);
            }
            TRAY_CMD_SYS_MONITOR => {
                self.companion.settings.sys_monitor_enabled =
                    !self.companion.settings.sys_monitor_enabled;
                let _ = storage::save_settings(&self.companion.settings);
                *self.shared_settings.lock().unwrap() = self.companion.settings.clone();
                settings_ui::push_quick_toggles(
                    self.companion.settings.sys_monitor_enabled,
                    self.companion.settings.dock_to_taskbar,
                );
                if self.companion.settings.sys_monitor_enabled {
                    self.sys_force_flag.store(true, Ordering::Relaxed);
                }
                self.companion.hud_needs_redraw = true;
                self.update_hud();
                if self.radial_visible {
                    self.update_radial();
                }
            }
            TRAY_CMD_DND => {
                let prev_dnd = self.companion.settings.dnd;
                self.companion.settings.dnd = !prev_dnd;
                let _ = storage::save_settings(&self.companion.settings);
                *self.shared_settings.lock().unwrap() = self.companion.settings.clone();
                settings_ui::push_dnd(self.companion.settings.dnd);
                self.companion.apply_dnd_transition(prev_dnd);
                self.present_main();
                self.update_hud();
                self.adjust_timer_rate();
            }
            TRAY_CMD_SCREENSHOT => {
                self.start_screenshot(false);
            }
            TRAY_CMD_TEST_BREAK => {
                self.companion.show_break_bubble(false);
                self.present_main();
                self.update_hud();
            }
            TRAY_CMD_RESET_TIMER => {
                let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                self.companion.handle_event(AppEvent::ResetBreakTimer, wa);
                self.present_main();
                self.update_hud();
            }
            TRAY_CMD_AWAY_BREAK => {
                self.companion.toggle_away_break();
                self.present_main();
                self.update_hud();
            }
            TRAY_CMD_RESET_POS => {
                let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                self.companion.handle_event(AppEvent::ResetWindowPosition, wa);
                self.present_main();
                self.update_hud();
            }
            TRAY_CMD_REMOTE_DISPLAY => {
                self.open_settings(Some("remote"));
            }
            TRAY_CMD_QUIT => unsafe {
                PostQuitMessage(0);
            },
            _ => {}
        }
    }

    fn open_settings(&mut self, tab: Option<&str>) {
        self.open_panel(tab, None);
    }

    fn open_panel(&mut self, tab: Option<&str>, files: Option<file_actions::DropMenu>) {
        let (cx, _, _, top, _, bottom) = self.companion.pet_screen_bounds();
        if tab == Some("quick") {
            self.companion.radial_suppressed = true;
            self.companion.hovered_pet = false;
            self.companion.hovered_radial = false;
            self.hide_radial_immediate();
        } else {
            self.companion.daily_stats.save();
        }
        settings_ui::open_or_focus(
            self.companion.bus.clone(),
            self.shared_settings.clone(),
            self.sys_preview_flag.clone(),
            self.sys_force_flag.clone(),
            self.remote.clone(),
            self.companion.achievements.clone(),
            self.companion.last_sys_metrics.clone(),
            (cx, top, bottom),
            tab,
            files,
        );
    }

    fn drain_events(&mut self) {
        let mut drop_menu = None;
        let mut quit = false;
        let mut open_settings_tab: Option<Option<String>> = None;
        let mut take_shot: Option<bool> = None;

        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                AppEvent::FilesDropped(paths)
                    if self.companion.settings.file_actions && file_actions::use_menu(&paths) =>
                {
                    drop_menu = Some(file_actions::DropMenu {
                        paths,
                        lang: self.companion.lang(),
                        trash: self.companion.settings.drop_to_trash,
                        bus: self.companion.bus.clone(),
                    });
                }
                AppEvent::Quit => {
                    quit = true;
                    break;
                }
                AppEvent::OpenSettings(tab) => {
                    open_settings_tab = Some(tab);
                }
                AppEvent::TakeScreenshot { full } => {
                    take_shot = Some(full);
                }
                AppEvent::SysMetrics(ref m) => {
                    settings_ui::push_sys_metrics(m);
                    let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                    self.companion.handle_event(ev, wa);
                }
                AppEvent::SettingsUpdated(ref s) => {
                    self.remote.set_enabled(s.remote_display_enabled);
                    let wa = self.companion.pet_work_area();
                    self.companion.handle_event(ev, wa);
                    self.sync_remote_visibility();
                    self.push_remote_snapshot(true, true);
                }
                AppEvent::RemoteCommand(cmd) => {
                    let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                    match cmd {
                        RemoteCommand::ClientConnected { .. } => {
                            self.sync_remote_visibility();
                            self.companion.refresh_system_volume();
                            if self.companion.settings.sys_monitor_enabled {
                                self.sys_force_flag.store(true, Ordering::Relaxed);
                            }
                            self.push_remote_snapshot(true, true);
                            settings_ui::notify_remote_changed();
                        }
                        RemoteCommand::ClientDisconnected => {
                            self.sync_remote_visibility();
                            settings_ui::notify_remote_changed();
                        }
                        RemoteCommand::PetTap => {
                            self.companion.on_pet_poke(wa);
                            self.companion.needs_redraw = true;
                        }
                        RemoteCommand::PetShake => {
                            self.companion.trigger_remote_shake();
                            self.companion.needs_redraw = true;
                        }
                        RemoteCommand::BubbleClose(idx) => {
                            if !self
                                .companion
                                .bubbles
                                .get(idx)
                                .is_some_and(|b| b.alarm().is_some())
                            {
                                self.companion.handle_hit_action(HitAction::BubbleClose(idx));
                            }
                        }
                        RemoteCommand::BubbleCopy(idx) => {
                            self.companion.handle_hit_action(HitAction::BubbleCopy(idx));
                        }
                        RemoteCommand::BubbleBodyClick(idx) => {
                            self.companion.handle_hit_action(HitAction::BubbleBodyClick(idx));
                        }
                        RemoteCommand::BubbleAction(idx, action_id) => {
                            self.companion
                                .handle_hit_action(HitAction::BubbleAction(idx, action_id));
                        }
                        RemoteCommand::MediaControl(mcmd) => {
                            let _ = crate::activity::control_media(&mcmd);
                        }
                        RemoteCommand::HubRequest => {
                            self.push_remote_snapshot(false, true);
                        }
                        RemoteCommand::HubClear(tab) => {
                            match tab.as_str() {
                                "notifs" => self.companion.notif_history.clear(),
                                "clip" => self.companion.clip_history.clear(),
                                _ => {}
                            }
                            self.companion.needs_redraw = true;
                            self.push_remote_snapshot(true, true);
                        }
                        RemoteCommand::HubNotifClick(idx) => {
                            self.companion.handle_hit_action(HitAction::HubNotifClick(idx));
                        }
                        RemoteCommand::HubNotifCopy(idx) => {
                            self.companion.handle_hit_action(HitAction::HubNotifCopy(idx));
                            self.push_remote_snapshot(false, true);
                        }
                        RemoteCommand::HubClipCopy(idx) => {
                            self.companion.handle_hit_action(HitAction::HubClipClick(idx));
                            self.push_remote_snapshot(false, true);
                        }
                        RemoteCommand::ToggleDnd => {
                            self.handle_tray_cmd(TRAY_CMD_DND);
                            self.push_remote_snapshot(true, false);
                        }
                        RemoteCommand::ToggleAway => {
                            self.handle_tray_cmd(TRAY_CMD_AWAY_BREAK);
                            self.push_remote_snapshot(true, false);
                        }
                        RemoteCommand::ResetBreak => {
                            self.handle_tray_cmd(TRAY_CMD_RESET_TIMER);
                            self.push_remote_snapshot(true, false);
                        }
                        RemoteCommand::ToggleSysMonitor => {
                            self.handle_tray_cmd(TRAY_CMD_SYS_MONITOR);
                            self.push_remote_snapshot(true, false);
                        }
                        RemoteCommand::SetVolume(level) => {
                            if let Ok(v) = crate::sys_volume::set_system_volume(level) {
                                self.companion.apply_volume_state(v);
                            } else {
                                self.companion.refresh_system_volume();
                            }
                            self.push_remote_snapshot(true, false);
                        }
                        RemoteCommand::ToggleMute => {
                            if let Ok(v) = crate::sys_volume::toggle_system_mute() {
                                self.companion.apply_volume_state(v);
                            } else {
                                self.companion.refresh_system_volume();
                            }
                            self.push_remote_snapshot(true, false);
                        }
                    }
                }
                AppEvent::SkinsUpdated => {
                    settings_ui::reload_skins();
                    let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                    self.companion.handle_event(ev, wa);
                }
                AppEvent::SkinActivated(id) => {
                    self.shared_settings.lock().unwrap().active_skin_id = id.clone();
                    settings_ui::set_active_skin(&id);
                }
                AppEvent::AchievementsUpdated(ref data) => {
                    settings_ui::push_achievements(data);
                    let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                    self.companion.handle_event(ev, wa);
                }
                AppEvent::SmokeStateChanged => {
                    let mut s = self.shared_settings.lock().unwrap();
                    s.smoke_timer_enabled = self.companion.settings.smoke_timer_enabled;
                    s.smoke_prompt_answered = self.companion.settings.smoke_prompt_answered;
                    s.smoke_daily_limit = self.companion.settings.smoke_daily_limit;
                    s.smoke_wake_hour = self.companion.settings.smoke_wake_hour;
                    s.smoke_sleep_hour = self.companion.settings.smoke_sleep_hour;
                    drop(s);
                    let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                    self.companion.handle_event(AppEvent::SmokeStateChanged, wa);
                }
                other => {
                    let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                    self.companion.handle_event(other, wa);
                }
            }
        }

        if quit {
            unsafe {
                PostQuitMessage(0);
            }
            return;
        }
        if let Some(tab) = open_settings_tab {
            self.open_settings(tab.as_deref());
        }
        if let Some(menu) = drop_menu {
            self.open_panel(Some("quick"), Some(menu));
        }
        if let Some(full) = take_shot {
            self.start_screenshot(full);
        }
        if self.companion.needs_redraw {
            self.present_main();
        }
        if self.companion.hud_needs_redraw {
            self.update_hud();
        }
        if self.remote.is_connected() {
            self.push_remote_snapshot(false, false);
        }
    }
}

fn show_tray_menu_safe(hwnd: HWND) {
    // Read menu state first and RELEASE APP RefCell borrow BEFORE TrackPopupMenu modal loop!
    let menu_state = APP.with(|cell| {
        cell.try_borrow().ok().and_then(|g| {
            g.as_ref().map(|app| {
                (
                    app.companion.lang(),
                    app.companion.settings.sys_monitor_enabled,
                    app.companion.settings.dnd,
                    app.companion.user_hidden,
                    app.companion.away_started_at.is_some(),
                    app.remote.is_connected(),
                )
            })
        })
    });
    let Some((lang, sys_mon_enabled, dnd, user_hidden, away_active, remote_connected)) = menu_state else {
        return;
    };

    let chosen_cmd = unsafe {
        let Ok(hmenu) = CreatePopupMenu() else {
            return;
        };
        let add_item = |id: u32, text: &str, checked: Option<bool>| {
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let mut flags = MF_STRING;
            if let Some(c) = checked {
                flags |= if c { MF_CHECKED } else { MF_UNCHECKED };
            }
            let _ = AppendMenuW(hmenu, flags, id as usize, windows::core::PCWSTR(wide.as_ptr()));
        };

        // Exact v1.8.2 tray menu order & labels (main:src-tauri/src/lib.rs)
        add_item(TRAY_REMINDER, i18n::tr(lang, "Напомнить…", "Remind me…"), None);
        add_item(TRAY_CMD_SETTINGS, i18n::tr(lang, "Настройки...", "Settings..."), None);
        add_item(
            TRAY_CMD_SCREENSHOT,
            i18n::tr(lang, "Сделать скриншот", "Take screenshot"),
            None,
        );
        add_item(
            TRAY_CMD_SYS_MONITOR,
            i18n::tr(lang, "Мониторинг ПК", "PC Monitor"),
            Some(sys_mon_enabled),
        );
        add_item(
            TRAY_CMD_DND,
            i18n::tr(lang, "Режим «Не беспокоить»", "Do Not Disturb"),
            Some(dnd),
        );
        add_item(
            TRAY_CMD_AWAY_BREAK,
            i18n::tr(lang, "Перерыв", "Break"),
            Some(away_active),
        );
        add_item(
            TRAY_CMD_RESET_TIMER,
            i18n::tr(lang, "Сбросить таймер перерыва", "Reset break timer"),
            None,
        );
        let remote_lbl = if remote_connected {
            i18n::tr(lang, "Внешний экран (подключён)", "External Display (connected)")
        } else {
            i18n::tr(lang, "Внешний экран (Android)...", "External Display (Android)...")
        };
        add_item(TRAY_CMD_REMOTE_DISPLAY, remote_lbl, Some(remote_connected));
        let show_lbl = if user_hidden {
            i18n::tr(lang, "Показать", "Show")
        } else {
            i18n::tr(lang, "Показать / Скрыть", "Show / Hide")
        };
        add_item(TRAY_CMD_SHOW, show_lbl, None);
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, windows::core::PCWSTR::null());
        add_item(TRAY_CMD_QUIT, i18n::tr(lang, "Выход", "Quit"), None);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            hmenu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        );
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(hmenu);
        cmd.0 as u32
    };

    if chosen_cmd != 0 {
        APP.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(app) = guard.as_mut() {
                    app.handle_tray_cmd(chosen_cmd);
                }
            }
        });
    }
}

fn loword_i16(l: isize) -> f32 {
    ((l as u16) as i16) as f32
}

fn hiword_i16(l: isize) -> f32 {
    (((l >> 16) as u16) as i16) as f32
}

unsafe extern "system" fn hud_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn radial_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let lx = loword_i16(lparam.0);
            let ly = hiword_i16(lparam.0);
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        if !app.radial_visible || app.companion.hub_open || settings_ui::popup_open() {
                            return;
                        }
                        if !app.radial_mouse_tracked {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                            app.radial_mouse_tracked = true;
                        }
                        app.companion.hover_leave_at = None;
                        app.companion.hovered_radial = true;
                        let hit = app.radial.hit_test(lx, ly);
                        if hit != app.radial.hovered_action {
                            app.radial.hovered_action = hit;
                            app.update_radial();
                            app.adjust_timer_rate();
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_SETCURSOR => {
            let mut handled = false;
            APP.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(app) = guard.as_ref() {
                        let cur_id = if app.radial.hovered_action.is_some() {
                            IDC_HAND
                        } else {
                            IDC_ARROW
                        };
                        if let Ok(hcur) = LoadCursorW(None, cur_id) {
                            SetCursor(hcur);
                            handled = true;
                        }
                    }
                }
            });
            if handled {
                return LRESULT(1);
            }
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.radial_mouse_tracked = false;
                        app.radial.pressed_action = None;
                        app.companion.hovered_radial = false;
                        let had_hov = app.radial.hovered_action.take().is_some();
                        if app.companion.hovered_pet || app.radial_visible {
                            app.companion.hover_leave_at =
                                Some(Instant::now() + Duration::from_millis(280));
                        }
                        if had_hov {
                            app.update_radial();
                        }
                        app.adjust_timer_rate();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            let lx = loword_i16(lparam.0);
            let ly = hiword_i16(lparam.0);
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        let hit = app.radial.hit_test(lx, ly);
                        if !app.radial_visible || !app.companion.is_radial_active() {
                            app.radial.pressed_action = None;
                            return;
                        }
                        if msg == WM_LBUTTONDOWN {
                            app.radial.pressed_action = hit;
                            return;
                        }
                        let Some(action) = app.radial.release(hit) else { return };
                        match action {
                            radial_menu::RadialAction::Reminder => app
                                .companion
                                .bus
                                .send(AppEvent::OpenSettings(Some("quick".into()))),
                            radial_menu::RadialAction::Screenshot => {
                                app.start_screenshot(false);
                            }
                            radial_menu::RadialAction::ToggleMonitor => {
                                app.companion.settings.sys_monitor_enabled =
                                    !app.companion.settings.sys_monitor_enabled;
                                let _ = storage::save_settings(&app.companion.settings);
                                *app.shared_settings.lock().unwrap() =
                                    app.companion.settings.clone();
                                settings_ui::push_quick_toggles(
                                    app.companion.settings.sys_monitor_enabled,
                                    app.companion.settings.dock_to_taskbar,
                                );
                                if app.companion.settings.sys_monitor_enabled {
                                    app.sys_force_flag.store(true, Ordering::Relaxed);
                                }
                                app.companion.hud_needs_redraw = true;
                                app.update_hud();
                                app.update_radial();
                            }
                            radial_menu::RadialAction::ToggleDock => {
                                let mut settings = app.companion.settings.clone();
                                settings.dock_to_taskbar = !settings.dock_to_taskbar;
                                let wa = app.companion.pet_work_area();
                                app.companion.handle_event(AppEvent::SettingsUpdated(settings), wa);
                                if app.companion.settings.dock_to_taskbar {
                                    app.radial.side_locked = false;
                                } else {
                                    app.companion.save_position();
                                }
                                let _ = storage::save_settings(&app.companion.settings);
                                *app.shared_settings.lock().unwrap() =
                                    app.companion.settings.clone();
                                settings_ui::push_quick_toggles(
                                    app.companion.settings.sys_monitor_enabled,
                                    app.companion.settings.dock_to_taskbar,
                                );
                                app.present_main();
                                app.update_hud();
                                app.update_radial();
                                app.adjust_timer_rate();
                            }
                            radial_menu::RadialAction::AwayBreak => {
                                app.companion.radial_suppressed = true;
                                app.companion.hovered_pet = false;
                                app.companion.hovered_radial = false;
                                app.companion.hover_leave_at = None;
                                app.hide_radial_immediate();
                                app.companion.toggle_away_break();
                                app.present_main();
                                app.update_hud();
                            }
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_EVENT => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.drain_events();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_APP_TRAY => {
            let mouse_msg = (lparam.0 & 0xFFFF) as u32;
            if mouse_msg == WM_RBUTTONUP {
                show_tray_menu_safe(hwnd);
            } else if mouse_msg == WM_LBUTTONDBLCLK {
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.open_settings(None);
                        }
                    }
                });
            }
            return LRESULT(0);
        }
        WM_HOTKEY => {
            activity::shortcut_input();
            let id = wparam.0 as i32;
            if settings_ui::capture_registered_shortcut(id) {
                return LRESULT(0);
            }
            if (clip_slots::MENU..=clip_slots::LAST).contains(&id) {
                let info = APP.with(|cell| {
                    let guard = cell.try_borrow().ok()?;
                    let pet = &guard.as_ref()?.companion;
                    Some((pet.lang(), pet.settings.clip_slots.clone()))
                });
                if let Some((lang, keys)) = info {
                    if let Some(msg) = clip_slots::run(id, lang, &keys, hwnd) {
                        APP.with(|cell| {
                            if let Ok(mut guard) = cell.try_borrow_mut() {
                                if let Some(app) = guard.as_mut() { app.companion.slot_notice(msg); }
                            }
                        });
                    }
                }
                return LRESULT(0);
            }
            if id == screenshot::REMINDER || id == screenshot::FINDER {
                APP.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(app) = g.as_mut() {
                            if id == screenshot::REMINDER {
                                app.companion
                                    .bus
                                    .send(AppEvent::OpenSettings(Some("quick".into())))
                            } else {
                                app.finder.requested = true
                            }
                        }
                    }
                });
            }
            let full = id == screenshot::HOTKEY_ID_FULL;
            if id == screenshot::HOTKEY_ID_REGION || full {
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.start_screenshot(full);
                        }
                    }
                });
            }
            return LRESULT(0);
        }
        WM_TIMER => {
            if wparam.0 == ANIM_TIMER_ID {
                if screenshot_ui::is_open() {
                    return LRESULT(0);
                }
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                        // Fullscreen & remote system volume check every 1.2s
                        if app.last_fs_check.elapsed() >= Duration::from_millis(1200) {
                            app.last_fs_check = Instant::now();
                            screenshot::retry_missing(app.main_hwnd, &app.shared_settings.lock().unwrap());
                            if app.remote.is_connected() {
                                app.companion.refresh_system_volume();
                            }
                            app.companion.fullscreen = win_monitor::is_fullscreen_app_active()
                                || win_monitor::foreground_covers_monitor();
                            let fs = app.companion.settings.hide_in_fullscreen && app.companion.fullscreen;
                            if fs != app.companion.hidden_for_fs {
                                app.companion.hidden_for_fs = fs;
                                app.sync_visibility();
                            }
                        }

                        let wa = app.companion.pet_work_area();
                        let cursor = win_monitor::get_cursor_pos();
                        let idle_ms = win_monitor::get_idle_ms();
                        let c = &mut app.companion;
                        if app.finder.tick(
                            &app.d2d,
                            &c.settings.finder,
                            c.compiled_skin.skin.accent.as_deref().unwrap_or("#50a8eb"),
                            cursor,
                            c.dragging || c.file_drag_over || c.fullscreen || c.activity.activity == "gaming",
                        ) {
                            c.found_cursor(cursor);
                        }
                        let invite_pending = c.settings.memory.consent.is_none();
                        c.update_radial_bridge(&app.radial, cursor);
                        let moved = c.tick(wa, cursor, idle_ms);
                        if invite_pending && c.settings.memory.consent == Some(false) {
                            app.shared_settings.lock().unwrap().memory.consent = Some(false);
                            settings_ui::invitation_shown();
                            let _ = storage::save_settings(&c.settings);
                        }

                        let now_step = Instant::now();
                        let dt = now_step
                            .duration_since(app.radial_last_step)
                            .as_secs_f32()
                            .clamp(0.001, 0.06);
                        app.radial_last_step = now_step;
                        let prev_rad_prog = app.radial.progress;
                        let radial_active = app.companion.is_radial_active();
                        let radial_busy = app.radial.step(radial_active, dt);
                        let radial_just_closed =
                            prev_rad_prog > 0.001 && app.radial.progress <= 0.001;

                        if app.companion.needs_redraw || moved || radial_just_closed {
                            app.present_main();
                        }
                        if app.companion.hud_needs_redraw || moved || radial_just_closed {
                            app.update_hud();
                        }
                        if radial_busy || moved || radial_just_closed {
                            app.update_radial();
                        }
                        if app.remote.is_connected() {
                            app.push_remote_snapshot(false, false);
                        }
                        app.adjust_timer_rate();
                        }
                    }
                });
            }
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            if app.companion.hub_open {
                                app.companion.hub_open = false;
                                app.present_main();
                                app.update_hud();
                            }
                        }
                    }
                });
                return LRESULT(0);
            }
        }
        WM_SETCURSOR => {
            let mut handled = false;
            APP.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(app) = guard.as_ref() {
                    let cur_id = match &app.last_hovered_action {
                        Some(HitAction::HubResize(HubResizeDir::N)) => IDC_SIZENS,
                        Some(HitAction::HubResize(HubResizeDir::W | HubResizeDir::E)) => IDC_SIZEWE,
                        Some(HitAction::HubResize(HubResizeDir::NW | HubResizeDir::SE)) => IDC_SIZENWSE,
                        Some(HitAction::HubResize(HubResizeDir::NE | HubResizeDir::SW)) => IDC_SIZENESW,
                        Some(
                            HitAction::BubbleClose(_)
                            | HitAction::BubbleCopy(_)
                            | HitAction::BubbleBodyClick(_)
                            | HitAction::BubbleAction(_, _)
                            | HitAction::HubTab(_)
                            | HitAction::HubClear
                            | HitAction::HubSettings
                            | HitAction::HubClose
                            | HitAction::HubNotifClick(_)
                            | HitAction::HubNotifCopy(_)
                            | HitAction::HubNotifDismiss(_)
                            | HitAction::HubClipClick(_)
                            | HitAction::MiniPlayerPrev
                            | HitAction::MiniPlayerPlayPause
                            | HitAction::MiniPlayerNext,
                        ) => IDC_HAND,
                        _ => IDC_ARROW,
                    };
                    if let Ok(hcur) = LoadCursorW(None, cur_id) {
                        SetCursor(hcur);
                        handled = true;
                    }
                    }
                }
            });
            if handled {
                return LRESULT(1);
            }
        }
        WM_LBUTTONDOWN => {
            let lx = loword_i16(lparam.0);
            let ly = hiword_i16(lparam.0);
            APP.with(|cell| {
                let Ok(mut guard) = cell.try_borrow_mut() else {
                    return;
                };
                let Some(app) = guard.as_mut() else {
                    return;
                };
                // Check topmost hit zone first
                let hit = app
                    .companion
                    .hit_zones
                    .iter()
                    .rev()
                    .find(|z| z.rect.contains(lx, ly))
                    .map(|z| z.action.clone());

                match hit {
                    Some(HitAction::HubResize(dir)) => {
                        app.companion.note_companion_click_down(Instant::now());
                        let cur = win_monitor::get_cursor_pos();
                        let d = app.companion.dpi_scale.max(1.0);
                        let (sw, sh) = app
                            .companion
                            .hub_rect
                            .map(|r| ((r.w / d).round() as u32, (r.h / d).round() as u32))
                            .unwrap_or((270, 220));
                        app.companion.hub_resizing = Some(dir);
                        app.companion.hub_resize_start_cursor = cur;
                        app.companion.hub_resize_start_size = (sw, sh);
                        let _ = SetCapture(hwnd);
                        app.present_main();
                        return;
                    }
                    Some(HitAction::PetBody) => {
                        // Start potential drag/poke (do not reset rest timer on a stationary click)
                        app.companion.note_companion_click_down(Instant::now());
                        app.hide_radial_immediate();
                        let cur = win_monitor::get_cursor_pos();
                        app.companion.dragging = true;
                        app.companion.drag_moved = false;
                        app.companion.drag_dizzy_triggered = false;
                        app.companion.cancel_flight();
                        app.companion.gravity_dropping = false;
                        app.companion.drag_start_cursor = cur;
                        app.companion.drag_start_win = (app.companion.win_x, app.companion.win_y);
                        app.companion.drag_samples.clear();
                        app.companion.drag_samples.push_back((Instant::now(), cur.0, cur.1));
                        app.companion.shake_accum = 0.0;
                        let _ = SetCapture(hwnd);
                    }
                    Some(action) => {
                        if !matches!(action, HitAction::HubSettings | HitAction::HubNotifClick(_)) {
                            app.companion.note_companion_click_down(Instant::now());
                        }
                        app.companion.handle_hit_action(action);
                        app.present_main();
                        app.update_hud();
                        return;
                    }
                    None => {}
                }
            });
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let lx = loword_i16(lparam.0);
            let ly = hiword_i16(lparam.0);
            APP.with(|cell| {
                let Ok(mut guard) = cell.try_borrow_mut() else {
                    return;
                };
                let Some(app) = guard.as_mut() else {
                    return;
                };
                if !app.mouse_tracked {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    app.mouse_tracked = true;
                }

                if app.companion.pointer_motion(win_monitor::get_cursor_pos()) {
                    app.present_main();
                    app.update_hud();
                    return;
                }

                // Pure v1.8.2 hover behavior: NO hover-petting!
                // Hover ONLY: (1) shows Mini-Player on media session, (2) pauses Bubble auto-hide, (3) highlights interactive UI controls.
                app.companion.cursor_local = Some((lx, ly));
                let top_hit = app
                    .companion
                    .hit_zones
                    .iter()
                    .rev()
                    .find(|z| z.rect.contains(lx, ly))
                    .map(|z| z.action.clone());

                // A bubble below the pet can overlap the stage's transparent foot padding.
                let over_pet = matches!(top_hit, Some(HitAction::PetBody));
                let over_mp = app
                    .companion
                    .hit_zones
                    .iter()
                    .any(|z| {
                        matches!(
                            z.action,
                            HitAction::MiniPlayerArea
                                | HitAction::MiniPlayerPrev
                                | HitAction::MiniPlayerPlayPause
                                | HitAction::MiniPlayerNext
                        ) && z.rect.contains(lx, ly)
                    });
                let over_bubble = app
                    .companion
                    .hit_zones
                    .iter()
                    .any(|z| {
                        matches!(
                            z.action,
                            HitAction::BubbleArea(_)
                                | HitAction::BubbleBodyClick(_)
                                | HitAction::BubbleClose(_)
                                | HitAction::BubbleCopy(_)
                                | HitAction::BubbleAction(_, _)
                        ) && z.rect.contains(lx, ly)
                    });

                app.companion.set_bubble_hovered(over_bubble);

                if !over_pet {
                    app.companion.radial_suppressed = false;
                }
                let prev_stage = app.companion.hovered_pet || app.companion.hovered_ui;
                let prev_radial = app.companion.is_radial_active();
                let now_stage = over_pet || over_mp;
                if now_stage {
                    app.companion.hover_leave_at = None;
                    app.companion.set_hovered_pet(over_pet);
                    app.companion.hovered_ui = over_mp;
                    if over_pet && !app.companion.is_radial_active() {
                        app.adjust_timer_rate();
                    }
                } else if prev_stage && !app.companion.hovered_radial {
                    if prev_radial || app.companion.hovered_ui {
                        if app.companion.hover_leave_at.is_none() {
                            app.companion.hover_leave_at = Some(Instant::now() + Duration::from_millis(280));
                        }
                    } else {
                        app.companion.set_hovered_pet(false);
                        app.companion.hovered_ui = false;
                        app.companion.hover_leave_at = None;
                    }
                }

                let action_changed = top_hit != app.last_hovered_action;
                app.last_hovered_action = top_hit;
                let stage_changed = (app.companion.hovered_pet || app.companion.hovered_ui) != prev_stage;
                let radial_changed = app.companion.is_radial_active() != prev_radial;

                if radial_changed {
                    app.radial_last_step = Instant::now();
                    if app.companion.is_radial_active() && app.radial.progress < 0.02 {
                        app.radial.step(true, 0.016);
                    }
                    app.present_main();
                    app.update_hud();
                    app.update_radial();
                    app.adjust_timer_rate();
                } else if (stage_changed && app.companion.activity.has_media_session && app.companion.settings.mini_player_enabled)
                    || (action_changed
                        && (app.companion.hub_open
                            || app.companion.has_visible_bubbles()
                            || (app.companion.activity.has_media_session
                                && app.companion.settings.mini_player_enabled)))
                {
                    app.present_main();
                    if stage_changed {
                        app.update_hud();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                let Ok(mut guard) = cell.try_borrow_mut() else {
                    return;
                };
                if let Some(app) = guard.as_mut() {
                    app.mouse_tracked = false;
                    app.companion.cursor_local = None;
                    if !app.companion.dragging {
                        app.companion.clear_companion_click_down();
                    }
                    app.companion.radial_suppressed = false;
                    app.companion.set_bubble_hovered(false);
                    if (app.companion.hovered_pet || app.companion.hovered_ui)
                        && !app.companion.hovered_radial
                    {
                        if app.companion.is_radial_active() || app.companion.hovered_ui {
                            app.companion.hover_leave_at =
                                Some(Instant::now() + Duration::from_millis(280));
                        } else {
                            app.companion.set_hovered_pet(false);
                            app.companion.hovered_ui = false;
                            app.companion.hover_leave_at = None;
                        }
                    }
                    let had_action = app.last_hovered_action.take().is_some();
                    if had_action
                        && (app.companion.hub_open || app.companion.has_visible_bubbles())
                    {
                        app.present_main();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            APP.with(|cell| {
                let Ok(mut guard) = cell.try_borrow_mut() else {
                    return;
                };
                let Some(app) = guard.as_mut() else {
                    return;
                };
                if app.companion.hub_resizing.take().is_some() {
                    app.companion.note_companion_click_up(Instant::now());
                    let _ = storage::save_settings(&app.companion.settings);
                    *app.shared_settings.lock().unwrap() = app.companion.settings.clone();
                    app.present_main();
                    return;
                }
                if !app.companion.dragging {
                    app.companion.note_companion_click_up(Instant::now());
                    return;
                }
                app.companion.dragging = false;
                let wa = app.companion.pet_work_area();

                if !app.companion.drag_moved {
                    app.companion.note_companion_click_up(Instant::now());
                    app.companion.radial_suppressed = true;
                    app.companion.set_hovered_pet(false);
                    app.companion.hovered_radial = false;
                    app.companion.hover_leave_at = None;
                    app.hide_radial_immediate();
                    app.companion.on_pet_poke(wa);
                    app.present_main();
                    app.update_hud();
                    return;
                }

                app.companion.clear_companion_click_suppress();
                app.companion.finish_drag(wa);
                app.adjust_timer_rate();
                app.present_main();
                app.update_hud();
            });
            return LRESULT(0);
        }
        WM_RBUTTONDOWN => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.companion.note_companion_click_down(Instant::now());
                    }
                }
            });
            return LRESULT(0);
        }
        WM_RBUTTONUP => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.companion.note_companion_right_click_up(Instant::now());
                        app.companion.hub_open = !app.companion.hub_open;
                        if app.companion.hub_open {
                            app.hide_radial_immediate();
                            app.companion.dismiss_transient_bubbles_for_hub();
                            app.companion.hub_scroll = 0.0;
                        }
                        app.present_main();
                        app.update_hud();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16) as i16;
            let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            APP.with(|cell| {
                let Ok(mut guard) = cell.try_borrow_mut() else {
                    return;
                };
                let Some(app) = guard.as_mut() else {
                    return;
                };
                if ctrl {
                    let step = if delta > 0 { 0.1 } else { -0.1 };
                    let next = (app.companion.settings.scale + step).clamp(0.5, 2.5);
                    if (next - app.companion.settings.scale).abs() > 0.001 {
                        let old_w = app.companion.win_w;
                        let old_h = app.companion.win_h;
                        app.companion.settings.scale = (next * 100.0).round() / 100.0;
                        let (nw, nh) =
                            compute_main_window_size(app.companion.settings.scale, app.companion.dpi_scale);
                        app.companion.win_x += (old_w - nw) / 2;
                        app.companion.win_y += old_h - nh;
                        app.companion.win_w = nw;
                        app.companion.win_h = nh;
                        if app.companion.settings.dock_to_taskbar {
                            let wa = win_monitor::get_monitor_work_area_for_hwnd(hwnd);
                            app.companion.snap_to_taskbar(wa);
                        }
                        let _ = storage::save_settings(&app.companion.settings);
                        *app.shared_settings.lock().unwrap() = app.companion.settings.clone();
                        app.present_main();
                        app.update_hud();
                    }
                } else if app.companion.hub_open {
                    let step_px = 42.0 * app.companion.dpi_scale.max(1.0);
                    let dir = if delta > 0 { -step_px } else { step_px };
                    app.companion.hub_scroll =
                        (app.companion.hub_scroll + dir).clamp(0.0, app.companion.hub_max_scroll);
                    app.present_main();
                }
            });
            return LRESULT(0);
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            let mut paths = Vec::new();
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    let got = DragQueryFileW(hdrop, i, Some(&mut buf));
                    if got > 0 {
                        let s = String::from_utf16_lossy(&buf[..got as usize]);
                        paths.push(PathBuf::from(s));
                    }
                }
            }
            DragFinish(hdrop);
            if !paths.is_empty() {
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.companion.bus.send(AppEvent::FilesDropped(paths));
                            app.present_main();
                            app.update_hud();
                        }
                    }
                });
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, ANIM_TIMER_ID);
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

}
