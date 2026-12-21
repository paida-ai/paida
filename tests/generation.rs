use paida::studio::Studio;
use std::{
    fs,
    path::Path,
    thread::sleep,
    time::{Duration, Instant},
};

fn press(rt: &mut rune::Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
}

#[test]
fn late_video_arrives_at_original_node_even_after_creating_a_second_one() {
    let path = std::env::temp_dir().join(format!("paida-late-{}", std::process::id()));
    let mut s = Studio::open_project(path.clone()).unwrap();
    let original = 3;
    s.import_media(
        Some(original),
        Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/sync.mp4"),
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
#[ignore = "explicit local model, weights and FFmpeg required"]
fn live_generated_take_is_selectable_and_remains_playable_after_restart() {
    let path = std::env::var_os("PAIDA_GENERATED_EVIDENCE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("paida-live-{}", std::process::id())));
    let mut s = Studio::open_project(path.clone()).unwrap();
    let id = 3;
    let before = s.board.get(id).unwrap().roll.len();
    let task=s.generate(id,"A red tram moving through the streets of a rainy city, amber headlights, cinematic teal shadows").unwrap();
    let limit = Instant::now() + Duration::from_secs(1200);
    while s.busy() && Instant::now() < limit {
        s.collect_media();
        sleep(Duration::from_millis(75));
    }
    let n = s.board.get(id).unwrap();
    assert_eq!(n.roll.len(), before + 1, "{}", s.media_message());
    assert_ne!(n.roll.main().unwrap().id, task);
    let previous = n.roll.main().unwrap().id;
    let duration = n.roll.clip(task).unwrap().duration;
    let mut rt = rune::Runtime::new(
        s,
        paida::studio::view,
        (1360., 850.),
        rune::Env::new(true, 1.),
    );
    rt.frame(0.);
    let eye = rt.state.board.view;
    press(&mut rt, "open-history-3");
    // The generator appends its result, so one step back wraps to it.
    press(&mut rt, "prev-take");
    press(&mut rt, &format!("play-3-{task}"));
    for _ in 0..6 {
        rt.frame(duration / 12.);
    }
    let playing = rt
        .state
        .shown_time()
        .expect("actual new take presented on the board");
    assert!(playing > 0. && playing < duration);
    assert_eq!(
        rt.state.board.get(id).unwrap().roll.main().unwrap().id,
        previous
    );
    press(&mut rt, &format!("choose-3-{task}"));
    assert_eq!(rt.state.board.view, eye);
    rt.state.flush().unwrap();
    drop(rt);
    let s = Studio::open_project(path.clone()).unwrap();
    let clip = s.board.get(id).unwrap().roll.main().unwrap();
    assert_eq!(clip.id, task);
    let p = rune::Player::file(s.root.join(&clip.file));
    let mut rt = rune::Runtime::new(
        p.clone(),
        |v, _| rune::el().size(448., 252.).video(v, rune::SurfaceFit::Fit),
        (448., 252.),
        rune::Env::new(true, 1.),
    );
    rt.frame(0.);
    rt.frame(0.);
    assert_eq!(p.state(), rune::PlayerState::Ready);
    p.seek(clip.duration / 2.);
    rt.frame(0.);
    let pts = p
        .presented_time()
        .expect("generated result must be decoded");
    assert!(pts > 0.);
    println!(
        "LOCAL GENERATION target={id} take={task} {}x{} duration={} s PTS={pts:.4} path={}",
        clip.width,
        clip.height,
        clip.duration,
        clip.file.display()
    );
    drop(rt);
    drop(p);
    let mut reopened = rune::Runtime::new(
        s,
        paida::studio::view,
        (1360., 850.),
        rune::Env::new(true, 1.),
    );
    reopened.frame(0.);
    press(&mut reopened, "play-3");
    for _ in 0..6 {
        reopened.frame(duration / 12.);
    }
    let after = reopened.state.shown_time().unwrap();
    assert!(after > 0. && after < duration);
    println!(
        "RETURN TO NODE take={task} before selection PTS={playing:.4} reopened selected PTS={after:.4}"
    );
}

#[test]
fn stopped_local_job_is_not_added_as_a_new_take() {
    let path = std::env::temp_dir().join(format!("paida-stop-{}", std::process::id()));
    let mut s = Studio::open_project(path.clone()).unwrap();
    assert!(!s.stop_generation());
    assert!(!s.busy());
    assert_eq!(s.board.get(3).unwrap().roll.len(), 2);
    drop(s);
    fs::remove_dir_all(path).unwrap();
}

#[test]
#[ignore = "requires a configured local Python binary"]
fn cancelling_a_submission_releases_the_worker_and_preserves_the_main_take() {
    let path = std::env::temp_dir().join(format!("paida-cancel-{}", std::process::id()));
    let mut s = Studio::open_project(path.clone()).unwrap();
    let id = s.generate(3, "A misty mountain").unwrap();
    sleep(Duration::from_millis(350));
    assert!(s.busy());
    assert!(s.stop_generation());
    let deadline = Instant::now() + Duration::from_secs(8);
    while s.busy() && Instant::now() < deadline {
        s.collect_media();
        sleep(Duration::from_millis(25));
    }
    assert!(!s.busy(), "worker failed to stop");
    assert!(s.media_message().contains("停止"));
    let roll = &s.board.get(3).unwrap().roll;
    assert!(roll.clip(id).is_none());
    assert_eq!(roll.main().unwrap().id, 1);
    drop(s);
    fs::remove_dir_all(path).unwrap();
}
