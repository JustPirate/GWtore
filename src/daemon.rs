use crate::state::{CompositorAdapter, RuntimeState, StateMachine};
use crate::wallpaper::{self, StorageStore};
use gtk::gdk;
use gtk::gdk::prelude::*;
use gtk::prelude::*;
use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use javascriptcore::ValueExt;
use std::cell::Cell;
use std::cell::RefCell;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};
use webkit2gtk::{
    NavigationPolicyDecisionExt, PolicyDecisionExt, SettingsExt, URIRequestExt,
    UserContentInjectedFrames, UserContentManagerExt, UserScript, UserScriptInjectionTime,
    WebContextExt, WebViewExt, WebViewExtManual,
};

pub fn socket_path() -> Result<PathBuf, String> {
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR").ok_or_else(|| {
        "XDG_RUNTIME_DIR is not set; start gwtore from a user session".to_string()
    })?;
    Ok(PathBuf::from(runtime_dir).join("gwtore.sock"))
}

pub fn ensure_stopped() -> Result<(), String> {
    let path = socket_path()?;
    match UnixStream::connect(&path) {
        Ok(_) => Err("stop gwtored before changing installed wallpapers".to_string()),
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            Ok(())
        }
        Err(error) => Err(format!(
            "check whether gwtored is running at {}: {error}",
            path.display()
        )),
    }
}

pub fn apply_installed_wallpaper(id: &str) -> Result<String, String> {
    apply_wallpaper_selection(Some(id))
}

pub fn apply_builtin_wallpaper() -> Result<String, String> {
    apply_wallpaper_selection(None)
}

fn apply_wallpaper_selection(id: Option<&str>) -> Result<String, String> {
    let path = socket_path()?;
    let mut restart = false;
    let request = id
        .map(|id| format!("switch {id}"))
        .unwrap_or_else(|| "switch-builtin".to_string());
    match UnixStream::connect(&path) {
        Ok(mut stream) => {
            writeln!(stream, "{request}")
                .map_err(|error| format!("send wallpaper switch request to gwtored: {error}"))?;
            let mut response = String::new();
            BufReader::new(stream)
                .read_line(&mut response)
                .map_err(|error| format!("read wallpaper switch response: {error}"))?;
            let response = response.trim();
            if let Some(error) = response.strip_prefix("error:") {
                return Err(error.trim().to_string());
            }
            if !response.starts_with("selected ") {
                return Err(format!("unexpected wallpaper switch response: {response}"));
            }
            restart = true;
        }
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            match id {
                Some(id) => {
                    crate::archive::activate_installed(id)?;
                }
                None => {
                    crate::archive::activate_builtin()?;
                }
            }
        }
        Err(error) => {
            return Err(format!(
                "check whether gwtored is running at {}: {error}",
                path.display()
            ))
        }
    }

    if restart {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            match UnixStream::connect(&path) {
                Ok(_) => std::thread::sleep(Duration::from_millis(50)),
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                    ) =>
                {
                    break
                }
                Err(error) => {
                    return Err(format!(
                        "wait for gwtored to stop at {}: {error}",
                        path.display()
                    ))
                }
            }
        }
        if UnixStream::connect(&path).is_ok() {
            return Err("gwtored did not stop after the wallpaper switch request".into());
        }
    }

    start_runtime()?;
    Ok(match id {
        Some(id) => format!("Wallpaper selected and runtime started for {id}."),
        None => "Built-in Flappy wallpaper selected and runtime started.".into(),
    })
}

fn start_runtime() -> Result<(), String> {
    let path = socket_path()?;
    let current_exe =
        std::env::current_exe().map_err(|error| format!("locate Gwtore executable: {error}"))?;
    let bundled_daemon = current_exe
        .parent()
        .map(|parent| parent.join("gwtored"))
        .filter(|candidate| candidate.is_file());
    let mut command = if let Some(daemon) = bundled_daemon {
        Command::new(daemon)
    } else {
        let mut command = Command::new("cargo");
        command.args(["run", "--locked", "--bin", "gwtored"]);
        command.current_dir(env!("CARGO_MANIFEST_DIR"));
        command
    };
    let mut child = command
        .env_remove("GWTore_WALLPAPER_DIR")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("start gwtored: {error}"))?;

    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        match UnixStream::connect(&path) {
            Ok(_) => return Ok(()),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                ) =>
            {
                if let Some(status) = child
                    .try_wait()
                    .map_err(|error| format!("check gwtored startup: {error}"))?
                {
                    return Err(format!("gwtored exited during startup with {status}"));
                }
            }
            Err(error) => {
                return Err(format!(
                    "wait for gwtored to start at {}: {error}",
                    path.display()
                ))
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err("timed out waiting for gwtored to start".into())
}

pub fn run(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create socket directory: {e}"))?;
    }
    if path.exists() {
        match UnixStream::connect(path) {
            Ok(_) => {
                return Err(format!(
                    "another gwtored is already listening at {}",
                    path.display()
                ));
            }
            Err(_) => {
                let metadata = fs::symlink_metadata(path)
                    .map_err(|e| format!("inspect existing socket {}: {e}", path.display()))?;
                if !metadata.file_type().is_socket() {
                    return Err(format!(
                        "{} exists and is not a Unix socket",
                        path.display()
                    ));
                }
                fs::remove_file(path)
                    .map_err(|e| format!("remove stale socket {}: {e}", path.display()))?;
            }
        }
    }

    let listener = UnixListener::bind(path).map_err(|e| format!("bind {}: {e}", path.display()))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("set IPC socket nonblocking: {e}"))?;

    let app = gtk::Application::new(
        Some("org.gwtore.Runtime"),
        gio::ApplicationFlags::NON_UNIQUE,
    );
    let source = crate::package::runtime_source()?;
    let wallpaper_id = source.manifest.id.clone();
    let entry_uri = wallpaper::entry_uri(&wallpaper_id, &source.manifest.entry);
    let storage = Rc::new(RefCell::new(StorageStore::load_for(&wallpaper_id)?));
    let listener = Rc::new(listener);
    let state = Rc::new(RefCell::new(StateMachine::default()));
    let app_listener = Rc::clone(&listener);
    let app_state = Rc::clone(&state);
    let app_storage = Rc::clone(&storage);
    let app_wallpaper_root = source.root.clone();
    let app_wallpaper_id = wallpaper_id.clone();
    let app_entry_uri = entry_uri.clone();

    app.connect_activate(move |app| {
        let display = gdk::Display::default().expect("GDK display is unavailable");
        let context =
            webkit2gtk::WebContext::default().expect("WebKit default context is unavailable");
        context.set_cache_model(webkit2gtk::CacheModel::DocumentViewer);
        wallpaper::register_scheme(
            &context,
            app_wallpaper_root.clone(),
            app_wallpaper_id.clone(),
        );

        let surfaces = Rc::new(RefCell::new(Vec::new()));
        let snapshot = Rc::new(RefCell::new(query_active_compositor_snapshot()));
        let focused = snapshot
            .borrow()
            .as_ref()
            .and_then(|snapshot| focused_monitor_index(&display, snapshot))
            .unwrap_or_else(|| primary_monitor_index(&display));
        let handle = RuntimeHandle {
            state: Rc::clone(&app_state),
            storage: Rc::clone(&app_storage),
            surfaces: Rc::downgrade(&surfaces),
            active_monitor: Rc::new(Cell::new(focused)),
            focused_monitor: Rc::new(Cell::new(focused)),
            snapshot,
        };
        let app_weak = glib::WeakRef::new();
        app_weak.set(Some(app));
        let quit_app = app_weak.clone();
        let factory = SurfaceFactory {
            app: app_weak,
            context,
            wallpaper_id: app_wallpaper_id.clone(),
            entry_uri: app_entry_uri.clone(),
            handle: handle.clone(),
        };

        rebuild_surfaces(&factory, &display, true);

        let monitor_factory = factory.clone();
        display.connect_monitor_added(move |display, _| {
            let factory = monitor_factory.clone();
            let display = display.clone();
            glib::idle_add_local_once(move || rebuild_surfaces(&factory, &display, true));
        });
        let monitor_factory = factory.clone();
        display.connect_monitor_removed(move |display, _| {
            let factory = monitor_factory.clone();
            let display = display.clone();
            glib::idle_add_local_once(move || rebuild_surfaces(&factory, &display, true));
        });

        install_compositor_events(handle.clone(), display.clone());

        let ipc_fd = app_listener.as_raw_fd();
        let ipc_listener = Rc::clone(&app_listener);
        let ipc_handle = handle.clone();
        glib::source::unix_fd_add_local(ipc_fd, glib::IOCondition::IN, move |_, _| {
            loop {
                match ipc_listener.accept() {
                    Ok((stream, _)) => {
                        let previous = ipc_handle.state.borrow().state();
                        let should_quit =
                            match handle_client(stream, &mut ipc_handle.state.borrow_mut()) {
                                Ok(should_quit) => should_quit,
                                Err(error) => {
                                    eprintln!("gwtored: {error}");
                                    false
                                }
                            };
                        if should_quit {
                            if let Some(app) = quit_app.upgrade() {
                                app.quit();
                            }
                            break;
                        }
                        let current = ipc_handle.state.borrow().state();
                        if current == RuntimeState::Playing && previous != RuntimeState::Playing {
                            ipc_handle
                                .active_monitor
                                .set(ipc_handle.focused_monitor.get());
                        }
                        if current != previous {
                            apply_surfaces(&ipc_handle);
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(error) => {
                        eprintln!("gwtored: accept client: {error}");
                        break;
                    }
                }
            }
            glib::ControlFlow::Continue
        });

        // Only the short pause/game-over deadlines use a timer; IPC and compositor
        // updates remain event-driven.
        let tick_handle = handle.clone();
        let surfaces_keepalive = Rc::clone(&surfaces);
        glib::timeout_add_local(Duration::from_millis(100), move || {
            let _surfaces_lifetime = &surfaces_keepalive;
            let previous = tick_handle.state.borrow().state();
            tick_handle.state.borrow_mut().tick();
            if tick_handle.state.borrow().state() != previous {
                apply_surfaces(&tick_handle);
            }
            glib::ControlFlow::Continue
        });
    });

    let interrupt_app = app.clone();
    glib::source::unix_signal_add_local_once(libc::SIGINT, move || interrupt_app.quit());
    let terminate_app = app.clone();
    glib::source::unix_signal_add_local_once(libc::SIGTERM, move || terminate_app.quit());

    app.run();
    drop(listener);
    let _ = fs::remove_file(path);
    Ok(())
}

struct WallpaperSurface {
    monitor_index: i32,
    hypr_id: Option<i32>,
    window: gtk::ApplicationWindow,
    webview: webkit2gtk::WebView,
    play_target: Cell<PlayTarget>,
    last_state: Cell<RuntimeState>,
    last_muted: Cell<bool>,
}

#[derive(Clone, Copy)]
enum PlayTarget {
    Default,
    Hidden,
    Custom {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
}

#[derive(Clone)]
struct RuntimeHandle {
    state: Rc<RefCell<StateMachine>>,
    storage: Rc<RefCell<StorageStore>>,
    surfaces: std::rc::Weak<RefCell<Vec<WallpaperSurface>>>,
    active_monitor: Rc<Cell<i32>>,
    focused_monitor: Rc<Cell<i32>>,
    snapshot: Rc<RefCell<Option<HyprSnapshot>>>,
}

#[derive(Clone)]
struct SurfaceFactory {
    app: glib::WeakRef<gtk::Application>,
    context: webkit2gtk::WebContext,
    wallpaper_id: String,
    entry_uri: String,
    handle: RuntimeHandle,
}

#[derive(Clone, Default)]
struct HyprSnapshot {
    monitors: Vec<HyprMonitor>,
}

#[derive(Clone)]
struct HyprMonitor {
    id: i32,
    name: String,
    make: String,
    model: String,
    description: String,
    focused: bool,
    occluded: bool,
}

fn rebuild_surfaces(factory: &SurfaceFactory, display: &gdk::Display, reset_state: bool) {
    let Some(app) = factory.app.upgrade() else {
        return;
    };
    let Some(surfaces) = factory.handle.surfaces.upgrade() else {
        return;
    };
    if let Some(snapshot) = query_active_compositor_snapshot() {
        *factory.handle.snapshot.borrow_mut() = Some(snapshot);
    }
    if reset_state {
        factory.handle.state.borrow_mut().ambient();
    }
    for surface in surfaces.borrow_mut().drain(..) {
        // All GTK operations happen on the main thread while the window owns a
        // live application reference, so destroying the old layer is safe here.
        unsafe { surface.window.destroy() };
    }

    let monitor_count = display.n_monitors();
    if monitor_count <= 0 {
        return;
    }
    let focused = factory
        .handle
        .snapshot
        .borrow()
        .as_ref()
        .and_then(|snapshot| focused_monitor_index(display, snapshot))
        .unwrap_or_else(|| primary_monitor_index(display));
    factory.handle.focused_monitor.set(focused);
    factory.handle.active_monitor.set(focused);

    for monitor_index in 0..monitor_count {
        let Some(monitor) = display.monitor(monitor_index) else {
            continue;
        };
        let hypr_id = factory
            .handle
            .snapshot
            .borrow()
            .as_ref()
            .and_then(|snapshot| hypr_id_for_monitor(display, monitor_index, snapshot));
        let surface = create_wallpaper_surface(
            &app,
            &factory.context,
            &monitor,
            monitor_index,
            hypr_id,
            &factory.wallpaper_id,
            &factory.entry_uri,
            &factory.handle,
        );
        surfaces.borrow_mut().push(surface);
    }
    apply_surfaces(&factory.handle);
}

fn create_wallpaper_surface(
    app: &gtk::Application,
    context: &webkit2gtk::WebContext,
    monitor: &gdk::Monitor,
    monitor_index: i32,
    hypr_id: Option<i32>,
    wallpaper_id: &str,
    entry_uri: &str,
    handle: &RuntimeHandle,
) -> WallpaperSurface {
    let window = gtk::ApplicationWindow::new(app);
    window.set_title("gwtore");
    window.set_decorated(false);
    window.set_default_size(1280, 720);
    window.init_layer_shell();
    window.set_namespace("gwtore-wallpaper");
    window.set_layer(Layer::Background);
    window.set_monitor(monitor);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Bottom, true);
    window.set_anchor(Edge::Left, true);
    window.set_anchor(Edge::Right, true);
    window.set_exclusive_zone(-1);
    window.set_keyboard_mode(KeyboardMode::None);

    let manager = webkit2gtk::UserContentManager::new();
    let bridge = UserScript::new(
        wallpaper::BRIDGE_SCRIPT,
        UserContentInjectedFrames::TopFrame,
        UserScriptInjectionTime::Start,
        &[],
        &[],
    );
    manager.add_script(&bridge);
    if !manager.register_script_message_handler("gwtore") {
        eprintln!("gwtored: failed to register the Wallpaper SDK message handler");
    }

    let weak_window = glib::WeakRef::<gtk::ApplicationWindow>::new();
    weak_window.set(Some(&window));
    let message_window = weak_window.clone();
    let message_handle = handle.clone();
    manager.connect_script_message_received(Some("gwtore"), move |_, value| {
        let Some(message) = value.js_value().map(|value| value.to_str().to_string()) else {
            return;
        };
        if message.len() > 1024 * 1024 + 4096 {
            eprintln!("gwtored: ignored oversized wallpaper bridge message");
            return;
        }
        let request = serde_json::from_str::<serde_json::Value>(&message).ok();
        if request
            .as_ref()
            .and_then(|request| request.get("type"))
            .and_then(serde_json::Value::as_str)
            == Some("storage")
        {
            if let (Some(window), Some(request)) = (message_window.upgrade(), request.as_ref()) {
                handle_storage_request(&window, &message_handle.storage, request);
            }
            return;
        }
        if request
            .as_ref()
            .and_then(|request| request.get("type"))
            .and_then(serde_json::Value::as_str)
            == Some("play-target")
        {
            let Some(request) = request.as_ref() else {
                return;
            };
            let Some(surfaces) = message_handle.surfaces.upgrade() else {
                return;
            };
            let mut surfaces = surfaces.borrow_mut();
            let Some(surface) = surfaces
                .iter_mut()
                .find(|surface| surface.monitor_index == monitor_index)
            else {
                return;
            };
            if let Some(target) = requested_play_target(request, &surface.window) {
                surface.play_target.set(target);
                drop(surfaces);
                apply_surfaces(&message_handle);
            }
            return;
        }

        let command = request
            .as_ref()
            .and_then(serde_json::Value::as_str)
            .or_else(|| {
                request
                    .as_ref()
                    .and_then(|request| request.get("command"))
                    .and_then(serde_json::Value::as_str)
            })
            .unwrap_or(message.as_str());
        let is_play = matches!(command, "play" | "retry");
        if is_play && is_monitor_occluded_ref(&message_handle.snapshot, hypr_id) {
            return;
        }
        if is_play {
            message_handle.active_monitor.set(monitor_index);
        } else if message_handle.active_monitor.get() != monitor_index {
            return;
        }

        {
            let mut machine = message_handle.state.borrow_mut();
            match command {
                "game-over" => {
                    machine.game_over();
                }
                "play" | "retry" => {
                    machine.play();
                }
                "ready" => {
                    machine.ready();
                }
                "ambient" => {
                    machine.ambient();
                }
                _ => return,
            }
        }
        apply_surfaces(&message_handle);
    });

    let webview = webkit2gtk::WebView::new_with_context_and_user_content_manager(context, &manager);
    let settings = webkit2gtk::Settings::new();
    settings.set_enable_html5_local_storage(false);
    settings.set_enable_webgl(true);
    settings.set_enable_media(true);
    webview.set_settings(&settings);
    webview.set_hexpand(true);
    webview.set_vexpand(true);
    webview.load_uri(entry_uri);

    let recovery_attempts = Rc::new(Cell::new(0_u8));
    let health_epoch = Rc::new(Cell::new(0_u64));
    let stable_attempts = Rc::clone(&recovery_attempts);
    let stable_epoch = Rc::clone(&health_epoch);

    let allowed_host = wallpaper_id.to_string();
    webview.connect_decide_policy(move |_, decision, decision_type| {
        if matches!(
            decision_type,
            webkit2gtk::PolicyDecisionType::NavigationAction
                | webkit2gtk::PolicyDecisionType::NewWindowAction
        ) {
            let allowed = decision
                .clone()
                .downcast::<webkit2gtk::NavigationPolicyDecision>()
                .ok()
                .and_then(|navigation| navigation.navigation_action())
                .and_then(|action| action.request())
                .and_then(|request| request.uri())
                .is_some_and(|uri| wallpaper::is_trusted_uri(uri.as_str(), &allowed_host));
            if !allowed {
                decision.ignore();
                return true;
            }
        }
        false
    });
    window.add(&webview);

    let load_handle = handle.clone();
    let load_monitor_index = monitor_index;
    webview.connect_load_changed(move |_, event| {
        if event == webkit2gtk::LoadEvent::Finished {
            let epoch = stable_epoch.get().wrapping_add(1);
            stable_epoch.set(epoch);
            let epoch_ref = Rc::clone(&stable_epoch);
            let attempts_ref = Rc::clone(&stable_attempts);
            glib::timeout_add_local_once(Duration::from_secs(30), move || {
                if epoch_ref.get() == epoch {
                    attempts_ref.set(0);
                }
            });
            if let Some(surfaces) = load_handle.surfaces.upgrade() {
                if let Some(surface) = surfaces
                    .borrow_mut()
                    .iter_mut()
                    .find(|surface| surface.monitor_index == load_monitor_index)
                {
                    // A state event may have arrived while the document was loading.
                    // Reset the native event cursor so the loaded bridge receives it.
                    surface.last_state.set(RuntimeState::Ambient);
                    surface.last_muted.set(true);
                }
            }
            apply_surfaces(&load_handle);
        }
    });
    webview.connect_load_failed(|_, event, uri, error| {
        eprintln!("gwtored: WebKit load failed at {uri} ({event:?}): {error}");
        false
    });

    let weak_webview = glib::WeakRef::<webkit2gtk::WebView>::new();
    weak_webview.set(Some(&webview));
    let crash_webview = weak_webview.clone();
    let crash_attempts = Rc::clone(&recovery_attempts);
    let crash_epoch = Rc::clone(&health_epoch);
    let crash_handle = handle.clone();
    webview.connect_web_process_terminated(move |_, reason| {
        let attempt = crash_attempts.get().saturating_add(1);
        crash_attempts.set(attempt);
        crash_epoch.set(crash_epoch.get().wrapping_add(1));

        let previous = crash_handle.state.borrow().state();
        crash_handle.state.borrow_mut().ambient();
        if crash_handle.state.borrow().state() != previous {
            apply_surfaces(&crash_handle);
        }

        if attempt > 3 {
            eprintln!(
                "gwtored: WebKit process for monitor {monitor_index} terminated ({reason:?}); paused automatic recovery after 3 reloads"
            );
            return;
        }

        let delay = match attempt {
            1 => 1,
            2 => 3,
            _ => 10,
        };
        eprintln!(
            "gwtored: WebKit process for monitor {monitor_index} terminated ({reason:?}); reloading in {delay}s (attempt {attempt}/3)"
        );
        let retry_webview = crash_webview.clone();
        glib::timeout_add_local_once(Duration::from_secs(delay), move || {
            if let Some(webview) = retry_webview.upgrade() {
                webview.reload();
            }
        });
    });

    let has_keyboard_focus = Rc::new(Cell::new(false));
    let focus_in_state = Rc::clone(&has_keyboard_focus);
    window.connect_focus_in_event(move |_, _| {
        focus_in_state.set(true);
        glib::Propagation::Proceed
    });
    let focus_out_seen = Rc::clone(&has_keyboard_focus);
    let focus_handle = handle.clone();
    window.connect_focus_out_event(move |_, _| {
        if !focus_out_seen.replace(false) {
            return glib::Propagation::Proceed;
        }
        if focus_handle.active_monitor.get() == monitor_index {
            let previous = focus_handle.state.borrow().state();
            match previous {
                RuntimeState::Playing => {
                    focus_handle.state.borrow_mut().pause();
                }
                RuntimeState::GameOver => {
                    focus_handle.state.borrow_mut().ambient();
                }
                RuntimeState::Ambient | RuntimeState::Ready | RuntimeState::Paused => {}
            }
            if focus_handle.state.borrow().state() != previous {
                apply_surfaces(&focus_handle);
            }
        }
        glib::Propagation::Proceed
    });

    window.show_all();
    set_pointer_region(&window, false, true, PlayTarget::Default);
    WallpaperSurface {
        monitor_index,
        hypr_id,
        window,
        webview,
        play_target: Cell::new(PlayTarget::Default),
        last_state: Cell::new(RuntimeState::Ambient),
        last_muted: Cell::new(true),
    }
}

fn requested_play_target(
    request: &serde_json::Value,
    window: &gtk::ApplicationWindow,
) -> Option<PlayTarget> {
    if request
        .get("clear")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
    {
        return Some(PlayTarget::Default);
    }
    if request
        .get("hidden")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
    {
        return Some(PlayTarget::Hidden);
    }
    let rect = request.get("rect")?;
    let x = rect.get("x")?.as_f64()?;
    let y = rect.get("y")?.as_f64()?;
    let width = rect.get("width")?.as_f64()?;
    let height = rect.get("height")?.as_f64()?;
    if ![x, y, width, height].iter().all(|value| value.is_finite())
        || width <= 0.0
        || height <= 0.0
        || width > 512.0
        || height > 128.0
        || width * height > 32_768.0
    {
        return None;
    }
    let window_width = window.allocated_width().max(0);
    let window_height = window.allocated_height().max(0);
    let left = x.floor().clamp(0.0, f64::from(window_width)) as i32;
    let top = y.floor().clamp(0.0, f64::from(window_height)) as i32;
    let right = (x + width).ceil().clamp(0.0, f64::from(window_width)) as i32;
    let bottom = (y + height).ceil().clamp(0.0, f64::from(window_height)) as i32;
    if right <= left || bottom <= top {
        return Some(PlayTarget::Hidden);
    }
    Some(PlayTarget::Custom {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

fn apply_surfaces(handle: &RuntimeHandle) {
    let Some(surfaces) = handle.surfaces.upgrade() else {
        return;
    };
    let state = handle.state.borrow().state();
    let active_monitor = handle.active_monitor.get();
    let snapshot = handle.snapshot.borrow();
    for surface in surfaces.borrow_mut().iter_mut() {
        let occluded = is_monitor_occluded(&snapshot, surface.hypr_id);
        let local_state = if surface.monitor_index == active_monitor {
            state
        } else {
            RuntimeState::Ambient
        };
        surface.webview.set_visible(!occluded);
        let muted = local_state != RuntimeState::Playing || occluded;
        surface.webview.set_is_muted(muted);
        GtkLayerShellAdapter {
            window: &surface.window,
        }
        .apply(local_state, occluded, surface.play_target.get());

        let previous_state = surface.last_state.replace(local_state);
        let previous_muted = surface.last_muted.replace(muted);
        let mut script = String::new();
        if previous_state != local_state {
            script.push_str(&format!(
                "window.dispatchEvent(new CustomEvent('gwtore-statechange', {{detail: {{state: '{}', previous: '{}'}}}}));",
                local_state, previous_state
            ));
        }
        if previous_muted != muted {
            script.push_str(if muted {
                "window.dispatchEvent(new CustomEvent('gwtore-mutechange', {detail: {muted: true}}));"
            } else {
                "window.dispatchEvent(new CustomEvent('gwtore-mutechange', {detail: {muted: false}}));"
            });
        }
        if !script.is_empty() {
            surface.webview.evaluate_javascript(
                &script,
                None,
                None,
                None::<&webkit2gtk::gio::Cancellable>,
                |_| {},
            );
        }
        if local_state == RuntimeState::Playing
            && previous_state != RuntimeState::Playing
            && !occluded
        {
            surface.window.present();
        }
    }
}

fn install_compositor_events(handle: RuntimeHandle, display: gdk::Display) {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        install_hyprland_events(handle, display);
    } else if std::env::var_os("SWAYSOCK").is_some() {
        install_sway_events(handle, display);
    }
}

fn install_sway_events(handle: RuntimeHandle, display: gdk::Display) {
    let mut child = match Command::new("swaymsg")
        .args([
            "-m",
            "-t",
            "subscribe",
            r#"["workspace","window","output"]"#,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            eprintln!("gwtored: cannot subscribe to Sway events: {error}");
            return;
        }
    };
    let Some(stdout) = child.stdout.take() else {
        eprintln!("gwtored: Sway event subscription has no output stream");
        terminate_child(&mut child);
        return;
    };
    let fd = stdout.as_raw_fd();
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags == -1 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } == -1 {
        eprintln!(
            "gwtored: cannot set Sway event subscription nonblocking: {}",
            std::io::Error::last_os_error()
        );
        terminate_child(&mut child);
        return;
    }
    child.stdout = Some(stdout);
    let child = Rc::new(RefCell::new(child));
    let buffer = Rc::new(RefCell::new(String::new()));
    glib::source::unix_fd_add_local(
        fd,
        glib::IOCondition::IN | glib::IOCondition::HUP | glib::IOCondition::ERR,
        move |_, condition| {
            let mut bytes = [0_u8; 4096];
            let mut changed = false;
            let mut disconnected = false;
            loop {
                let result = child
                    .borrow_mut()
                    .stdout
                    .as_mut()
                    .expect("Sway event stream remains owned by its child")
                    .read(&mut bytes);
                match result {
                    Ok(0) => {
                        disconnected = true;
                        break;
                    }
                    Ok(length) => {
                        let mut buffered = buffer.borrow_mut();
                        buffered.push_str(&String::from_utf8_lossy(&bytes[..length]));
                        if buffered.len() > 64 * 1024 {
                            eprintln!("gwtored: Sway event exceeded the 64 KiB buffer limit");
                            buffered.clear();
                        }
                        while let Some(end) = buffered.find('\n') {
                            buffered.drain(..=end);
                            changed = true;
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(error) => {
                        eprintln!("gwtored: Sway event read failed: {error}");
                        disconnected = true;
                        break;
                    }
                }
            }
            if changed {
                refresh_compositor_snapshot(&handle, &display);
            }
            if disconnected
                || condition.contains(glib::IOCondition::HUP)
                || condition.contains(glib::IOCondition::ERR)
            {
                eprintln!("gwtored: Sway event subscription disconnected");
                terminate_child(&mut child.borrow_mut());
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        },
    );
}

fn terminate_child(child: &mut std::process::Child) {
    match child.try_wait() {
        Ok(Some(_)) => return,
        Ok(None) => {
            if let Err(error) = child.kill() {
                eprintln!("gwtored: stop Sway event subscription: {error}");
            }
        }
        Err(error) => {
            eprintln!("gwtored: check Sway event subscription: {error}");
            if let Err(error) = child.kill() {
                eprintln!("gwtored: stop Sway event subscription: {error}");
            }
        }
    }
    if let Err(error) = child.wait() {
        eprintln!("gwtored: reap Sway event subscription: {error}");
    }
}

fn refresh_compositor_snapshot(handle: &RuntimeHandle, display: &gdk::Display) {
    let Some(snapshot) = query_active_compositor_snapshot() else {
        return;
    };
    let next_focus =
        focused_monitor_index(display, &snapshot).unwrap_or_else(|| primary_monitor_index(display));
    let previous_focus = handle.focused_monitor.replace(next_focus);
    *handle.snapshot.borrow_mut() = Some(snapshot);
    if next_focus != previous_focus {
        handle.active_monitor.set(next_focus);
        if handle.state.borrow().state() != RuntimeState::Ambient {
            handle.state.borrow_mut().ambient();
        }
    }
    let active_id = {
        let snapshot = handle.snapshot.borrow();
        hypr_id_for_index(display, handle.active_monitor.get(), &snapshot)
    };
    if is_monitor_occluded_ref(&handle.snapshot, active_id)
        && handle.state.borrow().state() != RuntimeState::Ambient
    {
        handle.state.borrow_mut().ambient();
    }
    apply_surfaces(handle);
}

fn install_hyprland_events(handle: RuntimeHandle, display: gdk::Display) {
    let Some(signature) = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE") else {
        return;
    };
    let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR") else {
        return;
    };
    let socket_path = PathBuf::from(runtime_dir)
        .join("hypr")
        .join(signature)
        .join(".socket2.sock");
    let Ok(stream) = UnixStream::connect(&socket_path) else {
        eprintln!("gwtored: Hyprland event socket unavailable; using focus fallback only");
        return;
    };
    if let Err(error) = stream.set_nonblocking(true) {
        eprintln!("gwtored: cannot set Hyprland event socket nonblocking: {error}");
        return;
    }

    let stream = Rc::new(RefCell::new(stream));
    let buffer = Rc::new(RefCell::new(String::new()));
    let fd = stream.borrow().as_raw_fd();
    glib::source::unix_fd_add_local(
        fd,
        glib::IOCondition::IN | glib::IOCondition::HUP | glib::IOCondition::ERR,
        move |_, condition| {
            let mut bytes = [0_u8; 4096];
            let mut relevant = false;
            let mut disconnected = false;
            loop {
                match stream.borrow_mut().read(&mut bytes) {
                    Ok(0) => {
                        disconnected = true;
                        break;
                    }
                    Ok(length) => {
                        buffer
                            .borrow_mut()
                            .push_str(&String::from_utf8_lossy(&bytes[..length]));
                        let mut buffered = buffer.borrow_mut();
                        while let Some(end) = buffered.find('\n') {
                            let line = buffered[..end].trim().to_string();
                            buffered.drain(..=end);
                            let event = line.split_once(">>").map(|(event, _)| event).unwrap_or("");
                            if matches!(
                                event,
                                "focusedmon"
                                    | "workspace"
                                    | "fullscreen"
                                    | "openwindow"
                                    | "closewindow"
                                    | "movewindow"
                                    | "movewindowv2"
                                    | "changefloatingmode"
                                    | "monitoradded"
                                    | "monitorremoved"
                                    | "configreloaded"
                            ) {
                                relevant = true;
                            }
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(error) => {
                        eprintln!("gwtored: Hyprland event read failed: {error}");
                        disconnected = true;
                        break;
                    }
                }
            }

            if relevant {
                refresh_compositor_snapshot(&handle, &display);
            }

            if disconnected
                || condition.contains(glib::IOCondition::HUP)
                || condition.contains(glib::IOCondition::ERR)
            {
                eprintln!("gwtored: Hyprland event socket disconnected");
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        },
    );
}

fn query_active_compositor_snapshot() -> Option<HyprSnapshot> {
    if std::env::var_os("SWAYSOCK").is_some()
        && std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none()
    {
        return query_sway_snapshot();
    }
    query_hyprland_snapshot()
}

fn query_sway_snapshot() -> Option<HyprSnapshot> {
    let outputs = swaymsg_json(&["-t", "get_outputs", "-r"])?;
    let tree = swaymsg_json(&["-t", "get_tree", "-r"])?;
    let focused_output = focused_sway_output(&tree, None);
    let outputs = outputs.as_array()?;
    let monitors = outputs
        .iter()
        .filter(|output| {
            output
                .get("active")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
        })
        .enumerate()
        .filter_map(|(index, output)| {
            let name = output.get("name")?.as_str()?.to_string();
            let rect = output.get("rect")?;
            let x = rect
                .get("x")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            let y = rect
                .get("y")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            let width = rect
                .get("width")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            let height = rect
                .get("height")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            Some(HyprMonitor {
                id: index as i32,
                focused: focused_output.as_deref() == Some(name.as_str()),
                occluded: sway_output_is_occluded(&tree, &name, x, y, width, height),
                name,
                make: String::new(),
                model: String::new(),
                description: String::new(),
            })
        })
        .collect();
    Some(HyprSnapshot { monitors })
}

fn swaymsg_json(args: &[&str]) -> Option<serde_json::Value> {
    let output = Command::new("swaymsg").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    serde_json::from_slice(&output.stdout).ok()
}

fn focused_sway_output(node: &serde_json::Value, output: Option<&str>) -> Option<String> {
    let current_output = if node.get("type").and_then(serde_json::Value::as_str) == Some("output") {
        node.get("name").and_then(serde_json::Value::as_str)
    } else {
        output
    };
    if node
        .get("focused")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
    {
        return current_output.map(str::to_string);
    }
    for key in ["nodes", "floating_nodes"] {
        if let Some(children) = node.get(key).and_then(serde_json::Value::as_array) {
            for child in children {
                if let Some(focused) = focused_sway_output(child, current_output) {
                    return Some(focused);
                }
            }
        }
    }
    None
}

fn sway_output_is_occluded(
    tree: &serde_json::Value,
    output_name: &str,
    x: i64,
    y: i64,
    width: i64,
    height: i64,
) -> bool {
    if width <= 0 || height <= 0 {
        return false;
    }
    let bounds = (x, y, x + width, y + height);
    let mut rectangles = Vec::new();
    collect_sway_windows(tree, None, output_name, &mut rectangles);
    rectangles = rectangles
        .into_iter()
        .filter_map(|(left, top, right, bottom)| {
            let clipped = (
                left.max(bounds.0),
                top.max(bounds.1),
                right.min(bounds.2),
                bottom.min(bounds.3),
            );
            (clipped.2 > clipped.0 && clipped.3 > clipped.1).then_some(clipped)
        })
        .collect();
    covered_area(&rectangles) * 1000 >= width * height * 999
}

fn collect_sway_windows(
    node: &serde_json::Value,
    output: Option<&str>,
    output_name: &str,
    rectangles: &mut Vec<(i64, i64, i64, i64)>,
) {
    if node.get("visible").and_then(serde_json::Value::as_bool) == Some(false) {
        return;
    }
    let node_type = node.get("type").and_then(serde_json::Value::as_str);
    let current_output = if node_type == Some("output") {
        node.get("name").and_then(serde_json::Value::as_str)
    } else {
        output
    };
    if current_output == Some(output_name) {
        if node_type == Some("workspace")
            && node
                .get("fullscreen_mode")
                .and_then(serde_json::Value::as_i64)
                .is_some_and(|mode| mode > 0)
        {
            if let Some(rect) = node.get("rect") {
                if let Some(bounds) = sway_rect(rect) {
                    rectangles.push(bounds);
                }
            }
        }
        let is_leaf = ["nodes", "floating_nodes"].iter().all(|key| {
            node.get(key)
                .and_then(serde_json::Value::as_array)
                .is_none_or(Vec::is_empty)
        });
        if is_leaf && matches!(node_type, Some("con" | "floating_con")) {
            if let Some(rect) = node.get("rect").and_then(sway_rect) {
                rectangles.push(rect);
            }
        }
    }
    for key in ["nodes", "floating_nodes"] {
        if let Some(children) = node.get(key).and_then(serde_json::Value::as_array) {
            for child in children {
                collect_sway_windows(child, current_output, output_name, rectangles);
            }
        }
    }
}

fn sway_rect(rect: &serde_json::Value) -> Option<(i64, i64, i64, i64)> {
    let x = rect.get("x")?.as_i64()?;
    let y = rect.get("y")?.as_i64()?;
    let width = rect.get("width")?.as_i64()?;
    let height = rect.get("height")?.as_i64()?;
    (width > 0 && height > 0).then_some((x, y, x + width, y + height))
}

fn query_hyprland_snapshot() -> Option<HyprSnapshot> {
    let monitors = hyprctl_json("monitors")?;
    let clients = hyprctl_json("clients").unwrap_or_else(|| serde_json::Value::Array(Vec::new()));
    let mut parsed = Vec::new();
    for monitor in monitors.as_array()? {
        let id = monitor.get("id")?.as_i64()? as i32;
        let x = monitor
            .get("x")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let y = monitor
            .get("y")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let width = monitor
            .get("width")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let height = monitor
            .get("height")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let workspace_id = monitor
            .get("activeWorkspace")
            .and_then(|workspace| workspace.get("id"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(-1);
        parsed.push(HyprMonitor {
            id,
            name: monitor
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            make: monitor
                .get("make")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            model: monitor
                .get("model")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            description: monitor
                .get("description")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            focused: monitor
                .get("focused")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            occluded: monitor_is_fully_covered(id, workspace_id, x, y, width, height, &clients),
        });
    }
    Some(HyprSnapshot { monitors: parsed })
}

fn hyprctl_json(command: &str) -> Option<serde_json::Value> {
    let output = Command::new("hyprctl")
        .args(["-j", command])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    serde_json::from_slice(&output.stdout).ok()
}

fn monitor_is_fully_covered(
    monitor_id: i32,
    workspace_id: i64,
    monitor_x: i64,
    monitor_y: i64,
    monitor_width: i64,
    monitor_height: i64,
    clients: &serde_json::Value,
) -> bool {
    if monitor_width <= 0 || monitor_height <= 0 {
        return false;
    }
    let Some(clients) = clients.as_array() else {
        return false;
    };
    let mut rectangles = Vec::new();
    for client in clients {
        if client.get("monitor").and_then(serde_json::Value::as_i64) != Some(monitor_id as i64)
            || !client
                .get("mapped")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
            || client
                .get("hidden")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
            || !client
                .get("visible")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true)
        {
            continue;
        }
        let pinned = client
            .get("pinned")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let client_workspace = client
            .get("workspace")
            .and_then(|workspace| workspace.get("id"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(-1);
        if client_workspace != workspace_id && !pinned {
            continue;
        }
        if client
            .get("fullscreen")
            .and_then(serde_json::Value::as_i64)
            .is_some_and(|fullscreen| fullscreen != 0)
        {
            return true;
        }
        if client
            .get("floating")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true)
        {
            continue;
        }
        let Some(at) = client.get("at").and_then(serde_json::Value::as_array) else {
            continue;
        };
        let Some(size) = client.get("size").and_then(serde_json::Value::as_array) else {
            continue;
        };
        if at.len() < 2 || size.len() < 2 {
            continue;
        }
        let x = at[0].as_i64().unwrap_or(0);
        let y = at[1].as_i64().unwrap_or(0);
        let width = size[0].as_i64().unwrap_or(0);
        let height = size[1].as_i64().unwrap_or(0);
        let left = x.max(monitor_x);
        let top = y.max(monitor_y);
        let right = (x + width).min(monitor_x + monitor_width);
        let bottom = (y + height).min(monitor_y + monitor_height);
        if right > left && bottom > top {
            rectangles.push((left, top, right, bottom));
        }
    }
    covered_area(&rectangles) * 1000 >= monitor_width * monitor_height * 999
}

fn covered_area(rectangles: &[(i64, i64, i64, i64)]) -> i64 {
    let mut xs = Vec::with_capacity(rectangles.len() * 2);
    for &(left, _, right, _) in rectangles {
        xs.push(left);
        xs.push(right);
    }
    xs.sort_unstable();
    xs.dedup();
    let mut area = 0_i64;
    for window in xs.windows(2) {
        let left = window[0];
        let right = window[1];
        if right <= left {
            continue;
        }
        let mut intervals: Vec<(i64, i64)> = rectangles
            .iter()
            .filter(|(rect_left, _, rect_right, _)| *rect_left <= left && *rect_right >= right)
            .map(|(_, top, _, bottom)| (*top, *bottom))
            .collect();
        intervals.sort_unstable();
        let mut covered_height = 0_i64;
        let mut current: Option<(i64, i64)> = None;
        for (top, bottom) in intervals {
            current = match current {
                Some((start, end)) if top <= end => Some((start, end.max(bottom))),
                Some((start, end)) => {
                    covered_height += end - start;
                    Some((top, bottom))
                }
                None => Some((top, bottom)),
            };
        }
        if let Some((start, end)) = current {
            covered_height += end - start;
        }
        area += (right - left) * covered_height;
    }
    area
}

fn primary_monitor_index(display: &gdk::Display) -> i32 {
    (0..display.n_monitors())
        .find(|index| {
            display
                .monitor(*index)
                .is_some_and(|monitor| monitor.is_primary())
        })
        .unwrap_or(0)
}

fn focused_monitor_index(display: &gdk::Display, snapshot: &HyprSnapshot) -> Option<i32> {
    let monitor = snapshot.monitors.iter().find(|monitor| monitor.focused)?;
    gdk_index_for_hypr_monitor(display, monitor, snapshot)
}

fn gdk_index_for_hypr_monitor(
    display: &gdk::Display,
    target: &HyprMonitor,
    snapshot: &HyprSnapshot,
) -> Option<i32> {
    (0..display.n_monitors())
        .find(|index| {
            display
                .monitor(*index)
                .is_some_and(|monitor| gdk_monitor_matches_hypr(&monitor, target))
        })
        .or_else(|| (target.id < display.n_monitors()).then_some(target.id))
        .or_else(|| {
            snapshot
                .monitors
                .iter()
                .position(|monitor| monitor.name == target.name)
                .map(|index| index as i32)
        })
}

fn hypr_id_for_monitor(
    display: &gdk::Display,
    monitor_index: i32,
    snapshot: &HyprSnapshot,
) -> Option<i32> {
    let monitor = display.monitor(monitor_index)?;
    snapshot
        .monitors
        .iter()
        .find(|target| gdk_monitor_matches_hypr(&monitor, target))
        .map(|target| target.id)
        .or_else(|| {
            snapshot
                .monitors
                .iter()
                .find(|target| target.id == monitor_index)
                .map(|target| target.id)
        })
}

fn hypr_id_for_index(
    display: &gdk::Display,
    monitor_index: i32,
    snapshot: &Option<HyprSnapshot>,
) -> Option<i32> {
    snapshot
        .as_ref()
        .and_then(|snapshot| hypr_id_for_monitor(display, monitor_index, snapshot))
}

fn gdk_monitor_matches_hypr(monitor: &gdk::Monitor, target: &HyprMonitor) -> bool {
    let make = monitor.manufacturer().unwrap_or_default().to_string();
    let model = monitor.model().unwrap_or_default().to_string();
    (!make.is_empty()
        && !model.is_empty()
        && make.eq_ignore_ascii_case(&target.make)
        && model.eq_ignore_ascii_case(&target.model))
        || (!model.is_empty()
            && target
                .description
                .to_ascii_lowercase()
                .contains(&model.to_ascii_lowercase()))
}

fn is_monitor_occluded(snapshot: &Option<HyprSnapshot>, hypr_id: Option<i32>) -> bool {
    snapshot
        .as_ref()
        .and_then(|snapshot| {
            snapshot
                .monitors
                .iter()
                .find(|monitor| Some(monitor.id) == hypr_id)
        })
        .is_some_and(|monitor| monitor.occluded)
}

fn is_monitor_occluded_ref(snapshot: &RefCell<Option<HyprSnapshot>>, hypr_id: Option<i32>) -> bool {
    is_monitor_occluded(&snapshot.borrow(), hypr_id)
}

fn handle_storage_request(
    window: &gtk::ApplicationWindow,
    storage: &Rc<RefCell<StorageStore>>,
    request: &serde_json::Value,
) {
    let Some(id) = request.get("id").and_then(serde_json::Value::as_u64) else {
        return;
    };
    let operation = request
        .get("operation")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let key = request.get("key").and_then(serde_json::Value::as_str);
    let value = request.get("value");
    let (success, result, error) = match storage.borrow_mut().handle(operation, key, value) {
        Ok(result) => (true, result, String::new()),
        Err(error) => (false, serde_json::Value::Null, error),
    };
    let result = json_literal(&result);
    let error = json_literal(&serde_json::Value::String(error));
    let script = format!("window.Wallpaper?.__resolveStorage({id}, {success}, {result}, {error});");
    if let Some(child) = window.child() {
        if let Ok(webview) = child.downcast::<webkit2gtk::WebView>() {
            webview.evaluate_javascript(
                &script,
                None,
                None,
                None::<&webkit2gtk::gio::Cancellable>,
                |_| {},
            );
        }
    }
}

fn json_literal(value: &serde_json::Value) -> String {
    serde_json::to_string(value)
        .unwrap_or_else(|_| "null".to_string())
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

struct GtkLayerShellAdapter<'a> {
    window: &'a gtk::ApplicationWindow,
}

impl GtkLayerShellAdapter<'_> {
    fn apply(&self, state: RuntimeState, occluded: bool, play_target: PlayTarget) {
        let interactive = matches!(state, RuntimeState::Playing | RuntimeState::GameOver);
        self.window.set_keyboard_mode(if interactive && !occluded {
            KeyboardMode::OnDemand
        } else {
            KeyboardMode::None
        });
        set_pointer_region(self.window, interactive, !occluded, play_target);
    }
}

impl CompositorAdapter for GtkLayerShellAdapter<'_> {
    fn apply_runtime_state(&self, state: RuntimeState) {
        self.apply(state, false, PlayTarget::Default);
    }
}

fn set_pointer_region(
    window: &gtk::ApplicationWindow,
    capture_all: bool,
    enabled: bool,
    play_target: PlayTarget,
) {
    if let Some(gdk_window) = window.window() {
        let (x, y, width, height) = if !enabled {
            (0, 0, 0, 0)
        } else if capture_all {
            (0, 0, window.allocated_width(), window.allocated_height())
        } else {
            match play_target {
                PlayTarget::Hidden => (0, 0, 0, 0),
                PlayTarget::Custom {
                    x,
                    y,
                    width,
                    height,
                } => (x, y, width, height),
                PlayTarget::Default => {
                    // The default Play affordance sits at bottom-left; all other
                    // pointer input passes through to desktop windows.
                    (
                        20,
                        (window.allocated_height() - 72).max(0),
                        350.min((window.allocated_width() - 20).max(0)),
                        52.min(window.allocated_height()),
                    )
                }
            }
        };
        let region = gtk::cairo::Region::create_rectangle(&gtk::cairo::RectangleInt::new(
            x.max(0),
            y.max(0),
            width.max(0),
            height.max(0),
        ));
        gdk_window.input_shape_combine_region(&region, 0, 0);
    }
}

fn handle_client(stream: UnixStream, machine: &mut StateMachine) -> Result<bool, String> {
    let mut reader = BufReader::new(stream);
    let mut request = String::new();
    reader
        .read_line(&mut request)
        .map_err(|e| format!("read request: {e}"))?;
    let request = request.trim();
    let (response, should_quit) = if let Some(id) = request.strip_prefix("switch ") {
        match crate::archive::activate_installed(id) {
            Ok(manifest) => (
                format!("selected {} {}\n", manifest.name, manifest.version),
                true,
            ),
            Err(error) => (format!("error: {error}\n"), false),
        }
    } else if request == "switch-builtin" {
        match crate::archive::activate_builtin() {
            Ok(manifest) => (
                format!("selected {} {}\n", manifest.name, manifest.version),
                true,
            ),
            Err(error) => (format!("error: {error}\n"), false),
        }
    } else {
        (
            match request {
                "status" => format!("{}\n", machine.state()),
                "play" => format!("{}\n", machine.play()),
                "ready" => format!("{}\n", machine.ready()),
                "ambient" => format!("{}\n", machine.ambient()),
                "toggle" => format!("{}\n", machine.toggle()),
                "game-over" => format!("{}\n", machine.game_over()),
                "retry" => format!("{}\n", machine.play()),
                other => format!("error: unknown command '{other}'\n"),
            },
            false,
        )
    };
    reader
        .get_mut()
        .write_all(response.as_bytes())
        .map_err(|e| format!("write response: {e}"))?;
    Ok(should_quit)
}

#[cfg(test)]
mod tests {
    use super::{focused_sway_output, sway_output_is_occluded};
    use serde_json::json;

    #[test]
    fn finds_focused_sway_output_from_focused_workspace() {
        let tree = json!({
            "type": "root",
            "nodes": [{
                "type": "output",
                "name": "DP-1",
                "nodes": [{
                    "type": "workspace",
                    "focused": true,
                    "nodes": []
                }]
            }]
        });
        assert_eq!(focused_sway_output(&tree, None).as_deref(), Some("DP-1"));
    }

    #[test]
    fn detects_sway_fullscreen_and_tiled_occlusion_by_monitor_geometry() {
        let fullscreen = json!({
            "type": "root",
            "nodes": [{
                "type": "output",
                "name": "DP-1",
                "nodes": [{
                    "type": "workspace",
                    "fullscreen_mode": 1,
                    "visible": true,
                    "rect": {"x": 0, "y": 0, "width": 100, "height": 100}
                }]
            }]
        });
        assert!(sway_output_is_occluded(&fullscreen, "DP-1", 0, 0, 100, 100));

        let tiled = json!({
            "type": "root",
            "nodes": [{
                "type": "output",
                "name": "DP-1",
                "nodes": [{
                    "type": "workspace",
                    "visible": true,
                    "nodes": [
                        {"type": "con", "visible": true, "rect": {"x": 0, "y": 0, "width": 50, "height": 100}},
                        {"type": "con", "visible": true, "rect": {"x": 50, "y": 0, "width": 50, "height": 100}}
                    ]
                }]
            }]
        });
        assert!(sway_output_is_occluded(&tiled, "DP-1", 0, 0, 100, 100));
        assert!(!sway_output_is_occluded(&tiled, "DP-1", 0, 0, 200, 100));
    }
}
