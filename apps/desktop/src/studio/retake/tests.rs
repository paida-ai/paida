use super::*;

#[test]
fn inclusive_editor_labels_have_one_half_open_translation() {
    let sel = Ends::new(361, 409);
    assert_eq!(sel.last.text, "408");
    assert_eq!(sel.span(624).unwrap(), (361, 409));
    let father = Ends::new(570, 619);
    assert_eq!(father.span(648).unwrap(), (570, 619));
    for (a, b) in [(0, 901), (12, 13), (33, 31)] {
        assert!(Ends::new(a, b).span(900).is_err());
    }
}

#[test]
fn retake_prepare_defaults_inherit_continuity_anti_text_and_anchored_reference() {
    let take = Take {
        target: Target { node: 5, take: 1 },
        clip: Clip::new(1, PathBuf::from("media/v.mp4"), [1024, 576], 26.0),
        marks: Ends::new(361, 409),
        info: None,
        probe: None,
        error: None,
    };
    let mut ed = Editor {
        base: take,
        patch: None,
        link: None,
        reviewed: None,
        initial_range: Some((361, 409)),
        root: PathBuf::new(),
        canvas: 0,
        page: Page::Prepare,
        preview_patch: false,
        guide: Guide::Pair,
        anchored_reference: true,
        inherit_continuity: true,
        no_onscreen_text: true,
        use_previous: true,
        use_next: false,
        fit: RetakeFit::Stretch,
        cursor: 361,
        seek: false,
        prompt: TextEdit::new("徒弟抽手松碗"),
        task: None,
        error: None,
        discard: false,
        dirty: false,
        exiting: None,
    };

    // Pair mode: inherits continuity + anti-text, does not set anchored_reference.
    let pair = ed.build_prepare(361, 409, 24, 360, Some(408), None);
    assert!(!pair.reference);
    assert!(!pair.anchored_reference);
    assert!(pair.inherit_continuity);
    assert_eq!(pair.no_onscreen_text, Some(true));
    assert_eq!(pair.first_frame, 360);
    assert_eq!(pair.last_frame, Some(408));

    // Reference mode with anchored_reference=true: sets anchored_reference without conflicting reference=true.
    ed.guide = Guide::Reference;
    let hybrid = ed.build_prepare(361, 409, 24, 360, Some(408), None);
    assert!(!hybrid.reference);
    assert!(hybrid.anchored_reference);
    assert!(hybrid.inherit_continuity);
    assert_eq!(hybrid.no_onscreen_text, Some(true));

    // Reference mode with anchored_reference=false: plain reference=true.
    ed.anchored_reference = false;
    ed.inherit_continuity = false;
    ed.no_onscreen_text = false;
    let plain_ref = ed.build_prepare(361, 409, 24, 360, Some(408), None);
    assert!(plain_ref.reference);
    assert!(!plain_ref.anchored_reference);
    assert!(!plain_ref.inherit_continuity);
    assert_eq!(plain_ref.no_onscreen_text, Some(false));
}
