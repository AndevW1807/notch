//! Flecha nativa para recuperar el notch sin mantener una vista web.

/// Medidas lógicas de la flecha, centrada en el borde superior de la pantalla principal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArrowSpec {
    pub width: f64,
    pub height: f64,
    pub top: f64,
}

/// Ventana mínima, siempre encima, que aparece sin robar el foco y avisa cuando se pulsa.
pub struct NativeArrow {
    #[cfg(windows)]
    inner: native::Handle,
}

impl NativeArrow {
    /// Prepara la flecha, oculta al principio. Solo puede crearse una por proceso.
    pub fn spawn(spec: ArrowSpec, on_click: impl Fn() + Send + 'static) -> anyhow::Result<Self> {
        #[cfg(windows)]
        {
            Ok(Self {
                inner: native::Handle::spawn(spec, on_click)?,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = (spec, on_click);
            anyhow::bail!("la flecha nativa no está disponible en este sistema")
        }
    }

    /// Muestra la flecha y espera a que quede dibujada.
    pub fn show(&self) -> anyhow::Result<()> {
        #[cfg(windows)]
        {
            self.inner.show()
        }
        #[cfg(not(windows))]
        {
            anyhow::bail!("la flecha nativa no está disponible en este sistema")
        }
    }

    pub fn hide(&self) {
        #[cfg(windows)]
        self.inner.hide();
    }
}

#[cfg(any(windows, test))]
mod paint {
    use super::ArrowSpec;

    pub const BACKGROUND: (u8, u8, u8) = (17, 17, 19);
    const BORDER: (u8, u8, u8) = (55, 55, 57);
    const GLYPH: (u8, u8, u8) = (244, 244, 245);
    const GLYPH_WIDTH: f64 = 6.0;
    const GLYPH_HEIGHT: f64 = 4.0;
    const SAMPLES: u32 = 4;

    /// Posición y tamaño en píxeles físicos dentro del monitor.
    pub fn bounds(spec: ArrowSpec, origin: (i32, i32), width: u32, scale: f64) -> [i32; 4] {
        let w = (spec.width * scale).round() as i32;
        let h = (spec.height * scale).round() as i32;
        [
            origin.0 + (width as i32 - w) / 2,
            origin.1 + (spec.top * scale).round() as i32,
            w,
            h,
        ]
    }

    fn pack((r, g, b): (u8, u8, u8)) -> u32 {
        (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
    }

    fn mix(from: u8, to: u8, amount: f64) -> u8 {
        (f64::from(from) + (f64::from(to) - f64::from(from)) * amount).round() as u8
    }

    /// Dibuja un borde fino y un triángulo suavizado que apunta hacia abajo.
    pub fn draw(pixels: &mut [u32], width: u32, height: u32, scale: f64) {
        let border = scale.round().max(1.0) as u32;
        let half = GLYPH_WIDTH * scale / 2.0;
        let tall = GLYPH_HEIGHT * scale;
        let center = f64::from(width) / 2.0;
        let top = (f64::from(height) - tall) / 2.0;

        for (index, pixel) in pixels.iter_mut().enumerate() {
            let x = index as u32 % width;
            let y = index as u32 / width;
            if x < border || y < border || x + border >= width || y + border >= height {
                *pixel = pack(BORDER);
                continue;
            }
            let mut hits = 0;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let px = f64::from(x) + (f64::from(sx) + 0.5) / f64::from(SAMPLES);
                    let py = f64::from(y) + (f64::from(sy) + 0.5) / f64::from(SAMPLES);
                    let depth = (py - top) / tall;
                    if (0.0..1.0).contains(&depth) && (px - center).abs() <= half * (1.0 - depth) {
                        hits += 1;
                    }
                }
            }
            let amount = f64::from(hits) / f64::from(SAMPLES * SAMPLES);
            *pixel = pack((
                mix(BACKGROUND.0, GLYPH.0, amount),
                mix(BACKGROUND.1, GLYPH.1, amount),
                mix(BACKGROUND.2, GLYPH.2, amount),
            ));
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn centers_on_the_monitor() {
            let spec = ArrowSpec {
                width: 22.0,
                height: 12.0,
                top: 8.0,
            };
            assert_eq!(bounds(spec, (0, 0), 1920, 1.0), [949, 8, 22, 12]);
            assert_eq!(bounds(spec, (100, 0), 2560, 2.0), [1358, 16, 44, 24]);
        }

        #[test]
        fn draws_border_and_downward_triangle() {
            let (w, h) = (44, 24);
            let mut pixels = vec![0; (w * h) as usize];
            draw(&mut pixels, w, h, 2.0);
            let at = |x: u32, y: u32| pixels[(y * w + x) as usize];
            let lit = |y: u32| (2..w - 2).filter(|&x| at(x, y) != pack(BACKGROUND)).count();

            assert_eq!(at(0, 0), pack(BORDER));
            assert_eq!(at(w - 1, h - 1), pack(BORDER));
            assert_eq!(at(5, 12), pack(BACKGROUND));
            assert_eq!(at(22, 9), pack(GLYPH));
            assert!(lit(8) > lit(14));
            assert_eq!(lit(4), 0);
        }
    }
}

#[cfg(windows)]
mod native {
    use std::num::NonZeroU32;
    use std::rc::Rc;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use anyhow::Context;
    use winit::application::ApplicationHandler;
    use winit::dpi::{PhysicalPosition, PhysicalSize};
    use winit::event::{ElementState, MouseButton, WindowEvent};
    use winit::event_loop::{
        ActiveEventLoop, ControlFlow, DeviceEvents, EventLoop, EventLoopProxy,
    };
    use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
    use winit::platform::windows::{
        CornerPreference, EventLoopBuilderExtWindows, WindowAttributesExtWindows,
    };
    use winit::window::{CursorIcon, Window, WindowButtons, WindowId, WindowLevel};

    use super::{ArrowSpec, paint};

    const REPLY_TIMEOUT: Duration = Duration::from_secs(3);

    fn paint_error(error: softbuffer::SoftBufferError) -> anyhow::Error {
        anyhow::anyhow!("{error}")
    }

    type Reply = mpsc::Sender<anyhow::Result<()>>;

    enum Request {
        Show(Reply),
        Hide,
    }

    pub struct Handle {
        proxy: EventLoopProxy<Request>,
    }

    impl Handle {
        pub fn spawn(
            spec: ArrowSpec,
            on_click: impl Fn() + Send + 'static,
        ) -> anyhow::Result<Self> {
            let (ready, started) = mpsc::channel();
            thread::Builder::new()
                .name("notch-arrow".into())
                .spawn(move || {
                    let built = EventLoop::<Request>::with_user_event()
                        .with_any_thread(true)
                        .build()
                        .context("no se pudo crear el bucle de la flecha");
                    let mut events = match built {
                        Ok(events) => events,
                        Err(error) => {
                            let _ = ready.send(Err(error));
                            return;
                        }
                    };
                    events.set_control_flow(ControlFlow::Wait);
                    events.listen_device_events(DeviceEvents::Never);
                    if ready.send(Ok(events.create_proxy())).is_err() {
                        return;
                    }
                    let mut app = App {
                        spec,
                        on_click,
                        view: None,
                    };
                    if let Err(error) = events.run_app_on_demand(&mut app) {
                        tracing::error!(error = %error, "el bucle de la flecha se detuvo");
                    }
                })
                .context("no se pudo iniciar el hilo de la flecha")?;
            let proxy = started
                .recv_timeout(REPLY_TIMEOUT)
                .context("la flecha nativa no arrancó")??;
            Ok(Self { proxy })
        }

        pub fn show(&self) -> anyhow::Result<()> {
            let (reply, answer) = mpsc::channel();
            self.proxy
                .send_event(Request::Show(reply))
                .map_err(|_| anyhow::anyhow!("el hilo de la flecha se detuvo"))?;
            let result = answer
                .recv_timeout(REPLY_TIMEOUT)
                .context("la flecha nativa no respondió")
                .and_then(|result| result);
            if result.is_err() {
                self.hide();
            }
            result
        }

        pub fn hide(&self) {
            let _ = self.proxy.send_event(Request::Hide);
        }
    }

    struct App<F> {
        spec: ArrowSpec,
        on_click: F,
        view: Option<View>,
    }

    impl<F: Fn()> ApplicationHandler<Request> for App<F> {
        fn resumed(&mut self, _: &ActiveEventLoop) {}

        fn user_event(&mut self, events: &ActiveEventLoop, request: Request) {
            self.view = None;
            if let Request::Show(reply) = request {
                let result = View::open(events, self.spec).map(|view| self.view = Some(view));
                let _ = reply.send(result);
            }
        }

        fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            if let Some(view) = self.view.as_mut()
                && view.window.id() == id
                && view.handle(event)
            {
                (self.on_click)();
            }
        }
    }

    struct View {
        // La superficie debe soltarse antes que la ventana.
        surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
        window: Rc<Window>,
        scale: f64,
        pressed: bool,
        inside: bool,
    }

    impl View {
        fn open(events: &ActiveEventLoop, spec: ArrowSpec) -> anyhow::Result<Self> {
            let monitor = events
                .primary_monitor()
                .context("no hay un monitor principal")?;
            let scale = monitor.scale_factor();
            let origin = monitor.position();
            let [x, y, width, height] =
                paint::bounds(spec, (origin.x, origin.y), monitor.size().width, scale);
            let size = PhysicalSize::new(width.max(1) as u32, height.max(1) as u32);
            let position = PhysicalPosition::new(x, y);

            let attributes = Window::default_attributes()
                .with_title("Mostrar notch")
                .with_inner_size(size)
                .with_min_inner_size(size)
                .with_position(position)
                .with_decorations(false)
                .with_resizable(false)
                .with_enabled_buttons(WindowButtons::empty())
                .with_window_level(WindowLevel::AlwaysOnTop)
                .with_active(false)
                .with_visible(false)
                .with_cursor(CursorIcon::Pointer)
                .with_skip_taskbar(true)
                .with_undecorated_shadow(false)
                .with_corner_preference(CornerPreference::DoNotRound)
                .with_drag_and_drop(false);
            let window = events
                .create_window(attributes)
                .context("no se pudo crear la ventana de la flecha")?;
            let _ = window.request_inner_size(size);
            window.set_outer_position(position);

            let window = Rc::new(window);
            let context = softbuffer::Context::new(window.clone())
                .map_err(paint_error)
                .context("no se pudo preparar el dibujo de la flecha")?;
            let surface = softbuffer::Surface::new(&context, window.clone())
                .map_err(paint_error)
                .context("no se pudo crear la superficie de la flecha")?;
            let mut view = Self {
                surface,
                window,
                scale,
                pressed: false,
                inside: true,
            };
            view.window.set_visible(true);
            view.draw()?;
            view.window.request_redraw();
            Ok(view)
        }

        fn draw(&mut self) -> anyhow::Result<()> {
            let size = self.window.inner_size();
            let (Some(width), Some(height)) =
                (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
            else {
                return Ok(());
            };
            self.surface.resize(width, height).map_err(paint_error)?;
            let mut buffer = self.surface.buffer_mut().map_err(paint_error)?;
            paint::draw(&mut buffer, size.width, size.height, self.scale);
            buffer.present().map_err(paint_error)
        }

        /// Devuelve `true` cuando se completa un clic.
        fn handle(&mut self, event: WindowEvent) -> bool {
            match event {
                WindowEvent::RedrawRequested => {
                    if let Err(error) = self.draw() {
                        tracing::warn!(error = %error, "no se pudo dibujar la flecha");
                    }
                }
                WindowEvent::Resized(_) => self.window.request_redraw(),
                WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                    self.scale = scale_factor;
                    self.window.request_redraw();
                }
                WindowEvent::CursorMoved { position, .. } => {
                    let size = self.window.inner_size();
                    self.inside = position.x >= 0.0
                        && position.y >= 0.0
                        && position.x < f64::from(size.width)
                        && position.y < f64::from(size.height);
                }
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Left,
                    ..
                } => match state {
                    ElementState::Pressed => self.pressed = true,
                    ElementState::Released => {
                        return std::mem::take(&mut self.pressed) && self.inside;
                    }
                },
                _ => {}
            }
            false
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Muestra la flecha en pantalla y espera un clic real.
    #[test]
    #[ignore = "requiere un clic en la flecha"]
    fn shows_and_reports_click() {
        let (tx, rx) = std::sync::mpsc::channel();
        let spec = ArrowSpec {
            width: 22.0,
            height: 12.0,
            top: 8.0,
        };
        let arrow = NativeArrow::spawn(spec, move || {
            let _ = tx.send(());
        })
        .unwrap();
        arrow.show().unwrap();
        arrow.hide();
        arrow.show().unwrap();
        rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap();
        arrow.hide();
    }
}
