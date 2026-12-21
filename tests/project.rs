use paida::{
    canvas::{Board, Kind},
    project::Project,
};
use std::{fs, path::Path};

#[test]
fn a_moved_project_restores_the_view_and_selected_take_without_the_original_directory() {
    let dir = std::env::temp_dir().join(format!("paida-transfer-{}", std::process::id()));
    let old = dir.join("原机");
    let new = dir.join("换机 · test");
    fs::create_dir_all(&old).unwrap();
    {
        let book = Project::open(old.clone()).unwrap();
        let mut board = Board::default();
        let shot = board.add(Kind::Video, [28., 85.], "留在节点");
        let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/window.mp4");
        let file = book.import(&input).unwrap();
        assert!(file.is_relative());
        board.receive(shot, paida::video::Clip::new(981, file, [512, 288], 2.));
        board.view.pan([104., 10.]);
        book.save(&board).unwrap();
        assert!(Project::open(old.clone()).is_err());
    }
    fs::rename(&old, &new).unwrap();
    let current = Project::open(new.clone()).unwrap();
    let board = current.load().unwrap().unwrap();
    assert_eq!(board.view.offset, [104., 10.]);
    let clip = board.get(1).unwrap().roll.main().unwrap();
    assert!(new.join(&clip.file).is_file());
    drop(current);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn materialised_return_is_probed_and_has_its_own_offline_poster() {
    let dir = std::env::temp_dir().join(format!("paida-poster-{}", std::process::id()));
    let p = Project::open(dir.clone()).unwrap();
    let file = p
        .import(&Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/window.mp4"))
        .unwrap();
    let clip = paida::media::inspect_video(&dir, file, 238).unwrap();
    assert_eq!([clip.width, clip.height], [512, 288]);
    assert!((clip.duration - 2.).abs() < 0.05);
    let preview = dir.join(clip.file.with_extension("preview.mp4"));
    assert!(
        preview.is_file(),
        "seek proxy missing for source with B-frames"
    );
    assert_eq!(
        fs::read(dir.join(&clip.file)).unwrap(),
        include_bytes!("../samples/window.mp4")
    );
    let probe = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=has_b_frames",
            "-of",
            "csv=p=0",
        ])
        .arg(preview)
        .output()
        .unwrap();
    assert!(probe.status.success());
    assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(), "0");
    assert!(
        dir.join(clip.file.with_extension("jpg"))
            .metadata()
            .unwrap()
            .len()
            > 200
    );
    drop(p);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn relaunch_keeps_the_main_take_and_both_offline_candidates() {
    let path = std::env::temp_dir().join(format!("paida-node-{}", std::process::id()));
    {
        let mut s = paida::studio::Studio::open_project(path.clone()).unwrap();
        assert!(s.choose(3, 2));
        s.flush().unwrap();
    }
    let s = paida::studio::Studio::open_project(path.clone()).unwrap();
    let roll = &s.board.get(3).unwrap().roll;
    assert_eq!(roll.len(), 2);
    assert_eq!(roll.main().unwrap().id, 2);
    for v in roll.iter() {
        assert!(path.join(&v.file).exists());
        assert!(path.join(v.file.with_extension("jpg")).exists());
    }
    drop(s);
    fs::remove_dir_all(path).unwrap();
}

#[test]
fn moving_a_windows_project_to_another_platform_keeps_the_video_visible() {
    let path = std::env::temp_dir().join(format!("paida-路径-{}", std::process::id()));
    let book = Project::open(path.clone()).unwrap();
    let mut board = Board::default();
    let id = board.add(Kind::Video, [0., 0.], "跨平台");
    let asset = book
        .import(&Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/sync.mp4"))
        .unwrap();
    let windows_file = asset.to_str().unwrap().replace('/', "\\");
    board.receive(
        id,
        paida::video::Clip::new(21, windows_file.into(), [384, 216], 3.0),
    );
    book.save(&board).unwrap();
    let saved = book.load().unwrap().unwrap();
    let clip = saved.get(id).unwrap().roll.main().unwrap();
    assert!(path.join(&clip.file).is_file());
    let bytes = String::from_utf8(saved.to_json().unwrap()).unwrap();
    assert!(bytes.contains("episodes/ep01/assets/"));
    let movie = rune::Player::file(paida::media::playback_path(&book.root, clip));
    let mut rt = rune::Runtime::new(
        movie.clone(),
        |v, _| rune::el().size(384., 216.).video(v, rune::SurfaceFit::Fit),
        (384., 216.),
        rune::Env::new(true, 1.),
    );
    rt.frame(0.);
    rt.frame(0.);
    assert_eq!(movie.state(), rune::PlayerState::Ready);
    assert!(movie.presented_time().is_some());
    drop(rt);
    drop(movie);
    drop(book);
    fs::remove_dir_all(path).unwrap();
}
