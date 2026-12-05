//! Conversion del numero de iteraciones a los colores de la imagen.

/// Paletas de color disponibles en los menus de la aplicacion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Palette {
    /// Ciclo de colores clasico de 16 tonos.
    Basico,
    /// Degradado coseno continuo.
    Suave,
    /// Paleta coseno ciclica de 64 entradas.
    Colors64,
    /// Paleta coseno ciclica de 32 entradas.
    Colors32,
    /// Paleta coseno ciclica de 16 entradas.
    Colors16,
    /// Escala de grises de 32 entradas.
    Grayscale,
}

impl Palette {
    /// Paletas en el orden que se muestran en la interfaz.
    pub(crate) const ALL: [Self; 6] = [
        Self::Basico,
        Self::Suave,
        Self::Colors64,
        Self::Colors32,
        Self::Colors16,
        Self::Grayscale,
    ];

    /// Etiqueta legible que aparece en el menu.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Basico => "Basico",
            Self::Suave => "Suave",
            Self::Colors64 => "64 colores",
            Self::Colors32 => "32 colores",
            Self::Colors16 => "16 colores",
            Self::Grayscale => "Tonos de gris",
        }
    }

    /// Obtiene el color RGB que representa el resultado de un pixel.
    pub(crate) fn color(self, iterations: u32, max_iterations: u32) -> [u8; 3] {
        if iterations >= max_iterations {
            return if self == Self::Grayscale {
                [0, 0, 0]
            } else {
                [2, 2, 8]
            };
        }

        match self {
            Self::Basico => BASIC_COLORS[iterations as usize % BASIC_COLORS.len()],
            Self::Suave => cosine_color(f64::from(iterations) / 38.0),
            Self::Colors64 => discrete_cosine(iterations, 64),
            Self::Colors32 => discrete_cosine(iterations, 32),
            Self::Colors16 => discrete_cosine(iterations, 16),
            Self::Grayscale => {
                let gray = (255 * (iterations as usize % 32) / 31) as u8;
                [gray, gray, gray]
            }
        }
    }
}

const BASIC_COLORS: [[u8; 3]; 16] = [
    [66, 30, 15],
    [25, 7, 26],
    [9, 1, 47],
    [4, 4, 73],
    [0, 7, 100],
    [12, 44, 138],
    [24, 82, 177],
    [57, 125, 209],
    [134, 181, 229],
    [211, 236, 248],
    [241, 233, 191],
    [248, 201, 95],
    [255, 170, 0],
    [204, 128, 0],
    [153, 87, 0],
    [106, 52, 3],
];

fn discrete_cosine(iterations: u32, length: usize) -> [u8; 3] {
    cosine_color((iterations as usize % length) as f64 / length as f64)
}

fn cosine_color(t: f64) -> [u8; 3] {
    let channels = [
        (0.03, 0.55, 1.0, 0.0, 0.92),
        (0.04, 0.65, 1.05, 0.28, 0.92),
        (0.12, 0.90, 0.95, 0.52, 0.88),
    ];
    channels.map(|(base, amplitude, frequency, phase, gamma)| {
        let value = (base + amplitude * (std::f64::consts::TAU * (frequency * t + phase)).cos())
            .clamp(0.0, 1.0)
            .powf(gamma);
        (value * 255.0) as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calculator::MAX_ITERATIONS;

    #[test]
    fn interior_colors_match_each_palette() {
        for palette in Palette::ALL {
            let color = palette.color(MAX_ITERATIONS, MAX_ITERATIONS);
            assert_eq!(
                color,
                if palette == Palette::Grayscale {
                    [0, 0, 0]
                } else {
                    [2, 2, 8]
                }
            );
        }
    }

    #[test]
    fn variable_iteration_limit_controls_interior_coloring() {
        assert_ne!(Palette::Basico.color(700, 1_000), [2, 2, 8]);
        assert_eq!(Palette::Basico.color(1_000, 1_000), [2, 2, 8]);
    }
}
