use super::*;

const MIN: Size = Size::new(MIN_WIDTH, MIN_HEIGHT);

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height)
}

#[test]
fn places_beside_on_the_right_with_zero_overlap() {
    let geometry = place_preview(
        Some(rect(100.0, 60.0, 800.0, 600.0)),
        Some(rect(0.0, 25.0, 1440.0, 875.0)),
        MIN,
    );

    assert_eq!(geometry.placement, Placement::SideRight);
    assert_eq!(geometry.size, Size::new(486.0, 600.0));
    // The work area starts 25 px down, plus the 36 px margin, so the
    // preview's top edge snaps to 61 even though the main window is at 60.
    assert_eq!(geometry.position, Some(Position::new(918.0, 61.0)));
    let position = geometry.position.unwrap();
    assert!(position.x >= 100.0 + 800.0, "must not overlap the main window");
    assert!(
        position.x + geometry.size.width <= 1440.0 - MARGIN + f64::EPSILON,
        "must stay inside the work-area margin"
    );
}

#[test]
fn falls_back_to_the_left_when_the_right_side_is_too_narrow() {
    let geometry = place_preview(
        Some(rect(600.0, 50.0, 800.0, 600.0)),
        Some(rect(0.0, 0.0, 1440.0, 900.0)),
        MIN,
    );

    assert_eq!(geometry.placement, Placement::SideLeft);
    assert_eq!(geometry.size, Size::new(546.0, 600.0));
    assert_eq!(geometry.position, Some(Position::new(36.0, 50.0)));
    let position = geometry.position.unwrap();
    assert!(position.x + geometry.size.width <= 600.0, "must not overlap the main window");
}

#[test]
fn offsets_over_the_main_window_when_neither_side_fits() {
    let main = rect(100.0, 100.0, 500.0, 600.0);
    let geometry = place_preview(Some(main), Some(rect(0.0, 0.0, 1000.0, 800.0)), MIN);

    assert_eq!(geometry.placement, Placement::OffsetRight);
    // 95 % of 500 is 475, raised to the 480 px builder minimum.
    assert_eq!(geometry.size, Size::new(480.0, 570.0));
    assert_eq!(geometry.position, Some(Position::new(148.0, 148.0)));
    let position = geometry.position.unwrap();
    assert!(position.y >= main.y + 30.0, "the main title bar must stay visible");
    assert!(position.x > main.x, "the preview shifts towards the roomier side");
}

#[test]
fn offsets_left_towards_the_roomier_side() {
    let main = rect(500.0, 100.0, 500.0, 600.0);
    let geometry = place_preview(Some(main), Some(rect(0.0, 0.0, 1000.0, 800.0)), MIN);

    assert_eq!(geometry.placement, Placement::OffsetLeft);
    // Right edge sits 48 px inside the main window's right edge.
    assert_eq!(geometry.position, Some(Position::new(472.0, 148.0)));
    let position = geometry.position.unwrap();
    assert!(position.y >= main.y + 30.0, "the main title bar must stay visible");
    assert!(position.x < main.x, "the preview shifts towards the roomier side");
}

#[test]
fn clamps_an_offset_preview_into_the_work_area() {
    let geometry = place_preview(
        Some(rect(0.0, 0.0, 1000.0, 700.0)),
        Some(rect(0.0, 0.0, 1000.0, 700.0)),
        MIN,
    );

    assert_eq!(geometry.placement, Placement::OffsetRight);
    assert_eq!(geometry.size, Size::new(928.0, 628.0));
    assert_eq!(
        geometry.position,
        Some(Position::new(MARGIN, MARGIN)),
        "both axes must clamp to the work-area margin"
    );
}

#[test]
fn respects_the_work_area_origin_of_a_secondary_monitor() {
    let geometry = place_preview(
        Some(rect(1540.0, 50.0, 800.0, 600.0)),
        Some(rect(1440.0, 0.0, 1440.0, 900.0)),
        MIN,
    );

    assert_eq!(geometry.placement, Placement::SideRight);
    assert_eq!(geometry.position, Some(Position::new(2358.0, 50.0)));
    let position = geometry.position.unwrap();
    assert!(position.x >= 1440.0, "must land on the secondary monitor");
}

#[test]
fn centres_at_eighty_percent_without_a_main_window() {
    let geometry = place_preview(None, Some(rect(0.0, 25.0, 1440.0, 875.0)), MIN);

    assert_eq!(geometry.placement, Placement::Centered);
    assert_eq!(geometry.size, Size::new(1152.0, 700.0));
    assert_eq!(geometry.position, Some(Position::new(144.0, 112.5)));
}

#[test]
fn keeps_the_default_size_when_the_work_area_is_unreadable() {
    let geometry = place_preview(Some(rect(10.0, 10.0, 800.0, 600.0)), None, MIN);

    assert_eq!(geometry.placement, Placement::Default);
    assert_eq!(geometry.size, Size::new(DEFAULT_WIDTH, DEFAULT_HEIGHT));
    assert_eq!(geometry.position, None);
}

#[test]
fn rejects_nonsense_work_areas() {
    for area in [
        rect(0.0, 0.0, 0.0, 900.0),
        rect(0.0, 0.0, 1440.0, -10.0),
        rect(f64::NAN, 0.0, 1440.0, 900.0),
    ] {
        let geometry = place_preview(Some(rect(0.0, 0.0, 800.0, 600.0)), Some(area), MIN);
        assert_eq!(geometry.placement, Placement::Default, "{area:?}");
    }
}

#[test]
fn side_by_side_respects_the_minimum_width() {
    let geometry =
        place_preview(Some(rect(0.0, 0.0, 300.0, 200.0)), Some(rect(0.0, 0.0, 1440.0, 900.0)), MIN);

    assert_eq!(geometry.placement, Placement::SideRight);
    assert!(
        geometry.size.width >= MIN_WIDTH,
        "side-by-side width must satisfy the builder minimum"
    );
    assert!(geometry.size.height >= MIN_HEIGHT);
}

#[test]
fn overlapping_preview_respects_the_minimum_size() {
    // Centred 200 × 100 window: 246 px to its left and 446 px to its
    // right, both below the 480 px threshold.
    let geometry = place_preview(
        Some(rect(300.0, 100.0, 200.0, 100.0)),
        Some(rect(0.0, 0.0, 1000.0, 800.0)),
        MIN,
    );

    assert_eq!(geometry.placement, Placement::OffsetRight);
    assert!(geometry.size.width >= MIN_WIDTH);
    assert!(geometry.size.height >= MIN_HEIGHT);
}
