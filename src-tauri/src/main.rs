#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod sysinfo_win;

use std::sync::Mutex;
use sysinfo_win::{
    is_autostart_enabled, read_system_stats, set_autostart_enabled, SysMonitorState, SystemStats,
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, LogicalSize, Manager, PhysicalPosition, State, WebviewWindow,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum LaunchMode {
    Normal,
    Screensaver,
    Config,
}

struct WindowFlags {
    click_through: Mutex<bool>,
    always_on_top: Mutex<bool>,
}

impl Default for WindowFlags {
    fn default() -> Self {
        Self {
            click_through: Mutex::new(false),
            always_on_top: Mutex::new(false),
        }
    }
}

fn parse_launch_mode() -> LaunchMode {
    for raw in std::env::args().skip(1) {
        let arg = raw.trim().to_ascii_lowercase();
        if arg == "/p" || arg == "-p" || arg.starts_with("/p:") || arg.starts_with("-p:") {
            // Windows Screen Saver preview mini-box: exit cleanly immediately
            std::process::exit(0);
        }
        if arg == "/s" || arg == "-s" || arg == "--screensaver" {
            return LaunchMode::Screensaver;
        }
        if arg == "/c" || arg == "-c" || arg.starts_with("/c:") || arg.starts_with("-c:") {
            return LaunchMode::Config;
        }
    }
    LaunchMode::Normal
}

fn apply_window_mode(
    win: &WebviewWindow,
    flags: &WindowFlags,
    mode: &str,
) -> Result<(), String> {
    match mode {
        "fullscreen" => {
            let _ = win.set_ignore_cursor_events(false);
            if let Ok(mut ct) = flags.click_through.lock() {
                *ct = false;
            }
            win.set_decorations(false).map_err(|e| e.to_string())?;
            win.set_fullscreen(true).map_err(|e| e.to_string())?;
            win.show().map_err(|e| e.to_string())?;
            let _ = win.set_focus();
        }
        "floating" => {
            win.set_fullscreen(false).map_err(|e| e.to_string())?;
            win.set_decorations(false).map_err(|e| e.to_string())?;
            win.set_always_on_top(true).map_err(|e| e.to_string())?;
            if let Ok(mut aot) = flags.always_on_top.lock() {
                *aot = true;
            }
            let target_w = 460.0;
            let target_h = 280.0;
            win.set_size(LogicalSize::new(target_w, target_h))
                .map_err(|e| e.to_string())?;
            if let Ok(Some(mon)) = win.current_monitor() {
                let scale = mon.scale_factor();
                let pos = mon.position();
                let sz = mon.size();
                let margin_px = (24.0 * scale) as i32;
                let w_px = (target_w * scale) as i32;
                let h_px = (target_h * scale) as i32;
                let x = pos.x + (sz.width as i32) - w_px - margin_px;
                let y = pos.y + (sz.height as i32) - h_px - (margin_px * 2);
                let _ = win.set_position(PhysicalPosition::new(x, y));
            }
            win.show().map_err(|e| e.to_string())?;
        }
        _ => {
            win.set_fullscreen(false).map_err(|e| e.to_string())?;
            win.set_decorations(true).map_err(|e| e.to_string())?;
            win.set_always_on_top(false).map_err(|e| e.to_string())?;
            win.set_ignore_cursor_events(false)
                .map_err(|e| e.to_string())?;
            if let Ok(mut ct) = flags.click_through.lock() {
                *ct = false;
            }
            if let Ok(mut aot) = flags.always_on_top.lock() {
                *aot = false;
            }
            win.set_size(LogicalSize::new(1200.0, 750.0))
                .map_err(|e| e.to_string())?;
            let _ = win.center();
            win.show().map_err(|e| e.to_string())?;
            let _ = win.set_focus();
        }
    }
    Ok(())
}

#[tauri::command]
fn get_system_stats(state: State<'_, SysMonitorState>) -> SystemStats {
    read_system_stats(&state)
}

#[tauri::command]
fn set_window_mode(
    win: WebviewWindow,
    flags: State<'_, WindowFlags>,
    mode: String,
) -> Result<(), String> {
    apply_window_mode(&win, &flags, &mode)
}

#[tauri::command]
fn set_click_through(
    win: WebviewWindow,
    flags: State<'_, WindowFlags>,
    enabled: bool,
) -> Result<(), String> {
    win.set_ignore_cursor_events(enabled)
        .map_err(|e| e.to_string())?;
    if let Ok(mut ct) = flags.click_through.lock() {
        *ct = enabled;
    }
    Ok(())
}

#[tauri::command]
fn set_always_on_top(
    win: WebviewWindow,
    flags: State<'_, WindowFlags>,
    enabled: bool,
) -> Result<(), String> {
    win.set_always_on_top(enabled).map_err(|e| e.to_string())?;
    if let Ok(mut aot) = flags.always_on_top.lock() {
        *aot = enabled;
    }
    Ok(())
}

#[tauri::command]
fn get_autostart() -> bool {
    is_autostart_enabled()
}

#[tauri::command]
fn set_autostart(enabled: bool) -> Result<bool, String> {
    set_autostart_enabled(enabled)
}

#[tauri::command]
fn exit_app(app: AppHandle) {
    app.exit(0);
}

fn main() {
    let launch_mode = parse_launch_mode();

    tauri::Builder::default()
        .manage(SysMonitorState::default())
        .manage(WindowFlags::default())
        .invoke_handler(tauri::generate_handler![
            get_system_stats,
            set_window_mode,
            set_click_through,
            set_always_on_top,
            get_autostart,
            set_autostart,
            exit_app
        ])
        .setup(move |app| {
            let win = app
                .get_webview_window("main")
                .expect("main window must exist");

            if launch_mode == LaunchMode::Screensaver {
                let _ = win.set_decorations(false);
                let _ = win.set_fullscreen(true);
                let _ = win.set_always_on_top(true);
                let _ = win.eval(
                    "if (!location.search.includes('mode=screensaver')) location.replace('?mode=screensaver');",
                );
            } else if launch_mode == LaunchMode::Config {
                let _ = win.eval(
                    "if (!location.search.includes('mode=config')) location.replace('?mode=config');",
                );
            }

            let show_item = MenuItem::with_id(app, "show", "显示 / 聚焦鱼缸", true, None::<&str>)?;
            let fs_item =
                MenuItem::with_id(app, "mode_fullscreen", "全屏屏保模式", true, None::<&str>)?;
            let float_item = MenuItem::with_id(
                app,
                "mode_floating",
                "桌面悬浮小窗 (460×280)",
                true,
                None::<&str>,
            )?;
            let normal_item =
                MenuItem::with_id(app, "mode_normal", "正常窗口模式", true, None::<&str>)?;
            let ct_item = MenuItem::with_id(
                app,
                "toggle_click_through",
                "切换鼠标穿透 (不挡办公)",
                true,
                None::<&str>,
            )?;
            let aot_item = MenuItem::with_id(
                app,
                "toggle_always_on_top",
                "切换窗口置顶",
                true,
                None::<&str>,
            )?;
            let settings_item =
                MenuItem::with_id(app, "open_settings", "打开定制面板", true, None::<&str>)?;
            let quit_item =
                MenuItem::with_id(app, "quit", "退出赛博鱼缸", true, None::<&str>)?;

            let menu = Menu::with_items(
                app,
                &[
                    &show_item,
                    &fs_item,
                    &float_item,
                    &normal_item,
                    &ct_item,
                    &aot_item,
                    &settings_item,
                    &quit_item,
                ],
            )?;

            let icon = app
                .default_window_icon()
                .cloned()
                .expect("default window icon must exist");

            TrayIconBuilder::new()
                .icon(icon)
                .tooltip("赛博鱼缸 · Cyber Aquarium")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(w) = tray.app_handle().get_webview_window("main") {
                            let _ = w.unminimize();
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                })
                .on_menu_event(|app, event| {
                    let Some(w) = app.get_webview_window("main") else {
                        return;
                    };
                    let flags = app.state::<WindowFlags>();
                    match event.id.as_ref() {
                        "show" => {
                            let _ = w.unminimize();
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                        "mode_fullscreen" => {
                            let _ = apply_window_mode(&w, &flags, "fullscreen");
                        }
                        "mode_floating" => {
                            let _ = apply_window_mode(&w, &flags, "floating");
                        }
                        "mode_normal" => {
                            let _ = apply_window_mode(&w, &flags, "normal");
                        }
                        "toggle_click_through" => {
                            if let Ok(mut ct) = flags.click_through.lock() {
                                *ct = !*ct;
                                let _ = w.set_ignore_cursor_events(*ct);
                            }
                        }
                        "toggle_always_on_top" => {
                            if let Ok(mut aot) = flags.always_on_top.lock() {
                                *aot = !*aot;
                                let _ = w.set_always_on_top(*aot);
                            }
                        }
                        "open_settings" => {
                            let _ = w.set_ignore_cursor_events(false);
                            if let Ok(mut ct) = flags.click_through.lock() {
                                *ct = false;
                            }
                            let _ = w.unminimize();
                            let _ = w.show();
                            let _ = w.set_focus();
                            let _ = w.eval("window.__openCyberDrawer && window.__openCyberDrawer();");
                        }
                        "quit" => {
                            app.exit(0);
                        }
                        _ => {}
                    }
                })
                .build(app)?;

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Cyber Aquarium");
}
