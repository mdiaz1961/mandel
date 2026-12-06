//! Calculador que reparte filas de una imagen entre GPU f64 y CPU.

use std::sync::atomic::AtomicU64;

use crate::{
    calculator::{CalculationSpec, CpuCalculator},
    gpu_calculator_f64::GpuCalculatorF64,
};

/// Porcentaje GPU predeterminado para cada render hibrido.
pub(crate) const DEFAULT_GPU_PERCENTAGE: u8 = 60;

/// Calculador que ejecuta una fraccion de las filas en GPU y el resto en CPU.
pub(crate) struct HybridCalculator {
    gpu_percentage: u8,
}

impl Default for HybridCalculator {
    fn default() -> Self {
        Self::new(DEFAULT_GPU_PERCENTAGE).expect("el porcentaje GPU predeterminado es valido")
    }
}

impl HybridCalculator {
    /// Crea un reparto con el porcentaje GPU indicado, entre 0 y 100 inclusive.
    pub(crate) fn new(gpu_percentage: u8) -> Result<Self, String> {
        if gpu_percentage > 100 {
            return Err("el porcentaje GPU debe estar entre 0 y 100".to_owned());
        }
        Ok(Self { gpu_percentage })
    }

    /// Devuelve la fraccion del trabajo asignada a GPU.
    pub(crate) fn gpu_percentage(&self) -> u8 {
        self.gpu_percentage
    }

    /// Calcula la imagen completa y combina las filas de ambos motores.
    ///
    /// La GPU recibe las filas superiores y la CPU las restantes. Ambos
    /// segmentos se calculan simultaneamente en hilos independientes.
    pub(crate) fn compute(
        &self,
        gpu: &GpuCalculatorF64,
        spec: CalculationSpec,
        max_iterations: u32,
        generation: &AtomicU64,
        expected_generation: u64,
    ) -> Result<Option<Vec<u32>>, String> {
        let [width, height] = spec.image_size;
        if width == 0 || height == 0 {
            return Err("el tamano de imagen no puede ser cero".to_owned());
        }
        let gpu_rows = rows_for_percentage(height, self.gpu_percentage);
        let cpu_rows = height - gpu_rows;

        let (gpu_result, cpu_result) = std::thread::scope(|scope| {
            let gpu_task = scope.spawn(|| gpu.compute_rows(spec, 0, gpu_rows, max_iterations));
            let cpu_result = CpuCalculator.compute_rows(
                spec,
                gpu_rows,
                cpu_rows,
                max_iterations,
                generation,
                expected_generation,
            );
            let gpu_result = gpu_task
                .join()
                .map_err(|_| "el worker GPU hibrido termino con panic".to_owned())?;
            Ok::<_, String>((gpu_result, cpu_result))
        })?;

        let gpu_result = gpu_result?;
        let Some(cpu_result) = cpu_result? else {
            return Ok(None);
        };
        let total_pixels = width
            .checked_mul(height)
            .ok_or_else(|| "tamano de imagen hibrida fuera de rango".to_owned())?;
        let mut iterations = Vec::with_capacity(total_pixels);
        iterations.extend(gpu_result);
        iterations.extend(cpu_result);
        Ok(Some(iterations))
    }
}

fn rows_for_percentage(height: usize, gpu_percentage: u8) -> usize {
    let percentage = usize::from(gpu_percentage);
    let whole_hundreds = height / 100;
    let remainder = height % 100;
    whole_hundreds * percentage + (remainder * percentage + 50) / 100
}

#[cfg(test)]
#[path = "tests/hybrid_calculator.rs"]
mod tests;
