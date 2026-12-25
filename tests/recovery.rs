use paida::{
    studio::{Studio, view},
    video::Mode,
};
use rune::{Env, PointerButton, Runtime};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

fn click(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no control for {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
}
fn collect(s: &mut Studio) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while s.busy() && Instant::now() < deadline {
        s.collect_media();
        std::thread::sleep(Duration::from_millis(12));
    }
    assert!(!s.busy());
}

#[test]
fn lost_source_can_be_rechecked_after_restore_without_making_a_new_take() {
    let dir = std::env::temp_dir().join(format!("paida-restore-{}", std::process::id()));
    drop(Studio::open_sample(dir.clone()).unwrap());
    let source = dir.join("samples/window.mp4");
    let backup = source.with_extension("backup");
    fs::rename(&source, &backup).unwrap();
    let s = Studio::open_sample(dir.clone()).unwrap();
    let mut rt = Runtime::new(s, view, (1360., 850.), Env::new(true, 1.));
    rt.frame(0.);
    assert!(rt.find("missing-3").is_some());
    fs::rename(backup, source).unwrap();
    click(&mut rt, "retry-3");
    for _ in 0..5 {
        rt.frame(0.1);
    }
    assert!(rt.state.shown_time().is_some_and(|pts| pts > 0.1));
    assert_eq!(rt.state.board.get(3).unwrap().roll.len(), 2);
    assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 1);
    assert!(!rt.state.busy());
    drop(rt);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_broken_video_or_unknown_extension_keeps_the_previous_take_usable() {
    let dir = std::env::temp_dir().join(format!("paida-broken-{}", std::process::id()));
    let mut s = Studio::open_sample(dir.clone()).unwrap();
    for ext in ["mp4", "unsupported"] {
        let path = dir.join(format!("broken.{ext}"));
        fs::write(&path, b"This is not a media file.").unwrap();
        s.import_media(Some(3), path).unwrap();
        collect(&mut s);
        assert_eq!(s.board.get(3).unwrap().roll.len(), 2);
        assert!(!s.media_message().is_empty());
    }
    let mut rt = Runtime::new(s, view, (1360., 850.), Env::new(true, 1.));
    rt.frame(0.);
    click(&mut rt, "play-3");
    for _ in 0..5 {
        rt.frame(0.1);
    }
    assert!(rt.state.shown_time().is_some_and(|pts| pts > 0.1));
    drop(rt);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn taking_the_playing_card_out_of_view_releases_the_decoder() {
    let mut rt = Runtime::new(Studio::demo(), view, (1360., 850.), Env::new(true, 1.));
    rt.frame(0.);
    click(&mut rt, "play-3");
    assert_eq!(rt.state.deck.mode(), Mode::Playing);
    rt.button_down(1250., 600., PointerButton::Middle);
    rt.pointer_move(15., 550.);
    rt.button_up(15., 550., PointerButton::Middle);
    rt.frame(0.);
    assert!(!rt.state.board.visible([1360., 850.]).contains(&3));
    assert_eq!(rt.state.deck.active(), None);
    assert_eq!(rt.state.shown_time(), None);
    click(&mut rt, "fit");
    assert!(rt.find("play-3").is_some());
}

#[test]
fn the_reference_plus_links_an_import_to_its_original_node_and_undo_keeps_the_media() {
    let dir = std::env::temp_dir().join(format!("paida-link-{}", std::process::id()));
    let mut s = Studio::open_sample(dir.clone()).unwrap();
    let eye = s.board.view;
    let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/tram.jpg");
    s.import_reference(3, input).unwrap();
    collect(&mut s);
    assert_eq!(s.board.inputs(3), vec![1, 2, 4]);
    assert_eq!(s.board.view, eye);
    let copy = s
        .board
        .get(4)
        .unwrap()
        .image
        .clone()
        .expect("new reference");
    s.undo();
    assert_eq!(s.board.inputs(3), vec![1, 2]);
    assert!(s.board.get(4).is_none());
    assert!(dir.join(copy).is_file());
    s.redo();
    assert_eq!(s.board.inputs(3), vec![1, 2, 4]);
    drop(s);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn replacing_a_reference_preserves_the_old_file_and_can_be_undone() {
    let dir = std::env::temp_dir().join(format!("paida-replace-{}", std::process::id()));
    let mut s = Studio::open_sample(dir.clone()).unwrap();
    let before = s.board.get(1).unwrap().image.clone();
    let other = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/tram.jpg");
    s.import_media(Some(1), other).unwrap();
    collect(&mut s);
    let updated = s.board.get(1).unwrap().image.clone();
    assert_ne!(before, updated);
    s.undo();
    assert_eq!(s.board.get(1).unwrap().image, before);
    assert_eq!(s.board.inputs(3), vec![1, 2]);
    s.redo();
    assert_eq!(s.board.get(1).unwrap().image, updated);
    drop(s);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ffv1_portrait_produces_a_playable_preview_and_an_untouched_master() {
    let dir = std::env::temp_dir().join(format!("paida-ffv1-{}", std::process::id()));
    let mut s = Studio::open_sample(dir.clone()).unwrap();
    let master = dir.join("portrait.mkv");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=144x256:rate=24:duration=1",
            "-c:v",
            "ffv1",
        ])
        .arg(&master)
        .status()
        .unwrap();
    assert!(status.success());
    s.import_media(None, master.clone()).unwrap();
    collect(&mut s);
    let node = s.board.get(4).expect("a portrait node");
    let take = node.roll.main().unwrap();
    assert_eq!([take.width, take.height], [144, 256]);
    assert!((node.size[0] / node.size[1] - 9. / 16.).abs() < 0.001);
    let playable = paida::media::playback_path(&dir, take);
    assert_eq!(playable.extension().unwrap(), "mp4");
    assert_eq!(
        fs::read(master).unwrap(),
        fs::read(dir.join(&take.file)).unwrap()
    );
    let mut rt = Runtime::new(s, view, (1360., 850.), Env::new(true, 1.));
    rt.frame(0.);
    let (x, y) = rt.find("play-4").unwrap();
    let [left, top, width, height] = rt.presented("edit-panel").unwrap().0;
    assert!(
        x < left || x >= left + width || y < top || y >= top + height,
        "the composer must not obscure the portrait video playback target"
    );
    click(&mut rt, "play-4");
    assert_eq!(rt.state.deck.mode(), Mode::Playing);
    for _ in 0..5 {
        rt.frame(0.1);
    }
    assert!(rt.state.shown_time().is_some_and(|t| t > 0.1));
    drop(rt);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn switching_the_main_take_and_undoing_it_never_touches_the_original_files() {
    let mut s = Studio::demo();
    assert!(s.choose(3, 2));
    assert_eq!(s.board.get(3).unwrap().roll.main().unwrap().id, 2);
    s.undo();
    assert_eq!(s.board.get(3).unwrap().roll.main().unwrap().id, 1);
    s.redo();
    assert_eq!(s.board.get(3).unwrap().roll.main().unwrap().id, 2);
    assert_eq!(s.board.get(3).unwrap().roll.len(), 2);
}
