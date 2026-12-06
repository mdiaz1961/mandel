//! Calculador de iteraciones que ejecuta un compute shader con wgpu.

use std::{
    future::Future,
    sync::{mpsc, Arc, OnceLock},
    task::{Context, Poll, Wake, Waker},
    thread,
};

use wgpu::util::DeviceExt;

use crate::{fractal_view::FractalKind, view_state::ViewState};

const WORKGROUP_SIZE: u32 = 16;
const GPU_MIN_SCALE: f64 = 1e-5;

const SHADER: &str = r#"
struct Params {
    width: u32,
    height: u32,
    center_x: f32,
    center_y: f32,
    scale: f32,
    julia_real: f32,
    julia_imaginary: f32,
    julia_enabled: u32,
    max_iterations: u32,
    padding_0: u32,
    padding_1: u32,
    padding_2: u32,
};

@group(0) @binding(0)
var<uniform> params: Params;

@group(0) @binding(1)
var<storage, read_write> iterations: array<u32>;

@compute @workgroup_size(16, 16)
fn calculate(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= params.width || id.y >= params.height) {
        return;
    }

    let index = id.y * params.width + id.x;
    let real = params.center_x
        + (f32(id.x) - f32(params.width) * 0.5) * params.scale;
    let imaginary = params.center_y
        + (f32(id.y) - f32(params.height) * 0.5) * params.scale;

    var z_real = 0.0;
    var z_imaginary = 0.0;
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

/// Recursos GPU reutilizables para calcular imagenes de ambos fractales.
pub(crate) struct GpuCalculator {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    adapter_name: String,
}

impl GpuCalculator {
    /// Busca un adaptador, crea el device y compila el shader.
    fn new() -> Result<Self, String> {
        let instance = wgpu::Instance::default();
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok_or_else(|| "wgpu no encontro un adaptador grafico".to_owned())?;

        let adapter_name = adapter.get_info().name;
        let (device, queue) =
            block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
                .map_err(|error| format!("no se pudo crear el device wgpu: {error}"))?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fractal-compute-shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("fractal-compute-pipeline"),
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

    /// Devuelve las iteraciones de todos los pixeles en una imagen.
    ///
    /// wgpu/WGSL usa f32 en este shader. Para evitar resultados imprecisos,
    /// esta ruta solo se utiliza en escalas donde f32 conserva detalle util.
    pub(crate) fn compute(
        &self,
        kind: FractalKind,
        size: [usize; 2],
        view: ViewState,
        julia_constant: (f64, f64),
        max_iterations: u32,
    ) -> Result<Vec<u32>, String> {
        let [width, height] = size;
        if width == 0 || height == 0 {
            return Err("el tamano de imagen no puede ser cero".to_owned());
        }
        let coordinate_magnitude = (view.center_x + view.center_x_low)
            .abs()
            .max((view.center_y + view.center_y_low).abs())
            .max(julia_constant.0.abs())
            .max(julia_constant.1.abs())
            .max(1.0);
        let minimum_accurate_scale =
            GPU_MIN_SCALE.max(coordinate_magnitude * f64::from(f32::EPSILON) * 8.0);
        if view.scale < minimum_accurate_scale {
            return Err(format!(
                "el zoom requiere precision f64; escala GPU minima para esta vista: {minimum_accurate_scale:e}"
            ));
        }
        let width = u32::try_from(width).map_err(|_| "ancho de imagen invalido".to_owned())?;
        let height = u32::try_from(height).map_err(|_| "alto de imagen invalido".to_owned())?;
        let pixel_count = (width as u64)
            .checked_mul(height as u64)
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

        let mut params_bytes = Vec::with_capacity(48);
        push_u32(&mut params_bytes, width);
        push_u32(&mut params_bytes, height);
        push_f32(
            &mut params_bytes,
            (view.center_x + view.center_x_low) as f32,
        );
        push_f32(
            &mut params_bytes,
            (view.center_y + view.center_y_low) as f32,
        );
        push_f32(&mut params_bytes, view.scale as f32);
        push_f32(&mut params_bytes, julia_constant.0 as f32);
        push_f32(&mut params_bytes, julia_constant.1 as f32);
        push_u32(&mut params_bytes, u32::from(kind == FractalKind::Julia));
        push_u32(&mut params_bytes, max_iterations);
        push_u32(&mut params_bytes, 0);
        push_u32(&mut params_bytes, 0);
        push_u32(&mut params_bytes, 0);
        let params_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("fractal-parameters"),
                contents: &params_bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let output_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fractal-iterations"),
            size: output_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fractal-readback"),
            size: output_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let bind_group_layout = self.pipeline.get_bind_group_layout(0);
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fractal-bind-group"),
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
                label: Some("fractal-compute-encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("fractal-compute-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(
                width.div_ceil(WORKGROUP_SIZE),
                height.div_ceil(WORKGROUP_SIZE),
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
            .map_err(|error| format!("no se recibio el resultado GPU: {error}"))?
            .map_err(|error| format!("no se pudo leer el buffer GPU: {error}"))?;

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

fn push_f32(bytes: &mut Vec<u8>, value: f32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

/// Espera una operacion async de wgpu en el hilo worker, no en la UI.
pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    struct ThreadWake(thread::Thread);

    impl Wake for ThreadWake {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }

    let waker = Waker::from(Arc::new(ThreadWake(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = Box::pin(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

/// Obtiene e inicializa una sola calculadora GPU para toda la aplicacion.
pub(crate) fn gpu_calculator() -> Result<&'static GpuCalculator, &'static str> {
    static CALCULATOR: OnceLock<Result<GpuCalculator, String>> = OnceLock::new();
    match CALCULATOR.get_or_init(GpuCalculator::new) {
        Ok(calculator) => Ok(calculator),
        Err(error) => Err(error.as_str()),
    }
}

/// Nombre del adaptador seleccionado, para indicar el estado del motor.
pub(crate) fn adapter_name(calculator: &GpuCalculator) -> &str {
    &calculator.adapter_name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_shader_matches_known_mandelbrot_and_julia_points() {
        let calculator = match GpuCalculator::new() {
            Ok(calculator) => calculator,
            Err(error) => {
                eprintln!("GPU test skipped; no usable adapter: {error}");
                return;
            }
        };

        let inside_view = ViewState {
            center_x: -0.45,
            center_x_low: 0.0,
            center_y: 0.05,
            center_y_low: 0.0,
            scale: 0.1,
        };
        let inside = calculator
            .compute(FractalKind::Mandelbrot, [1, 1], inside_view, (0.0, 0.0), 37)
            .expect("Mandelbrot compute should succeed");
        assert_eq!(inside, [37]);

        let outside_view = ViewState {
            center_x: 2.05,
            center_x_low: 0.0,
            center_y: 0.05,
            center_y_low: 0.0,
            scale: 0.1,
        };
        let outside = calculator
            .compute(
                FractalKind::Mandelbrot,
                [1, 1],
                outside_view,
                (0.0, 0.0),
                37,
            )
            .expect("Mandelbrot compute should succeed");
        assert!(outside[0] < 37);

        let julia_view = ViewState {
            center_x: -0.05,
            center_x_low: 0.0,
            center_y: 0.05,
            center_y_low: 0.0,
            scale: 0.1,
        };
        let julia = calculator
            .compute(FractalKind::Julia, [1, 1], julia_view, (-0.5, 0.0), 37)
            .expect("Julia compute should succeed");
        assert_eq!(julia, [37]);
    }
}
