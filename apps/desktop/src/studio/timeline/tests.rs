//! Full workspace tests use real Rune hits and the existing local sample
//! clips. No generation service, upload or personal project is involved.
use super::*;
use crate::{
    canvas::ProjectKind,
    project::{MEDIA, uid},
    video::Clip,
};
use paida_core::{Session, audio::AudioAsset};
use rune::{Cx, Env, Mods, Runtime};
use std::{fs, path::Path};

type Ui = Runtime<Studio>;

const MOVIE: Id = 1;
const OTHER: Id = 2;
const VOICE: Id = 3;
const AMBIENCE: Id = 4;
const EDIT: Id = 5;

fn scene(s: &Studio, cx: &mut Cx<Studio>) -> El {
    crate::studio::view(s, cx).key_layer(crate::studio::on_key)
}
fn frame(ui: &mut Ui) {
    ui.invalidate();
    ui.frame(0.);
}
fn key(ui: &mut Ui, key: Key, shift: bool) {
    ui.key(KeyEvent {
        key,
        mods: Mods {
            shift,
            ..Default::default()
        },
    });
    frame(ui);
}
fn tag(name: &str) -> String {
    format!("timeline-{name}-{EDIT}")
}
fn click(ui: &mut Ui, name: &str) {
    let k = tag(name);
    let (x, y) = ui.find(&k).unwrap_or_else(|| panic!("missing {k}"));
    ui.pointer_move(x, y);
    ui.pointer_down(x, y);
    ui.pointer_up(x, y);
    frame(ui);
}

fn clip(root: &Path, name: &str, take: Id) -> Clip {
    let relative = Path::new(MEDIA).join(format!("{name}.mp4"));
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
    let destination = root.join(&relative);
    fs::copy(samples.join(format!("{name}.mp4")), destination).unwrap();
    fs::copy(
        samples.join(format!("{name}.jpg")),
        root.join(relative.with_extension("poster.png")),
    )
    .unwrap();
    Clip::new(take, relative, [512, 288], 2.)
}
fn audio(s: &mut Session, id: Id, title: &str) {
    let src = s.create(Kind::Audio, [0., 2000.], title, "").unwrap();
    assert_eq!(src, id);
    let mut n = s.node(src).unwrap().clone();
    let path = Path::new(MEDIA).join(format!("{id}.wav"));
    // One second of normalized mono, little-endian PCM.
    let mut bytes = b"RIFF".to_vec();
    bytes.extend(88_236_u32.to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16_u32.to_le_bytes());
    bytes.extend([1, 0, 1, 0]);
    bytes.extend(44_100_u32.to_le_bytes());
    bytes.extend(88_200_u32.to_le_bytes());
    bytes.extend([2, 0, 16, 0]);
    bytes.extend(b"data");
    bytes.extend(88_200_u32.to_le_bytes());
    bytes.resize(88_244, 0);
    fs::write(s.root.join(&path), bytes).unwrap();
    n.audio = Some(AudioAsset::new(50 + id, path, 1000, vec![0; 30]));
    s.board.put(n);
}

fn fixture(parent: &Path) -> PathBuf {
    let mut session = Session::create_project(parent, ProjectKind::Drama).unwrap();
    let root = session.root.clone();
    fs::create_dir_all(root.join(MEDIA)).unwrap();
    assert_eq!(
        session
            .create(Kind::Video, [0., 1700.], "窗边", "")
            .unwrap(),
        MOVIE
    );
    assert_eq!(
        session
            .create(Kind::Video, [800., 1700.], "回头", "")
            .unwrap(),
        OTHER
    );
    let first = clip(&root, "window", 10);
    let mut alternate = clip(&root, "turn", 11);
    assert!(session.board.receive(MOVIE, first));
    assert!(session.board.receive(MOVIE, alternate.clone()));
    alternate.id = 12;
    assert!(session.board.receive(OTHER, alternate));
    audio(&mut session, VOICE, "对白");
    audio(&mut session, AMBIENCE, "环境");
    let id = session
        .create(Kind::Timeline, [200., 440.], "多轨剪辑器", "")
        .unwrap();
    assert_eq!(id, EDIT);
    session.board.view.zoom = 5. / 6.;
    session.flush().unwrap();
    root
}
fn run(night: bool, case: impl FnOnce(&mut Ui)) {
    let parent = std::env::temp_dir().join(format!("paida-rune-timeline-{}", uid()));
    let project = fixture(&parent);
    let mut studio = Studio::open_project(project.clone()).unwrap();
    studio.enter_stage(shell::Stage::Assets);
    let mut ui = Runtime::new(studio, scene, (1370., 932.), Env::new(night, 1.));
    frame(&mut ui);
    case(&mut ui);
    assert!(
        ui.state
            .session
            .jobs
            .receipts()
            .all(|r| r.service_id.is_none() && r.external_id.is_none())
    );
    let position = ui.state.node(EDIT).unwrap().pos;
    let timeline = ui.state.board.timeline(EDIT);
    ui.state.flush().unwrap();
    // Release the desktop's exclusive project lock before reopening.
    drop(ui);
    let reopened = Session::open(project).unwrap();
    assert_eq!(reopened.node(EDIT).unwrap().pos, position);
    assert_eq!(reopened.board.timeline(EDIT), timeline);
    drop(reopened);
    fs::remove_dir_all(parent).unwrap();
}

#[test]
fn picker_and_reorder_are_persistent_and_full_screen_edits_the_same_cut() {
    run(true, |ui| {
        for k in ["ruler", "eye", "play", "scale", "add", "expand"] {
            assert!(ui.find(&tag(k)).is_some(), "{k}");
        }
        let [_, _, width, height] = ui.presented(&format!("node-body-{EDIT}")).unwrap().0;
        assert!((width - 1000.).abs() < 1. && (height - 193.33).abs() < 1.);
        click(ui, "add");
        assert!(ui.find(&tag("picker")).is_some());
        key(ui, Key::Escape, false);
        assert!(ui.find(&tag("picker")).is_none());
        click(ui, "add");
        click(ui, "pick-1");
        assert_eq!(ui.state.board.cut_ids(), [MOVIE]);
        assert_eq!(ui.state.board.inputs(EDIT), [MOVIE]);
        let main = ui.state.node(MOVIE).unwrap().roll.main().unwrap().id;
        click(ui, "take");
        assert_ne!(ui.state.node(MOVIE).unwrap().roll.main().unwrap().id, main);
        click(ui, "replace");
        click(ui, "pick-2");
        assert_eq!(ui.state.board.cut_ids(), [OTHER]);
        click(ui, "append");
        click(ui, "pick-1");
        assert_eq!(ui.state.board.cut_ids(), [OTHER, MOVIE]);
        click(ui, "left");
        assert_eq!(ui.state.board.cut_ids(), [MOVIE, OTHER]);
        key(ui, Key::Right, true);
        assert_eq!(ui.state.board.cut_ids(), [OTHER, MOVIE]);
        click(ui, "trash");
        assert_eq!(ui.state.board.cut_ids(), [OTHER]);
        assert!(ui.state.node(MOVIE).is_ok());
        click(ui, "undo");
        assert_eq!(ui.state.board.cut_ids(), [OTHER, MOVIE]);
        click(ui, "redo");
        assert_eq!(ui.state.board.cut_ids(), [OTHER]);
        click(ui, "undo");
        click(ui, "expand");
        assert!(ui.find("timeline-full").is_some());
        click(ui, "draft");
        click(ui, "sequence");
        assert_eq!(ui.state.shell.work.stage, shell::Stage::Edit);
        assert_eq!(ui.state.board.cut_ids(), [OTHER, MOVIE]);
    });
}

#[test]
fn two_parallel_sound_tracks_and_transport_use_the_project_files() {
    run(false, |ui| {
        click(ui, "add");
        click(ui, "picker-audio");
        click(ui, "pick-3");
        click(ui, "soundtrack");
        click(ui, "pick-4");
        assert_eq!(ui.state.board.inputs(EDIT), [VOICE, AMBIENCE]);
        click(ui, "lane-mute-3");
        assert!(ui.state.timeline.muted.contains(&VOICE));
        click(ui, "add");
        click(ui, "pick-1");
        click(ui, "append");
        click(ui, "pick-2");
        click(ui, "clip-1");
        assert_eq!(ui.state.timeline.cursor, 0.);
        assert!(ui.find(&tag("monitor")).is_some());
        click(ui, "eye");
        assert!(ui.find(&tag("monitor")).is_none());
        click(ui, "eye-off");
        assert!(ui.find(&tag("monitor")).is_some());
        click(ui, "volume");
        assert!(ui.state.timeline.silent);
        click(ui, "play");
        assert!(ui.state.timeline.running(EDIT));
        key(ui, Key::Text(" ".into()), false);
        assert!(!ui.state.timeline.running(EDIT));
        let [x, y, w, h] = ui.presented(&tag("ruler")).unwrap().0;
        let y = y + h / 2.;
        ui.pointer_down(x + w * 0.06, y);
        ui.pointer_move(x + w * 0.25, y);
        frame(ui);
        ui.pointer_up(x + w * 0.25, y);
        frame(ui);
        assert!((ui.state.timeline.cursor - 2.5).abs() < 0.04);
        assert_eq!(
            ui.state
                .timeline
                .snapshot
                .at(ui.state.timeline.cursor)
                .unwrap()
                .node_id,
            OTHER
        );
        assert!(!ui.state.timeline.running(EDIT));
        key(ui, Key::Right, false);
        assert!((ui.state.timeline.cursor - 2.5 - 1. / 24.).abs() < 0.04);
        click(ui, "sound-4");
        key(ui, Key::Delete, false);
        assert!(!ui.state.board.has_link(AMBIENCE, EDIT));
        assert!(ui.state.board.has_link(VOICE, EDIT));
        assert!(ui.state.node(AMBIENCE).is_ok());
        click(ui, "undo");
        assert!(ui.state.board.has_link(AMBIENCE, EDIT));
    });
}

#[test]
fn dragging_the_title_moves_the_persisted_card_without_reordering_sources() {
    run(true, |ui| {
        click(ui, "add");
        click(ui, "pick-2");
        let k = format!("handle-{EDIT}");
        let (x, y) = ui.find(&k).expect("timeline header");
        let before = ui.state.node(EDIT).unwrap().pos;
        ui.pointer_move(x, y);
        ui.pointer_down(x, y);
        ui.pointer_move(x + 72., y - 40.);
        frame(ui);
        ui.pointer_up(x + 72., y - 40.);
        frame(ui);
        let after = ui.state.node(EDIT).unwrap().pos;
        assert_ne!(before, after);
        assert_eq!(ui.state.board.cut_ids(), [OTHER]);
    });
}

#[test]
fn full_screen_library_can_find_edit_and_annotate_a_cut_without_losing_the_canvas() {
    run(true, |ui| {
        let before = ui.state.shell.work.assistant;
        click(ui, "expand");
        assert!(ui.find("timeline-full").is_some());
        assert!(ui.find(&tag("empty-upload")).is_some());
        assert!(ui.find(&tag("create")).is_some());
        assert!(ui.find(&tag("upload")).is_some());
        click(ui, "library-toggle");
        assert!(ui.find(&tag("upload")).is_none());
        click(ui, "library-toggle");
        let (x, y) = ui.find("timeline-search").unwrap();
        ui.pointer_down(x, y);
        ui.pointer_up(x, y);
        ui.ime(rune::Ime::Commit("回头".into()));
        frame(ui);
        assert!(ui.find(&tag("pick-2")).is_some());
        assert!(ui.find(&tag("pick-1")).is_none());
        click(ui, "search-clear");
        click(ui, "pick-1");
        assert_eq!(ui.state.board.cut_ids(), [MOVIE]);
        click(ui, "filter");
        assert!(ui.find(&tag("pick-1")).is_none());
        click(ui, "picker-audio");
        click(ui, "pick-3");
        assert_eq!(ui.state.board.inputs(EDIT), [MOVIE, VOICE]);
        click(ui, "ratio");
        click(ui, "ratio-2");
        let [_, _, w, h] = ui.presented(&tag("monitor")).unwrap().0;
        assert!((w / h - 9. / 16.).abs() < 0.02);
        click(ui, "note");
        assert!(ui.find("timeline-note-field").is_some());
        ui.ime(rune::Ime::Commit("停顿一下再看向车窗".into()));
        frame(ui);
        click(ui, "save-note");
        assert!(ui.state.node(EDIT).unwrap().prompt.contains("停顿一下"));
        click(ui, "back");
        assert!(ui.find("timeline-full").is_none());
        assert_eq!(ui.state.shell.work.assistant, before);
        assert_eq!(ui.state.shell.work.stage, shell::Stage::Assets);
        assert_eq!(ui.state.board.cut_ids(), [MOVIE]);
        assert!(ui.find(&tag("clip-1")).is_some());
    });
}

#[test]
fn both_export_buttons_share_a_real_local_task_and_only_publish_a_separate_project_video() {
    use std::time::{Duration, Instant};
    run(true, |ui| {
        click(ui, "add");
        click(ui, "pick-1");
        click(ui, "download");
        assert!(ui.find(&tag("export-dialog")).is_some());
        click(ui, "export-dismiss");
        assert!(ui.state.jobs.receipts().next().is_none());
        click(ui, "expand");
        click(ui, "pick-2");
        click(ui, "picker-audio");
        click(ui, "pick-3");
        click(ui, "export");
        click(ui, "export-original");
        click(ui, "export-submit");
        let start = Instant::now();
        loop {
            ui.state.collect_media();
            let receipt = ui
                .state
                .jobs
                .receipts()
                .next()
                .expect("local export queued");
            if receipt.status != "running" {
                assert_eq!(receipt.status, "completed", "{}", receipt.message);
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "export timed out"
            );
            std::thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(ui.state.jobs.receipts().count(), 1);
        let result = ui.state.jobs.receipts().next().unwrap().node_id.unwrap();
        assert_ne!(result, EDIT);
        assert_eq!(ui.state.board.cut_ids(), [MOVIE, OTHER]);
        let clip = ui.state.node(result).unwrap().roll.main().unwrap();
        assert!(ui.state.root.join(&clip.file).is_file());
        assert!((clip.duration - 4.).abs() < 0.04);
        frame(ui);
        assert!(ui.find(&tag("export-save")).is_some());
        click(ui, "export-locate");
        assert!(ui.find("timeline-full").is_none());
        assert_eq!(ui.state.session.selected, [result]);
    });
}

#[test]
fn full_screen_accepts_local_drops_but_only_adds_the_chosen_shot_to_the_timeline() {
    use std::time::{Duration, Instant};
    run(false, |ui| {
        click(ui, "expand");
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
        let area = ui.presented(&tag("preview")).unwrap().0;
        let center = Some((area[0] + area[2] / 2., area[1] + 80.));
        ui.drop_files(vec![samples.join("window.jpg")], center);
        frame(ui);
        assert_eq!(ui.state.session.jobs.receipts().count(), 0);
        ui.drop_files(vec![samples.join("turn.mp4")], center);
        frame(ui);
        let start = Instant::now();
        loop {
            ui.state.collect_media();
            let task = ui.state.jobs.receipts().next().expect("local media import");
            if task.status != "running" {
                assert_eq!(task.status, "completed", "{}", task.message);
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(15));
        }
        frame(ui);
        assert!(ui.find("timeline-full").is_some());
        let source = ui.state.jobs.receipts().next().unwrap().node_id.unwrap();
        assert_eq!(ui.state.node(source).unwrap().size, [568., 320.]);
        assert!(ui.state.board.cut_ids().is_empty());
        let loaded = ui.presented(&tag(&format!("pick-{source}"))).unwrap().0;
        let previous = ui.presented(&tag("pick-2")).unwrap().0;
        assert!(
            loaded[1] + loaded[3] <= previous[1],
            "imported row {loaded:?} overlaps {previous:?}"
        );
        click(ui, &format!("pick-{source}"));
        assert_eq!(ui.state.board.cut_ids(), [source]);
        click(ui, "back");
        assert_eq!(ui.state.selected.as_slice(), [EDIT]);
    });
}
