use super::*;
use crate::{fractal_view::FractalKind, view_state::ViewState};

#[test]
fn gpu_perturbation_matches_cpu_for_deep_mandelbrot_and_julia() {
    let calculator = match GpuPerturbationCalculator::new() {
        Ok(calculator) => calculator,
        Err(error) => {
            eprintln!("GPU perturbation test skipped; no compatible adapter: {error}");
            return;
        }
    };

    let generation = AtomicU64::new(1);
    let cases = [
        (
            FractalKind::Mandelbrot,
            ViewState {
                center_x: -0.743643,
                center_x_low: 0.0,
                center_y: 0.131825,
                center_y_low: 0.0,
                scale: 3e-9,
            },
            (-0.5, 0.0),
        ),
        (
            FractalKind::Mandelbrot,
            ViewState {
                center_x: -0.170337396699,
                center_x_low: 0.0,
                center_y: -1.0650603561,
                center_y_low: 0.0,
                scale: 9.9e-11,
            },
            (-0.5, 0.0),
        ),
        (
            FractalKind::Mandelbrot,
            ViewState {
                center_x: 0.42883621390396764,
                center_x_low: 0.0,
                center_y: -0.23134282255078162,
                center_y_low: 0.0,
                scale: 3.949805525581182e-12,
            },
            (-0.5, 0.0),
        ),
        (
            FractalKind::Mandelbrot,
            ViewState {
                center_x: -0.75,
                center_x_low: 0.0,
                center_y: 0.1,
                center_y_low: 0.0,
                scale: 1e-6,
            },
            (-0.5, 0.0),
        ),
        (
            FractalKind::Mandelbrot,
            ViewState {
                center_x: -0.743643887037151,
                center_x_low: 0.0,
                center_y: 0.13182590420533,
                center_y_low: 0.0,
                scale: 1e-18,
            },
            (-0.5, 0.0),
        ),
        (
            FractalKind::Mandelbrot,
            ViewState {
                center_x: -0.743643887037151,
                center_x_low: 7.5e-19,
                center_y: 0.13182590420533,
                center_y_low: -4.25e-19,
                scale: 1e-18,
            },
            (-0.5, 0.0),
        ),
        (
            FractalKind::Julia,
            ViewState {
                center_x: 0.25,
                center_x_low: 0.0,
                center_y: 0.1,
                center_y_low: 0.0,
                scale: 1e-5,
            },
            (-0.8, 0.156),
        ),
    ];
    for (kind, view, julia_constant) in cases {
        let spec = CalculationSpec {
            kind,
            image_size: [96, 64],
            view,
            julia_constant,
        };
        let gpu = calculator
            .compute(spec, 500, &generation, 1)
            .expect("GPU perturbation calculation should succeed")
            .expect("GPU perturbation render should not be cancelled");
        let cpu = PerturbationCalculator::new(500)
            .expect("iteration limit should be valid")
            .compute(spec, &generation, 1)
            .expect("CPU perturbation calculation should succeed")
            .expect("CPU perturbation render should not be cancelled");
        for (pixel, (gpu_count, cpu_count)) in gpu.iter().zip(&cpu).enumerate() {
            if gpu_count != cpu_count {
                let direct_count = crate::perturbation_calculator::direct_pixel_iterations(
                    spec,
                    pixel % spec.image_size[0],
                    pixel / spec.image_size[0],
                    500,
                );
                panic!(
                        "difference at pixel {pixel}, {kind:?}, view {view:?}, c={julia_constant:?}, GPU={gpu_count}, CPU={cpu_count}, direct={direct_count}"
                    );
            }
        }
    }
}
