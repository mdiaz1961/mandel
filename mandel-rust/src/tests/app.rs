use super::*;

#[test]
fn animation_preview_preserves_aspect_ratio_and_caps_large_images() {
    let size = animation_preview_size([1920, 1080]);
    assert_eq!(size, [480, 270]);
    assert_eq!(animation_preview_size([400, 300]), [400, 300]);
}
