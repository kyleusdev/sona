//! Ephemeral WebView2 Google Sign-In helper.
//!
//! Runs in a short-lived subprocess (`sona.exe --google-login`) spawned only when the user
//! explicitly clicks "Sign in with Google" in Settings. Uses YouTube's official `service=youtube`
//! sign-in handoff so Google redirects straight into `music.youtube.com` (with an automatic
//! handoff if Google detours through `myaccount.google.com`), captures the complete
//! `.youtube.com` cookie set (including `SAPISID` required by `rustypipe`), emits it over stdout
//! to the parent `sona.exe` pipe, and exits immediately—releasing 100% of WebView2 memory.

#[cfg(target_os = "windows")]
pub fn run_login_window() -> anyhow::Result<Option<String>> {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use tao::event::{Event, StartCause, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoop};
    use tao::window::WindowBuilder;
    use wry::{WebContext, WebViewBuilder};

    const YTM_HOME_URL: &str = "https://music.youtube.com/";

    let pid = std::process::id();
    let temp_profile = std::env::temp_dir().join(format!("sona-google-login-{pid}"));
    let _ = std::fs::remove_dir_all(&temp_profile);
    let _ = std::fs::create_dir_all(&temp_profile);

    let event_loop = EventLoop::new();
    let (icon_rgba, icon_size) = crate::integrations::tray::generate_window_icon_rgba();
    let window_icon = tao::window::Icon::from_rgba(icon_rgba, icon_size, icon_size).ok();
    let window = WindowBuilder::new()
        .with_title("Вход в YouTube Music — Sona")
        .with_window_icon(window_icon)
        .with_inner_size(tao::dpi::LogicalSize::new(960.0, 700.0))
        .with_min_inner_size(tao::dpi::LogicalSize::new(500.0, 520.0))
        .build(&event_loop)?;

    let mut web_context = Some(WebContext::new(Some(temp_profile.clone())));
    let webview = WebViewBuilder::new_with_web_context(
        web_context
            .as_mut()
            .expect("web_context initialized above"),
    )
    .with_url(YTM_HOME_URL)
    .with_clipboard(true)
    .build(&window)
    .map_err(|err| {
        anyhow::anyhow!(
            "Microsoft Edge WebView2 Runtime is required for Google sign-in ({err}). \
             Install WebView2 Runtime from https://developer.microsoft.com/microsoft-edge/webview2/ \
             or use Settings -> Advanced: Cookies."
        )
    })?;
    let mut webview = Some(webview);

    let result: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let last_check = Rc::new(RefCell::new(Instant::now()));
    let last_handoff = Rc::new(RefCell::new(Option::<Instant>::None));

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(600));

        match event {
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) | Event::MainEventsCleared => {
                if last_check.borrow().elapsed() < Duration::from_millis(600) {
                    return;
                }
                *last_check.borrow_mut() = Instant::now();

                let Some(wv) = webview.as_ref() else {
                    return;
                };
                // Merge cookies from both music.youtube.com and www.youtube.com so we never miss
                // SAPISID, SID, HSID, SSID, APISID, or LOGIN_INFO required by rustypipe.
                let mut merged: BTreeMap<String, String> = BTreeMap::new();
                for url in ["https://www.youtube.com", "https://music.youtube.com"] {
                    if let Ok(cookies) = wv.cookies_for_url(url) {
                        for c in cookies {
                            let name = c.name().trim();
                            let value = c.value().trim();
                            if !name.is_empty() && !value.is_empty() {
                                merged.insert(name.to_owned(), value.to_owned());
                            }
                        }
                    }
                }

                let has_sapisid = merged.contains_key("SAPISID");
                let has_session = merged.contains_key("LOGIN_INFO") || merged.contains_key("SID");
                let current_url = wv.url().unwrap_or_default();
                let on_ytm = current_url.starts_with("https://music.youtube.com");

                if has_sapisid && has_session && on_ytm {
                    let header = merged
                        .into_iter()
                        .map(|(k, v)| format!("{k}={v}"))
                        .collect::<Vec<_>>()
                        .join("; ");

                    if !header.is_empty() {
                        *result.borrow_mut() = Some(header);
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                }

                // If Google detoured to myaccount.google.com (e.g. Security Checkup) after login,
                // return directly to music.youtube.com so .youtube.com session cookies are populated.
                let detoured_to_account = current_url.starts_with("https://myaccount.google.com");
                if detoured_to_account {
                    let should_redirect = last_handoff
                        .borrow()
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(3));
                    if should_redirect {
                        *last_handoff.borrow_mut() = Some(Instant::now());
                        let _ = wv.load_url(YTM_HOME_URL);
                    }
                } else if has_sapisid && has_session && !on_ytm {
                    let should_redirect = last_handoff
                        .borrow()
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(3));
                    if should_redirect {
                        *last_handoff.borrow_mut() = Some(Instant::now());
                        let _ = wv.load_url(YTM_HOME_URL);
                    }
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }
            Event::LoopDestroyed => {
                // Release WebView2 & WebContext handles before deleting the ephemeral profile so
                // Windows releases SQLite locks on EBWebView\Default\Network\Cookies.
                drop(webview.take());
                drop(web_context.take());
                for _ in 0..5 {
                    if !temp_profile.exists() || std::fs::remove_dir_all(&temp_profile).is_ok() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
                if let Some(cookie_header) = result.borrow().as_deref() {
                    use std::io::Write;
                    let mut out = std::io::stdout().lock();
                    let _ = out.write_all(cookie_header.as_bytes());
                    let _ = out.flush();
                }
            }
            _ => {}
        }
    });
}

#[cfg(not(target_os = "windows"))]
pub fn run_login_window() -> anyhow::Result<Option<String>> {
    Err(anyhow::anyhow!(
        "Embedded WebView2 Google sign-in is only supported on Windows."
    ))
}

/// Spawns `sona.exe --google-login` as an isolated ephemeral subprocess and returns
/// the captured `music.youtube.com` Cookie header over stdout without touching disk logs.
pub async fn spawn_login_subprocess() -> Result<String, String> {
    use std::process::Stdio;
    use tokio::process::Command;

    let exe = std::env::current_exe()
        .map_err(|err| format!("Failed to locate Sona executable: {err}"))?;

    let mut cmd = Command::new(exe);
    cmd.arg("--google-login")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let child = cmd
        .spawn()
        .map_err(|err| format!("Failed to launch Google sign-in window: {err}"))?;
    let child_pid = child.id();
    let output = child
        .wait_with_output()
        .await
        .map_err(|err| format!("Failed waiting for Google sign-in window: {err}"))?;

    // Sweep the ephemeral WebView2 temp profile (and any legacy un-PID'd folder) after child exit
    // once msedgewebview2.exe releases its SQLite cookie file locks.
    let temp_root = std::env::temp_dir();
    let cleanup_dirs: Vec<std::path::PathBuf> = [
        child_pid.map(|pid| temp_root.join(format!("sona-google-login-{pid}"))),
        Some(temp_root.join("sona-google-login")),
    ]
    .into_iter()
    .flatten()
    .collect();
    tokio::spawn(async move {
        for attempt in 0..8u64 {
            let mut remaining = false;
            for dir in &cleanup_dirs {
                if dir.exists() && std::fs::remove_dir_all(dir).is_err() {
                    remaining = true;
                }
            }
            if !remaining {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(150 * (attempt + 1))).await;
        }
    });

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if stderr.is_empty() {
            "Google sign-in window exited with an error.".to_owned()
        } else {
            stderr
        });
    }

    let cookie_header = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if cookie_header.is_empty() {
        return Err("Sign-in window closed before completing Google login.".to_owned());
    }

    Ok(cookie_header)
}
