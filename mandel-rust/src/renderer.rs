//! Renderizado paralelo y cancelable de imagenes de Mandelbrot y Julia.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::{
    calculator::{CalculationSpec, CalculatorBackend, CpuCalculator},
    fractal_view::FractalKind,
    gpu_calculator::{adapter_name, gpu_calculator},
    gpu_calculator_f64::{adapter_name as adapter_name_f64, gpu_calculator_f64},
    gpu_perturbation_calculator::{
        adapter_name as perturbation_adapter_name, gpu_perturbation_calculator,
    },
    hybrid_calculator::HybridCalculator,
    palette::Palette,
    perturbation_calculator::PerturbationCalculator,
    view_state::ViewState,
};

/// Imagen calculada por el worker, lista para convertirse en textura de egui.
pub(crate) struct RenderResult {
    /// Vista a la que corresponde el resultado.
    pub(crate) kind: FractalKind,
    /// Version usada para descartar resultados antiguos.
    pub(crate) generation: u64,
    /// Dimensiones de la imagen en pixeles.
    pub(crate) size: [usize; 2],
    /// Transformacion del plano complejo usada en el calculo.
    pub(crate) view: ViewState,
    /// Pixeles RGB empaquetados por filas.
    pub(crate) pixels: Vec<u8>,
    /// Indica que esta imagen se calculo durante una animacion.
    pub(crate) animation_frame: bool,
    /// Desplazamiento de arrastre ya incorporado en esta imagen.
    pub(crate) pan_preview_offset: [f32; 2],
    /// Motor usado realmente, incluyendo cualquier fallback.
    pub(crate) backend_status: String,
    /// Error del render, si el trabajo no produjo una imagen.
    pub(crate) error: Option<String>,
}

/// Parametros inmutables de un trabajo de render.
pub(crate) struct RenderRequest {
    pub(crate) kind: FractalKind,
    pub(crate) size: [usize; 2],
    pub(crate) view: ViewState,
    pub(crate) julia_constant: (f64, f64),
    pub(crate) palette: Palette,
    pub(crate) backend: CalculatorBackend,
    pub(crate) max_iterations: u32,
    pub(crate) cancellation: std::sync::Arc<AtomicU64>,
    pub(crate) expected_generation: u64,
}

/// Calcula todos los pixeles; devuelve `None` si el trabajo fue cancelado.
///
/// Las filas se distribuyen en el pool de Rayon. Cada fila comprueba el numero
/// de generacion compartido para interrumpir pronto un render reemplazado.
pub(crate) fn render_pixels(request: RenderRequest) -> Result<Option<(Vec<u8>, String)>, String> {
    let RenderRequest {
        kind,
        size,
        view,
        julia_constant,
        palette,
        backend,
        max_iterations,
        cancellation,
        expected_generation,
    } = request;
    let generation = &cancellation;
    if size[0] == 0 || size[1] == 0 {
        return Err("el tamano de imagen no puede ser cero".to_owned());
    }
    let spec = CalculationSpec {
        kind,
        image_size: size,
        view,
        julia_constant,
    };
    let rendered = match backend {
        CalculatorBackend::Cpu => cpu_result(
            spec,
            max_iterations,
            generation,
            expected_generation,
            "CPU (Rayon)".to_owned(),
        )?,
        CalculatorBackend::Gpu => match gpu_calculator() {
            Ok(calculator) => {
                match calculator.compute(kind, size, view, julia_constant, max_iterations) {
                    Ok(iterations) => {
                        Some((iterations, format!("GPU ({})", adapter_name(calculator))))
                    }
                    Err(reason) => cpu_result(
                        spec,
                        max_iterations,
                        generation,
                        expected_generation,
                        format!("CPU fallback: {reason}"),
                    )?,
                }
            }
            Err(reason) => cpu_result(
                spec,
                max_iterations,
                generation,
                expected_generation,
                format!("CPU fallback: {reason}"),
            )?,
        },
        CalculatorBackend::Gpu64 => match gpu_calculator_f64() {
            Ok(calculator) => {
                match calculator.compute(kind, size, view, julia_constant, max_iterations) {
                    Ok(iterations) => Some((
                        iterations,
                        format!("GPU f64 ({})", adapter_name_f64(calculator)),
                    )),
                    Err(reason) => cpu_result(
                        spec,
                        max_iterations,
                        generation,
                        expected_generation,
                        format!("CPU f64 fallback: {reason}"),
                    )?,
                }
            }
            Err(reason) => cpu_result(
                spec,
                max_iterations,
                generation,
                expected_generation,
                format!("CPU f64 fallback: {reason}"),
            )?,
        },
        CalculatorBackend::GpuPerturbation => match gpu_perturbation_calculator() {
            Ok(calculator) => {
                match calculator.compute(spec, max_iterations, generation, expected_generation) {
                    Ok(Some(iterations)) => Some((
                        iterations,
                        format!(
                            "GPU perturbacion f64 ({})",
                            perturbation_adapter_name(calculator)
                        ),
                    )),
                    Ok(None) => None,
                    Err(reason) => cpu_perturbation_result(
                        spec,
                        max_iterations,
                        generation,
                        expected_generation,
                        format!("CPU perturbacion fallback: {reason}"),
                    )?,
                }
            }
            Err(reason) => cpu_perturbation_result(
                spec,
                max_iterations,
                generation,
                expected_generation,
                format!("CPU perturbacion fallback: {reason}"),
            )?,
        },
        CalculatorBackend::Hybrid => {
            let hybrid = HybridCalculator::default();
            match gpu_calculator_f64() {
                Ok(calculator) => {
                    match hybrid.compute(
                        calculator,
                        spec,
                        max_iterations,
                        generation,
                        expected_generation,
                    ) {
                        Ok(Some(iterations)) => Some((
                            iterations,
                            format!(
                                "Hibrido ({}% GPU f64: {}, {}% CPU)",
                                hybrid.gpu_percentage(),
                                adapter_name_f64(calculator),
                                100 - hybrid.gpu_percentage()
                            ),
                        )),
                        Ok(None) => None,
                        Err(reason) => cpu_result(
                            spec,
                            max_iterations,
                            generation,
                            expected_generation,
                            format!("CPU f64 fallback del hibrido: {reason}"),
                        )?,
                    }
                }
                Err(reason) => cpu_result(
                    spec,
                    max_iterations,
                    generation,
                    expected_generation,
                    format!("CPU f64 fallback del hibrido: {reason}"),
                )?,
            }
        }
        CalculatorBackend::Perturbation => {
            let calculator = PerturbationCalculator::new(max_iterations)?;
            match calculator.compute(spec, generation, expected_generation)? {
                Some(iterations) => Some((
                    iterations,
                    format!("CPU perturbacion ({max_iterations} iteraciones)"),
                )),
                None => None,
            }
        }
    };
    let Some((iterations, status)) = rendered else {
        return Ok(None);
    };

    if generation.load(Ordering::Relaxed) != expected_generation {
        return Ok(None);
    }
    let pixels = iterations
        .into_iter()
        .flat_map(|count| palette.color(count, max_iterations))
        .collect();
    Ok(Some((pixels, status)))
}

fn cpu_result(
    spec: CalculationSpec,
    max_iterations: u32,
    generation: &AtomicU64,
    expected_generation: u64,
    status: String,
) -> Result<Option<(Vec<u32>, String)>, String> {
    let Some(iterations) = render_cpu(spec, max_iterations, generation, expected_generation)?
    else {
        return Ok(None);
    };
    Ok(Some((iterations, status)))
}

fn cpu_perturbation_result(
    spec: CalculationSpec,
    max_iterations: u32,
    generation: &AtomicU64,
    expected_generation: u64,
    status: String,
) -> Result<Option<(Vec<u32>, String)>, String> {
    let calculator = PerturbationCalculator::new(max_iterations)?;
    let Some(iterations) = calculator.compute(spec, generation, expected_generation)? else {
        return Ok(None);
    };
    Ok(Some((iterations, status)))
}

fn render_cpu(
    spec: CalculationSpec,
    max_iterations: u32,
    generation: &AtomicU64,
    expected_generation: u64,
) -> Result<Option<Vec<u32>>, String> {
    CpuCalculator.compute_rows(
        spec,
        0,
        spec.image_size[1],
        max_iterations,
        generation,
        expected_generation,
    )
}

#[cfg(test)]
#[path = "tests/renderer.rs"]
mod tests;
