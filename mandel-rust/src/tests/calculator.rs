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
