//! Orquestacion de la interfaz, eventos del usuario y workers de renderizado.

use std::{
    sync::{
        atomic::Ordering,
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use eframe::egui::{self, Color32, ColorImage, FontId, Pos2, Rect, Sense};

use crate::{
    animation::{format_coordinate, format_zoom, lerp, smooth_step, Animation},
    calculator::{CalculatorBackend, MAX_ITERATIONS},
    fractal_view::{FractalKind, FractalView},
    palette::Palette,
    perturbation_calculator::MAX_ITERATION_LIMIT,
    renderer::{render_pixels, RenderRequest, RenderResult},
    view_state::ViewState,
};

const ZOOM_FACTOR: f64 = 0.85;
const ANIMATION_PREVIEW_MAX_SIZE: usize = 480;
const ITERATION_RENDER_DEBOUNCE: Duration = Duration::from_millis(250);

/// Aplicacion egui que administra los paneles y comparte preferencias de color.
pub(crate) struct MandelbrotApp {
    mandelbrot: FractalView,
    julia: FractalView,
    julia_visible: bool,
    julia_constant: (f64, f64),
    last_mandelbrot_coordinate: (f64, f64),
    palette: Palette,
    backend: CalculatorBackend,
    max_iterations: u32,
    backend_status: String,
    render_tx: Sender<RenderResult>,
    render_rx: Receiver<RenderResult>,
    animation: Option<Animation>,
}

impl Default for MandelbrotApp {
    fn default() -> Self {
        let (render_tx, render_rx) = mpsc::channel();
        Self {
            mandelbrot: FractalView::new(FractalKind::Mandelbrot),
            julia: FractalView::new(FractalKind::Julia),
            julia_visible: false,
            julia_constant: (-0.5, 0.0),
            last_mandelbrot_coordinate: (-0.5, 0.0),
            palette: Palette::Basico,
            backend: CalculatorBackend::Gpu64,
            max_iterations: MAX_ITERATIONS,
            backend_status: "GPU f64 aun no inicializada".to_owned(),
            render_tx,
            render_rx,
            animation: None,
        }
    }
}

impl MandelbrotApp {
    /// Inicia un calculo en un hilo de trabajo, sin bloquear la interfaz.
    fn queue_render(&mut self, kind: FractalKind, panel_size: [usize; 2], ctx: &egui::Context) {
        let julia_constant = self.julia_constant;
        let animation_frame = kind == FractalKind::Mandelbrot && self.animation.is_some();
        let size = if animation_frame {
            animation_preview_size(panel_size)
        } else {
            panel_size
        };
        let (view, generation, cancellation) = {
            let fractal_view = self.view_mut(kind);
            fractal_view.render_due = None;
            fractal_view.active_render_size = size;
            fractal_view.render_in_flight = true;
            let generation = fractal_view.generation.fetch_add(1, Ordering::Relaxed) + 1;
            (
                fractal_view.state,
                generation,
                Arc::clone(&fractal_view.generation),
            )
        };
        let palette = self.palette;
        let backend = self.backend;
        let max_iterations = self.max_iterations;
        let pan_preview_offset = {
            let offset = self.view(kind).pan_preview_offset;
            [offset.x, offset.y]
        };
        let sender = self.render_tx.clone();
        let repaint_context = ctx.clone();

        thread::spawn(move || {
            let rendered = match render_pixels(RenderRequest {
                kind,
                size,
                view,
                julia_constant,
                palette,
                backend,
                max_iterations,
                cancellation,
                expected_generation: generation,
            }) {
                Ok(rendered) => rendered,
                Err(error) => {
                    eprintln!("No se pudo renderizar el fractal: {error}");
                    let _ = sender.send(RenderResult {
                        kind,
                        generation,
                        size,
                        view,
                        pixels: Vec::new(),
                        animation_frame,
                        pan_preview_offset,
                        backend_status: String::new(),
                        error: Some(error),
                    });
                    repaint_context.request_repaint();
                    return;
                }
            };
            let Some((pixels, backend_status)) = rendered else {
                return;
            };
            let _ = sender.send(RenderResult {
                kind,
                generation,
                size,
                view,
                pixels,
                animation_frame,
                pan_preview_offset,
                backend_status,
                error: None,
            });
            repaint_context.request_repaint();
        });
    }

    fn view(&self, kind: FractalKind) -> &FractalView {
        match kind {
            FractalKind::Mandelbrot => &self.mandelbrot,
            FractalKind::Julia => &self.julia,
        }
    }

    fn view_mut(&mut self, kind: FractalKind) -> &mut FractalView {
        match kind {
            FractalKind::Mandelbrot => &mut self.mandelbrot,
            FractalKind::Julia => &mut self.julia,
        }
    }

    /// Recibe imagenes y acepta solo el ultimo resultado vigente por panel.
    fn receive_renders(&mut self, ctx: &egui::Context) {
        while let Ok(result) = self.render_rx.try_recv() {
            let view = self.view_mut(result.kind);
            if view.generation.load(Ordering::Relaxed) != result.generation {
                continue;
            }
            view.render_in_flight = false;
            if let Some(error) = result.error {
                eprintln!("No se pudo renderizar el fractal: {error}");
                continue;
            }
            if view.active_render_size != result.size {
                continue;
            }
            let image = ColorImage::from_rgb(result.size, &result.pixels);
            view.texture = Some(ctx.load_texture(
                match result.kind {
                    FractalKind::Mandelbrot => "mandelbrot",
                    FractalKind::Julia => "julia",
                },
                image,
                egui::TextureOptions::NEAREST,
            ));
            view.rendered_size = result.size;
            view.rendered_animation_frame = result.animation_frame;
            view.hold_previous_frame = false;
            view.accept_pan_preview(result.pan_preview_offset);
            view.rendered_view = Some(result.view);
            self.backend_status = result.backend_status;
        }
    }

    /// Comienza una animacion desde la vista actual a la vista indicada.
    fn start_animation(&mut self, target: ViewState, duration: Duration, pan_first: bool) {
        self.animation = Some(Animation {
            start: self.mandelbrot.state,
            target,
            started: Instant::now(),
            duration,
            pan_first,
        });
    }

    /// Inicia una de las cinco ubicaciones profundas incluidas en la app Java.
    fn animate_to_preset(&mut self, index: usize) {
        const PRESETS: [(f64, f64, f64); 5] = [
            (-0.743643, 0.131825, 0.000000003),
            (-0.17033739669900003, -1.0650603561, 9.900000000000033e-11),
            (
                0.42883621390396764,
                -0.23134282255078162,
                3.949805525581182e-12,
            ),
            (
                -1.943035808586426,
                9.194024224049161e-16,
                7.746945919291003e-17,
            ),
            (
                -0.761575333854055,
                -0.08475973655846687,
                9.20864502069162e-16,
            ),
        ];
        if let Some(&(center_x, center_y, scale)) = PRESETS.get(index) {
            self.mandelbrot.state = ViewState::mandelbrot();
            self.start_animation(
                ViewState {
                    center_x,
                    center_x_low: 0.0,
                    center_y,
                    center_y_low: 0.0,
                    scale,
                },
                Duration::from_secs(10),
                true,
            );
        }
    }

    /// Actualiza una animacion en curso y solicita repintados entre fotogramas.
    fn update_animation(&mut self, ctx: &egui::Context) {
        let Some(animation) = self.animation else {
            return;
        };
        let elapsed = animation.started.elapsed();
        let progress = (elapsed.as_secs_f64() / animation.duration.as_secs_f64()).clamp(0.0, 1.0);
        let (center_x, center_y, center_x_low, center_y_low, scale) = if animation.pan_first {
            if progress < 0.1 {
                let t = smooth_step(progress / 0.1);
                (
                    lerp(animation.start.center_x, animation.target.center_x, t),
                    lerp(animation.start.center_y, animation.target.center_y, t),
                    lerp(
                        animation.start.center_x_low,
                        animation.target.center_x_low,
                        t,
                    ),
                    lerp(
                        animation.start.center_y_low,
                        animation.target.center_y_low,
                        t,
                    ),
                    animation.start.scale,
                )
            } else {
                let t = smooth_step((progress - 0.1) / 0.9);
                let (log_start, log_end) = (
                    animation.start.scale.max(1e-300).ln(),
                    animation.target.scale.max(1e-300).ln(),
                );
                (
                    animation.target.center_x,
                    animation.target.center_y,
                    animation.target.center_x_low,
                    animation.target.center_y_low,
                    (log_start + (log_end - log_start) * t).exp(),
                )
            }
        } else if progress < 0.9 {
            let t = smooth_step(progress / 0.9);
            let (log_start, log_end) = (
                animation.start.scale.max(1e-300).ln(),
                animation.target.scale.max(1e-300).ln(),
            );
            (
                animation.start.center_x,
                animation.start.center_y,
                animation.start.center_x_low,
                animation.start.center_y_low,
                (log_start + (log_end - log_start) * t).exp(),
            )
        } else {
            let t = smooth_step((progress - 0.9) / 0.1);
            (
                lerp(animation.start.center_x, animation.target.center_x, t),
                lerp(animation.start.center_y, animation.target.center_y, t),
                lerp(
                    animation.start.center_x_low,
                    animation.target.center_x_low,
                    t,
                ),
                lerp(
                    animation.start.center_y_low,
                    animation.target.center_y_low,
                    t,
                ),
                animation.target.scale,
            )
        };
        self.mandelbrot.state = ViewState {
            center_x,
            center_x_low,
            center_y,
            center_y_low,
            scale,
        };

        if progress >= 1.0 {
            self.mandelbrot.state = animation.target;
            self.animation = None;
            self.mandelbrot.schedule_render(Duration::ZERO);
        } else {
            if !self.mandelbrot.render_in_flight {
                self.mandelbrot.schedule_render(Duration::ZERO);
            }
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    /// Construye la barra de opciones de la aplicacion.
    fn show_toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Conjunto de Mandelbrot");
                ui.separator();

                let mut show_julia = self.julia_visible;
                if ui.checkbox(&mut show_julia, "Mostrar Julia").changed() {
                    self.julia_visible = show_julia;
                    if show_julia {
                        self.julia_constant = self.last_mandelbrot_coordinate;
                        self.julia.state = ViewState::julia();
                        self.julia.schedule_render(Duration::ZERO);
                    }
                }

                ui.menu_button("Paleta", |ui| {
                    let mut selected = None;
                    for palette in Palette::ALL {
                        if ui.radio(self.palette == palette, palette.name()).clicked() {
                            selected = Some(palette);
                        }
                    }
                    if let Some(palette) = selected {
                        self.palette = palette;
                        self.mandelbrot.schedule_render(Duration::ZERO);
                        if self.julia_visible {
                            self.julia.schedule_render(Duration::ZERO);
                        }
                        ui.close_menu();
                    }
                });

                ui.menu_button(format!("Motor: {}", self.backend.name()), |ui| {
                    let mut selected = None;
                    for backend in [
                        CalculatorBackend::Hybrid,
                        CalculatorBackend::GpuPerturbation,
                        CalculatorBackend::Gpu64,
                        CalculatorBackend::Gpu,
                        CalculatorBackend::Cpu,
                        CalculatorBackend::Perturbation,
                    ] {
                        if ui
                            .radio(self.backend == backend, backend.name())
                            .clicked()
                        {
                            selected = Some(backend);
                        }
                    }
                    if let Some(backend) = selected {
                        self.backend = backend;
                        self.backend_status = format!("Calculando en {}", backend.name());
                        self.mandelbrot.schedule_render(Duration::ZERO);
                        if self.julia_visible {
                            self.julia.schedule_render(Duration::ZERO);
                        }
                        ui.close_menu();
                    }
                });

                ui.menu_button(format!("Iteraciones: {}", self.max_iterations), |ui| {
                    ui.label("Maximo de iteraciones para todos los motores");
                    let changed = ui
                        .add(
                            egui::DragValue::new(&mut self.max_iterations)
                                .range(1..=MAX_ITERATION_LIMIT)
                                .speed(100.0)
                                .suffix(" iteraciones"),
                        )
                        .changed();
                    if changed {
                        self.mandelbrot
                            .schedule_render(ITERATION_RENDER_DEBOUNCE);
                        if self.julia_visible {
                            self.julia.schedule_render(ITERATION_RENDER_DEBOUNCE);
                        }
                    }
                });
                ui.label(&self.backend_status);

                ui.menu_button("Fractales", |ui| {
                    for index in 0..5 {
                        if ui.button(format!("Animar a fractal {}", index + 1)).clicked() {
                            self.animate_to_preset(index);
                            ui.close_menu();
                        }
                    }
                    if ui.button("Regresar a vista inicial").clicked() {
                        self.start_animation(ViewState::mandelbrot(), Duration::from_secs(10), false);
                        ui.close_menu();
                    }
                });

                ui.label("Rueda: zoom | Arrastrar: mover | Doble clic: acercar | Ctrl sobre Mandelbrot: explorar Julia");
            });
        });
    }

    /// Dibuja un panel y aplica zoom, pan, lectura de coordenadas y menu contextual.
    fn show_fractal(&mut self, ui: &mut egui::Ui, kind: FractalKind, ctx: &egui::Context) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if rect.width() < 1.0 || rect.height() < 1.0 {
            return;
        }

        let size = [
            rect.width().round() as usize,
            rect.height().round() as usize,
        ];
        let now = Instant::now();
        let schedule = {
            let fractal_view = self.view_mut(kind);
            if fractal_view.requested_size != size {
                fractal_view.requested_size = size;
                fractal_view.generation.fetch_add(1, Ordering::Relaxed);
                fractal_view.render_in_flight = false;
                fractal_view.schedule_render(Duration::ZERO);
            }

            if response.dragged() {
                let delta = ui.input(|input| input.pointer.delta());
                if delta != egui::Vec2::ZERO {
                    fractal_view.state.pan(delta);
                    fractal_view.pan_preview = true;
                    fractal_view.pan_preview_offset += delta;
                    fractal_view.schedule_render(Duration::from_millis(150));
                }
            }

            if response.hovered() {
                let scroll = ui.input(|input| input.raw_scroll_delta.y);
                if scroll != 0.0 {
                    if let Some(pointer) = ui.input(|input| input.pointer.hover_pos()) {
                        let factor = if scroll > 0.0 {
                            ZOOM_FACTOR
                        } else {
                            1.0 / ZOOM_FACTOR
                        };
                        fractal_view.state.zoom_at(pointer, rect, factor);
                        fractal_view.pan_preview = false;
                        fractal_view.pan_preview_offset = egui::Vec2::ZERO;
                        fractal_view.schedule_render(Duration::from_millis(150));
                    }
                }

                if response.double_clicked() {
                    if let Some(pointer) = response.interact_pointer_pos() {
                        fractal_view.state.zoom_at(pointer, rect, 0.25);
                        fractal_view.pan_preview = false;
                        fractal_view.pan_preview_offset = egui::Vec2::ZERO;
                        fractal_view.hold_previous_frame = true;
                        fractal_view.schedule_render(Duration::ZERO);
                    }
                }
            }
            fractal_view
                .render_due
                .map(|deadline| deadline <= now)
                .unwrap_or(false)
        };

        if kind == FractalKind::Mandelbrot && response.hovered() {
            if let Some(pointer) = response.hover_pos() {
                let coordinate = self.mandelbrot.state.pixel_to_complex(pointer, rect);
                self.last_mandelbrot_coordinate = coordinate;
                if self.julia_visible
                    && ui.input(|input| input.modifiers.ctrl)
                    && coordinate != self.julia_constant
                {
                    self.julia_constant = coordinate;
                    self.julia.schedule_render(Duration::from_millis(80));
                }
            }
        }

        if schedule {
            self.queue_render(kind, size, ctx);
        }

        let animation_frame = kind == FractalKind::Mandelbrot && self.animation.is_some();
        let view = self.view(kind);
        ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
        if let (Some(texture), Some(rendered_view)) = (&view.texture, view.rendered_view) {
            let ratio = (rendered_view.scale / view.state.scale) as f32;
            let (dx, dy) = if view.pan_preview {
                (view.pan_preview_offset.x, view.pan_preview_offset.y)
            } else {
                let (center_dx, center_dy) = rendered_view.center_delta_from(view.state);
                (
                    (center_dx / view.state.scale) as f32,
                    (center_dy / view.state.scale) as f32,
                )
            };
            let image_size = rect.size() * ratio;
            let image_rect = if !view.pan_preview
                && (animation_frame || view.rendered_animation_frame || view.hold_previous_frame)
            {
                rect
            } else {
                Rect::from_center_size(rect.center() + egui::vec2(dx, dy), image_size)
            };
            ui.painter().image(
                texture.id(),
                image_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        let title = match kind {
            FractalKind::Mandelbrot => "Mandelbrot".to_owned(),
            FractalKind::Julia => format!(
                "Julia  c = {} {} {}i",
                format_coordinate(self.julia_constant.0, view.state.scale),
                if self.julia_constant.1 >= 0.0 {
                    "+"
                } else {
                    "-"
                },
                format_coordinate(self.julia_constant.1.abs(), view.state.scale)
            ),
        };
        ui.painter().text(
            rect.left_top() + egui::vec2(10.0, 10.0),
            egui::Align2::LEFT_TOP,
            title,
            FontId::proportional(15.0),
            Color32::from_white_alpha(220),
        );

        if let Some(pointer) = response.hover_pos() {
            let (real, imaginary) = view.state.pixel_to_complex(pointer, rect);
            let lines = [
                format!("Re: {}", format_coordinate(real, view.state.scale)),
                format!("Im: {}", format_coordinate(imaginary, view.state.scale)),
                format!("Zoom: {}", format_zoom(view.state.zoom_factor())),
            ];
            let width = 170.0;
            let height = 62.0;
            let x = (pointer.x + 16.0)
                .min(rect.right() - width - 8.0)
                .max(rect.left() + 8.0);
            let y = (pointer.y + 16.0)
                .min(rect.bottom() - height - 8.0)
                .max(rect.top() + 8.0);
            let hint_rect = Rect::from_min_size(Pos2::new(x, y), egui::vec2(width, height));
            ui.painter()
                .rect_filled(hint_rect, 6.0, Color32::from_black_alpha(205));
            for (index, line) in lines.iter().enumerate() {
                ui.painter().text(
                    hint_rect.left_top() + egui::vec2(7.0, 5.0 + index as f32 * 17.0),
                    egui::Align2::LEFT_TOP,
                    line,
                    FontId::proportional(12.0),
                    Color32::WHITE,
                );
            }
        }

        response.context_menu(|ui| {
            if ui.button("Regresar a vista inicial").clicked() {
                if kind == FractalKind::Mandelbrot {
                    self.start_animation(ViewState::mandelbrot(), Duration::from_secs(10), false);
                } else {
                    self.julia.state = ViewState::julia();
                    self.julia.schedule_render(Duration::ZERO);
                }
                ui.close_menu();
            }
            ui.separator();
            ui.menu_button("Animar a fractal", |ui| {
                for index in 0..5 {
                    if ui.button(format!("Fractal {}", index + 1)).clicked() {
                        self.animate_to_preset(index);
                        ui.close_menu();
                    }
                }
            });
        });
    }
}

impl eframe::App for MandelbrotApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.receive_renders(ctx);
        self.update_animation(ctx);
        self.show_toolbar(ctx);

        if self.julia_visible {
            egui::SidePanel::right("julia_panel")
                .resizable(true)
                .default_width(ctx.available_rect().width() * 0.5)
                .min_width(120.0)
                .show(ctx, |ui| self.show_fractal(ui, FractalKind::Julia, ctx));
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            self.show_fractal(ui, FractalKind::Mandelbrot, ctx);
        });

        self.show_rendering_indicator(ctx);
        self.start_due_renders(ctx);
    }
}

impl MandelbrotApp {
    fn show_rendering_indicator(&self, ctx: &egui::Context) {
        let calculating = self.animation.is_some()
            || self.mandelbrot.render_in_flight
            || self.mandelbrot.render_due.is_some()
            || (self.julia_visible
                && (self.julia.render_in_flight || self.julia.render_due.is_some()));
        if !calculating {
            return;
        }

        egui::Area::new(egui::Id::new("rendering_indicator"))
            .order(egui::Order::Foreground)
            .fixed_pos(ctx.screen_rect().center())
            .pivot(egui::Align2::CENTER_CENTER)
            .interactable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    draw_hourglass(ui);
                    ui.label("Calculando...");
                });
            });
    }

    /// Envia al worker los renders cuyo periodo de debounce ya termino.
    fn start_due_renders(&mut self, ctx: &egui::Context) {
        let mut next_render = None;
        for kind in [FractalKind::Mandelbrot, FractalKind::Julia] {
            if kind == FractalKind::Mandelbrot || self.julia_visible {
                if let Some(deadline) = self.view(kind).render_due {
                    if deadline <= Instant::now() {
                        if !self.view(kind).render_in_flight {
                            let size = self.view(kind).requested_size;
                            if size[0] > 0 && size[1] > 0 {
                                self.queue_render(kind, size, ctx);
                            }
                        }
                    } else {
                        next_render = Some(
                            next_render.map_or(deadline, |current: Instant| current.min(deadline)),
                        );
                    }
                }
            }
        }
        if let Some(deadline) = next_render {
            ctx.request_repaint_after(deadline.saturating_duration_since(Instant::now()));
        }
    }
}

fn animation_preview_size(size: [usize; 2]) -> [usize; 2] {
    let largest_dimension = size[0].max(size[1]);
    if largest_dimension <= ANIMATION_PREVIEW_MAX_SIZE {
        return size;
    }

    let ratio = ANIMATION_PREVIEW_MAX_SIZE as f64 / largest_dimension as f64;
    [
        (size[0] as f64 * ratio).round().max(1.0) as usize,
        (size[1] as f64 * ratio).round().max(1.0) as usize,
    ]
}

fn draw_hourglass(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 20.0), Sense::hover());
    let left = rect.left() + 3.0;
    let right = rect.right() - 3.0;
    let top = rect.top() + 2.0;
    let bottom = rect.bottom() - 2.0;
    let middle = rect.center().x;
    let neck_top = top + 6.0;
    let neck_bottom = bottom - 6.0;
    let stroke = egui::Stroke::new(1.5_f32, ui.visuals().text_color());
    let painter = ui.painter();

    painter.line_segment([egui::pos2(left, top), egui::pos2(right, top)], stroke);
    painter.line_segment(
        [egui::pos2(left, bottom), egui::pos2(right, bottom)],
        stroke,
    );
    painter.line_segment(
        [egui::pos2(left, top + 1.0), egui::pos2(middle, neck_bottom)],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(right, top + 1.0),
            egui::pos2(middle, neck_bottom),
        ],
        stroke,
    );
    painter.line_segment(
        [egui::pos2(middle, neck_top), egui::pos2(left, bottom - 1.0)],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(middle, neck_top),
            egui::pos2(right, bottom - 1.0),
        ],
        stroke,
    );
    let sand = ui.visuals().warn_fg_color;
    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(left + 1.0, top + 2.0),
            egui::pos2(right - 1.0, top + 2.0),
            egui::pos2(middle, neck_bottom - 1.0),
        ],
        sand,
        egui::Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(middle, neck_top + 1.0),
            egui::pos2(left + 1.0, bottom - 2.0),
            egui::pos2(right - 1.0, bottom - 2.0),
        ],
        sand,
        egui::Stroke::NONE,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animation_preview_preserves_aspect_ratio_and_caps_large_images() {
        let size = animation_preview_size([1920, 1080]);
        assert_eq!(size, [480, 270]);
        assert_eq!(animation_preview_size([400, 300]), [400, 300]);
    }
}
