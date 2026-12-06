//! Algoritmo de iteracion de escape para Mandelbrot y Julia.

use std::sync::atomic::{AtomicU64, Ordering};

use rayon::prelude::*;

use crate::{fractal_view::FractalKind, view_state::ViewState};

/// Maximo predeterminado de iteraciones por pixel.
pub(crate) const MAX_ITERATIONS: u32 = 500;

/// Motor seleccionado para el calculo de los pixeles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CalculatorBackend {
    /// Calcula en la CPU usando Rayon.
    Cpu,
    /// Calcula con el shader GPU f32, con fallback CPU para zoom profundo.
    Gpu,
    /// Solicita un shader GPU f64 y cae solo a CPU f64 si no esta disponible.
    Gpu64,
    /// Calcula perturbaciones en un shader GPU f64.
    GpuPerturbation,
    /// Reparte filas entre el calculador GPU f64 y el calculador CPU.
    Hybrid,
    /// Calcula Mandelbrot y Julia por perturbacion en la CPU.
    Perturbation,
}

impl CalculatorBackend {
    /// Etiqueta corta para mostrar en la interfaz.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Gpu => "GPU f32",
            Self::Gpu64 => "GPU f64",
            Self::GpuPerturbation => "GPU perturbacion",
            Self::Hybrid => "Hibrido",
            Self::Perturbation => "Perturbacion (CPU)",
        }
    }
}

/// Calculador CPU que puede resolver una seccion contigua de filas de la imagen.
pub(crate) struct CpuCalculator;

/// Datos compartidos que definen una imagen de fractal que se va a calcular.
#[derive(Clone, Copy)]
pub(crate) struct CalculationSpec {
    pub(crate) kind: FractalKind,
    pub(crate) image_size: [usize; 2],
    pub(crate) view: ViewState,
    pub(crate) julia_constant: (f64, f64),
}

impl CpuCalculator {
    /// Calcula `row_count` filas empezando en `first_row` de la imagen completa.
    pub(crate) fn compute_rows(
        &self,
        spec: CalculationSpec,
        first_row: usize,
        row_count: usize,
        max_iterations: u32,
        generation: &AtomicU64,
        expected_generation: u64,
    ) -> Result<Option<Vec<u32>>, String> {
        let [width, height] = spec.image_size;
        let end_row = first_row
            .checked_add(row_count)
            .ok_or_else(|| "rango de filas fuera de rango".to_owned())?;
        if width == 0 || end_row > height {
            return Err("rango de filas invalido para la imagen".to_owned());
        }
        let capacity = width
            .checked_mul(row_count)
            .ok_or_else(|| "tamano de seccion CPU fuera de rango".to_owned())?;
        let mut iterations = vec![0_u32; capacity];
        iterations
            .par_chunks_mut(width)
            .enumerate()
            .for_each(|(local_y, row)| {
                if generation.load(Ordering::Relaxed) != expected_generation {
                    return;
                }
                let y = first_row + local_y;
                let imaginary = spec.view.center_y
                    + spec.view.center_y_low
                    + (y as f64 - height as f64 / 2.0) * spec.view.scale;
                for (x, pixel) in row.iter_mut().enumerate() {
                    let real = spec.view.center_x
                        + spec.view.center_x_low
                        + (x as f64 - width as f64 / 2.0) * spec.view.scale;
                    *pixel = match spec.kind {
                        FractalKind::Mandelbrot => {
                            escape_iterations(0.0, 0.0, real, imaginary, max_iterations)
                        }
                        FractalKind::Julia => escape_iterations(
                            real,
                            imaginary,
                            spec.julia_constant.0,
                            spec.julia_constant.1,
                            max_iterations,
                        ),
                    };
                }
            });
        Ok((generation.load(Ordering::Relaxed) == expected_generation).then_some(iterations))
    }
}

/// Cuenta las iteraciones de `z = z² + c` hasta que `z` escapa del radio 2.
///
/// Para Mandelbrot se inicia `z` en cero y `c` es el punto de la imagen.
/// Para Julia se inicia `z` en el punto de la imagen y `c` es la constante
/// elegida por el usuario.
pub(crate) fn escape_iterations(
    mut z_real: f64,
    mut z_imaginary: f64,
    c_real: f64,
    c_imaginary: f64,
    max_iterations: u32,
) -> u32 {
    let mut iteration = 0;
    while iteration < max_iterations {
        let real_squared = z_real * z_real;
        let imaginary_squared = z_imaginary * z_imaginary;
        if real_squared + imaginary_squared > 4.0 {
            return iteration;
        }
        z_imaginary = 2.0 * z_real * z_imaginary + c_imaginary;
        z_real = real_squared - imaginary_squared + c_real;
        iteration += 1;
    }
    max_iterations
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_inside_the_set_reach_the_iteration_limit() {
        assert_eq!(
            escape_iterations(0.0, 0.0, -0.5, 0.0, MAX_ITERATIONS),
            MAX_ITERATIONS
        );
    }

    #[test]
    fn points_outside_the_set_escape_before_the_limit() {
        assert!(escape_iterations(0.0, 0.0, 2.0, 0.0, MAX_ITERATIONS) < MAX_ITERATIONS);
    }

    #[test]
    fn escape_iterations_respects_custom_limit() {
        assert_eq!(escape_iterations(0.0, 0.0, -0.5, 0.0, 37), 37);
    }
}
