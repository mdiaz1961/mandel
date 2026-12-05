//! Estado de una vista de fractal y su imagen lista para mostrar.

use std::{
    sync::{atomic::AtomicU64, Arc},
    time::{Duration, Instant},
};

use eframe::egui::TextureHandle;

use crate::view_state::ViewState;

/// Tipo de fractal que se calcula en un panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FractalKind {
    /// El punto de la imagen es el parametro `c` y `z` comienza en cero.
    Mandelbrot,
    /// El punto de la imagen es `z` inicial y `c` se mantiene fijo.
    Julia,
}

/// Datos persistentes del panel, separados del calculo del fractal.
pub(crate) struct FractalView {
    /// Centro y escala actualmente seleccionados.
    pub(crate) state: ViewState,
    /// Textura de GPU creada a partir del ultimo render aceptado.
    pub(crate) texture: Option<TextureHandle>,
    /// Vista matematica que produjo la textura mostrada.
    pub(crate) rendered_view: Option<ViewState>,
    /// Tamano de la textura actual.
    pub(crate) rendered_size: [usize; 2],
    /// Indica que la textura corresponde a un fotograma de animacion.
    pub(crate) rendered_animation_frame: bool,
    /// Evita transformar la textura anterior durante un zoom solicitado por doble clic.
    pub(crate) hold_previous_frame: bool,
    /// Permite transformar la textura inmediatamente mientras se desplaza la vista.
    pub(crate) pan_preview: bool,
    /// Desplazamiento en pantalla acumulado desde el ultimo render aceptado.
    pub(crate) pan_preview_offset: eframe::egui::Vec2,
    /// Tamano del panel solicitado para el siguiente render.
    pub(crate) requested_size: [usize; 2],
    /// Tamano del render activo, que puede ser una vista previa reducida.
    pub(crate) active_render_size: [usize; 2],
    /// Indica que un worker esta calculando esta vista.
    pub(crate) render_in_flight: bool,
    /// Numero de version para invalidar calculos obsoletos.
    pub(crate) generation: Arc<AtomicU64>,
    /// Instante en que vence el debounce del siguiente render.
    pub(crate) render_due: Option<Instant>,
}

impl FractalView {
    /// Crea un panel con el centro inicial adecuado para su tipo de fractal.
    pub(crate) fn new(kind: FractalKind) -> Self {
        Self {
            state: if kind == FractalKind::Mandelbrot {
                ViewState::mandelbrot()
            } else {
                ViewState::julia()
            },
            texture: None,
            rendered_view: None,
            rendered_size: [0, 0],
            rendered_animation_frame: false,
            hold_previous_frame: false,
            pan_preview: false,
            pan_preview_offset: eframe::egui::Vec2::ZERO,
            requested_size: [0, 0],
            active_render_size: [0, 0],
            render_in_flight: false,
            generation: Arc::new(AtomicU64::new(0)),
            render_due: None,
        }
    }

    /// Programa un render para una fecha posterior, agrupando eventos rapidos.
    pub(crate) fn schedule_render(&mut self, delay: Duration) {
        self.render_due = Some(Instant::now() + delay);
    }

    pub(crate) fn accept_pan_preview(&mut self, rendered_offset: [f32; 2]) {
        self.pan_preview_offset -= eframe::egui::vec2(rendered_offset[0], rendered_offset[1]);
        self.pan_preview = self.pan_preview_offset.length_sq() > 0.0001;
        if !self.pan_preview {
            self.pan_preview_offset = eframe::egui::Vec2::ZERO;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepted_render_repaints_after_a_pan_preview() {
        let mut view = FractalView::new(FractalKind::Mandelbrot);
        view.pan_preview = true;
        view.pan_preview_offset = eframe::egui::vec2(12.0, -4.0);

        view.accept_pan_preview([12.0, -4.0]);

        assert!(!view.pan_preview);
        assert_eq!(view.pan_preview_offset, eframe::egui::Vec2::ZERO);
    }

    #[test]
    fn accepted_render_keeps_drag_motion_that_happened_while_rendering() {
        let mut view = FractalView::new(FractalKind::Mandelbrot);
        view.pan_preview = true;
        view.pan_preview_offset = eframe::egui::vec2(20.0, -10.0);

        view.accept_pan_preview([12.0, -4.0]);

        assert!(view.pan_preview);
        assert_eq!(view.pan_preview_offset, eframe::egui::vec2(8.0, -6.0));
    }
}
