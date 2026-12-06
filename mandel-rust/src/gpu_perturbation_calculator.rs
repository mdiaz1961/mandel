//! Calculador GPU que evalua pixeles mediante perturbaciones f64.

use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc, OnceLock,
};

use rayon::prelude::*;
use wgpu::util::DeviceExt;

use crate::{
    calculator::CalculationSpec, fractal_view::FractalKind, gpu_calculator::block_on,
    perturbation_calculator::PerturbationCalculator,
};

const WORKGROUP_SIZE: u32 = 16;
const CPU_RECOMPUTE: u32 = u32::MAX;

const SHADER: &str = r#"
struct Params {
    width: u32,
    height: u32,
    center_x: f64,
    center_y: f64,
    scale: f64,
    julia_real: f64,
    julia_imaginary: f64,
    julia_enabled: u32,
    max_iterations: u32,
    padding_0: u32,
    padding_1: u32,
    padding_2: u32,
    padding_3: u32,
    padding_4: u32,
    padding_5: u32,
    padding_6: u32,
    padding_7: u32,
    padding_8: u32,
    padding_9: u32,
};

struct DoubleDouble {
    high: f64,
    low: f64,
};

@group(0) @binding(0)
var<uniform> params: Params;

@group(0) @binding(1)
var<storage, read> reference_orbit: array<vec4<f64>>;

@group(0) @binding(2)
var<storage, read_write> iterations: array<u32>;

fn two_sum(left: f64, right: f64) -> vec2<f64> {
    let sum = left + right;
    let virtual_right = sum - left;
    let error = (left - (sum - virtual_right)) + (right - virtual_right);
    return vec2<f64>(sum, error);
}

fn dd_from_f64(value: f64) -> DoubleDouble {
    return DoubleDouble(value, 0.0);
}

fn dd_add(left: DoubleDouble, right: DoubleDouble) -> DoubleDouble {
    let sum = two_sum(left.high, right.high);
    let result = two_sum(sum.x, sum.y + left.low + right.low);
    return DoubleDouble(result.x, result.y);
}

fn dd_negate(value: DoubleDouble) -> DoubleDouble {
    return DoubleDouble(-value.high, -value.low);
}

fn dd_subtract(left: DoubleDouble, right: DoubleDouble) -> DoubleDouble {
    return dd_add(left, dd_negate(right));
}

fn dd_multiply(left: DoubleDouble, right: DoubleDouble) -> DoubleDouble {
    let product = left.high * right.high;
    let error = fma(left.high, right.high, -product)
        + left.high * right.low
        + left.low * right.high
        + left.low * right.low;
    let result = two_sum(product, error);
    return DoubleDouble(result.x, result.y);
}

fn dd_magnitude_squared(real: DoubleDouble, imaginary: DoubleDouble) -> DoubleDouble {
    return dd_add(dd_multiply(real, real), dd_multiply(imaginary, imaginary));
}

fn dd_is_nan(value: DoubleDouble) -> bool {
    return value.high != value.high || value.low != value.low;
}

fn dd_exceeds_four(value: DoubleDouble) -> bool {
    return dd_is_nan(value)
        || value.high > 4.0
        || (value.high == 4.0 && value.low > 0.0);
}

fn dd_greater(left: DoubleDouble, right: DoubleDouble) -> bool {
    return left.high > right.high
        || (left.high == right.high && left.low > right.low);
}

@compute @workgroup_size(16, 16)
fn calculate(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= params.width || id.y >= params.height) {
        return;
    }

    let index = id.y * params.width + id.x;
    let offset_real = (f64(id.x) - f64(params.width) * 0.5) * params.scale;
    let offset_imaginary = (f64(id.y) - f64(params.height) * 0.5) * params.scale;

    var delta_real = dd_from_f64(0.0);
    var delta_imaginary = dd_from_f64(0.0);
    var delta_c_real = dd_from_f64(offset_real);
    var delta_c_imaginary = dd_from_f64(offset_imaginary);
    if (params.julia_enabled != 0u) {
        delta_real = dd_from_f64(offset_real);
        delta_imaginary = dd_from_f64(offset_imaginary);
        delta_c_real = dd_from_f64(0.0);
        delta_c_imaginary = dd_from_f64(0.0);
    }

    let glitch_threshold = dd_from_f64(1e-12);
    for (var count = 0u; count < params.max_iterations; count += 1u) {
        let reference_values = reference_orbit[count];
        let reference_real = DoubleDouble(reference_values.x, reference_values.y);
        let reference_imaginary = DoubleDouble(reference_values.z, reference_values.w);
        let reference_magnitude =
            dd_magnitude_squared(reference_real, reference_imaginary);
        let delta_magnitude = dd_magnitude_squared(delta_real, delta_imaginary);

        if (dd_exceeds_four(reference_magnitude)
            || dd_is_nan(delta_magnitude)
            || dd_greater(delta_magnitude, dd_multiply(reference_magnitude, glitch_threshold))) {
            iterations[index] = 0xffffffffu;
            return;
        }

        let z_real = dd_add(reference_real, delta_real);
        let z_imaginary = dd_add(reference_imaginary, delta_imaginary);
        let magnitude_squared = dd_magnitude_squared(z_real, z_imaginary);
        if (dd_is_nan(magnitude_squared)) {
            iterations[index] = 0xffffffffu;
            return;
        }
        if (dd_exceeds_four(magnitude_squared)) {
            iterations[index] = count;
            return;
        }

        let real_cross = dd_subtract(
            dd_multiply(reference_real, delta_real),
            dd_multiply(reference_imaginary, delta_imaginary),
        );
        let imaginary_cross = dd_add(
            dd_multiply(reference_real, delta_imaginary),
            dd_multiply(reference_imaginary, delta_real),
        );
        let delta_product = dd_multiply(delta_real, delta_imaginary);
        delta_real = dd_add(
            dd_add(
                dd_add(real_cross, real_cross),
                dd_subtract(
                    dd_multiply(delta_real, delta_real),
                    dd_multiply(delta_imaginary, delta_imaginary),
                ),
            ),
            delta_c_real,
        );
        delta_imaginary = dd_add(
            dd_add(dd_add(imaginary_cross, imaginary_cross), delta_product),
            dd_add(delta_product, delta_c_imaginary),
        );
    }

    iterations[index] = params.max_iterations;
}
"#;

/// Recursos persistentes del shader de perturbacion.
pub(crate) struct GpuPerturbationCalculator {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    adapter_name: String,
}

impl GpuPerturbationCalculator {
    fn new() -> Result<Self, String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..Default::default()
        });
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok_or_else(|| "no se encontro un adaptador Vulkan para GPU perturbacion".to_owned())?;

        if !adapter.features().contains(wgpu::Features::SHADER_F64) {
            return Err(format!(
                "el adaptador Vulkan '{}' no ofrece SHADER_F64",
                adapter.get_info().name
            ));
        }

        let adapter_name = adapter.get_info().name;
        let descriptor = wgpu::DeviceDescriptor {
            required_features: wgpu::Features::SHADER_F64,
            ..Default::default()
        };
        let (device, queue) = block_on(adapter.request_device(&descriptor, None))
            .map_err(|error| format!("no se pudo crear el device GPU perturbacion: {error}"))?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fractal-perturbation-shader-f64"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("fractal-perturbation-pipeline-f64"),
            layout: None,
            module: &shader,
            entry_point: Some("calculate"),
            compilation_options: Default::default(),
            cache: None,
        });

        Ok(Self {
            device,
            queue,
            pipeline,
            adapter_name,
        })
    }

    pub(crate) fn compute(
        &self,
        spec: CalculationSpec,
        max_iterations: u32,
        generation: &AtomicU64,
        expected_generation: u64,
    ) -> Result<Option<Vec<u32>>, String> {
        let [width, height] = spec.image_size;
        if width == 0 || height == 0 {
            return Err("el tamano de imagen no puede ser cero".to_owned());
        }
        let calculator = PerturbationCalculator::new(max_iterations)?;
        let Some(reference_orbit) =
            calculator.reference_orbit_for_gpu(spec, generation, expected_generation)
        else {
            return Ok(None);
        };
        if generation.load(Ordering::Relaxed) != expected_generation {
            return Ok(None);
        }

        let width_u32 = u32::try_from(width).map_err(|_| "ancho de imagen invalido".to_owned())?;
        let height_u32 = u32::try_from(height).map_err(|_| "alto de imagen invalido".to_owned())?;
        let pixel_count = (width as u64)
            .checked_mul(height as u64)
            .ok_or_else(|| "tamano de imagen fuera de rango".to_owned())?;
        let output_size = pixel_count
            .checked_mul(std::mem::size_of::<u32>() as u64)
            .ok_or_else(|| "buffer de iteraciones fuera de rango".to_owned())?;
        let reference_size = (reference_orbit.len() as u64)
            .checked_mul(4 * std::mem::size_of::<f64>() as u64)
            .ok_or_else(|| "buffer de orbita de referencia fuera de rango".to_owned())?;
        let limits = self.device.limits();
        for (size, name) in [
            (output_size, "iteraciones"),
            (reference_size, "orbita de referencia"),
        ] {
            if size > limits.max_buffer_size
                || size > u64::from(limits.max_storage_buffer_binding_size)
            {
                return Err(format!(
                    "el buffer de {name} excede el limite de memoria del adaptador"
                ));
            }
        }

        let mut reference_bytes = Vec::with_capacity(reference_size as usize);
        for [real_high, real_low, imaginary_high, imaginary_low] in reference_orbit {
            push_f64(&mut reference_bytes, real_high);
            push_f64(&mut reference_bytes, real_low);
            push_f64(&mut reference_bytes, imaginary_high);
            push_f64(&mut reference_bytes, imaginary_low);
        }
        let reference_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("fractal-reference-orbit"),
                contents: &reference_bytes,
                usage: wgpu::BufferUsages::STORAGE,
            });

        let mut params_bytes = Vec::with_capacity(96);
        push_u32(&mut params_bytes, width_u32);
        push_u32(&mut params_bytes, height_u32);
        push_f64(&mut params_bytes, spec.view.center_x);
        push_f64(&mut params_bytes, spec.view.center_y);
        push_f64(&mut params_bytes, spec.view.scale);
        push_f64(&mut params_bytes, spec.julia_constant.0);
        push_f64(&mut params_bytes, spec.julia_constant.1);
        push_u32(
            &mut params_bytes,
            u32::from(spec.kind == FractalKind::Julia),
        );
        push_u32(&mut params_bytes, max_iterations);
        for _ in 0..10 {
            push_u32(&mut params_bytes, 0);
        }
        let params_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("fractal-perturbation-parameters"),
                contents: &params_bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let output_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fractal-perturbation-iterations"),
            size: output_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fractal-perturbation-readback"),
            size: output_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fractal-perturbation-bind-group"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: reference_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: output_buffer.as_entire_binding(),
                },
            ],
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("fractal-perturbation-encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("fractal-perturbation-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(
                width_u32.div_ceil(WORKGROUP_SIZE),
                height_u32.div_ceil(WORKGROUP_SIZE),
                1,
            );
        }
        encoder.copy_buffer_to_buffer(&output_buffer, 0, &readback_buffer, 0, output_size);
        self.queue.submit(Some(encoder.finish()));

        let slice = readback_buffer.slice(..);
        let (sender, receiver) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        self.device.poll(wgpu::Maintain::Wait);
        receiver
            .recv()
            .map_err(|error| format!("no se recibio el resultado GPU perturbacion: {error}"))?
            .map_err(|error| format!("no se pudo leer el buffer GPU perturbacion: {error}"))?;

        let mapped = slice.get_mapped_range();
        let (iteration_bytes, _) = mapped.as_chunks::<4>();
        let mut iterations: Vec<u32> = iteration_bytes
            .iter()
            .map(|bytes| u32::from_le_bytes(*bytes))
            .collect();
        drop(mapped);
        readback_buffer.unmap();

        if generation.load(Ordering::Relaxed) != expected_generation {
            return Ok(None);
        }

        iterations
            .par_iter_mut()
            .enumerate()
            .for_each(|(index, count)| {
                if generation.load(Ordering::Relaxed) == expected_generation
                    && *count == CPU_RECOMPUTE
                {
                    *count = crate::perturbation_calculator::direct_pixel_iterations(
                        spec,
                        index % width,
                        index / width,
                        max_iterations,
                    );
                }
            });

        Ok((generation.load(Ordering::Relaxed) == expected_generation).then_some(iterations))
    }
}

fn push_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn push_f64(bytes: &mut Vec<u8>, value: f64) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

pub(crate) fn gpu_perturbation_calculator(
) -> Result<&'static GpuPerturbationCalculator, &'static str> {
    static CALCULATOR: OnceLock<Result<GpuPerturbationCalculator, String>> = OnceLock::new();
    match CALCULATOR.get_or_init(GpuPerturbationCalculator::new) {
        Ok(calculator) => Ok(calculator),
        Err(error) => Err(error.as_str()),
    }
}

pub(crate) fn adapter_name(calculator: &GpuPerturbationCalculator) -> &str {
    &calculator.adapter_name
}

#[cfg(test)]
mod tests {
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
}
