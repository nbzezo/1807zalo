//! Composer width budgets.

use zalo_rust::gui::test_api::{compute_composer_layout, COMPOSER_BASE_HEIGHT};

#[test]
fn composer_layout_stays_within_central_bounds_across_widths() {
    let cases = [652.5_f32, 1100.0, 320.0, 220.0, 100.0, 0.0, f32::NAN];

    for central_w in cases {
        let m = compute_composer_layout(central_w);
        assert!(m.outer_w > 0.0 && m.outer_w.is_finite());
        assert!(
            m.comp_inner_w + 2.0 * m.frame_pad_x <= m.outer_w + 1e-3,
            "comp_inner_w overflows outer_w for central_w={central_w}"
        );
        assert!(
            m.row_inner_w + 2.0 * m.row_pad_x <= m.comp_inner_w + 1e-3,
            "row_inner_w overflows comp_inner_w for central_w={central_w}"
        );
        assert!(
            m.input_w <= m.row_inner_w + 1e-3,
            "input_w overflows row_inner_w for central_w={central_w}"
        );
        if m.input_w >= 8.0 {
            assert!(
                m.text_desired_w + 8.0 <= m.input_w + 1e-3,
                "text_desired_w overflows input_w for central_w={central_w}"
            );
        }
    }

    let standard = compute_composer_layout(652.5);
    assert!((standard.comp_inner_w - 624.5).abs() < 1e-3);
    assert!((standard.row_inner_w - 608.5).abs() < 1e-3);
    const { assert!(COMPOSER_BASE_HEIGHT >= 116.0) };
}
