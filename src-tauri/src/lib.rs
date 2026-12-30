#![forbid(unsafe_code)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use anyhow::Context;
use notch_core::{Bus, Command, Event, NotchState, Registry};
use notch_reloj::RelojModule;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewWindow, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

const EVENT_NAME: &str = "notch-event";
const TOP_MARGIN: i32 = 8;
const ARROW_WIDTH: f64 = 22.0;
const ARROW_HEIGHT: f64 = 12.0;

struct AppState {
    bus: Bus,
    notch_state: Mutex<NotchState>,
    visible: Mutex<bool>,
    ignore_outside_click: AtomicBool,
    _registry: Registry,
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
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    tracing::info!(
        platform = notch_platform::platform_name(),
        "iniciando Notch"
    );

    let (bus, receivers) = Bus::new();
    let command_rx = receivers.commands;
    let event_rx = receivers.events;

    let mut registry = Registry::new();
    registry.register(Box::new(RelojModule));
    registry
        .start_all(&bus)
        .context("no se pudieron iniciar los módulos")?;

    tauri::Builder::default()
        .manage(AppState {
            bus: bus.clone(),
            notch_state: Mutex::new(NotchState::Idle),
            visible: Mutex::new(true),
            ignore_outside_click: AtomicBool::new(false),
            _registry: registry,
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
        .run(tauri::generate_context!())
        .context("error al iniciar Tauri")?;

    Ok(())
}

fn configure_window(app: &AppHandle) -> anyhow::Result<()> {
    let window = main_window(app)?;
    apply_state_to_window(&window, NotchState::Idle)?;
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
            if let Err(error) = app.emit(EVENT_NAME, event) {
                tracing::error!(error = %error, "no se pudo emitir el Event a la interfaz");
            }
        }
    });
}

fn handle_command(app: &AppHandle, command: Command) -> anyhow::Result<()> {
    match command {
        Command::SetNotchState { state } => set_notch_state(app, state),
        Command::HideTemporarily => set_visibility(app, false),
        Command::Show => set_visibility(app, true),
        Command::Quit => {
            app.exit(0);
            Ok(())
        }
    }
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

    let window = main_window(app)?;
    apply_state_to_window(&window, state)?;

    *app_state
        .notch_state
        .lock()
        .map_err(|_| anyhow::anyhow!("el estado del notch quedó envenenado"))? = state;

    app_state
        .bus
        .send_event(Event::NotchStateChanged { state })
        .context("no se pudo publicar el cambio de estado")?;
    Ok(())
}

fn set_visibility(app: &AppHandle, visible: bool) -> anyhow::Result<()> {
    let window = main_window(app)?;
    let app_state = app.state::<AppState>();

    if visible {
        app_state.ignore_outside_click.store(true, Ordering::SeqCst);
        *app_state
            .notch_state
            .lock()
            .map_err(|_| anyhow::anyhow!("el estado del notch quedó envenenado"))? =
            NotchState::Idle;
        window.show().context("no se pudo mostrar el notch")?;
        apply_state_to_window(&window, NotchState::Idle)?;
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
        apply_arrow_bounds(&window)?;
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

fn apply_arrow_bounds(window: &WebviewWindow) -> anyhow::Result<()> {
    apply_centered_bounds(window, ARROW_WIDTH, ARROW_HEIGHT)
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
    if !visible {
        return Ok(());
    }

    let window = main_window(app)?;
    if cursor_inside_window(app, &window)? {
        return Ok(());
    }

    app_state
        .bus
        .send_command(Command::HideTemporarily)
        .context("no se pudo ocultar el notch tras un clic fuera")?;
    Ok(())
}

fn cursor_inside_window(app: &AppHandle, window: &WebviewWindow) -> anyhow::Result<bool> {
    let cursor = app
        .cursor_position()
        .context("no se pudo leer la posición del cursor")?;
    let position = window
        .outer_position()
        .context("no se pudo leer la posición del notch")?;
    let size = window
        .outer_size()
        .context("no se pudo leer el tamaño del notch")?;

    let left = f64::from(position.x);
    let top = f64::from(position.y);
    let right = left + f64::from(size.width);
    let bottom = top + f64::from(size.height);

    Ok(cursor.x >= left && cursor.x < right && cursor.y >= top && cursor.y < bottom)
}

fn apply_state_to_window(window: &WebviewWindow, state: NotchState) -> anyhow::Result<()> {
    let (width, height) = match state {
        NotchState::Idle => (420.0, 36.0),
        NotchState::Preview => (420.0, 72.0),
        NotchState::Expanded => (420.0, 280.0),
    };

    apply_centered_bounds(window, width, height)?;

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

fn apply_centered_bounds(
    window: &WebviewWindow,
    logical_width: f64,
    logical_height: f64,
) -> anyhow::Result<()> {
    let monitor = window
        .primary_monitor()
        .context("no se pudo consultar el monitor principal")?
        .context("no hay un monitor principal")?;

    let scale = monitor.scale_factor();
    let monitor_pos = monitor.position();
    let monitor_size = monitor.size();
    let physical_width = (logical_width * scale).round() as i32;
    let x = monitor_pos.x + ((monitor_size.width as i32 - physical_width) / 2);
    let y = monitor_pos.y + ((TOP_MARGIN as f64) * scale).round() as i32;

    window
        .set_size(LogicalSize::new(logical_width, logical_height))
        .context("no se pudo cambiar el tamaño del notch")?;
    window
        .set_position(PhysicalPosition::new(x, y))
        .context("no se pudo centrar el notch en la pantalla principal")?;

    Ok(())
}

fn main_window(app: &AppHandle) -> anyhow::Result<WebviewWindow> {
    app.get_webview_window("main")
        .context("no se encontró la ventana principal del notch")
}
