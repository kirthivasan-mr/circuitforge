//! CircuitForge's own frameless window: a WebView2 view of the loopback
//! workspace. The page draws the title bar (header) and the window buttons and
//! asks for window actions through `window.ipc.postMessage`.
use anyhow::{Context, Result, bail};
use std::path::PathBuf;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopBuilder},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows},
    window::{Icon, ResizeDirection, Window, WindowBuilder},
};
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder};

/// Microsoft's redistributable WebView2 loader, unpacked on first use. The
/// patched webview2-com-sys finds this already loaded copy.
const LOADER: &[u8] = include_bytes!("../vendor/webview2-com-sys/x64/WebView2Loader.dll");

enum UserEvent {
    Ipc(String),
    Title(String),
}

pub struct NativeWindow {
    event_loop: EventLoop<UserEvent>,
    window: Window,
    webview: WebView,
    _context: WebContext,
}

fn data_dir() -> Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(base).join("CircuitForge"))
}

fn load_loader(dir: &std::path::Path) -> Result<()> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(name: *const u16) -> isize;
    }
    std::fs::create_dir_all(dir)?;
    let path = dir.join("WebView2Loader.dll");
    if std::fs::read(&path).ok().as_deref() != Some(LOADER) {
        // Another CircuitForge window may have it loaded; use a fresh name then.
        if std::fs::write(&path, LOADER).is_err() {
            let alt = dir.join(format!("WebView2Loader-{}.dll", std::process::id()));
            std::fs::write(&alt, LOADER)?;
            return load_path(&alt);
        }
    }
    return load_path(&path);
    fn load_path(path: &std::path::Path) -> Result<()> {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        if unsafe { LoadLibraryW(wide.as_ptr()) } == 0 {
            bail!("could not load {}", path.display());
        }
        Ok(())
    }
}

/// Open a URL in the user's default browser (links the workspace does not handle).
fn open_external(url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(0x08000000)
            .spawn();
    }
}

/// Create the window and its web view. Fails (and the caller falls back to a
/// browser window) when the WebView2 runtime is unavailable.
pub fn open(url: &str) -> Result<NativeWindow> {
    let dir = data_dir()?;
    load_loader(&dir)?;
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("CircuitForge")
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_inner_size(LogicalSize::new(1480.0, 940.0))
        .with_min_inner_size(LogicalSize::new(900.0, 560.0))
        .with_window_icon(Icon::from_resource(1, None).ok())
        .with_visible(false)
        .build(&event_loop)?;
    let origin = url.split('#').next().unwrap_or(url).to_owned();
    let mut context = WebContext::new(Some(dir.join("WebView2")));
    let ipc = event_loop.create_proxy();
    let title = event_loop.create_proxy();
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(url)
        .with_background_color((30, 30, 30, 255))
        .with_devtools(cfg!(debug_assertions))
        .with_ipc_handler(move |req| {
            let _ = ipc.send_event(UserEvent::Ipc(req.body().clone()));
        })
        .with_document_title_changed_handler(move |t| {
            let _ = title.send_event(UserEvent::Title(t));
        })
        // The workspace never navigates away: links open in the default browser.
        .with_navigation_handler(move |to| {
            if to.starts_with(&origin) || to == "about:blank" {
                return true;
            }
            open_external(&to);
            false
        })
        .with_new_window_req_handler(|to, _| {
            open_external(&to);
            NewWindowResponse::Deny
        })
        .build(&window)?;
    Ok(NativeWindow {
        event_loop,
        window,
        webview,
        _context: context,
    })
}

impl NativeWindow {
    /// Show the window and run its event loop until it is closed.
    pub fn run(self) -> ! {
        let NativeWindow {
            event_loop,
            window,
            webview,
            _context,
        } = self;
        crate::dialog::OWNER.store(window.hwnd(), std::sync::atomic::Ordering::Relaxed);
        window.set_maximized(true);
        window.set_visible(true);
        window.set_focus();
        let report = move |window: &Window, webview: &WebView| {
            let _ = webview.evaluate_script(&format!(
                "window.cfWindowState && cfWindowState({})",
                window.is_maximized()
            ));
        };
        event_loop.run(move |event, _, flow| {
            *flow = ControlFlow::Wait;
            let _keep = &_context;
            match event {
                Event::UserEvent(UserEvent::Title(t)) => window.set_title(&t),
                Event::UserEvent(UserEvent::Ipc(msg)) => match msg.as_str() {
                    "minimize" => window.set_minimized(true),
                    "maximize" => window.set_maximized(true),
                    "restore" => window.set_maximized(false),
                    "toggle" => window.set_maximized(!window.is_maximized()),
                    "drag" => {
                        let _ = window.drag_window();
                    }
                    "state" => report(&window, &webview),
                    "close" => std::process::exit(0),
                    m => {
                        let dir = match m.strip_prefix("resize:").unwrap_or("") {
                            "n" => ResizeDirection::North,
                            "s" => ResizeDirection::South,
                            "e" => ResizeDirection::East,
                            "w" => ResizeDirection::West,
                            "ne" => ResizeDirection::NorthEast,
                            "nw" => ResizeDirection::NorthWest,
                            "se" => ResizeDirection::SouthEast,
                            "sw" => ResizeDirection::SouthWest,
                            _ => return,
                        };
                        if !window.is_maximized() {
                            let _ = window.drag_resize_window(dir);
                        }
                    }
                },
                Event::WindowEvent {
                    event: WindowEvent::Resized(_),
                    ..
                } => report(&window, &webview),
                Event::WindowEvent {
                    event: WindowEvent::CloseRequested,
                    ..
                } => std::process::exit(0),
                _ => {}
            }
        })
    }
}
