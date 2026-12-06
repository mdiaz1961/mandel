//! Calculador GPU que exige aritmetica f64 en el shader.
//!
//! wgpu solo expone `SHADER_F64` en Vulkan y el adaptador debe anunciar esa
//! capacidad. Si no se cumple cualquiera de las condiciones, la inicializacion
//! falla para que el selector de motor pueda usar el calculador CPU f64.

use std::sync::{mpsc, OnceLock};

use wgpu::util::DeviceExt;

use crate::{
    calculator::CalculationSpec, fractal_view::FractalKind, gpu_calculator::block_on,
    view_state::ViewState,
};

const WORKGROUP_SIZE: u32 = 16;

const SHADER_F64: &str = r#"
struct Params {
    width: u32,
    height: u32,
    first_row: u32,
    region_height: u32,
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
};

@group(0) @binding(0)
var<uniform> params: Params;

@group(0) @binding(1)
var<storage, read_write> iterations: array<u32>;

@compute @workgroup_size(16, 16)
fn calculate(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= params.width || id.y >= params.region_height) {
        return;
    }

    let index = id.y * params.width + id.x;
    let global_y = params.first_row + id.y;
    let real = params.center_x
        + (f64(id.x) - f64(params.width) * 0.5) * params.scale;
    let imaginary = params.center_y
        + (f64(global_y) - f64(params.height) * 0.5) * params.scale;

    var z_real: f64 = 0.0;
    var z_imaginary: f64 = 0.0;
    var c_real = real;
    var c_imaginary = imaginary;
    if (params.julia_enabled != 0u) {
        z_real = real;
        z_imaginary = imaginary;
        c_real = params.julia_real;
        c_imaginary = params.julia_imaginary;
    }

    var count = 0u;
    loop {
        if (count >= params.max_iterations) {
            break;
        }
        let real_squared = z_real * z_real;
        let imaginary_squared = z_imaginary * z_imaginary;
        if (real_squared + imaginary_squared > 4.0) {
            break;
        }
        z_imaginary = 2.0 * z_real * z_imaginary + c_imaginary;
        z_real = real_squared - imaginary_squared + c_real;
        count += 1u;
    }
    iterations[index] = count;
}
"#;

/// Recursos persistentes del shader de doble precision.
pub(crate) struct GpuCalculatorF64 {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    adapter_name: String,
}

impl GpuCalculatorF64 {
    /// Busca especificamente un adaptador Vulkan con soporte de shader f64.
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
        .ok_or_else(|| "no se encontro un adaptador Vulkan para GPU f64".to_owned())?;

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
            .map_err(|error| format!("no se pudo crear el device Vulkan f64: {error}"))?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fractal-compute-shader-f64"),
            source: wgpu::ShaderSource::Wgsl(SHADER_F64.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("fractal-compute-pipeline-f64"),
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

    /// Calcula las iteraciones de todos los pixeles usando exclusivamente f64.
    pub(crate) fn compute(
        &self,
        kind: FractalKind,
        size: [usize; 2],
        view: ViewState,
        julia_constant: (f64, f64),
        max_iterations: u32,
    ) -> Result<Vec<u32>, String> {
        self.compute_rows(
            CalculationSpec {
                kind,
                image_size: size,
                view,
                julia_constant,
            },
            0,
            size[1],
            max_iterations,
        )
    }

    /// Calcula un bloque de filas manteniendo coordenadas de la imagen global.
    pub(crate) fn compute_rows(
        &self,
        spec: CalculationSpec,
        first_row: usize,
        row_count: usize,
        max_iterations: u32,
    ) -> Result<Vec<u32>, String> {
        let [width, height] = spec.image_size;
        if width == 0 || height == 0 {
            return Err("el tamano de imagen no puede ser cero".to_owned());
        }
        let end_row = first_row
            .checked_add(row_count)
            .ok_or_else(|| "rango de filas fuera de rango".to_owned())?;
        if end_row > height {
            return Err("rango de filas invalido para la imagen".to_owned());
        }
        if row_count == 0 {
            return Ok(Vec::new());
        }
        let width = u32::try_from(width).map_err(|_| "ancho de imagen invalido".to_owned())?;
        let height = u32::try_from(height).map_err(|_| "alto de imagen invalido".to_owned())?;
        let first_row = u32::try_from(first_row).map_err(|_| "fila inicial invalida".to_owned())?;
        let region_height =
            u32::try_from(row_count).map_err(|_| "alto de seccion invalido".to_owned())?;
        let pixel_count = u64::from(width)
            .checked_mul(u64::from(region_height))
            .ok_or_else(|| "tamano de imagen fuera de rango".to_owned())?;
        let output_size = pixel_count
            .checked_mul(std::mem::size_of::<u32>() as u64)
            .ok_or_else(|| "buffer de imagen fuera de rango".to_owned())?;
        let limits = self.device.limits();
        if output_size > limits.max_buffer_size
            || output_size > u64::from(limits.max_storage_buffer_binding_size)
        {
            return Err("la imagen excede el limite de memoria del adaptador".to_owned());
        }

        let mut params_bytes = Vec::with_capacity(96);
        push_u32(&mut params_bytes, width);
        push_u32(&mut params_bytes, height);
        push_u32(&mut params_bytes, first_row);
        push_u32(&mut params_bytes, region_height);
        push_f64(
            &mut params_bytes,
            spec.view.center_x + spec.view.center_x_low,
        );
        push_f64(
            &mut params_bytes,
            spec.view.center_y + spec.view.center_y_low,
        );
        push_f64(&mut params_bytes, spec.view.scale);
        push_f64(&mut params_bytes, spec.julia_constant.0);
        push_f64(&mut params_bytes, spec.julia_constant.1);
        push_u32(
            &mut params_bytes,
            u32::from(spec.kind == FractalKind::Julia),
        );
        push_u32(&mut params_bytes, max_iterations);
        for _ in 0..8 {
            push_u32(&mut params_bytes, 0);
        }

        let params_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("fractal-parameters-f64"),
                contents: &params_bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let output_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fractal-iterations-f64"),
            size: output_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fractal-readback-f64"),
            size: output_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let bind_group_layout = self.pipeline.get_bind_group_layout(0);
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fractal-bind-group-f64"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output_buffer.as_entire_binding(),
                },
            ],
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("fractal-compute-encoder-f64"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("fractal-compute-pass-f64"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(
                width.div_ceil(WORKGROUP_SIZE),
                region_height.div_ceil(WORKGROUP_SIZE),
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
            .map_err(|error| format!("no se recibio el resultado GPU f64: {error}"))?
            .map_err(|error| format!("no se pudo leer el buffer GPU f64: {error}"))?;

        let mapped = slice.get_mapped_range();
        let (iteration_bytes, _) = mapped.as_chunks::<4>();
        let iterations = iteration_bytes
            .iter()
            .map(|bytes| u32::from_le_bytes(*bytes))
            .collect();
        drop(mapped);
        readback_buffer.unmap();
        Ok(iterations)
    }
}

fn push_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn push_f64(bytes: &mut Vec<u8>, value: f64) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

/// Instancia unica; conserva y devuelve cualquier error de inicializacion.
pub(crate) fn gpu_calculator_f64() -> Result<&'static GpuCalculatorF64, &'static str> {
    static CALCULATOR: OnceLock<Result<GpuCalculatorF64, String>> = OnceLock::new();
    match CALCULATOR.get_or_init(GpuCalculatorF64::new) {
        Ok(calculator) => Ok(calculator),
        Err(error) => Err(error.as_str()),
    }
}

/// Nombre del adaptador Vulkan usado por el calculador doble precision.
pub(crate) fn adapter_name(calculator: &GpuCalculatorF64) -> &str {
    &calculator.adapter_name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f64_shader_calculates_known_points_or_reports_missing_support() {
        let calculator = match GpuCalculatorF64::new() {
            Ok(calculator) => calculator,
            Err(error) => {
                eprintln!("GPU f64 unavailable; strict fallback condition verified: {error}");
                return;
            }
        };

        let view = ViewState {
            center_x: -0.45,
            center_x_low: 0.0,
            center_y: 0.05,
            center_y_low: 0.0,
            scale: 0.1,
        };
        let inside = calculator
            .compute(FractalKind::Mandelbrot, [1, 1], view, (0.0, 0.0), 37)
            .expect("f64 shader compute should succeed");
        assert_eq!(inside, [37]);
    }
}
