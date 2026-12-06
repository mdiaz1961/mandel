# Explorador de Mandelbrot en Rust

Aplicacion de escritorio en Rust para explorar los conjuntos de Mandelbrot y
Julia. La interfaz se implementa con egui/eframe y los pixeles se calculan en
paralelo en CPU o en la GPU con wgpu. El codigo esta dividido en modulos para
separar la interfaz de usuario de las matematicas y el renderizado.

## Estructura del codigo

- `src/main.rs`: configura y lanza la ventana, y declara los modulos.
- `src/app.rs`: conecta eventos de usuario, paneles, animaciones y tareas de
  renderizado.
- `src/view_state.rs`: centro, escala y conversion entre pixeles y coordenadas
  complejas; tambien aplica zoom y desplazamiento.
- `src/calculator.rs`: algoritmo de iteraciones de escape usado para ambos
  fractales y calculador CPU por secciones de filas.
- `src/gpu_calculator.rs`: compute shader wgpu f32 y transferencia de resultados.
- `src/gpu_calculator_f64.rs`: calculador wgpu f64 estricto, disponible solo si
  el adaptador Vulkan anuncia `SHADER_F64`; puede procesar bloques de filas.
- `src/gpu_perturbation_calculator.rs`: calcula perturbaciones por pixel en un
  shader GPU f64 y usa una orbita double-double de referencia.
- `src/hybrid_calculator.rs`: calculador que procesa filas simultaneamente en
  GPU f64 y CPU, con un reparto predeterminado de 60% GPU y 40% CPU.
- `src/perturbation_calculator.rs`: calculador CPU de Mandelbrot y Julia por
  perturbacion, con un limite de iteraciones configurable.
- `src/palette.rs`: convierte las iteraciones de cada pixel en colores RGB.
- `src/fractal_view.rs`: conserva el estado y la textura de cada panel.
- `src/renderer.rs`: calcula imagenes en paralelo y permite descartar trabajos
  obsoletos; decide el motor y usa CPU si la GPU no esta disponible.
- `src/animation.rs`: interpolaciones de las vistas y formato de coordenadas y
  nivel de zoom.

El menu **Motor** permite elegir CPU, GPU f32, GPU f64, GPU perturbacion,
Hibrido o Perturbacion (CPU). GPU perturbacion requiere Vulkan con
`SHADER_F64`; si no esta disponible, utiliza perturbacion CPU e informa el
fallback. El menu **Iteraciones** de la barra siempre esta visible y
permite ajustar el maximo usado por todos los motores entre 1 y 100.000.
El render espera 250 ms desde el ultimo cambio para evitar recalcular mientras
se sigue ajustando el valor.
La perturbacion calcula una orbita de referencia en el centro y calcula cada
pixel como un desplazamiento respecto a ella, evitando sumar desplazamientos
pequenos a coordenadas grandes. Cuando el desplazamiento diverge demasiado de
la referencia, recalcula ese pixel directamente en doble-doble para evitar
artefactos de perturbacion. El centro de la vista sigue usando f64, asi que no
ofrece precision arbitraria; mas iteraciones tambien aumentan el tiempo de
render.

El motor inicial sigue siendo GPU f64. El calculador hibrido reparte filas
(60% GPU f64, 40% CPU por defecto) y las calcula en paralelo;
`HybridCalculator` tambien permite definir otro porcentaje al crearse. Si no
se encuentra GPU f64, el render hibrido usa CPU f64 para la imagen completa e
informa el motivo. GPU f32 usa wgpu con DirectX 12 o Vulkan en Windows y cambia
a CPU f64 para acercamientos profundos. GPU f64 solicita exclusivamente Vulkan
y `SHADER_F64`. Si el adaptador no dispone de doble precision o falla el
calculo, informa el motivo y usa CPU f64; nunca sustituye el shader f64 por uno
f32. Las operaciones f64 de GPU pueden ser considerablemente mas lentas y
dependen del hardware y del driver.

El recorrido de un render es: `app` toma una copia del estado de vista y crea
una tarea; `renderer` selecciona `gpu_calculator` o el calculo CPU de
`calculator`, `gpu_calculator_f64`, `gpu_perturbation_calculator`,
`hybrid_calculator` o `perturbation_calculator`, y `palette` colorea las
iteraciones; al terminar, `app` recibe la imagen y la muestra en el panel
correspondiente.

Para una explicacion detallada de las matematicas, los motores y el flujo de
renderizado, consulta [DOCUMENTACION.md](DOCUMENTACION.md).

## Ejecutar

Requiere Rust y Cargo:

```powershell
cargo run --release
```

## Controles

- Rueda del raton: acercar o alejar manteniendo el punto bajo el cursor.
- Clic izquierdo y arrastrar: desplazar la vista.
- Doble clic: centrar y acercar.
- Activar **Mostrar Julia** para ver el conjunto de Julia junto a Mandelbrot.
- Mantener **Ctrl** y mover el cursor sobre Mandelbrot para cambiar el parametro
  `c` de Julia.
- **Paleta** permite seleccionar entre seis paletas.
- **Iteraciones** ajusta el maximo de iteraciones del motor seleccionado.
- **Fractales** anima la vista hacia cinco ubicaciones; tambien se puede regresar
  a la vista inicial.
- Clic derecho sobre una vista para abrir las opciones contextuales.

Las animaciones a los fractales primero desplazan la vista y despues hacen
zoom; el regreso a la vista inicial primero aleja y al final desplaza el
centro. Durante una animacion se calcula una vista previa de hasta 480 pixeles
por lado despues de cada fotograma disponible. Al terminar, se renderiza la
imagen a resolucion completa. La tasa de fotogramas depende del tiempo que
tarde el hardware en calcular cada vista.
