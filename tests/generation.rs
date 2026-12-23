use paida::studio::Studio;
use std::{
    fs,
    path::Path,
    thread::sleep,
    time::{Duration, Instant},
};

#[test]
fn late_video_arrives_at_original_node_even_after_creating_a_second_one() {
    let path = std::env::temp_dir().join(format!("paida-late-{}", std::process::id()));
    let mut s = Studio::open_sample(path.clone()).unwrap();
    let original = 3;
    s.import_media(
        Some(original),
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/sync.mp4"),
    )
    .unwrap();
    let next = s
        .board
        .add(paida::canvas::Kind::Video, [11., 22.], "第二条");
    let limit = Instant::now() + Duration::from_secs(20);
    while s.busy() && Instant::now() < limit {
        s.collect_media();
        sleep(Duration::from_millis(10));
    }
    assert_eq!(s.board.get(original).unwrap().roll.len(), 3);
    assert_eq!(s.board.get(original).unwrap().roll.main().unwrap().id, 1);
    assert!(s.board.get(next).unwrap().roll.is_empty());
    s.flush().unwrap();
    drop(s);
    fs::remove_dir_all(path).unwrap();
}

#[test]
fn stopping_an_idle_job_is_not_added_as_a_new_take() {
    let path = std::env::temp_dir().join(format!("paida-stop-{}", std::process::id()));
    let mut s = Studio::open_sample(path.clone()).unwrap();
    assert!(!s.stop_generation(3));
    assert!(!s.busy());
    assert_eq!(s.board.get(3).unwrap().roll.len(), 2);
    drop(s);
    fs::remove_dir_all(path).unwrap();
}
