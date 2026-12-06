//! Punto de entrada del explorador de fractales.
//!
//! La implementacion esta dividida por responsabilidades: modelo de vista,
//! calculo, paletas, renderizado en segundo plano y aplicacion grafica.

mod animation;
mod app;
mod calculator;
mod fractal_view;
mod gpu_calculator;
mod gpu_calculator_f64;
mod gpu_perturbation_calculator;
mod hybrid_calculator;
mod palette;
mod perturbation_calculator;
mod renderer;
mod view_state;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Conjunto de Mandelbrot")
            .with_maximized(true),
        ..Default::default()
    };

    eframe::run_native(
        "Conjunto de Mandelbrot",
        options,
        Box::new(|_creation_context| Ok(Box::<app::MandelbrotApp>::default())),
    )
}
