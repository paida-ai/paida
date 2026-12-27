//! Use an actual native file-dialog response and background JPEG decode.
//! The card selection can change between the request and the result.
use super::*;
use composer::keyframes::{invalid_frame, resolve_keyframes};
use std::time::{Duration, Instant};

fn sample() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples/portrait.jpg")
}

fn drain(ui: &mut Ui) {
    let start = Instant::now();
    while ui.state.session.busy() {
        ui.state.session.collect_media();
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "import timed out"
        );
        std::thread::yield_now();
    }
    ui.state.sync_text();
    frame(ui);
}

fn frames() -> (Temp, Ui, Id) {
    let (tmp, mut ui, id) = fixture(Kind::Video, None, (1370., 932.), true, 356., 233.);
    provider(&mut ui);
    click(&mut ui, "node-video-mode-trigger");
    click(&mut ui, "video-mode-first_last_frame");
    (tmp, ui, id)
}

fn picker(ui: &mut Ui, slot: &str) {
    click(ui, slot);
    click(ui, "import-keyframe-file");
    assert!(ui.file_dialog().is_some());
}

#[test]
fn native_tail_then_head_bind_to_the_requested_roles_without_guessing_the_newest_link() {
    let (_tmp, mut ui, id) = frames();
    picker(&mut ui, "slot-last-frame");
    ui.resolve_file_dialog(Some(sample())).unwrap();
    frame(&mut ui);
    assert!(
        invalid_frame(&ui.state, id).is_some(),
        "{:?} {}",
        ui.state.draft.prefs_for(id),
        ui.state.session.media_message()
    );
    drain(&mut ui);
    let (a, b) = resolve_keyframes(&ui.state, id);
    assert!(a.is_none() && b.is_some());
    picker(&mut ui, "slot-first-frame");
    ui.resolve_file_dialog(Some(sample())).unwrap();
    frame(&mut ui);
    drain(&mut ui);
    let (head, tail) = resolve_keyframes(&ui.state, id);
    assert!(head.is_some());
    assert_ne!(head, tail);
    assert_eq!(tail, b);
    assert_eq!(
        ui.state.board.nodes[&id].shot.as_ref().unwrap().keyframes,
        Some((head, tail))
    );
    assert_eq!(ui.state.session.selected, [id]);
    assert!(ui.state.session.undo());
    ui.state.sync_text();
    assert_eq!(resolve_keyframes(&ui.state, id), (None, b));
    assert!(!ui.state.gen_ui.visible());
}

#[test]
fn late_native_picker_cannot_publish_a_reference_into_a_different_project() {
    let (_tmp, mut original, id) = frames();
    let (_tmp2, mut other, id2) = frames();
    assert_eq!(id, id2);
    assert_ne!(original.state.session.root, other.state.session.root);
    picker(&mut original, "slot-first-frame");
    std::mem::swap(&mut original.state, &mut other.state);
    original.resolve_file_dialog(Some(sample())).unwrap();
    frame(&mut original);
    assert!(!original.state.session.busy());
    assert!(!other.state.session.busy());
    for ui in [&original, &other] {
        assert!(ui.state.session.linked_images(id).is_empty());
        assert_eq!(ui.state.session.jobs.receipts().count(), 0);
    }
}

#[test]
fn a_local_picture_can_be_attached_to_text_or_stage_without_submitting_to_the_director() {
    for kind in [Kind::Text, Kind::Stage3D] {
        let (_tmp, mut ui, id) = fixture(kind, None, (1370., 932.), false, 468., 224.);
        let original = ui.state.board.nodes[&id].clone();
        click(&mut ui, "add-ref");
        assert!(ui.file_dialog().is_some());
        ui.resolve_file_dialog_files(Some(vec![sample()])).unwrap();
        frame(&mut ui);
        drain(&mut ui);
        assert_eq!(ui.state.board.nodes[&id], original);
        let refs = ui.state.session.linked_images(id);
        assert_eq!(
            refs.len(),
            1,
            "{kind:?}: {}",
            ui.state.session.media_message()
        );
        assert_eq!(ui.state.session.selected, [id]);
        assert!(ui.find(&format!("ref-{}", refs[0])).is_some());
        assert!(!ui.state.session.director_busy());
    }
}
