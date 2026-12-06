use std::{
    sync::{atomic::AtomicU64, Arc},
    time::Instant,
};

use super::{render_pixels, RenderRequest};
use crate::{
    calculator::{CalculatorBackend, MAX_ITERATIONS},
    fractal_view::FractalKind,
    palette::Palette,
    view_state::ViewState,
};

const BENCHMARK_SIZE: [usize; 2] = [640, 480];
const BENCHMARK_ITERATIONS: u32 = MAX_ITERATIONS * 4;

fn render_benchmark_sample(
    backend: CalculatorBackend,
    size: [usize; 2],
    view: ViewState,
) -> Result<Option<(Vec<u8>, String)>, String> {
    render_pixels(RenderRequest {
        kind: FractalKind::Mandelbrot,
        size,
        view,
        julia_constant: (-0.5, 0.0),
        palette: Palette::Basico,
        backend,
        max_iterations: BENCHMARK_ITERATIONS,
        cancellation: Arc::new(AtomicU64::new(1)),
        expected_generation: 1,
    })
}

#[test]
#[ignore = "benchmark manual; ejecutar con --ignored --nocapture"]
fn deep_region_backend_benchmark() {
    let backends = [
        CalculatorBackend::Cpu,
        CalculatorBackend::Gpu,
        CalculatorBackend::Gpu64,
        CalculatorBackend::GpuPerturbation,
        CalculatorBackend::Hybrid,
        CalculatorBackend::Perturbation,
    ];
    let mut view = ViewState::mandelbrot();
    view.center_x = -0.743643887037151;
    view.center_y = 0.13182590420533;
    view.scale = 1.0e-8;

    println!(
        "\nBenchmark Mandelbrot profundo: {}x{}, {} iteraciones maximas",
        BENCHMARK_SIZE[0], BENCHMARK_SIZE[1], BENCHMARK_ITERATIONS
    );
    println!(
        "Centro: ({:.15}, {:.15}), escala: {:.1e}; calentamiento: 128x96",
        view.center_x, view.center_y, view.scale
    );

    for backend in backends {
        if let Err(error) = render_benchmark_sample(backend, [128, 96], view) {
            eprintln!("Calentamiento de {} fallo: {error}", backend.name());
        }
    }

    let pixel_count = BENCHMARK_SIZE[0] * BENCHMARK_SIZE[1];
    let mut cpu_elapsed = None;
    println!("\nResultados (mediana de 3 renders):");
    for backend in backends {
        let mut timings = Vec::with_capacity(3);
        let mut actual_backend = None;
        for _ in 0..3 {
            let started = Instant::now();
            match render_benchmark_sample(backend, BENCHMARK_SIZE, view) {
                Ok(Some((pixels, status))) => {
                    assert_eq!(pixels.len(), pixel_count * 3);
                    timings.push(started.elapsed().as_secs_f64());
                    actual_backend = Some(status);
                }
                Ok(None) => panic!("{}: render cancelado", backend.name()),
                Err(error) => panic!("{}: error de render: {error}", backend.name()),
            }
        }

        timings.sort_by(f64::total_cmp);
        let median_seconds = timings[1];
        let megapixels_per_second = pixel_count as f64 / median_seconds / 1_000_000.0;
        let speedup = if backend == CalculatorBackend::Cpu {
            cpu_elapsed = Some(median_seconds);
            Some(1.0)
        } else {
            cpu_elapsed.map(|cpu_seconds: f64| cpu_seconds / median_seconds)
        };
        let speedup_text = speedup
            .map(|value| format!("{value:.2}x"))
            .unwrap_or_else(|| "n/a".to_owned());
        println!(
            "{:<24} {:>9.2} ms  {:>7.2} MPix/s  {:>7}  [{}]",
            backend.name(),
            median_seconds * 1_000.0,
            megapixels_per_second,
            speedup_text,
            actual_backend.expect("cada motor debe producir una muestra")
        );
    }
}
