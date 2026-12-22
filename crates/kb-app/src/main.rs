#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;
mod chrome_html;

use std::time::Duration;

use browser::{BrowserHost, UserEvent};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Theme, WindowBuilder};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
use windows_core::{w, HSTRING};

fn main() {
    let mut incognito = false;
    let mut initial_urls = Vec::new();
    for arg in std::env::args().skip(1) {
        if arg == "--incognito" || arg == "-incognito" {
            incognito = true;
        } else if !arg.starts_with('-') {
            initial_urls.push(arg);
        }
    }

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let title = if incognito {
        "Rust Browser — Gizli"
    } else {
        "Rust Browser"
    };

    let window = match WindowBuilder::new()
        .with_title(title)
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_inner_size(LogicalSize::new(1360.0, 860.0))
        .with_min_inner_size(LogicalSize::new(720.0, 480.0))
        .with_theme(Some(Theme::Dark))
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(err) => {
            show_fatal_error(&format!("Pencere oluşturulamadı: {err}"));
            return;
        }
    };

    let hwnd = HWND(window.hwnd() as *mut core::ffi::c_void);
    browser::apply_window_icon(hwnd);

    let mut host = match BrowserHost::new(&window, hwnd, proxy.clone(), incognito, initial_urls) {
        Ok(h) => h,
        Err(err) => {
            show_fatal_error(&format!(
                "Rust Browser başlatılamadı.\n\nMicrosoft Edge WebView2 Runtime kurulu olduğundan emin olun.\n\nDetay: {err}"
            ));
            return;
        }
    };

    // Lightweight background timer for live RAM sampling (every 5s) and tab sleeping (every 15s).
    let tick_proxy = proxy.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(5));
        if tick_proxy.send_event(UserEvent::Tick).is_err() {
            break;
        }
    });

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                event: WindowEvent::Resized(size),
                ..
            } => {
                host.resize(
                    size.width,
                    size.height,
                    window.scale_factor(),
                    window.is_maximized(),
                );
            }
            Event::WindowEvent {
                event: WindowEvent::ScaleFactorChanged { scale_factor, .. },
                ..
            } => {
                let size = window.inner_size();
                host.resize(size.width, size.height, scale_factor, window.is_maximized());
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                host.save_session_on_exit();
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(user_event) => match user_event {
                UserEvent::ChromeMessage(raw) => {
                    if host.handle_chrome_message(&raw, &window) {
                        *control_flow = ControlFlow::Exit;
                    }
                }
                UserEvent::DrainPendingCom => {
                    host.drain_pending_com();
                }
                UserEvent::Shortcut(action) => {
                    if host.handle_shortcut(action, &window) {
                        *control_flow = ControlFlow::Exit;
                    }
                }
                UserEvent::CwsInstallFinished { ext_id, result } => {
                    host.handle_cws_install_finished(ext_id, result);
                }
                UserEvent::Tick => {
                    host.handle_tick();
                }
            },
            _ => {}
        }
    });
}

fn show_fatal_error(message: &str) {
    let text = HSTRING::from(message);
    unsafe {
        MessageBoxW(None, &text, w!("Rust Browser Hatası"), MB_OK | MB_ICONERROR);
    }
}
