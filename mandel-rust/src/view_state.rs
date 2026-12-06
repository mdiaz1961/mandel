//! Coordenadas y transformaciones de la ventana visible del plano complejo.

use eframe::egui::{self, Pos2, Rect};

/// Escala de inicio: tres unidades complejas por cada 600 pixeles.
pub(crate) const INITIAL_SCALE: f64 = 3.0 / 600.0;

/// Estado matematico de una vista: centro y unidades complejas por pixel.
///
/// El eje vertical sigue el sentido de la pantalla: los valores imaginarios
/// aumentan hacia abajo, igual que en la implementacion Java.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ViewState {
    /// Parte alta de la coordenada real del centro visible.
    pub(crate) center_x: f64,
    /// Residuo de la coordenada real, por debajo de la precision de `center_x`.
    pub(crate) center_x_low: f64,
    /// Parte alta de la coordenada imaginaria del centro visible.
    pub(crate) center_y: f64,
    /// Residuo de la coordenada imaginaria, por debajo de la precision de `center_y`.
    pub(crate) center_y_low: f64,
    /// Escala en unidades complejas por pixel.
    pub(crate) scale: f64,
}

impl ViewState {
    /// Vista inicial estandar del conjunto de Mandelbrot.
    pub(crate) fn mandelbrot() -> Self {
        Self {
            center_x: -0.5,
            center_x_low: 0.0,
            center_y: 0.0,
            center_y_low: 0.0,
            scale: INITIAL_SCALE,
        }
    }

    /// Vista inicial del conjunto de Julia, centrada en el origen.
    pub(crate) fn julia() -> Self {
        Self {
            center_x: 0.0,
            center_x_low: 0.0,
            center_y: 0.0,
            center_y_low: 0.0,
            scale: INITIAL_SCALE,
        }
    }

    /// Convierte una posicion de pantalla a su coordenada compleja.
    pub(crate) fn pixel_to_complex(self, position: Pos2, rect: Rect) -> (f64, f64) {
        let (real_high, real_low) = add_parts(
            self.center_x,
            self.center_x_low,
            f64::from(position.x - rect.center().x) * self.scale,
        );
        let (imaginary_high, imaginary_low) = add_parts(
            self.center_y,
            self.center_y_low,
            f64::from(position.y - rect.center().y) * self.scale,
        );
        (real_high + real_low, imaginary_high + imaginary_low)
    }

    /// Cambia el zoom sin mover el punto complejo situado bajo el cursor.
    pub(crate) fn zoom_at(&mut self, position: Pos2, rect: Rect, factor: f64) {
        let previous_scale = self.scale;
        let next_scale = previous_scale * factor;
        self.add_center_offset(
            f64::from(position.x - rect.center().x) * (previous_scale - next_scale),
            f64::from(position.y - rect.center().y) * (previous_scale - next_scale),
        );
        self.scale = next_scale;
    }

    /// Desplaza el centro en respuesta al movimiento del raton.
    pub(crate) fn pan(&mut self, delta: egui::Vec2) {
        self.add_center_offset(
            -f64::from(delta.x) * self.scale,
            -f64::from(delta.y) * self.scale,
        );
    }

    fn add_center_offset(&mut self, real: f64, imaginary: f64) {
        (self.center_x, self.center_x_low) = add_parts(self.center_x, self.center_x_low, real);
        (self.center_y, self.center_y_low) = add_parts(self.center_y, self.center_y_low, imaginary);
    }

    /// Diferencia entre centros, calculada sin descartar los residuos.
    pub(crate) fn center_delta_from(self, other: Self) -> (f64, f64) {
        let (real_high, real_low) = add_parts(self.center_x, self.center_x_low, -other.center_x);
        let (real_high, real_low) = add_parts(real_high, real_low, -other.center_x_low);
        let (imaginary_high, imaginary_low) =
            add_parts(self.center_y, self.center_y_low, -other.center_y);
        let (imaginary_high, imaginary_low) =
            add_parts(imaginary_high, imaginary_low, -other.center_y_low);
        (real_high + real_low, imaginary_high + imaginary_low)
    }

    /// Factor de ampliacion comparado con la vista inicial.
    pub(crate) fn zoom_factor(self) -> f64 {
        INITIAL_SCALE / self.scale
    }
}

fn add_parts(high: f64, low: f64, value: f64) -> (f64, f64) {
    let (sum, error) = two_sum(high, value);
    two_sum(sum, error + low)
}

fn two_sum(left: f64, right: f64) -> (f64, f64) {
    let sum = left + right;
    let virtual_right = sum - left;
    let error = (left - (sum - virtual_right)) + (right - virtual_right);
    (sum, error)
}

#[cfg(test)]
#[path = "tests/view_state.rs"]
mod tests;
