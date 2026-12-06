use super::*;

#[test]
fn hybrid_calculator_defaults_to_sixty_percent_gpu() {
    let calculator = HybridCalculator::default();
    assert_eq!(calculator.gpu_percentage(), 60);
    assert_eq!(rows_for_percentage(100, calculator.gpu_percentage()), 60);
}

#[test]
fn custom_percentage_is_validated_and_split_is_rounded() {
    assert!(HybridCalculator::new(101).is_err());
    assert_eq!(rows_for_percentage(11, 50), 6);
    assert_eq!(rows_for_percentage(11, 0), 0);
    assert_eq!(rows_for_percentage(11, 100), 11);
    assert_eq!(rows_for_percentage(usize::MAX, 100), usize::MAX);
}

#[test]
fn hybrid_combines_gpu_rows_and_cpu_rows() {
    let gpu = match crate::gpu_calculator_f64::gpu_calculator_f64() {
        Ok(gpu) => gpu,
        Err(error) => {
            eprintln!("hybrid GPU test skipped; no GPU f64 adapter: {error}");
            return;
        }
    };
    let spec = CalculationSpec {
        kind: crate::fractal_view::FractalKind::Mandelbrot,
        image_size: [24, 20],
        view: crate::view_state::ViewState::mandelbrot(),
        julia_constant: (0.0, 0.0),
    };
    let generation = AtomicU64::new(7);
    let calculator = HybridCalculator::default();
    let gpu_percentage = calculator.gpu_percentage();
    let mixed = calculator
        .compute(gpu, spec, 500, &generation, 7)
        .expect("hybrid calculation should succeed")
        .expect("render should not be cancelled");
    let cpu = CpuCalculator
        .compute_rows(spec, 0, spec.image_size[1], 500, &generation, 7)
        .expect("CPU calculation should succeed")
        .expect("CPU render should not be cancelled");

    assert_eq!(mixed.len(), cpu.len());
    let gpu_rows = rows_for_percentage(spec.image_size[1], gpu_percentage);
    let cpu_start = gpu_rows * spec.image_size[0];
    assert_eq!(&mixed[cpu_start..], &cpu[cpu_start..]);
    let gpu_full = gpu
        .compute_rows(spec, 0, spec.image_size[1], 500)
        .expect("full GPU calculation should succeed");
    assert_eq!(&mixed[..cpu_start], &gpu_full[..cpu_start]);
}
