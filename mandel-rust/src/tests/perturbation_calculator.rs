use super::*;
use crate::{fractal_view::FractalKind, view_state::ViewState};

fn spec(center_x: f64) -> CalculationSpec {
    CalculationSpec {
        kind: FractalKind::Mandelbrot,
        image_size: [2, 2],
        view: ViewState {
            center_x,
            center_x_low: 0.0,
            center_y: 0.0,
            center_y_low: 0.0,
            scale: 1e-30,
        },
        julia_constant: (0.0, 0.0),
    }
}

#[test]
fn max_iterations_is_configurable_per_calculation() {
    let generation = AtomicU64::new(1);
    let short = PerturbationCalculator::new(3)
        .unwrap()
        .compute(spec(0.5), &generation, 1)
        .unwrap()
        .unwrap();
    let long = PerturbationCalculator::new(10)
        .unwrap()
        .compute(spec(0.5), &generation, 1)
        .unwrap()
        .unwrap();

    assert!(short.iter().all(|&count| count == 3));
    assert!(long.iter().all(|&count| count == 5));
}

#[test]
fn overflowed_magnitude_is_counted_as_an_escape() {
    let generation = AtomicU64::new(1);
    let result = PerturbationCalculator::new(10)
        .unwrap()
        .compute(spec(1e200), &generation, 1)
        .unwrap()
        .unwrap();

    assert!(result.iter().all(|&count| count == 1));
}

#[test]
fn perturbation_keeps_pixel_offsets_below_coordinate_precision() {
    let view = ViewState {
        center_x: -0.5,
        center_x_low: 0.0,
        center_y: 0.0,
        center_y_low: 0.0,
        scale: 1e-30,
    };
    let offset = pixel_offset(1, 3, view.scale);
    let center = DoubleDouble::from_parts(view.center_x, view.center_x_low);
    let shifted_center = center.add(DoubleDouble::from_f64(offset));
    assert_eq!(view.center_x + offset, view.center_x);
    assert_ne!(offset, 0.0);
    assert_ne!(shifted_center, center);
}

#[test]
fn iteration_limit_is_validated() {
    assert!(PerturbationCalculator::new(0).is_err());
    assert!(PerturbationCalculator::new(MAX_ITERATION_LIMIT + 1).is_err());
}

#[test]
fn pixels_that_diverge_from_reference_are_recalculated_directly() {
    let mut sample = spec(-0.75);
    sample.image_size = [1, 1];
    sample.view.scale = 0.2;
    sample.view.center_y = 0.1;
    let calculator = PerturbationCalculator::new(300).unwrap();
    let generation = AtomicU64::new(1);
    let reference = calculator.reference_orbit(sample, &generation, 1).unwrap();
    let offset_real = pixel_offset(0, 1, sample.view.scale);
    let offset_imaginary = pixel_offset(0, 1, sample.view.scale);
    let (perturbed, used_fallback) = perturbation_iterations(
        sample,
        offset_real,
        offset_imaginary,
        &reference,
        calculator.max_iterations,
    );
    let direct = direct_iterations(
        sample,
        DoubleDouble::from_f64(offset_real),
        DoubleDouble::from_f64(offset_imaginary),
        calculator.max_iterations,
    );

    assert!(used_fallback);
    assert_eq!(perturbed, direct);
}
