// Wayland handling adapted from SCTK's simple_layer example (see SCTK-LICENSE.txt).
// The popup is a layer, so it has no task switcher entry or floating window position.
use super::{egui, Panel};
use calloop::{EventLoop, LoopHandle};
use calloop_wayland_source::WaylandSource;
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use smithay_client_toolkit::seat::pointer::{CursorIcon, ThemeSpec, ThemedPointer};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer,
    delegate_registry, delegate_seat, delegate_shm,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        Capability, SeatHandler, SeatState,
    },
    shell::{
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        WaylandSurface,
    },
    shm::{slot::SlotPool, Shm, ShmHandler},
};
use std::{
    io::Write,
    process::{Command, Stdio},
    time::Instant,
};
use wayland_client::{
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
    Connection, QueueHandle,
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SIDE: i32 = super::WINDOW[0] as i32;

pub fn run(
    create: impl FnOnce(&egui::Context) -> Panel,
    output: &str,
    x: i32,
    y: i32,
) -> Result<()> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init(&conn)?;
    let qh = queue.handle();
    let mut events = EventLoop::try_new()?;
    let compositor = CompositorState::bind(&globals, &qh)?;
    let shell = LayerShell::bind(&globals, &qh)?;
    let shm = Shm::bind(&globals, &qh)?;
    let pool = SlotPool::new((SIDE * SIDE * 4 + 4) as usize, &shm)?;
    let ctx = egui::Context::default();
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    let (ping, wake) = calloop::ping::make_ping()?;
    ctx.set_request_repaint_callback(move |r| {
        if r.delay.is_zero() {
            ping.ping()
        }
    });
    let mut state = Popup {
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        compositor,
        shm,
        pool,
        loop_handle: events.handle(),
        exit: false,
        ready: false,
        dirty: false,
        scale: 1,
        layer: None,
        backdrop: None,
        pointer: None,
        keyboard: None,
        input: Default::default(),
        panel: create(&ctx),
        ctx,
        renderer: EguiSoftwareRender::new(ColorFieldOrder::Bgra).with_caching(false),
        started: Instant::now(),
        next: None,
    };
    queue.roundtrip(&mut state)?;
    let monitor = state
        .output_state
        .outputs()
        .find(|o| state.output_state.info(o).and_then(|i| i.name).as_deref() == Some(output))
        .ok_or("RIZE: monitor disconnected")?;

    // Stretch a single transparent pixel beneath the popup to dismiss on outside click.
    let viewporter: WpViewporter = globals.bind(&qh, 1..=1, ())?;
    let bg = shell.create_layer_surface(
        &qh,
        state.compositor.create_surface(&qh),
        Layer::Top,
        Some("rize-dismiss"),
        Some(&monitor),
    );
    bg.set_anchor(Anchor::all());
    bg.set_exclusive_zone(-1);
    bg.set_size(0, 0);
    let viewport = viewporter.get_viewport(bg.wl_surface(), &qh, ());
    bg.commit();
    state.backdrop = Some((bg, viewport));
    let layer = shell.create_layer_surface(
        &qh,
        state.compositor.create_surface(&qh),
        Layer::Overlay,
        Some("rize-popup"),
        Some(&monitor),
    );
    layer.set_anchor(Anchor::TOP | Anchor::LEFT);
    layer.set_size(SIDE as u32, SIDE as u32);
    layer.set_margin(y, 0, 0, x);
    layer.set_exclusive_zone(-1);
    layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    layer.commit();
    state.layer = Some(layer);
    events
        .handle()
        .insert_source(wake, |_, _, s: &mut Popup| s.dirty = true)?;
    WaylandSource::new(conn.clone(), queue).insert(events.handle())?;
    while !state.exit {
        let timeout = state
            .next
            .map(|at| at.saturating_duration_since(Instant::now()));
        events.dispatch(timeout, &mut state)?;
        if state.ready
            && !state.exit
            && (state.dirty || state.next.is_some_and(|at| at <= Instant::now()))
        {
            state.draw(&conn)?;
        }
    }
    Ok(())
}

struct Popup {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor: CompositorState,
    shm: Shm,
    pool: SlotPool,
    loop_handle: LoopHandle<'static, Self>,
    layer: Option<LayerSurface>,
    backdrop: Option<(LayerSurface, WpViewport)>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<ThemedPointer>,
    panel: Panel,
    ctx: egui::Context,
    input: egui::RawInput,
    renderer: EguiSoftwareRender,
    started: Instant,
    next: Option<Instant>,
    ready: bool,
    dirty: bool,
    exit: bool,
    scale: i32,
}
impl Popup {
    fn draw(&mut self, conn: &Connection) -> Result<()> {
        self.dirty = false;
        let surface = self.layer.as_ref().unwrap().wl_surface();
        let mut input = self.input.take();
        input.time = Some(self.started.elapsed().as_secs_f64());
        input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            super::WINDOW.into(),
        ));
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(self.scale as f32);
        let out = self.ctx.run(input, |ctx| self.panel.draw(ctx));
        let root = &out.viewport_output[&egui::ViewportId::ROOT];
        if root
            .commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Close))
        {
            self.exit = true;
            return Ok(());
        }
        self.next = Instant::now().checked_add(root.repaint_delay);
        if let Some(pointer) = &self.pointer {
            let icon = match out.platform_output.cursor_icon {
                egui::CursorIcon::PointingHand => CursorIcon::Pointer,
                egui::CursorIcon::Text => CursorIcon::Text,
                _ => CursorIcon::Default,
            };
            let _ = pointer.set_cursor(conn, icon);
        }
        for command in out.platform_output.commands {
            if std::env::var("RIZE_CLIPBOARD").as_deref() == Ok("deny") {
                continue;
            }
            if let egui::OutputCommand::CopyText(text) = command {
                if let Ok(mut child) = Command::new("wl-copy").stdin(Stdio::piped()).spawn() {
                    if let Some(mut input) = child.stdin.take() {
                        let _ = input.write_all(text.as_bytes());
                    }
                    let _ = child.wait();
                }
            }
        }
        let size = SIDE * self.scale;
        let (buffer, bytes) =
            self.pool
                .create_buffer(size, size, size * 4, wl_shm::Format::Argb8888)?;
        bytes.fill(0);
        let mut frame = BufferMutRef::new(
            bytemuck::cast_slice_mut(bytes),
            size as usize,
            size as usize,
        );
        let meshes = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        self.renderer.render(
            &mut frame,
            &meshes,
            &out.textures_delta,
            out.pixels_per_point,
        );
        surface.set_buffer_scale(self.scale);
        surface.damage_buffer(0, 0, size, size);
        buffer.attach_to(surface)?;
        surface.commit();
        Ok(())
    }

    fn key(&mut self, event: KeyEvent, pressed: bool, repeat: bool) {
        use egui::{Event, Key};
        let modifiers = self.input.modifiers;
        let key = match event.keysym {
            Keysym::Escape => Some(Key::Escape),
            Keysym::Return | Keysym::KP_Enter => Some(Key::Enter),
            Keysym::BackSpace => Some(Key::Backspace),
            Keysym::Delete => Some(Key::Delete),
            Keysym::Home => Some(Key::Home),
            Keysym::End => Some(Key::End),
            Keysym::Left => Some(Key::ArrowLeft),
            Keysym::Right => Some(Key::ArrowRight),
            Keysym::Up => Some(Key::ArrowUp),
            Keysym::Down => Some(Key::ArrowDown),
            Keysym::Tab => Some(Key::Tab),
            _ => match event.raw_code {
                30 => Some(Key::A),
                44 => Some(Key::Z),
                45 => Some(Key::X),
                46 => Some(Key::C),
                47 => Some(Key::V),
                _ => None,
            },
        };
        let events = &mut self.input.events;
        if modifiers.command && pressed && matches!(key, Some(Key::V | Key::C | Key::X)) {
            if repeat || std::env::var("RIZE_CLIPBOARD").as_deref() == Ok("deny") {
                return;
            }
            match key {
                Some(Key::V) => {
                    if let Ok(data) = Command::new("wl-paste")
                        .args(["--no-newline", "--type", "text"])
                        .output()
                    {
                        if data.status.success() {
                            events.push(Event::Paste(
                                String::from_utf8_lossy(&data.stdout).into_owned(),
                            ))
                        }
                    }
                }
                Some(Key::X) => events.push(Event::Cut),
                _ => events.push(Event::Copy),
            }
        } else {
            if let Some(key) = key {
                events.push(Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat,
                    modifiers,
                });
            }
            if pressed && !modifiers.command && !modifiers.alt {
                if let Some(text) = event
                    .utf8
                    .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
                {
                    events.push(Event::Text(text));
                }
            }
        }
        self.dirty = true;
    }
}
impl CompositorHandler for Popup {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_factor: i32,
    ) {
        if self
            .layer
            .as_ref()
            .is_some_and(|l| l.wl_surface() == _surface)
        {
            self.scale = _new_factor.clamp(1, 3);
            self.dirty = true;
        }
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Popup {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }

    fn update_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }

    fn output_destroyed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }
}

impl LayerShellHandler for Popup {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _layer: &LayerSurface) {
        self.exit = true;
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        if let Some((bg, vp)) = &self.backdrop {
            if bg.wl_surface() == _layer.wl_surface() {
                let (w, h) = configure.new_size;
                if w > 0 && h > 0 {
                    vp.set_destination(w as i32, h as i32);
                    if let Ok((buffer, bytes)) =
                        self.pool.create_buffer(1, 1, 4, wl_shm::Format::Argb8888)
                    {
                        bytes.fill(0);
                        let _ = buffer.attach_to(bg.wl_surface());
                        bg.commit();
                    }
                }
                return;
            }
        }
        self.ready = true;
        self.dirty = true;
    }
}
impl SeatHandler for Popup {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            let keyboard = self
                .seat_state
                .get_keyboard_with_repeat(
                    qh,
                    &seat,
                    None,
                    self.loop_handle.clone(),
                    Box::new(|s, _, event| s.key(event, true, true)),
                )
                .expect("Failed to create keyboard");
            self.keyboard = Some(keyboard);
        }

        if capability == Capability::Pointer && self.pointer.is_none() {
            let pointer = self
                .seat_state
                .get_pointer_with_theme(
                    qh,
                    &seat,
                    self.shm.wl_shm(),
                    self.compositor.create_surface(qh),
                    ThemeSpec::System,
                )
                .expect("Failed to create pointer");
            self.pointer = Some(pointer);
        }
    }

    fn remove_capability(
        &mut self,
        _conn: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard && self.keyboard.is_some() {
            self.keyboard.take().unwrap().release();
        }

        if capability == Capability::Pointer && self.pointer.is_some() {
            self.pointer.take();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for Popup {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _surface: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _keysyms: &[Keysym],
    ) {
        self.input.focused = true;
        self.dirty = true;
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        self.exit = true;
    }
    fn press_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.key(event, true, false);
    }
    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.key(event, false, false);
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _serial: u32,
        modifiers: Modifiers,
        _layout: u32,
    ) {
        self.input.modifiers = egui::Modifiers {
            ctrl: modifiers.ctrl,
            command: modifiers.ctrl,
            alt: modifiers.alt,
            shift: modifiers.shift,
            mac_cmd: false,
        };
    }
}
impl PointerHandler for Popup {
    fn pointer_frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        use PointerEventKind::*;
        for event in events {
            use egui::{Event, PointerButton};
            if !self
                .layer
                .as_ref()
                .is_some_and(|l| l.wl_surface() == &event.surface)
            {
                if matches!(event.kind, Press { .. }) {
                    self.exit = true;
                }
                continue;
            }
            let pos = egui::pos2(event.position.0 as f32, event.position.1 as f32);
            let modifiers = self.input.modifiers;
            let input = match event.kind {
                Enter { .. } | Motion { .. } => Event::PointerMoved(pos),
                Leave { .. } => Event::PointerGone,
                Press { button, .. } | Release { button, .. } => Event::PointerButton {
                    pos,
                    button: match button {
                        272 => PointerButton::Primary,
                        273 => PointerButton::Secondary,
                        274 => PointerButton::Middle,
                        _ => continue,
                    },
                    pressed: matches!(event.kind, Press { .. }),
                    modifiers,
                },
                Axis {
                    horizontal,
                    vertical,
                    ..
                } => Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(-horizontal.absolute as f32, -vertical.absolute as f32),
                    modifiers,
                },
            };
            self.input.events.push(input);
            self.dirty = true;
        }
    }
}
wayland_client::delegate_noop!(Popup: ignore WpViewport);
wayland_client::delegate_noop!(Popup: ignore WpViewporter);
impl ShmHandler for Popup {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

delegate_compositor!(Popup);
delegate_output!(Popup);
delegate_shm!(Popup);

delegate_seat!(Popup);
delegate_keyboard!(Popup);
delegate_pointer!(Popup);

delegate_layer!(Popup);

delegate_registry!(Popup);

impl ProvidesRegistryState for Popup {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}
