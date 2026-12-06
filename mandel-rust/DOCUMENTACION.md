# Documentacion tecnica: explorador de Mandelbrot en Rust

## 1. Proposito

`mandel-rust` es una aplicacion de escritorio para explorar los conjuntos de
Mandelbrot y Julia. Permite desplazar y ampliar la vista, cambiar la paleta y
el limite de iteraciones, elegir entre varios motores de calculo y animar
transiciones entre regiones predefinidas.

La interfaz utiliza `eframe`/`egui`. El calculo puede ejecutarse en CPU, en GPU
con `wgpu`, o con un metodo de perturbacion para acercamientos profundos. Los
renders se ejecutan en workers para que el hilo de la interfaz siga
respondiendo.

Esta aplicacion es independiente de la implementacion Java que tambien vive en
este repositorio. Sus fuentes y comandos de Cargo estan en esta carpeta.

## 2. Compilar, ejecutar y probar

Requisitos:

- Rust y Cargo instalados.
- Para usar GPU, un adaptador y controladores compatibles con `wgpu`.
- Para GPU f64, un adaptador Vulkan que ofrezca la capacidad `SHADER_F64`.

Desde la raiz del repositorio:

```powershell
cd mandel-rust
cargo run --release
```

Para ejecutar las pruebas y revisar el formato:

```powershell
cargo fmt --check
cargo test
```

Para comparar el rendimiento de todos los motores en una region profunda y
mostrar los resultados en la terminal:

```powershell
cargo test --release renderer::tests::deep_region_backend_benchmark -- --ignored --nocapture
```

El benchmark usa la misma imagen de 640x480 y 2000 iteraciones por motor,
realiza un calentamiento y tres renders medidos. Muestra la mediana en
milisegundos, megapixeles por segundo, velocidad respecto a CPU y el motor
efectivo si hubo fallback.

El programa abre una ventana maximizada titulada **Conjunto de Mandelbrot**.
El motor inicial es GPU f64; si el hardware no lo admite, el render usa CPU
f64 e informa el fallback en la barra superior.

## 3. Fundamentos matematicos

### 3.1 Conjunto de Mandelbrot

Cada pixel representa un numero complejo `c = a + bi`. Para decidir su color,
se itera la sucesion:

```text
z(0) = 0
z(n + 1) = z(n)² + c
```

El calculo comprueba el cuadrado del modulo de `z` antes de cada iteracion:

```text
|z|² = real(z)² + imaginaria(z)²
```

Si `|z|² > 4`, la sucesion escapa y se conserva el numero de iteraciones
transcurridas. Si no escapa antes del limite configurado, el pixel se trata
como perteneciente al conjunto para fines de visualizacion. Alcanzar el limite
no es una demostracion matematica de pertenencia; es el criterio practico de
esta aproximacion numerica.

### 3.2 Conjunto de Julia

Julia usa la misma recurrencia `z(n + 1) = z(n)² + c`, pero cambia que valor
varia por pixel:

- El pixel define el valor inicial `z(0)`.
- `c` se mantiene fijo para toda la imagen y se llama constante de Julia.

Al activar **Mostrar Julia**, la constante se inicializa con la ultima
coordenada observada sobre Mandelbrot. Mientras se mantiene **Ctrl** y se mueve
el cursor sobre Mandelbrot, la constante cambia y se programa un nuevo render
de Julia.

### 3.3 Coordenadas y zoom

`ViewState` contiene el centro complejo `(center_x, center_y)` y la escala
`scale`, medida en unidades complejas por pixel. Para un pixel `(x, y)` de una
imagen de ancho `W` y alto `H`:

```text
real      = center_x + (x - W / 2) * scale
imaginaria = center_y + (y - H / 2) * scale
```

El eje imaginario aumenta hacia abajo, siguiendo el sentido de las coordenadas
de pantalla. La vista inicial de Mandelbrot esta centrada en `(-0.5, 0)`; Julia
empieza en `(0, 0)`. Ambas usan una escala inicial de `3 / 600`.

El zoom con la rueda cambia la escala por un factor de `0.85` al acercar y por
su inverso al alejar. Se recalcula el centro para que la coordenada compleja
bajo el cursor permanezca fija. El arrastre modifica el centro segun el
desplazamiento en pixeles y la escala actual.

El centro y la escala de la vista se almacenan en `f64`. Esto ofrece mas
precision que `f32`. Cada componente del centro se conserva como una parte
alta `f64` y un residuo bajo `f64`; el pan y el zoom agregan cambios a ambas
partes para no descartar desplazamientos menores que un ULP de la parte alta.
Los motores de perturbacion usan el par completo al crear la orbita y al
recalcular pixeles. Los motores directos f32/f64 siguen limitados a la
precision de un solo `f64` al formar sus coordenadas. Esta representacion
double-double mejora la precision, pero no es aritmetica arbitraria ni hace
infinita la escala; la lectura textual de coordenadas tambien termina
redondeada a `f64`.

## 4. Estructura del codigo

| Archivo | Responsabilidad |
|---|---|
| `src/main.rs` | Declara modulos, configura la ventana maximizada y arranca `eframe`. |
| `src/app.rs` | Orquesta la interfaz, controles, animaciones, workers y recepcion de resultados. |
| `src/view_state.rs` | Centro, escala, conversion pixel/coordenada, zoom y desplazamiento. |
| `src/fractal_view.rs` | Estado independiente de cada panel, textura actual, render pendiente y preview de pan. |
| `src/animation.rs` | Tipo de animacion, interpolacion suave y formato de coordenadas/zoom. |
| `src/calculator.rs` | Especificacion compartida, motor CPU Rayon y recurrencia de escape. |
| `src/gpu_calculator.rs` | Shader compute `f32`, recursos `wgpu` y lectura del buffer GPU. |
| `src/gpu_calculator_f64.rs` | Shader compute `f64` exclusivo de Vulkan y calculo por bloques de filas. |
| `src/gpu_perturbation_calculator.rs` | Shader GPU f64 para perturbacion, orbita double-double y lectura de resultados. |
| `src/hybrid_calculator.rs` | Reparto simultaneo de filas entre GPU f64 y CPU. |
| `src/perturbation_calculator.rs` | Orbita de referencia, aritmetica double-double y recálculo de pixeles inestables. |
| `src/palette.rs` | Conversion del conteo de iteraciones en colores RGB. |
| `src/renderer.rs` | Seleccion del motor, fallbacks, coloreado y resultado de render. |

El manifiesto `Cargo.toml` declara `eframe`, `rayon` y `wgpu`. `Cargo.lock`
fija las versiones efectivas de las dependencias para las compilaciones de
este proyecto.

## 5. Flujo completo de un render

1. **Captura de parametros.** La interfaz toma una copia del tipo de fractal,
   dimensiones, vista, constante de Julia, paleta, motor, limite de
   iteraciones y generacion solicitada.
2. **Invalidacion del trabajo anterior.** Cada panel mantiene un contador
   atomico de generacion. Al iniciar un render nuevo, aumenta el contador. Un
   resultado cuya generacion ya no coincide se descarta para evitar que un
   calculo antiguo reemplace la vista mas reciente.
3. **Trabajo fuera de la interfaz.** `app.rs` lanza un worker y le entrega los
   parametros inmutables. La interfaz puede seguir respondiendo a eventos
   mientras se calcula.
4. **Calculo de iteraciones.** `renderer.rs` selecciona CPU, GPU f32, GPU f64,
   hibrido o perturbacion. Los motores producen un conteo por pixel.
5. **Coloreado.** `palette.rs` convierte cada conteo en tres bytes RGB.
6. **Entrega.** El worker envia dimensiones, pixeles, vista, generacion,
   desplazamiento incorporado y estado del motor por un canal `mpsc`.
7. **Aceptacion.** La interfaz acepta solo resultados vigentes cuyo tamano
   coincida con el render activo. Luego crea una textura `egui` y actualiza la
   imagen.

Los motores CPU y de perturbacion comprueban periodicamente la generacion para
abortar trabajo reemplazado. Un shader GPU no se interrumpe por cada pixel; si
su resultado ya no corresponde a la vista vigente, se descarta al volver del
calculo. Los errores se registran en la salida de errores y el resultado de
error limpia el estado de render activo sin sustituir la textura por una
imagen vacia.

El reloj de arena y el texto **Calculando...** aparecen en el centro de la
ventana cuando hay una animacion, un render en curso o un render pendiente.
Mientras se espera el debounce, la vista ya se considera pendiente.

## 6. Motores de calculo

El limite maximo de iteraciones es compartido por los motores. El valor inicial
es `500`; la interfaz permite elegir entre `1` y `100.000`. El conteo se usa
tanto para el calculo como para decidir el color de los pixeles interiores.
El selector incluye CPU, GPU f32, GPU f64, GPU perturbacion, hibrido y
perturbacion CPU.

### 6.1 CPU

`CpuCalculator` calcula una seccion contigua de filas. Usa `rayon` para
paralelizar el recorrido de filas en el pool de CPU. Cada pixel se calcula con
aritmetica `f64` y la recurrencia de escape comun a Mandelbrot y Julia.

La funcion de filas valida dimensiones, rangos y productos para evitar
desbordamientos al reservar memoria. Cuando cambia la generacion, devuelve
`None` para indicar que el trabajo fue cancelado.

### 6.2 GPU f32

`GpuCalculator` implementa un compute shader WGSL con grupos de trabajo de
`16 x 16`. Cada invocacion GPU calcula un pixel y escribe su conteo de
iteraciones en un buffer de almacenamiento. Luego el programa copia el buffer
a uno legible por CPU, espera su lectura y convierte los valores a `u32`.

Este shader usa `f32`, cuya precision no basta para acercamientos profundos.
Antes de ejecutarlo se estima una escala minima segura:

```text
max(1e-5, magnitud_maxima_de_coordenadas * EPSILON_f32 * 8)
```

Si la vista necesita una escala menor, el motor rechaza esa ruta y el
renderizador calcula la imagen en CPU `f64`. Tambien hay fallback a CPU si no
se encuentra adaptador o falla la ejecucion/lectura GPU. El recurso GPU se
inicializa una vez y se reutiliza durante la vida de la aplicacion.

### 6.3 GPU f64

`GpuCalculatorF64` solicita especificamente un adaptador Vulkan que anuncie
`SHADER_F64`. Si la capacidad no existe, la inicializacion falla con una causa
explicita: no se sustituye silenciosamente por un shader f32.

El shader calcula las coordenadas y la recurrencia en doble precision. Al
igual que el shader f32, usa grupos `16 x 16`, buffers GPU y lectura posterior
del resultado. Puede calcular bloques contiguos de filas, lo que permite
compartir su trabajo con el calculador CPU.

Si la GPU f64 no esta disponible o falla, el motor seleccionado como GPU f64
usa CPU f64 y la barra de estado informa el motivo. El rendimiento de f64 en
GPU depende del adaptador y el controlador, y puede ser mas lento que f32.

### 6.4 Hibrido

El motor hibrido divide la imagen en dos regiones horizontales y calcula ambas
al mismo tiempo:

- El 60 % superior se asigna a GPU f64.
- Las filas restantes se asignan a CPU Rayon.

El porcentaje predeterminado es 60 % y la estructura `HybridCalculator`
permite crear otra proporcion en codigo. La cantidad de filas se redondea al
entero mas cercano. Los resultados se concatenan respetando el orden de filas
de la imagen.

Este motor requiere GPU f64 para usar ambos dispositivos. Si no se puede
inicializar o falla la parte GPU, el renderizador vuelve a calcular toda la
imagen con CPU f64 e informa el fallback.

### 6.5 Perturbacion

La perturbacion calcula una orbita central de referencia y expresa los pixeles
cercanos como pequenas diferencias respecto de ella. Es util en zoom profundo
porque evita sumar directamente diferencias diminutas a un centro grande en
cada iteracion.

Sea `Z_n` la orbita de referencia y `delta_n` la diferencia del pixel respecto
a esa orbita. Para Mandelbrot, el centro define `c`, el pixel desplaza `c` en
`delta_c`, y `delta_0 = 0`. La recurrencia de diferencias es:

```text
delta_(n + 1) = 2 * Z_n * delta_n + delta_n² + delta_c
```

La coordenada del pixel se reconstruye conceptualmente como
`Z_n + delta_n`. Para Julia, el centro define el `z` inicial de referencia, el
desplazamiento del pixel define `delta_0`, y la constante `c` se mantiene
igual; por eso `delta_c = 0`.

#### Aritmetica double-double

El motor representa cada numero interno como dos valores `f64`: una parte alta
y una parte baja que conserva el error de redondeo de la parte alta. La suma
usa `two_sum`; la multiplicacion combina el producto y su residuo, calculado
con `mul_add`. Esta representacion aumenta la precision efectiva de las
operaciones internas, pero no cambia el tipo `f64` de centro y escala en
`ViewState`.

#### Deteccion de glitches

La aproximacion por perturbacion puede volverse inestable cuando la diferencia
crece demasiado respecto de la orbita de referencia. El codigo compara sus
modulos cuadrados y, si:

```text
|delta_n|² > |Z_n|² * 1e-6
```

recalcula ese pixel directamente en double-double. Tambien se detiene de forma
segura si aparecen valores no finitos o si la orbita escapa. Este recálculo
reduce artefactos, aunque no constituye aritmetica arbitraria ni elimina
absolutamente todos los limites numericos.

La orbita de referencia se calcula una vez por imagen. Despues las filas y
pixeles se recorren en paralelo con Rayon, comprobando la generacion para
abortar renders obsoletos.

### 6.6 GPU perturbacion

`GpuPerturbationCalculator` lleva la perturbacion a un compute shader WGSL:
cada invocacion GPU procesa un pixel y recorre la orbita, mientras grupos de
trabajo de `16 x 16` cubren la imagen. Se exige Vulkan con `SHADER_F64`, igual
que para GPU f64.

Antes de enviar el trabajo, la CPU construye la orbita de referencia en
double-double reutilizando las operaciones del motor CPU. Cada paso se
transfiere como cuatro valores `f64` (parte alta y baja de las componentes
real e imaginaria). El shader aplica la recurrencia de perturbacion en
double-double por pixel y comprueba el escape. Usa un umbral de divergencia
mas conservador que el motor CPU; si un pixel es inestable, la referencia ya
escapo o aparecen valores no numericos, escribe un marcador en vez de aceptar
un conteo dudoso. Una vez leido el buffer, CPU recalcula solo esos pixeles con
el algoritmo directo double-double. Los pixeles estables se conservan del
resultado GPU; la recuperacion de los marcados se paraleliza con Rayon.

La GPU devuelve los conteos de iteraciones en un buffer, que se lee en CPU y
se envia a la misma etapa de coloreado utilizada por los otros motores. La
construccion de la orbita se puede cancelar al cambiar la generacion; una vez
enviado el shader, el trabajo GPU no se interrumpe por pixel. Si termina
obsoleto, su resultado se descarta y no se inicia el recálculo de los pixeles
marcados.

Si no hay un adaptador Vulkan compatible, falla la inicializacion del shader
o falla la lectura del resultado, `renderer.rs` ejecuta la perturbacion CPU
con los mismos parametros y muestra el motivo del fallback. Por tanto, elegir
este motor conserva la imagen aun en equipos sin GPU f64, aunque el calculo
real en esos equipos se ejecuta en CPU.

## 7. Color

Los motores entregan un numero de iteraciones; el calculador de paleta lo
transforma en RGB. Los pixeles que alcanzan el limite se consideran interiores
y se colorean casi negros (o negros en escala de grises). El resto usa una de
seis paletas:

- **Basico:** ciclo de 16 colores predefinidos.
- **Suave:** color calculado con funciones coseno.
- **64 colores**, **32 colores** y **16 colores:** ciclos discretos basados en
  cosenos.
- **Tonos de gris:** escala ciclica de 32 niveles.

Las paletas trabajan con el conteo entero de escape; no se calcula un valor
continuo de iteracion fraccionaria.

## 8. Interaccion de la interfaz

| Accion | Efecto |
|---|---|
| Rueda del raton | Acerca o aleja manteniendo fijo el punto bajo el cursor. |
| Clic izquierdo y arrastrar | Desplaza la vista. |
| Doble clic | Acerca sobre el punto seleccionado. |
| **Mostrar Julia** | Muestra u oculta el panel Julia. |
| **Ctrl** y mover el cursor sobre Mandelbrot | Cambia la constante `c` de Julia. |
| **Paleta** | Cambia el esquema de color y solicita nuevos renders. |
| **Motor** | Selecciona CPU, GPU f32, GPU f64, hibrido o perturbacion. |
| **Iteraciones** | Ajusta el maximo compartido entre todos los motores. |
| **Fractales** | Anima hacia cinco regiones o regresa a la vista inicial. |
| Clic derecho sobre una vista | Abre opciones para volver o animar. |
| Escape | Cierra la ventana. |

Al cambiar el limite de iteraciones, la aplicacion espera 250 ms desde el
ultimo cambio antes de programar los renders. Esto evita recalcular por cada
paso del control mientras el usuario lo sigue ajustando. El cambio de paleta,
motor, zoom o Julia tambien programa nuevos calculos.

Al arrastrar, la textura existente se desplaza inmediatamente como preview y el
render se programa con un debounce de 150 ms. Cada resultado lleva el
desplazamiento que ya incorporo; cuando se acepta, ese tramo se descuenta del
desplazamiento acumulado. Asi se conserva tambien cualquier movimiento que
ocurra mientras el render estaba en curso.

La informacion que sigue al cursor muestra las coordenadas real e imaginaria
y el factor de zoom. Las coordenadas se formatean con mas decimales a medida
que aumenta el zoom, entre 4 y 14 decimales, segun `format_coordinate`.

## 9. Animaciones

Hay cinco ubicaciones profundas predefinidas. Al elegir un preset, la vista
parte de la vista inicial de Mandelbrot. Una transicion dura 10 segundos y usa
`smooth_step` para suavizar el inicio y el final.

- Al ir a uno de los presets, primero se desplaza el centro durante el primer
  10 % del tiempo y despues se acerca durante el 90 % restante.
- Al regresar a la vista inicial, primero se aleja durante el 90 % y desplaza
  el centro durante el ultimo 10 %.
- La escala se interpola en espacio logaritmico, lo que permite transiciones
  entre escalas muy diferentes.
- Durante la animacion se producen previews de Mandelbrot reducidas para que
  el render pueda seguir el movimiento. La dimension mayor se limita a 480
  pixeles y se conserva la relacion de aspecto.
- Al terminar, se solicita un render a la resolucion normal del panel.

La animacion actualiza la vista matematica sin depender de que cada fotograma
terminado se muestre; un render reemplazado se invalida con el contador de
generacion. El tiempo real por fotograma depende del motor y del hardware.

## 10. Errores, disponibilidad y limites

- Los errores de inicializacion, calculo o lectura GPU se convierten en texto
  de fallback cuando hay una ruta CPU equivalente.
- GPU f32 cambia a CPU f64 cuando la escala requiere mas precision o la ruta
  GPU falla.
- GPU f64 exige Vulkan y `SHADER_F64`; si no estan disponibles, usa CPU f64.
- GPU perturbacion tambien exige Vulkan y `SHADER_F64`; si no estan
  disponibles, usa perturbacion CPU.
- El motor hibrido necesita GPU f64 para dividir el trabajo; de lo contrario,
  hace fallback a CPU f64 para la imagen completa.
- La perturbacion es un motor CPU independiente. Los limites invalidos de
  iteraciones y los errores de dimension se reportan como errores de render.
- `ViewState` usa `f64`; la perturbacion mejora la precision del calculo local
  con double-double, pero no ofrece precision infinita.
- Un limite de iteraciones alto puede aumentar considerablemente el tiempo de
  render, sobre todo cerca de los bordes del conjunto.
- Las capacidades y el rendimiento GPU dependen de la tarjeta grafica y su
  controlador.

## 11. Pruebas incluidas

Las pruebas estan separadas por modulo en `src/tests/`; cada archivo se
declara como submodulo de su componente para conservar el acceso a sus
detalles privados.

Las pruebas unitarias verifican, entre otras cosas:

- La vista inicial y que el zoom conserve la coordenada bajo el cursor.
- La recurrencia de escape y el uso de limites de iteraciones personalizados.
- Los colores de interior y la respuesta de las paletas al limite configurado.
- La division y combinacion de filas del motor hibrido.
- La cancelacion y precision local del motor de perturbacion, la validacion de
  limites y el recálculo directo de pixeles que divergen de la referencia.
- La coincidencia entre GPU perturbacion y CPU perturbacion para Mandelbrot y
  Julia en una vista profunda cuando hay un adaptador compatible.
- La conservacion del movimiento del preview al aceptar un render.
- Los shaders GPU con puntos conocidos cuando hay un adaptador compatible.

Las pruebas GPU informan y omiten la parte que requiere una capacidad no
disponible en el equipo. Para validar el proyecto en cualquier maquina:

```powershell
cargo fmt --check
cargo test
```

El benchmark de rendimiento esta ignorado en la ejecucion normal porque sus
tiempos dependen del hardware. Se ejecuta manualmente con el comando de la
seccion 2.
