use paida_ui::{dialog::Dialog, menu, tokens::metrics};

#[test]
fn menu_keeps_its_parent_stable_and_flips_near_the_edge() {
    assert_eq!(menu::columns(560., 1370., 200., 3), (560., 204.));
    assert_eq!(menu::columns(560., 1370., 200., 1).0, 560.);
    let (x, step) = menu::columns(865., 900., 200., 3);
    assert!(step < 0. && x + step * 2. >= 8.);
    assert!(x + 200. <= 892.);
}

#[test]
fn keyboard_wraps_past_unavailable_items_and_stops_if_all_are_disabled() {
    assert_eq!(menu::advance(None, 3, false, |i| i != 0), Some(1));
    assert_eq!(menu::advance(Some(0), 3, true, |i| i != 2), Some(1));
    assert_eq!(menu::advance(Some(0), 3, false, |_| false), None);
    assert_eq!(menu::advance(None, 0, false, |_| true), None);
}

#[test]
fn settings_keep_the_large_form_and_fit_the_minimum_window() {
    let large = Dialog::settings([1370., 932.], 1.);
    assert!(large.width >= 1100. && large.height >= 700.);
    let small = Dialog::settings([840., 560.], 0.5);
    assert!(small.height <= 560. - metrics::HIT && small.width <= 840. - metrics::HIT);
}
