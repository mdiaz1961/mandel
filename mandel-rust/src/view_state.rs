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
    /// Coordenada real del centro visible.
    pub(crate) center_x: f64,
    /// Coordenada imaginaria del centro visible.
    pub(crate) center_y: f64,
    /// Escala en unidades complejas por pixel.
    pub(crate) scale: f64,
}

impl ViewState {
    /// Vista inicial estandar del conjunto de Mandelbrot.
    pub(crate) fn mandelbrot() -> Self {
        Self {
            center_x: -0.5,
            center_y: 0.0,
            scale: INITIAL_SCALE,
        }
    }

    /// Vista inicial del conjunto de Julia, centrada en el origen.
    pub(crate) fn julia() -> Self {
        Self {
            center_x: 0.0,
            center_y: 0.0,
            scale: INITIAL_SCALE,
        }
    }

    /// Convierte una posicion de pantalla a su coordenada compleja.
    pub(crate) fn pixel_to_complex(self, position: Pos2, rect: Rect) -> (f64, f64) {
        (
            self.center_x + f64::from(position.x - rect.center().x) * self.scale,
            self.center_y + f64::from(position.y - rect.center().y) * self.scale,
        )
    }

    /// Cambia el zoom sin mover el punto complejo situado bajo el cursor.
    pub(crate) fn zoom_at(&mut self, position: Pos2, rect: Rect, factor: f64) {
        let (world_x, world_y) = self.pixel_to_complex(position, rect);
        self.scale *= factor;
        self.center_x = world_x - f64::from(position.x - rect.center().x) * self.scale;
        self.center_y = world_y - f64::from(position.y - rect.center().y) * self.scale;
    }

    /// Desplaza el centro en respuesta al movimiento del raton.
    pub(crate) fn pan(&mut self, delta: egui::Vec2) {
        self.center_x -= f64::from(delta.x) * self.scale;
        self.center_y -= f64::from(delta.y) * self.scale;
    }

    /// Factor de ampliacion comparado con la vista inicial.
    pub(crate) fn zoom_factor(self) -> f64 {
        INITIAL_SCALE / self.scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_mandelbrot_view_has_expected_center_and_scale() {
        let view = ViewState::mandelbrot();
        assert_eq!(view.center_x, -0.5);
        assert_eq!(view.center_y, 0.0);
        assert_eq!(view.scale, INITIAL_SCALE);
    }

    #[test]
    fn zoom_keeps_the_complex_point_under_the_cursor_fixed() {
        let mut view = ViewState::mandelbrot();
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        let cursor = Pos2::new(175.0, 420.0);
        let before = view.pixel_to_complex(cursor, rect);
        view.zoom_at(cursor, rect, 0.85);
        let after = view.pixel_to_complex(cursor, rect);
        assert!((before.0 - after.0).abs() < 1e-12);
        assert!((before.1 - after.1).abs() < 1e-12);
    }
}
