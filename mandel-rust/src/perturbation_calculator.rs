//! Calculador CPU que usa una orbita de referencia y perturbaciones por pixel.

use std::sync::atomic::{AtomicU64, Ordering};

use rayon::prelude::*;

use crate::{calculator::CalculationSpec, fractal_view::FractalKind};

pub(crate) const MAX_ITERATION_LIMIT: u32 = 100_000;
const GLITCH_THRESHOLD_SQUARED: f64 = 1e-6;

/// Calcula fractales usando diferencias respecto a una orbita de referencia.
pub(crate) struct PerturbationCalculator {
    max_iterations: u32,
}

impl PerturbationCalculator {
    pub(crate) fn new(max_iterations: u32) -> Result<Self, String> {
        if !(1..=MAX_ITERATION_LIMIT).contains(&max_iterations) {
            return Err(format!(
                "las iteraciones deben estar entre 1 y {MAX_ITERATION_LIMIT}"
            ));
        }
        Ok(Self { max_iterations })
    }

    pub(crate) fn compute(
        &self,
        spec: CalculationSpec,
        generation: &AtomicU64,
        expected_generation: u64,
    ) -> Result<Option<Vec<u32>>, String> {
        let [width, height] = spec.image_size;
        if width == 0 || height == 0 {
            return Err("el tamano de imagen no puede ser cero".to_owned());
        }
        let capacity = width
            .checked_mul(height)
            .ok_or_else(|| "tamano de imagen fuera de rango".to_owned())?;
        let Some(reference_orbit) = self.reference_orbit(spec, generation, expected_generation)
        else {
            return Ok(None);
        };
        let mut iterations = vec![0_u32; capacity];
        iterations
            .par_chunks_mut(width)
            .enumerate()
            .for_each(|(y, row)| {
                if generation.load(Ordering::Relaxed) != expected_generation {
                    return;
                }
                let delta_y = pixel_offset(y, height, spec.view.scale);
                for (x, pixel) in row.iter_mut().enumerate() {
                    if generation.load(Ordering::Relaxed) != expected_generation {
                        return;
                    }
                    let delta_x = pixel_offset(x, width, spec.view.scale);
                    *pixel = perturbation_iterations(
                        spec,
                        delta_x,
                        delta_y,
                        &reference_orbit,
                        self.max_iterations,
                    )
                    .0;
                }
            });

        Ok((generation.load(Ordering::Relaxed) == expected_generation).then_some(iterations))
    }

    fn reference_orbit(
        &self,
        spec: CalculationSpec,
        generation: &AtomicU64,
        expected_generation: u64,
    ) -> Option<Vec<(DoubleDouble, DoubleDouble)>> {
        let center_real = DoubleDouble::from_parts(spec.view.center_x, spec.view.center_x_low);
        let center_imaginary = DoubleDouble::from_parts(spec.view.center_y, spec.view.center_y_low);
        let (mut z_real, mut z_imaginary, c_real, c_imaginary) = match spec.kind {
            FractalKind::Mandelbrot => (
                DoubleDouble::from_f64(0.0),
                DoubleDouble::from_f64(0.0),
                center_real,
                center_imaginary,
            ),
            FractalKind::Julia => (
                center_real,
                center_imaginary,
                DoubleDouble::from_f64(spec.julia_constant.0),
                DoubleDouble::from_f64(spec.julia_constant.1),
            ),
        };
        let mut orbit = Vec::with_capacity(self.max_iterations as usize);
        for iteration in 0..self.max_iterations {
            if iteration % 256 == 0 && generation.load(Ordering::Relaxed) != expected_generation {
                return None;
            }
            orbit.push((z_real, z_imaginary));
            let real_squared = z_real.multiply(z_real);
            let imaginary_squared = z_imaginary.multiply(z_imaginary);
            let product = z_real.multiply(z_imaginary);
            z_imaginary = product.add(product).add(c_imaginary);
            z_real = real_squared.subtract(imaginary_squared).add(c_real);
        }
        Some(orbit)
    }

    pub(crate) fn reference_orbit_for_gpu(
        &self,
        spec: CalculationSpec,
        generation: &AtomicU64,
        expected_generation: u64,
    ) -> Option<Vec<[f64; 4]>> {
        self.reference_orbit(spec, generation, expected_generation)
            .map(|orbit| {
                orbit
                    .into_iter()
                    .map(|(real, imaginary)| [real.high, real.low, imaginary.high, imaginary.low])
                    .collect()
            })
    }
}

fn perturbation_iterations(
    spec: CalculationSpec,
    offset_real: f64,
    offset_imaginary: f64,
    reference_orbit: &[(DoubleDouble, DoubleDouble)],
    max_iterations: u32,
) -> (u32, bool) {
    let offset_real = DoubleDouble::from_f64(offset_real);
    let offset_imaginary = DoubleDouble::from_f64(offset_imaginary);
    let (mut delta_real, mut delta_imaginary, delta_c_real, delta_c_imaginary) = match spec.kind {
        FractalKind::Mandelbrot => (
            DoubleDouble::from_f64(0.0),
            DoubleDouble::from_f64(0.0),
            offset_real,
            offset_imaginary,
        ),
        FractalKind::Julia => (
            offset_real,
            offset_imaginary,
            DoubleDouble::from_f64(0.0),
            DoubleDouble::from_f64(0.0),
        ),
    };

    let glitch_threshold = DoubleDouble::from_f64(GLITCH_THRESHOLD_SQUARED);
    let mut count = 0;
    for &(reference_real, reference_imaginary) in
        reference_orbit.iter().take(max_iterations as usize)
    {
        let reference_magnitude_squared = reference_real
            .multiply(reference_real)
            .add(reference_imaginary.multiply(reference_imaginary));
        let delta_magnitude_squared = delta_real
            .multiply(delta_real)
            .add(delta_imaginary.multiply(delta_imaginary));
        if delta_magnitude_squared.is_finite()
            && reference_magnitude_squared.is_finite()
            && delta_magnitude_squared
                .greater_than(reference_magnitude_squared.multiply(glitch_threshold))
        {
            return (
                direct_iterations(spec, offset_real, offset_imaginary, max_iterations),
                true,
            );
        }

        let z_real = reference_real.add(delta_real);
        let z_imaginary = reference_imaginary.add(delta_imaginary);
        let magnitude_squared = z_real
            .multiply(z_real)
            .add(z_imaginary.multiply(z_imaginary));
        if !z_real.is_finite()
            || !z_imaginary.is_finite()
            || !magnitude_squared.is_finite()
            || magnitude_squared.exceeds_four()
        {
            break;
        }

        // delta_z' = 2 * reference_z * delta_z + delta_z^2 + delta_c.
        let real_cross = reference_real
            .multiply(delta_real)
            .subtract(reference_imaginary.multiply(delta_imaginary));
        let imaginary_cross = reference_real
            .multiply(delta_imaginary)
            .add(reference_imaginary.multiply(delta_real));
        let delta_product = delta_real.multiply(delta_imaginary);
        let next_delta_real = real_cross
            .add(real_cross)
            .add(delta_real.multiply(delta_real))
            .subtract(delta_imaginary.multiply(delta_imaginary))
            .add(delta_c_real);
        let next_delta_imaginary = imaginary_cross
            .add(imaginary_cross)
            .add(delta_product)
            .add(delta_product)
            .add(delta_c_imaginary);
        delta_real = next_delta_real;
        delta_imaginary = next_delta_imaginary;
        count += 1;
    }
    (count, false)
}

fn direct_iterations(
    spec: CalculationSpec,
    offset_real: DoubleDouble,
    offset_imaginary: DoubleDouble,
    max_iterations: u32,
) -> u32 {
    let (mut z_real, mut z_imaginary, c_real, c_imaginary) = match spec.kind {
        FractalKind::Mandelbrot => (
            DoubleDouble::from_f64(0.0),
            DoubleDouble::from_f64(0.0),
            DoubleDouble::from_parts(spec.view.center_x, spec.view.center_x_low).add(offset_real),
            DoubleDouble::from_parts(spec.view.center_y, spec.view.center_y_low)
                .add(offset_imaginary),
        ),
        FractalKind::Julia => (
            DoubleDouble::from_parts(spec.view.center_x, spec.view.center_x_low).add(offset_real),
            DoubleDouble::from_parts(spec.view.center_y, spec.view.center_y_low)
                .add(offset_imaginary),
            DoubleDouble::from_f64(spec.julia_constant.0),
            DoubleDouble::from_f64(spec.julia_constant.1),
        ),
    };
    let mut count = 0;
    while count < max_iterations {
        let magnitude_squared = z_real
            .multiply(z_real)
            .add(z_imaginary.multiply(z_imaginary));
        if !magnitude_squared.is_finite() || magnitude_squared.exceeds_four() {
            break;
        }
        let real_squared = z_real.multiply(z_real);
        let imaginary_squared = z_imaginary.multiply(z_imaginary);
        let product = z_real.multiply(z_imaginary);
        z_imaginary = product.add(product).add(c_imaginary);
        z_real = real_squared.subtract(imaginary_squared).add(c_real);
        count += 1;
    }
    count
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct DoubleDouble {
    high: f64,
    low: f64,
}

impl DoubleDouble {
    fn from_f64(value: f64) -> Self {
        Self {
            high: value,
            low: 0.0,
        }
    }

    fn from_parts(high: f64, low: f64) -> Self {
        Self { high, low }
    }

    fn add(self, other: Self) -> Self {
        let (sum, error) = two_sum(self.high, other.high);
        let (high, low) = two_sum(sum, error + self.low + other.low);
        Self { high, low }
    }

    fn subtract(self, other: Self) -> Self {
        self.add(Self {
            high: -other.high,
            low: -other.low,
        })
    }

    fn multiply(self, other: Self) -> Self {
        let product = self.high * other.high;
        let error = self.high.mul_add(other.high, -product)
            + self.high * other.low
            + self.low * other.high
            + self.low * other.low;
        let (high, low) = two_sum(product, error);
        Self { high, low }
    }

    fn is_finite(self) -> bool {
        self.high.is_finite() && self.low.is_finite()
    }

    fn exceeds_four(self) -> bool {
        self.high > 4.0 || (self.high == 4.0 && self.low > 0.0)
    }

    fn greater_than(self, other: Self) -> bool {
        self.high > other.high || (self.high == other.high && self.low > other.low)
    }
}

fn two_sum(left: f64, right: f64) -> (f64, f64) {
    let sum = left + right;
    let virtual_right = sum - left;
    let error = (left - (sum - virtual_right)) + (right - virtual_right);
    (sum, error)
}

fn pixel_offset(pixel: usize, dimension: usize, scale: f64) -> f64 {
    (pixel as f64 - dimension as f64 / 2.0) * scale
}

pub(crate) fn direct_pixel_iterations(
    spec: CalculationSpec,
    x: usize,
    y: usize,
    max_iterations: u32,
) -> u32 {
    direct_iterations(
        spec,
        DoubleDouble::from_f64(pixel_offset(x, spec.image_size[0], spec.view.scale)),
        DoubleDouble::from_f64(pixel_offset(y, spec.image_size[1], spec.view.scale)),
        max_iterations,
    )
}

#[cfg(test)]
mod tests {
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
}
