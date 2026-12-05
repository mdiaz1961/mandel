//! Interpolacion temporal de las vistas para los accesos rapidos a fractales.

use std::time::{Duration, Instant};

use crate::view_state::ViewState;

/// Transicion entre dos vistas de Mandelbrot.
#[derive(Clone, Copy)]
pub(crate) struct Animation {
    /// Estado de vista al comenzar la transicion.
    pub(crate) start: ViewState,
    /// Vista de destino.
    pub(crate) target: ViewState,
    /// Instante de inicio.
    pub(crate) started: Instant,
    /// Duracion total de la animacion.
    pub(crate) duration: Duration,
    /// Si es verdadero, desplaza primero y hace zoom despues.
    pub(crate) pan_first: bool,
}

/// Aplica interpolacion suave al principio y al final del intervalo.
pub(crate) fn smooth_step(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// Interpola entre dos valores reales.
pub(crate) fn lerp(start: f64, end: f64, t: f64) -> f64 {
    start + (end - start) * t
}

/// Formatea una coordenada con mas decimales cuanto mayor sea el zoom.
pub(crate) fn format_coordinate(value: f64, scale: f64) -> String {
    let decimals = ((-scale.log10()).ceil() as i32 + 2).clamp(4, 14) as usize;
    format!("{value:.decimals$}")
}

/// Formatea el factor de aumento como en el panel de informacion.
pub(crate) fn format_zoom(zoom: f64) -> String {
    if zoom >= 1_000_000.0 || (zoom > 0.0 && zoom < 0.0001) {
        format!("{zoom:.4e}x")
    } else if zoom >= 100.0 {
        format!("{zoom:.1}x")
    } else {
        format!("{zoom:.2}x")
    }
}
