use paida_core::{Session, project::uid, stage3d::StageOp};
use std::{fs, path::PathBuf};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn undo_then_reopen_keeps_shot_poster_on_disk() {
    let root = Scratch(std::env::temp_dir().join(format!("paida-3d-audit-{}", uid())));
    fs::create_dir_all(&root.0).unwrap();
    let mut session = Session::open(root.0.clone()).unwrap();
    let id = session
        .stage_create([0.0, 0.0], Some("双人对话"), Some("dialogue"))
        .unwrap();
    let poster = |s: &Session| {
        let stage = s.node(id).unwrap().stage.as_ref().unwrap();
        root.0.join(stage.poster.as_ref().unwrap())
    };
    let original = poster(&session);
    let original_pixels = fs::read(&original).unwrap();
    session
        .stage_apply(
            id,
            &[StageOp::RemoveActor {
                id: "actor-2".into(),
            }],
            false,
        )
        .unwrap();
    assert_eq!(session.stage_load(id).unwrap().actors.len(), 1);
    let edited = poster(&session);
    let edited_pixels = fs::read(&edited).unwrap();
    assert_ne!(edited_pixels, original_pixels);
    assert!(session.undo());
    assert_eq!(session.stage_load(id).unwrap().actors.len(), 2);
    assert_eq!(fs::read(poster(&session)).unwrap(), original_pixels);
    assert!(session.redo());
    assert_eq!(fs::read(poster(&session)).unwrap(), edited_pixels);
    assert!(session.undo());
    assert_eq!(fs::read(poster(&session)).unwrap(), original_pixels);
    session.flush().unwrap();
    drop(session);
    let reopened = Session::open(root.0.clone()).unwrap();
    assert_eq!(reopened.stage_load(id).unwrap().actors.len(), 2);
    assert_eq!(fs::read(poster(&reopened)).unwrap(), original_pixels);
    assert!(
        !edited.exists(),
        "retired redo image should be released on close"
    );
}

#[test]
fn failed_scene_exchange_keeps_the_whole_group_retryable() {
    let root = Scratch(std::env::temp_dir().join(format!("paida-3d-undo-{}", uid())));
    let mut s = Session::open(root.0.clone()).unwrap();
    let a = s
        .stage_create([0., 0.], Some("正打"), Some("dialogue"))
        .unwrap();
    let b = s
        .stage_create([320., 0.], Some("反打"), Some("dialogue"))
        .unwrap();
    s.transaction(|s| {
        for id in [a, b] {
            s.transaction(|s| {
                s.stage_apply(
                    id,
                    &[StageOp::RemoveActor {
                        id: "actor-2".into(),
                    }],
                    false,
                )?;
                Ok(())
            })?;
        }
        s.edit_text(a, Some("新机位".into()), None)
    })
    .unwrap();
    let rev = s.revision;
    let poster = s.node(b).unwrap().stage.clone().unwrap();
    let scene_file = |s: &Session, node| {
        let id = &s.node(node).unwrap().stage.as_ref().unwrap().stage_id;
        s.root.join(paida_core::stage::stage_scene_rel(id))
    };
    // On both Windows and Unix, hiding the first scene fails the second
    // exchange while undoing. The already exchanged scene must roll back.
    let file = scene_file(&s, a);
    let hidden = file.with_extension("offline");
    fs::rename(&file, &hidden).unwrap();
    assert!(s.try_undo().is_err());
    assert_eq!(s.revision, rev);
    assert_eq!(s.node(a).unwrap().title, "新机位");
    assert_eq!(s.node(b).unwrap().stage.as_ref(), Some(&poster));
    assert_eq!(s.stage_load(b).unwrap().actors.len(), 1);
    assert!(s.can_undo() && !s.can_redo());
    fs::rename(hidden, file).unwrap();
    assert!(s.undo());
    assert_eq!(s.node(a).unwrap().title, "正打");
    for id in [a, b] {
        assert_eq!(s.stage_load(id).unwrap().actors.len(), 2);
    }
    let file = scene_file(&s, b);
    let hidden = file.with_extension("offline");
    fs::rename(&file, &hidden).unwrap();
    assert!(!s.redo());
    assert!(s.can_redo());
    assert_eq!(s.stage_load(a).unwrap().actors.len(), 2);
    fs::rename(hidden, file).unwrap();
    assert!(s.redo());
    for id in [a, b] {
        assert_eq!(s.stage_load(id).unwrap().actors.len(), 1);
    }
}
