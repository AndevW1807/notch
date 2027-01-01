#![forbid(unsafe_code)]

mod lifecycle;
mod motion;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use anyhow::Context;
use lifecycle::{Lifecycle, Progress};
use motion::Motion;
use notch_core::{
    Bus, Command, Config, Event, HimnosCommand, HimnosEvent, ModuleId, NotchState, Registry,
};
use notch_himnos::{CoverStore, HimnosModule};
use notch_reloj::RelojModule;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewWindow, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

const EVENT_NAME: &str = "notch-event";
const MAIN_WINDOW: &str = "main";
const TOP_MARGIN: i32 = 8;
const ARROW_WIDTH: f64 = 22.0;
const ARROW_HEIGHT: f64 = 12.0;
const COVER_SCHEME: &str = "himnos-cover";
const SCREEN_MARGIN: f64 = 16.0;

/// Espacio que necesita Himnos según haya sesión.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum HimnosLayout {
    #[default]
    Compact,
    Wide,
    Enlarged,
}

impl HimnosLayout {
    fn after(self, event: &HimnosEvent) -> Self {
        let wide = |enlarged| {
            if enlarged { Self::Enlarged } else { Self::Wide }
        };
        match event {
            HimnosEvent::State(state) if state.logged_in => wide(state.nav.enlarged),
            HimnosEvent::State(_) => Self::Compact,
            HimnosEvent::AuthChanged {
                logged_in: false, ..
            } => Self::Compact,
            HimnosEvent::AuthChanged {
                logged_in: true, ..
            } if self == Self::Compact => Self::Wide,
            HimnosEvent::NavChanged { nav } if self != Self::Compact => wide(nav.enlarged),
            _ => self,
        }
    }
}

struct AppState {
    himnos_layout: Mutex<HimnosLayout>,
    bus: Bus,
    notch_state: Mutex<NotchState>,
    visible: Mutex<bool>,
    active_module: Mutex<Option<ModuleId>>,
    ignore_outside_click: AtomicBool,
    /// Los clics atraviesan ahora mismo la parte transparente de la ventana.
    click_through: AtomicBool,
    /// Franja visible del notch, en píxeles físicos: izquierda, arriba, derecha y abajo.
    hit: Mutex<Option<(f64, f64, f64, f64)>>,
    registry: Registry,
    config: Mutex<Config>,
    lifecycle: Mutex<Lifecycle>,
    motion: Mutex<Motion>,
    progress: Mutex<Progress>,
    clock: Mutex<Option<String>>,
    /// Solo existe mientras Himnos esté activo.
    covers: Mutex<Option<CoverStore>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[tauri::command]
fn dispatch(command: Command, app: AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    state
        .bus
        .send_command(command)
        .map_err(|error| error.to_string())
}

pub fn run() -> anyhow::Result<()> {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"))
        // rspotify escribe el token de acceso en sus logs.
        .add_directive("rspotify_http=off".parse()?)
        .add_directive("rspotify=off".parse()?);
    tracing_subscriber::fmt().with_env_filter(filter).init();
    tracing::info!(
        platform = notch_platform::platform_name(),
        "iniciando Notch"
    );

    let (bus, receivers) = Bus::new();
    let command_rx = receivers.commands;
    let event_rx = receivers.events;

    let config = notch_storage::config_path()
        .and_then(|path| Config::load(&path))
        .unwrap_or_else(|error| {
            tracing::warn!(error = %format!("{error:#}"), "se usará la configuración por defecto");
            Config::default()
        });
    let mut registry = Registry::new();
    registry.register(Box::new(RelojModule));
    registry.register(Box::new(HimnosModule::default()));
    registry
        .start_all(&bus, &config)
        .context("no se pudieron iniciar los módulos")?;

    let covers = if registry.is_enabled(ModuleId::Himnos) {
        Some(CoverStore::new()?)
    } else {
        None
    };

    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol(COVER_SCHEME, |ctx, request, responder| {
            let covers = ctx
                .app_handle()
                .try_state::<AppState>()
                .and_then(|state| lock(&state.covers).clone());
            let key = request.uri().path().trim_start_matches('/').to_owned();
            tauri::async_runtime::spawn(async move {
                responder.respond(cover_response(covers.as_ref(), &key).await);
            });
        })
        .manage(AppState {
            himnos_layout: Mutex::default(),
            bus: bus.clone(),
            notch_state: Mutex::new(NotchState::Idle),
            visible: Mutex::new(true),
            active_module: Mutex::new(None),
            ignore_outside_click: AtomicBool::new(false),
            click_through: AtomicBool::new(false),
            hit: Mutex::new(None),
            registry,
            config: Mutex::new(config),
            lifecycle: Mutex::default(),
            motion: Mutex::default(),
            progress: Mutex::default(),
            clock: Mutex::default(),
            covers: Mutex::new(covers),
        })
        .invoke_handler(tauri::generate_handler![dispatch])
        .setup(move |app| {
            let handle = app.handle().clone();
            configure_window(&handle)?;
            configure_tray(&handle, bus.clone())?;
            spawn_command_loop(handle.clone(), command_rx);
            spawn_event_loop(handle.clone(), event_rx);
            spawn_outside_click_loop(handle);
            Ok(())
        })
        .build(tauri::generate_context!())
        .context("error al iniciar Tauri")?
        .run(|app, event| match event {
            // Sin ventanas web la app sigue viva en la bandeja.
            tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } => api.prevent_exit(),
            tauri::RunEvent::Exit => app.state::<AppState>().registry.stop_all(),
            _ => {}
        });

    Ok(())
}

async fn cover_response(covers: Option<&CoverStore>, key: &str) -> tauri::http::Response<Vec<u8>> {
    let cover = match covers {
        Some(covers) => covers.get(key).await,
        None => Err(anyhow::anyhow!("Himnos está desactivado")),
    };
    let response = match cover {
        Ok(cover) => tauri::http::Response::builder()
            .header("Content-Type", cover.mime)
            .header("Cache-Control", "max-age=86400")
            .body(cover.bytes.to_vec()),
        Err(error) => {
            tracing::debug!(error = %error, "carátula no disponible");
            tauri::http::Response::builder()
                .status(404)
                .body(Vec::new())
        }
    };
    response.unwrap_or_default()
}

fn himnos_layout(app_state: &AppState) -> HimnosLayout {
    app_state
        .himnos_layout
        .lock()
        .map(|layout| *layout)
        .unwrap_or_default()
}

fn update_himnos_layout(app: &AppHandle, event: &HimnosEvent) -> anyhow::Result<()> {
    let app_state = app.state::<AppState>();
    let changed = {
        let mut layout = app_state
            .himnos_layout
            .lock()
            .map_err(|_| anyhow::anyhow!("el tamaño de Himnos quedó envenenado"))?;
        let next = layout.after(event);
        std::mem::replace(&mut *layout, next) != next
    };
    if changed {
        let handle = app.clone();
        app.run_on_main_thread(move || {
            if let Err(error) = resize_if_expanded(&handle) {
                tracing::error!(error = %error, "no se pudo ajustar el tamaño del notch");
            }
        })
        .context("no se pudo pasar el cambio de tamaño al hilo principal")?;
    }
    Ok(())
}

fn resize_if_expanded(app: &AppHandle) -> anyhow::Result<()> {
    let app_state = app.state::<AppState>();
    let state = *app_state
        .notch_state
        .lock()
        .map_err(|_| anyhow::anyhow!("el estado del notch quedó envenenado"))?;
    if state == NotchState::Expanded && is_live(&app_state) {
        animate_bounds(app, &main_window(app)?, state)?;
    }
    Ok(())
}

fn configure_window(app: &AppHandle) -> anyhow::Result<()> {
    let window = main_window(app)?;
    snap_bounds(&window, NotchState::Idle, true)?;
    window
        .set_always_on_top(true)
        .context("no se pudo dejar el notch siempre encima")?;
    window
        .set_skip_taskbar(true)
        .context("no se pudo ocultar el notch de la barra de tareas")?;
    window
        .set_focusable(false)
        .context("no se pudo dejar el notch sin foco en reposo")?;

    let handle = app.clone();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Focused(false))
            && let Err(error) = hide_if_expanded_unfocused(&handle)
        {
            tracing::error!(error = %error, "no se pudo ocultar el notch al perder el foco");
        }
    });

    Ok(())
}

fn hide_if_expanded_unfocused(app: &AppHandle) -> anyhow::Result<()> {
    let app_state = app.state::<AppState>();
    let visible = *app_state
        .visible
        .lock()
        .map_err(|_| anyhow::anyhow!("la visibilidad del notch quedó envenenada"))?;
    let state = *app_state
        .notch_state
        .lock()
        .map_err(|_| anyhow::anyhow!("el estado del notch quedó envenenado"))?;

    if visible && state == NotchState::Expanded {
        app_state
            .bus
            .send_command(Command::HideTemporarily)
            .context("no se pudo ocultar el notch al perder el foco")?;
    }

    Ok(())
}

fn configure_tray(app: &AppHandle, bus: Bus) -> anyhow::Result<()> {
    let show = MenuItem::with_id(app, "show", "Mostrar notch", true, None::<&str>)
        .context("no se pudo crear el ítem Mostrar")?;
    let hide = MenuItem::with_id(app, "hide", "Ocultar temporalmente", true, None::<&str>)
        .context("no se pudo crear el ítem Ocultar")?;
    let quit = MenuItem::with_id(app, "quit", "Salir", true, None::<&str>)
        .context("no se pudo crear el ítem Salir")?;
    let menu = Menu::with_items(app, &[&show, &hide, &quit]).context("no se pudo crear el menú")?;

    let tray_bus = bus.clone();
    TrayIconBuilder::new()
        .icon(
            app.default_window_icon()
                .cloned()
                .context("no hay icono de ventana para la bandeja")?,
        )
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("Notch")
        .on_menu_event(move |_app, event| match event.id.as_ref() {
            "show" => {
                let _ = tray_bus.send_command(Command::Show);
            }
            "hide" => {
                let _ = tray_bus.send_command(Command::HideTemporarily);
            }
            "quit" => {
                let _ = tray_bus.send_command(Command::Quit);
            }
            _ => {}
        })
        .on_tray_icon_event({
            let bus = bus.clone();
            move |_tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    let _ = bus.send_command(Command::Show);
                }
            }
        })
        .build(app)
        .context("no se pudo crear la bandeja")?;

    Ok(())
}

fn spawn_command_loop(app: AppHandle, commands: flume::Receiver<Command>) {
    std::thread::spawn(move || {
        while let Ok(command) = commands.recv() {
            let app_state = app.state::<AppState>();
            // Detener una app puede tardar, así que se hace en este hilo y en orden.
            if let Command::SetModuleEnabled { module, enabled } = command {
                if let Err(error) = set_module_enabled(&app, module, enabled) {
                    tracing::error!(error = %format!("{error:#}"), "no se pudo cambiar el estado de la app");
                }
                continue;
            }
            let command = match app_state.registry.route(&app_state.bus, command) {
                Ok(Some(command)) => command,
                Ok(None) => continue,
                Err(error) => {
                    tracing::error!(error = %error, "no se pudo entregar un Command a su módulo");
                    continue;
                }
            };
            let handle = app.clone();
            if let Err(error) = handle.run_on_main_thread({
                let handle = handle.clone();
                move || {
                    if let Err(error) = handle_command(&handle, command) {
                        tracing::error!(error = %error, "falló un Command del notch");
                    }
                }
            }) {
                tracing::error!(error = %error, "no se pudo pasar el Command al hilo principal");
            }
        }
    });
}

fn spawn_event_loop(app: AppHandle, events: flume::Receiver<Event>) {
    std::thread::spawn(move || {
        while let Ok(event) = events.recv() {
            let reopen = matches!(
                event,
                Event::Himnos(HimnosEvent::LoginFinished { .. } | HimnosEvent::AudioPaired)
            );
            let app_state = app.state::<AppState>();
            if event
                .source_module()
                .is_some_and(|module| !app_state.registry.is_enabled(module))
            {
                continue;
            }
            let mut forward = is_live(&app_state);
            match &event {
                // Se publica aquí para que ocurra después de cualquier evento anterior.
                Event::ModulesChanged { modules } => {
                    if !modules
                        .iter()
                        .any(|module| module.id == ModuleId::Himnos && module.enabled)
                    {
                        *lock(&app_state.himnos_layout) = HimnosLayout::default();
                        *lock(&app_state.progress) = Progress::default();
                    }
                }
                Event::Himnos(himnos) => {
                    if let Err(error) = update_himnos_layout(&app, himnos) {
                        tracing::error!(error = %error, "no se pudo actualizar el tamaño de Himnos");
                    }
                    let expanded = forward && *lock(&app_state.notch_state) == NotchState::Expanded;
                    forward &= lock(&app_state.progress).forward(himnos, expanded);
                }
                Event::ClockUpdated { time } => *lock(&app_state.clock) = Some(time.clone()),
                _ => {}
            }
            if forward && let Err(error) = app.emit(EVENT_NAME, event) {
                tracing::error!(error = %error, "no se pudo emitir el Event a la interfaz");
            }
            if reopen && let Err(error) = reopen_module(&app, ModuleId::Himnos) {
                tracing::error!(error = %error, "no se pudo reabrir el notch tras el login");
            }
        }
    });
}

fn handle_command(app: &AppHandle, command: Command) -> anyhow::Result<()> {
    match command {
        Command::Sync => sync_ui(app),
        Command::SetNotchState { state } => set_notch_state(app, state),
        Command::HideTemporarily => set_visibility(app, false),
        Command::Show => set_visibility(app, true),
        Command::Quit => {
            app.exit(0);
            Ok(())
        }
        Command::OpenModule { module } => set_active_module(app, Some(module)),
        Command::CloseModule => set_active_module(app, None),
        Command::SetModuleEnabled { .. } => {
            anyhow::bail!("el cambio de estado de la app no se atendió en el bucle de comandos")
        }
        Command::Himnos(_) => anyhow::bail!("el Command de Himnos no se enrutó a su módulo"),
    }
}

fn set_module_enabled(app: &AppHandle, module: ModuleId, enabled: bool) -> anyhow::Result<()> {
    let app_state = app.state::<AppState>();
    let result = app_state
        .registry
        .set_enabled(&app_state.bus, module, enabled);
    let active = app_state.registry.is_enabled(module);

    if module == ModuleId::Himnos {
        let mut covers = lock(&app_state.covers);
        if !active {
            if let Some(store) = covers.take() {
                store.clear();
            }
        } else if covers.is_none() {
            *covers = CoverStore::new()
                .inspect_err(
                    |error| tracing::error!(error = %format!("{error:#}"), "sin carátulas"),
                )
                .ok();
        }
    }
    if !active {
        on_main(app, move |app| {
            let app_state = app.state::<AppState>();
            if active_module(&app_state)? == Some(module) && !app_state.registry.is_enabled(module)
            {
                set_active_module(app, None)?;
            }
            Ok(())
        });
    }
    // También se publica tras un fallo para que el interruptor muestre el estado real.
    app_state.bus.send_event(Event::ModulesChanged {
        modules: app_state.registry.modules(),
    })?;
    result?;

    tracing::info!(module = module.key(), enabled, "estado de la app cambiado");
    let mut config = lock(&app_state.config);
    config.set_enabled(module, enabled);
    config
        .save(&notch_storage::config_path()?)
        .context("no se pudo recordar el estado de la app")
}

fn reopen_module(app: &AppHandle, module: ModuleId) -> anyhow::Result<()> {
    let bus = &app.state::<AppState>().bus;
    bus.send_command(Command::Show)?;
    bus.send_command(Command::OpenModule { module })?;
    bus.send_command(Command::SetNotchState {
        state: NotchState::Expanded,
    })
}

fn active_module(app_state: &AppState) -> anyhow::Result<Option<ModuleId>> {
    Ok(*app_state
        .active_module
        .lock()
        .map_err(|_| anyhow::anyhow!("el módulo activo quedó envenenado"))?)
}

fn set_active_module(app: &AppHandle, module: Option<ModuleId>) -> anyhow::Result<()> {
    let app_state = app.state::<AppState>();
    if let Some(id) = module {
        anyhow::ensure!(
            app_state.registry.is_enabled(id),
            "la app {} está desactivada",
            id.key()
        );
    }
    *app_state
        .active_module
        .lock()
        .map_err(|_| anyhow::anyhow!("el módulo activo quedó envenenado"))? = module;

    resize_if_expanded(app)?;

    app_state
        .bus
        .send_event(Event::ActiveModuleChanged { module })
        .context("no se pudo publicar el módulo activo")?;

    if module == Some(ModuleId::Himnos) {
        app_state
            .bus
            .send_command(Command::Himnos(HimnosCommand::Sync))
            .context("no se pudo pedir el estado de Himnos")?;
    }
    Ok(())
}

fn set_notch_state(app: &AppHandle, state: NotchState) -> anyhow::Result<()> {
    let app_state = app.state::<AppState>();
    let visible = *app_state
        .visible
        .lock()
        .map_err(|_| anyhow::anyhow!("la visibilidad del notch quedó envenenada"))?;
    if !visible {
        return Ok(());
    }

    if is_live(&app_state) {
        let window = main_window(app)?;
        animate_bounds(app, &window, state)?;
        apply_focus(&window, state)?;
    }

    *app_state
        .notch_state
        .lock()
        .map_err(|_| anyhow::anyhow!("el estado del notch quedó envenenado"))? = state;

    app_state
        .bus
        .send_event(Event::NotchStateChanged { state })
        .context("no se pudo publicar el cambio de estado")?;
    if state == NotchState::Expanded
        && let Some(progress) = lock(&app_state.progress).take()
    {
        app_state.bus.send_event(progress)?;
    }
    Ok(())
}

fn set_visibility(app: &AppHandle, visible: bool) -> anyhow::Result<()> {
    let app_state = app.state::<AppState>();

    if !visible && !is_live(&app_state) {
        *lock(&app_state.notch_state) = NotchState::Idle;
        *lock(&app_state.visible) = false;
        return Ok(());
    }

    let window = main_window(app)?;
    if visible {
        app_state.ignore_outside_click.store(true, Ordering::SeqCst);
        *app_state
            .notch_state
            .lock()
            .map_err(|_| anyhow::anyhow!("el estado del notch quedó envenenado"))? =
            NotchState::Idle;
        window.show().context("no se pudo mostrar el notch")?;
        animate_bounds(app, &window, NotchState::Idle)?;
        apply_focus(&window, NotchState::Idle)?;
        app_state
            .bus
            .send_event(Event::NotchStateChanged {
                state: NotchState::Idle,
            })
            .context("no se pudo publicar el cambio de estado")?;
    } else {
        window
            .set_focusable(false)
            .context("no se pudo quitar el foco al ocultar")?;
        animate_to(app, &window, (ARROW_WIDTH, ARROW_HEIGHT), true)?;
        *app_state
            .notch_state
            .lock()
            .map_err(|_| anyhow::anyhow!("el estado del notch quedó envenenado"))? =
            NotchState::Idle;
        app_state
            .bus
            .send_event(Event::NotchStateChanged {
                state: NotchState::Idle,
            })
            .context("no se pudo publicar el cambio de estado")?;
    }

    *app_state
        .visible
        .lock()
        .map_err(|_| anyhow::anyhow!("la visibilidad del notch quedó envenenada"))? = visible;

    app_state
        .bus
        .send_event(Event::VisibilityChanged { visible })
        .context("no se pudo publicar el cambio de visibilidad")?;
    Ok(())
}

fn is_live(app_state: &AppState) -> bool {
    lock(&app_state.lifecycle).is_live()
}

/// Ejecuta una tarea en el hilo principal pasado un tiempo.
fn later(
    app: &AppHandle,
    delay: Duration,
    task: impl FnOnce(&AppHandle) -> anyhow::Result<()> + Send + 'static,
) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(delay).await;
        on_main(&app, task);
    });
}

fn on_main(app: &AppHandle, task: impl FnOnce(&AppHandle) -> anyhow::Result<()> + Send + 'static) {
    let handle = app.clone();
    if let Err(error) = app.run_on_main_thread(move || {
        if let Err(error) = task(&handle) {
            tracing::error!(error = %format!("{error:#}"), "falló un cambio de la interfaz");
        }
    }) {
        tracing::error!(error = %error, "no se pudo pasar el cambio al hilo principal");
    }
}

/// Entrega el estado actual a una interfaz que acaba de empezar a escuchar.
fn sync_ui(app: &AppHandle) -> anyhow::Result<()> {
    let app_state = app.state::<AppState>();
    let visible = *lock(&app_state.visible);
    let state = *lock(&app_state.notch_state);
    let module = active_module(&app_state)?;
    let time = lock(&app_state.clock).clone();

    let modules = app_state.registry.modules();
    let layout = lock(&app_state.motion).target();
    for event in lifecycle::sync_events(
        time,
        state,
        visible,
        module,
        modules,
        layout.map(layout_event),
    ) {
        app_state.bus.send_event(event)?;
    }
    if module == Some(ModuleId::Himnos) {
        app_state
            .bus
            .send_command(Command::Himnos(HimnosCommand::Sync))?;
    }
    Ok(())
}

fn layout_event((width, height): motion::Size) -> Event {
    Event::LayoutChanged {
        width: width.round() as u32,
        height: height.round() as u32,
    }
}

/// Prepara la ventana y avisa a la interfaz del tamaño hacia el que debe animar.
fn animate_bounds(
    app: &AppHandle,
    window: &WebviewWindow,
    state: NotchState,
) -> anyhow::Result<()> {
    let leaving = state == NotchState::Idle;
    animate_to(app, window, target_size(window, state, true)?, leaving)
}

fn animate_to(
    app: &AppHandle,
    window: &WebviewWindow,
    target: motion::Size,
    leaving: bool,
) -> anyhow::Result<()> {
    let app_state = app.state::<AppState>();
    let area = work_area(window)?;
    let limit = (area.0, area.1 - f64::from(TOP_MARGIN));
    let (before, step) = {
        let mut motion = lock(&app_state.motion);
        (motion.window(), motion.begin(target, limit, leaving))
    };
    if before != Some(step.now) {
        apply_height(window, step.now.1)?;
    }
    refresh_hit(app, window)?;
    sync_click_through(app, window)?;
    if let Some(mark) = step.settle {
        later(app, motion::SETTLE_AFTER, move |app| {
            settle_bounds(app, mark)
        });
    }
    app_state
        .bus
        .send_event(layout_event(target))
        .context("no se pudo publicar el tamaño del notch")
}

fn settle_bounds(app: &AppHandle, mark: u64) -> anyhow::Result<()> {
    let app_state = app.state::<AppState>();
    let Some(size) = lock(&app_state.motion).settle(mark) else {
        return Ok(());
    };
    let window = main_window(app)?;
    apply_height(&window, size.1)?;
    refresh_hit(app, &window)?;
    sync_click_through(app, &window)
}

fn snap_bounds(window: &WebviewWindow, state: NotchState, visible: bool) -> anyhow::Result<()> {
    let size = target_size(window, state, visible)?;
    lock(&window.state::<AppState>().motion).snap(size);
    place_window(window)?;
    apply_height(window, size.1)?;
    let app = window.app_handle().clone();
    refresh_hit(&app, window)?;
    sync_click_through(&app, window)
}

fn spawn_outside_click_loop(app: AppHandle) {
    thread::spawn(move || {
        let Some(pointer) = notch_platform::PointerButtons::new() else {
            tracing::error!("no se pudo iniciar la detección de clics fuera del notch");
            return;
        };

        let mut was_pressed = false;
        loop {
            let pressed = pointer.primary_pressed();
            let app_state = app.state::<AppState>();

            if let Err(error) = update_click_through(&app) {
                tracing::error!(error = %error, "no se pudo ajustar el paso de clics");
            }

            if app_state.ignore_outside_click.load(Ordering::SeqCst) {
                if !pressed {
                    app_state
                        .ignore_outside_click
                        .store(false, Ordering::SeqCst);
                }
                was_pressed = pressed;
                thread::sleep(Duration::from_millis(16));
                continue;
            }

            if pressed && !was_pressed {
                let handle = app.clone();
                if let Err(error) = handle.run_on_main_thread({
                    let handle = handle.clone();
                    move || {
                        if let Err(error) = hide_if_click_outside(&handle) {
                            tracing::error!(
                                error = %error,
                                "no se pudo ocultar el notch tras un clic fuera"
                            );
                        }
                    }
                }) {
                    tracing::error!(
                        error = %error,
                        "no se pudo pasar el clic fuera al hilo principal"
                    );
                }
            }

            was_pressed = pressed;
            thread::sleep(Duration::from_millis(16));
        }
    });
}

fn hide_if_click_outside(app: &AppHandle) -> anyhow::Result<()> {
    let app_state = app.state::<AppState>();
    let visible = *app_state
        .visible
        .lock()
        .map_err(|_| anyhow::anyhow!("la visibilidad del notch quedó envenenada"))?;
    if !visible || !is_live(&app_state) {
        return Ok(());
    }

    let window = main_window(app)?;
    if cursor_inside_notch(app, &window)? {
        return Ok(());
    }

    app_state
        .bus
        .send_command(Command::HideTemporarily)
        .context("no se pudo ocultar el notch tras un clic fuera")?;
    Ok(())
}

/// La ventana ocupa todo el ancho de la pantalla. Solo cuenta como dentro del notch
/// la franja centrada que ocupa su contenido visible.
fn cursor_inside_notch(app: &AppHandle, window: &WebviewWindow) -> anyhow::Result<bool> {
    let cursor = app
        .cursor_position()
        .context("no se pudo leer la posición del cursor")?;
    let position = window
        .outer_position()
        .context("no se pudo leer la posición del notch")?;
    let size = window
        .outer_size()
        .context("no se pudo leer el tamaño del notch")?;
    let scale = window
        .scale_factor()
        .context("no se pudo leer la escala del notch")?;
    let visual = lock(&app.state::<AppState>().motion)
        .window()
        .map(|(width, _)| width)
        .unwrap_or(f64::from(size.width) / scale);
    let width = (visual * scale).round();
    let left = f64::from(position.x) + ((f64::from(size.width) - width) / 2.0).max(0.0);
    let top = f64::from(position.y);
    Ok(cursor.x >= left
        && cursor.x < left + width
        && cursor.y >= top
        && cursor.y < top + f64::from(size.height))
}

fn update_click_through(app: &AppHandle) -> anyhow::Result<()> {
    let app_state = app.state::<AppState>();
    if !is_live(&app_state) {
        return Ok(());
    }
    let Some(ignore) = cursor_outside_cached(app)? else {
        return Ok(());
    };
    if app_state.click_through.load(Ordering::SeqCst) == ignore {
        return Ok(());
    }
    // La ventana solo se toca desde el hilo principal. Allí se vuelve a mirar el cursor
    // por si se movió mientras el cambio esperaba.
    app_state.click_through.store(ignore, Ordering::SeqCst);
    on_main(app, |app| {
        let window = main_window(app)?;
        sync_click_through(app, &window)?;
        // Si el cursor salió sin que la interfaz viera el `mouseleave`, el previo vuelve a reposo.
        if app.state::<AppState>().click_through.load(Ordering::SeqCst)
            && *lock(&app.state::<AppState>().notch_state) == NotchState::Preview
        {
            set_notch_state(app, NotchState::Idle)?;
        }
        Ok(())
    });
    Ok(())
}

fn refresh_hit(app: &AppHandle, window: &WebviewWindow) -> anyhow::Result<()> {
    let position = window
        .outer_position()
        .context("no se pudo leer la posición del notch")?;
    let size = window
        .outer_size()
        .context("no se pudo leer el tamaño del notch")?;
    let scale = window
        .scale_factor()
        .context("no se pudo leer la escala del notch")?;
    let visual = lock(&app.state::<AppState>().motion)
        .window()
        .map(|(width, _)| width)
        .unwrap_or(f64::from(size.width) / scale);
    let width = (visual * scale).round();
    let left = f64::from(position.x) + ((f64::from(size.width) - width) / 2.0).max(0.0);
    let top = f64::from(position.y);
    *lock(&app.state::<AppState>().hit) =
        Some((left, top, left + width, top + f64::from(size.height)));
    Ok(())
}

fn cursor_outside_cached(app: &AppHandle) -> anyhow::Result<Option<bool>> {
    let Some((left, top, right, bottom)) = *lock(&app.state::<AppState>().hit) else {
        return Ok(None);
    };
    let cursor = app
        .cursor_position()
        .context("no se pudo leer la posición del cursor")?;
    let inside = cursor.x >= left && cursor.x < right && cursor.y >= top && cursor.y < bottom;
    Ok(Some(!inside))
}

fn sync_click_through(app: &AppHandle, window: &WebviewWindow) -> anyhow::Result<()> {
    let ignore = !cursor_inside_notch(app, window)?;
    window
        .set_ignore_cursor_events(ignore)
        .context("no se pudo ajustar el paso de clics del notch")?;
    app.state::<AppState>()
        .click_through
        .store(ignore, Ordering::SeqCst);
    Ok(())
}

/// Tamaño lógico del notch, limitado al área útil del monitor.
fn window_size(
    state: NotchState,
    module: Option<ModuleId>,
    layout: HimnosLayout,
    area: (f64, f64),
) -> (f64, f64) {
    let available = (
        (area.0 - 2.0 * SCREEN_MARGIN).max(320.0),
        (area.1 - f64::from(TOP_MARGIN) - SCREEN_MARGIN).max(240.0),
    );
    let (width, height): (f64, f64) = match (state, module, layout) {
        (NotchState::Idle, ..) => return (420.0, 36.0),
        (NotchState::Preview, ..) => return (420.0, 72.0),
        (NotchState::Expanded, None, _) => (420.0, 280.0),
        (NotchState::Expanded, Some(ModuleId::Himnos), HimnosLayout::Compact) => (480.0, 560.0),
        (NotchState::Expanded, Some(ModuleId::Himnos), HimnosLayout::Wide) => (1100.0, 680.0),
        (NotchState::Expanded, Some(ModuleId::Himnos), HimnosLayout::Enlarged) => {
            (area.0 * 0.94, area.1 * 0.94)
        }
    };
    (width.min(available.0), height.min(available.1))
}

fn work_area(window: &WebviewWindow) -> anyhow::Result<motion::Size> {
    let monitor = window
        .primary_monitor()
        .context("no se pudo consultar el monitor principal")?
        .context("no hay un monitor principal")?;
    let scale = monitor.scale_factor();
    let area = monitor.work_area().size;
    Ok((
        f64::from(area.width) / scale,
        f64::from(area.height) / scale,
    ))
}

fn target_size(
    window: &WebviewWindow,
    state: NotchState,
    visible: bool,
) -> anyhow::Result<motion::Size> {
    if !visible {
        return Ok((ARROW_WIDTH, ARROW_HEIGHT));
    }
    let app_state = window.state::<AppState>();
    let (width, height) = window_size(
        state,
        active_module(&app_state)?,
        himnos_layout(&app_state),
        work_area(window)?,
    );
    Ok((width.round(), height.round()))
}

fn apply_focus(window: &WebviewWindow, state: NotchState) -> anyhow::Result<()> {
    let expanded = state == NotchState::Expanded;
    window
        .set_focusable(expanded)
        .context("no se pudo actualizar el foco del notch")?;
    if expanded {
        window
            .set_focus()
            .context("no se pudo dar foco al notch expandido")?;
    }

    Ok(())
}

/// La ventana ocupa siempre el ancho de la pantalla y no se mueve al cambiar de tamaño.
/// Así el contenido, centrado en la ventana, no salta de lado.
fn place_window(window: &WebviewWindow) -> anyhow::Result<()> {
    let monitor = primary_monitor(window)?;
    let scale = monitor.scale_factor();
    let width = f64::from(monitor.size().width) / scale;
    let y = monitor.position().y + ((TOP_MARGIN as f64) * scale).round() as i32;
    let height = f64::from(window.inner_size()?.height) / scale;
    window
        .set_size(LogicalSize::new(width, height))
        .context("no se pudo fijar el ancho del notch")?;
    window
        .set_position(PhysicalPosition::new(monitor.position().x, y))
        .context("no se pudo colocar el notch en la pantalla principal")
}

fn apply_height(window: &WebviewWindow, logical_height: f64) -> anyhow::Result<()> {
    let monitor = primary_monitor(window)?;
    let width = f64::from(monitor.size().width) / monitor.scale_factor();
    window
        .set_size(LogicalSize::new(width, logical_height))
        .context("no se pudo cambiar el alto del notch")
}

fn primary_monitor(window: &WebviewWindow) -> anyhow::Result<tauri::Monitor> {
    window
        .primary_monitor()
        .context("no se pudo consultar el monitor principal")?
        .context("no hay un monitor principal")
}

fn main_window(app: &AppHandle) -> anyhow::Result<WebviewWindow> {
    app.get_webview_window(MAIN_WINDOW)
        .context("no se encontró la ventana principal del notch")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn himnos_grows_after_login_within_the_screen() {
        let size =
            |layout, area| window_size(NotchState::Expanded, Some(ModuleId::Himnos), layout, area);
        let desktop = (1920.0, 1040.0);
        assert_eq!(size(HimnosLayout::Compact, desktop), (480.0, 560.0));
        assert_eq!(size(HimnosLayout::Wide, desktop), (1100.0, 680.0));
        assert_eq!(size(HimnosLayout::Wide, (1024.0, 640.0)), (992.0, 616.0));
        assert!(size(HimnosLayout::Enlarged, desktop).0 > 1100.0);
    }

    #[test]
    fn layout_follows_session() {
        let auth = |logged_in| HimnosEvent::AuthChanged {
            logged_in,
            login_pending: false,
            message: String::new(),
        };
        let layout = HimnosLayout::Compact.after(&auth(true));
        assert_eq!(layout, HimnosLayout::Wide);
        let layout = layout.after(&HimnosEvent::NavChanged {
            nav: notch_core::HimnosNav {
                enlarged: true,
                ..Default::default()
            },
        });
        assert_eq!(layout, HimnosLayout::Enlarged);
        assert_eq!(layout.after(&auth(false)), HimnosLayout::Compact);
    }
}
