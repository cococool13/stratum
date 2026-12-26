//! The Stratum app: one window that shows the interface from `site/src/app`. The interface can only
//! ask for the jobs in [`worker::Job`], and loads nothing from the internet.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod view;
mod worker;

use std::borrow::Cow;

use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Window, WindowBuilder};
use worker::{Job, News};
use wry::http::{Request, Response};
use wry::{NewWindowResponse, WebContext, WebViewBuilder};

/// Windows has no custom schemes in its web view, so it uses this name as a host instead.
const HOME: &str = if cfg!(windows) { "http://app.localhost/" } else { "app://localhost/" };

const RULES: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src data:; font-src 'self'; base-uri 'none'; form-action 'none'";

fn file(request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let (kind, body): (_, &'static [u8]) = match request.uri().path() {
        "/" => ("text/html", include_bytes!(concat!(env!("OUT_DIR"), "/app.html"))),
        "/app.js" => ("text/javascript", include_bytes!(concat!(env!("OUT_DIR"), "/app.js"))),
        "/app.css" => ("text/css", include_bytes!(concat!(env!("OUT_DIR"), "/app.css"))),
        "/gabarito-latin-wght-normal.woff2" => {
            ("font/woff2", include_bytes!(concat!(env!("OUT_DIR"), "/gabarito-latin-wght-normal.woff2")))
        }
        "/jetbrains-mono-latin-wght-normal.woff2" => {
            ("font/woff2", include_bytes!(concat!(env!("OUT_DIR"), "/jetbrains-mono-latin-wght-normal.woff2")))
        }
        _ => ("text/plain", b""),
    };
    let mut out = Response::new(Cow::Borrowed(body));
    for (name, value) in [("content-type", kind), ("content-security-policy", RULES)] {
        if let Ok(value) = value.parse() {
            out.headers_mut().insert(name, value);
        }
    }
    out
}

/// What the page asks the window itself for. Everything else goes to the worker.
#[derive(serde::Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
enum Ask {
    /// The page's own colors, for the title bar.
    Colors {
        back: u32,
        text: u32,
    },
    Open {
        url: String,
    },
}

const WIDTH: f64 = 1180.0;
const HEIGHT: f64 = 800.0;
/// Room for the taskbar and the window's own title bar.
const EDGES: f64 = 90.0;

/// The window's size on a screen this big, so a small laptop never gets one that hangs off the edge.
fn fit(width: f64, height: f64) -> (f64, f64) {
    (WIDTH.min(width - 24.0), HEIGHT.min(height - EDGES))
}

enum Tell {
    Page(String),
    Colors(u32, u32),
    /// The worker has finished its last job.
    Done,
}

fn main() {
    if let Err(why) = run() {
        complain(&why);
    }
}

fn trace(msg: &str) {
    if let Ok(path) = std::env::var("STRATUM_TRACE") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{msg}");
        }
    }
}

fn run() -> Result<(), String> {
    let events = EventLoopBuilder::<Tell>::with_user_event().build();
    let mut window = WindowBuilder::new()
        .with_title("Stratum")
        .with_inner_size(LogicalSize::new(WIDTH, HEIGHT))
        .with_min_inner_size(LogicalSize::new(760.0, 560.0))
        .with_visible(false);
    if let Some(screen) = events.primary_monitor() {
        let size = screen.size().to_logical::<f64>(screen.scale_factor());
        let (width, height) = fit(size.width, size.height);
        // Centered in the space above the taskbar.
        window = window
            .with_inner_size(LogicalSize::new(width, height))
            .with_position(LogicalPosition::new((size.width - width) / 2.0, (size.height - EDGES - height) / 2.0));
    }
    let window = window.build(&events).map_err(|e| e.to_string())?;
    let to_page = events.create_proxy();
    let jobs = worker::start(move |news: News| {
        let tell = match news {
            News::Bye => {
                trace("tell: Bye");
                Tell::Done
            }
            news => match serde_json::to_string(&news) {
                Ok(json) => {
                    trace(&format!("tell: Page len={}", json.len()));
                    Tell::Page(json)
                }
                Err(e) => {
                    trace(&format!("tell: serialize err={e}"));
                    return;
                }
            },
        };
        let r = to_page.send_event(tell);
        trace(&format!("tell: send_event={}", r.is_ok()));
    });
    let to_window = events.create_proxy();
    let to_worker = jobs.clone();
    // Stratum runs as administrator, so its web view keeps its files where only administrators can write.
    let mut context = WebContext::new(Some(stratum_core::ledger::home().join("window")));
    let page = WebViewBuilder::new_with_web_context(&mut context)
        .with_custom_protocol("app".into(), |_, request| file(&request))
        .with_url(HOME)
        .with_navigation_handler(|url| url.starts_with(HOME))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |request| {
            let text = request.body();
            trace(&format!("ipc: {text}"));
            if let Ok(job) = serde_json::from_str::<Job>(text) {
                let _ = to_worker.send(job);
            } else {
                match serde_json::from_str::<Ask>(text) {
                    Ok(Ask::Colors { back, text }) => drop(to_window.send_event(Tell::Colors(back, text))),
                    Ok(Ask::Open { url }) => open(&url),
                    Err(e) => eprintln!("The page asked for something odd: {e}"),
                }
            }
        })
        .with_devtools(cfg!(debug_assertions))
        .build(&window)
        .map_err(|e| format!("Stratum needs Microsoft Edge WebView2, which comes with Windows 11. Install it from https://go.microsoft.com/fwlink/p/?LinkId=2124703 and start Stratum again. ({e})"))?;
    let mut jobs = Some(jobs);
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Tell::Page(json)) => {
                trace(&format!("ev: Page len={}", json.len()));
                drop(page.evaluate_script(&format!("stratum({json})")));
            }
            Event::UserEvent(Tell::Colors(back, text)) => {
                trace("ev: Colors");
                paint(&window, back, text);
                window.set_visible(true);
            }
            Event::UserEvent(Tell::Done) => {
                trace("ev: Done");
                *flow = ControlFlow::Exit;
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                trace("ev: CloseRequested");
                // The worker finishes what it is writing before the window goes away.
                if let Some(jobs) = jobs.take() {
                    let _ = jobs.send(Job::Close);
                }
                let _ = page.evaluate_script("stratum({\"news\":\"closing\"})");
            }
            _ => {}
        }
    })
}

/// Opens a web page in the person's own browser. Going through Explorer keeps the browser from
/// running as administrator.
fn open(url: &str) {
    if !url.starts_with("https://") || url.contains(['"', ' ']) {
        return;
    }
    let program = if cfg!(windows) { "explorer.exe" } else { "open" };
    let _ = std::process::Command::new(program).arg(url).spawn();
}

/// Makes the title bar part of the page.
#[cfg(windows)]
fn paint(window: &Window, back: u32, text: u32) {
    use tao::platform::windows::WindowExtWindows;
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DwmSetWindowAttribute,
    };
    // Windows wants blue first.
    let flip = |c: u32| (c & 0xFF) << 16 | c & 0xFF00 | c >> 16 & 0xFF;
    for (what, color) in [(DWMWA_CAPTION_COLOR, back), (DWMWA_BORDER_COLOR, back), (DWMWA_TEXT_COLOR, text)] {
        let color = flip(color);
        // SAFETY: the window is open, and the value is a color that outlives the call.
        unsafe { DwmSetWindowAttribute(window.hwnd() as _, what as u32, (&raw const color).cast(), 4) };
    }
}

#[cfg(not(windows))]
fn paint(_: &Window, _: u32, _: u32) {}

#[cfg(windows)]
fn complain(why: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // SAFETY: both strings end in a null and outlive the call.
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(why).as_ptr(), wide("Stratum").as_ptr(), MB_ICONERROR) };
}

#[cfg(not(windows))]
fn complain(why: &str) {
    eprintln!("{why}");
}
