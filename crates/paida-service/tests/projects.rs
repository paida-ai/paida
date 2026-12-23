use paida_core::{Session, project::uid};
use paida_service::{
    Access,
    dispatch::{self, Request},
};
use serde_json::{Value, json};
use std::fs;

fn write() -> Access {
    Access {
        write: true,
        ..Default::default()
    }
}

fn run(session: &mut Session, name: &str, params: Value) -> Result<Value, String> {
    dispatch::execute(session, Request::parse(write(), name, params)?)
}

#[test]
fn title_edit_is_scoped_versioned_undoable_and_portable() {
    let root = std::env::temp_dir().join(format!("private-root-{}", uid()));
    let mut s = Session::open(root.clone()).unwrap();
    s.flush().unwrap();
    let initial = run(&mut s, "canvas_state", json!({})).unwrap();
    assert!(!initial.to_string().contains("private-root-"));
    assert!(initial["project_title"].is_null());
    assert!(Request::parse(Access::default(), "project_rename", json!({"title":"甲"})).is_err());
    assert!(
        Request::parse(
            write(),
            "project_rename",
            json!({"title":"甲","path":"/tmp"})
        )
        .is_err()
    );
    let before = s.revision;
    for name in [String::new(), "  ".into(), "甲\n乙".into(), "剧".repeat(51)] {
        assert!(run(&mut s, "project_rename", json!({"title":name})).is_err());
    }
    assert_eq!(before, s.revision);
    let name = "海边的车站 / 试拍 🎞";
    let reply = run(
        &mut s,
        "project_rename",
        json!({"title":format!(" {name} "),"if_revision":before}),
    )
    .unwrap();
    assert_eq!(reply["project_title"], name);
    assert_eq!(s.revision, before + 1);
    assert!(
        run(
            &mut s,
            "project_rename",
            json!({"title":"旧版本","if_revision":before})
        )
        .is_err()
    );
    run(&mut s, "project_rename", json!({"title":name})).unwrap();
    assert_eq!(s.revision, before + 1);
    run(&mut s, "canvas_undo", json!({})).unwrap();
    assert!(run(&mut s, "canvas_state", json!({})).unwrap()["project_title"].is_null());
    run(&mut s, "canvas_redo", json!({})).unwrap();
    run(&mut s, "project_save", json!({})).unwrap();
    drop(s);
    let moved = root.with_file_name(format!("moved-{}", uid()));
    fs::rename(&root, &moved).unwrap();
    let mut s = Session::open(moved.clone()).unwrap();
    assert_eq!(
        run(&mut s, "canvas_state", json!({})).unwrap()["project_title"],
        name
    );
    run(&mut s, "project_rename", json!({"title":"剧".repeat(50)})).unwrap();
    drop(s);
    fs::remove_dir_all(moved).unwrap();
}
#[test]
fn project_copy_needs_an_explicit_destination_and_never_copies_unregistered_files() {
    use paida_core::{canvas::Kind, project::MEDIA, video::Clip};
    let base = std::env::temp_dir().join(format!("paida-duplicate-{}", uid()));
    let source = base.join("source");
    let library = base.join("目标");
    let mut session = Session::open(source.clone()).unwrap();
    let rel = std::path::Path::new(MEDIA).join("clip.mp4");
    fs::write(source.join(&rel), b"selected").unwrap();
    fs::write(source.join(rel.with_extension("poster.png")), b"frame").unwrap();
    fs::write(source.join(rel.with_extension("preview.mp4")), b"preview").unwrap();
    fs::write(source.join(MEDIA).join("other.jpg"), b"private").unwrap();
    fs::write(source.join("generation.json"), b"secret").unwrap();
    let b = session.create(Kind::Video, [20., 30.], "分镜", "").unwrap();
    assert!(
        session
            .board
            .receive(b, Clip::new(1, rel.clone(), [12, 16], 1.))
    );
    let second = std::path::Path::new(MEDIA).join("other.mov");
    fs::write(source.join(&second), b"alternate").unwrap();
    assert!(
        session
            .board
            .receive(b, Clip::new(2, second.clone(), [12, 16], 1.))
    );
    session.rename_project("夜班").unwrap();
    session.flush().unwrap();

    for write in [false, true] {
        for read_media in [false, true] {
            for allow_copy in [false, true] {
                let granted = Access {
                    write,
                    read_media,
                    allow_copy,
                    ..Default::default()
                };
                let available = write && read_media && allow_copy;
                assert_eq!(
                    paida_service::catalogue(granted)
                        .iter()
                        .any(|s| s.name == "project_duplicate"),
                    available
                );
                assert_eq!(
                    Request::parse(granted, "project_duplicate", json!({})).is_ok(),
                    available
                );
            }
        }
    }
    let access = Access {
        write: true,
        read_media: true,
        allow_copy: true,
        ..Default::default()
    };
    let copy = || Request::parse(access, "project_duplicate", json!({})).unwrap();
    assert!(Request::parse(access, "project_duplicate", json!({"path":"other"})).is_err());
    assert!(dispatch::execute(&mut session, copy()).is_err());
    session.copy_library = Some(library.clone());
    let rev = session.revision;
    let task = dispatch::execute(&mut session, copy()).unwrap()["task_id"]
        .as_u64()
        .unwrap();
    session.rename_project("夜班 · 改稿").unwrap();
    let start = std::time::Instant::now();
    while session.busy() {
        session.collect_media();
        assert!(start.elapsed().as_secs() < 10);
        std::thread::yield_now();
    }
    assert_eq!(session.revision, rev + 1);
    let receipt = session.jobs.receipt(task).unwrap();
    assert_eq!(receipt.status, "completed", "{}", receipt.message);
    assert!(receipt.node_id.is_none());
    let target = session.jobs.ready_projects.pop().unwrap();
    assert!(
        target
            .canonicalize()
            .unwrap()
            .starts_with(library.canonicalize().unwrap())
    );
    assert!(!target.join("generation.json").exists());
    assert!(!target.join(MEDIA).join("other.jpg").exists());
    let clone = Session::open(target.clone()).unwrap();
    assert_eq!(clone.board.project_title.as_deref(), Some("夜班 副本"));
    assert_eq!(clone.board.get(b).unwrap().roll.len(), 2);
    assert_eq!(fs::read(target.join(&second)).unwrap(), b"alternate");
    assert_eq!(
        fs::read(target.join(rel.with_extension("poster.png"))).unwrap(),
        b"frame"
    );
    assert_eq!(
        fs::read(target.join(rel.with_extension("preview.mp4"))).unwrap(),
        b"preview"
    );
    fs::write(target.join(&rel), b"replaced").unwrap();
    assert_eq!(fs::read(source.join(&rel)).unwrap(), b"selected");
    drop(clone);
    fs::remove_file(source.join(&second)).unwrap();
    let broken = dispatch::execute(&mut session, copy()).unwrap()["task_id"]
        .as_u64()
        .unwrap();
    while session.busy() {
        session.collect_media();
        assert!(start.elapsed().as_secs() < 10);
        std::thread::yield_now();
    }
    assert_eq!(session.jobs.receipt(broken).unwrap().status, "failed");
    assert!(session.jobs.ready_projects.is_empty());
    assert_eq!(library.read_dir().unwrap().count(), 1);
    drop(session);
    fs::remove_dir_all(base).unwrap();
}
