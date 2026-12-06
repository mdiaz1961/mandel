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
