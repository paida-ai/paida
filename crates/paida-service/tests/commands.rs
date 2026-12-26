use paida_core::{
    Session,
    canvas::{Board, Kind},
    project::uid,
};
use paida_service::{
    Access, Permission, catalogue,
    dispatch::{self, Request},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

fn access() -> Access {
    Access {
        write: true,
        read_media: true,
        allow_generation: true,
        allow_director: true,
        allow_copy: true,
        desktop: true,
    }
}
fn call(session: &mut Session, tool: &str, params: Value) -> Result<Value, String> {
    dispatch::execute(session, Request::parse(access(), tool, params)?)
}
#[test]
fn access_and_discovery_match() {
    let all = catalogue(access());
    assert_eq!(all.len(), 70);
    let restricted = catalogue(Access::default());
    assert_eq!(restricted.len(), 6);
    assert!(restricted.iter().all(|s| s.permission == Permission::Read));
    let count = |a: Access| catalogue(a).len();
    assert_eq!(
        count(Access {
            allow_director: true,
            ..Default::default()
        }),
        6
    );
    assert_eq!(
        count(Access {
            read_media: true,
            ..Default::default()
        }),
        7
    );
    assert_eq!(
        count(Access {
            write: true,
            ..Default::default()
        }),
        50
    );
    assert_eq!(
        count(Access {
            write: true,
            allow_director: true,
            ..Default::default()
        }),
        50
    );
    assert_eq!(
        count(Access {
            write: true,
            read_media: true,
            ..Default::default()
        }),
        51
    );
    assert_eq!(
        count(Access {
            write: true,
            read_media: true,
            allow_copy: true,
            ..Default::default()
        }),
        52
    );
    assert_eq!(
        count(Access {
            write: true,
            allow_generation: true,
            ..Default::default()
        }),
        57
    );
    assert_eq!(
        count(Access {
            write: true,
            read_media: true,
            allow_generation: true,
            ..Default::default()
        }),
        58
    );
    assert_eq!(
        count(Access {
            write: true,
            read_media: true,
            allow_copy: true,
            allow_generation: true,
            ..Default::default()
        }),
        59
    );
    assert_eq!(
        count(Access {
            write: true,
            allow_generation: true,
            allow_director: true,
            ..Default::default()
        }),
        65
    );
    assert_eq!(
        count(Access {
            write: true,
            read_media: true,
            allow_generation: true,
            allow_director: true,
            ..Default::default()
        }),
        66
    );
    assert_eq!(
        count(Access {
            write: true,
            read_media: true,
            allow_copy: true,
            allow_generation: true,
            allow_director: true,
            ..Default::default()
        }),
        67
    );
    assert_eq!(
        count(Access {
            write: true,
            read_media: true,
            allow_copy: true,
            allow_generation: true,
            desktop: true,
            ..Default::default()
        }),
        62
    );
    assert_eq!(count(access()), 70);
    let mut names = std::collections::HashSet::new();
    for op in &all {
        assert!(names.insert(op.name));
        assert_eq!(op.input_schema["type"], "object", "{}", op.name);
        assert!(op.input_schema["additionalProperties"] == false);
        assert!(!op.description.is_empty());
        if op.permission != Permission::Read {
            assert!(Request::parse(Access::default(), op.name, json!({})).is_err());
        }
    }
    let local = Access {
        write: true,
        ..Default::default()
    };
    assert!(
        Request::parse(
            local,
            "node_create",
            json!({"kind":"image","position":[5.,6.]})
        )
        .is_ok()
    );
    for (name, args) in [
        ("media_read", json!({"node_id":1})),
        ("panorama_create", json!({"node_id":1,"method":"extend"})),
        (
            "image_retouch",
            json!({"node_id":1,"mode":"inpaint","prompt":"change"}),
        ),
        ("video_generate", json!({"node_id":1,"prompt":"test"})),
        ("task_reconcile", json!({"task_id":1})),
        ("video_player", json!({"action":"status"})),
        ("audio_player", json!({"action":"status"})),
        ("director_history", json!({})),
        ("director_current", json!({})),
        (
            "node_update",
            json!({"node_id":1,"prompt":"test","host_path":"untrusted"}),
        ),
    ] {
        assert!(Request::parse(local, name, args).is_err(), "{name}");
    }
}

#[test]
fn one_bad_reference_rolls_back_more_than_a_hundred_deltas_and_the_id_cursor() {
    let mut s = Session::preview(Board::default(), PathBuf::new());
    for i in 1..=32 {
        assert_eq!(s.create(Kind::Image, [0., 0.], "图", "").unwrap(), i);
    }
    let original = s.board.to_json().unwrap();
    let revision = s.revision;
    let selection = s.selected.clone();
    let mut batch = vec![];
    for i in 0..5 {
        batch.push(json!({"action":"create","kind":"image","position":[i,100.],"inputs":(1..=32).collect::<Vec<_>>()}));
    }
    batch.push(json!({"action":"delete","node_ids":[99999]}));
    assert!(call(&mut s, "canvas_batch", json!({"edits":batch})).is_err());
    assert_eq!(s.board.to_json().unwrap(), original);
    assert_eq!(s.selected, selection);
    assert_eq!(s.revision, revision);
    assert!(!s.can_redo());
}
#[test]
fn manual_typing_and_remote_writes_share_one_revision_and_history() {
    let mut s = Session::preview(Board::default(), PathBuf::new());
    let id = s.create(Kind::Text, [0., 0.], "text", "").unwrap();
    let r = s.type_prompt(id, "街".into(), None).unwrap();
    let v = s.type_prompt(id, "街角".into(), Some(r)).unwrap();
    assert!(
        call(
            &mut s,
            "node_update",
            json!({"node_id":id,"prompt":"stale","if_revision":r})
        )
        .is_err()
    );
    call(
        &mut s,
        "node_update",
        json!({"node_id":id,"prompt":"夕阳下的街角","if_revision":v}),
    )
    .unwrap();
    assert!(s.undo());
    assert_eq!(s.node(id).unwrap().prompt, "街角");
    call(&mut s, "canvas_undo", json!({})).unwrap();
    assert_eq!(s.node(id).unwrap().prompt, "");
    assert!(s.redo());
    assert_eq!(s.node(id).unwrap().prompt, "街角");
}

#[test]
fn partial_uploads_are_bounded_and_never_leave_a_node_after_abort() {
    let dir = std::env::temp_dir().join(format!("paida transfers {}", uid()));
    let mut s = Session::open(dir.clone()).unwrap();
    assert!(s.start_upload(None, "mkv", u64::MAX).is_err());
    assert!(s.start_upload(None, "../picture.png", 20).is_err());
    let key = s.start_upload(None, "mp4", 20 * 1024 * 1024).unwrap();
    let part = vec![1; 512 * 1024];
    assert_eq!(s.upload_part(key, 0, &part).unwrap(), part.len() as u64);
    assert!(s.upload_part(key, 0, &part).is_err());
    assert!(s.finish_upload(key).is_err());
    assert_eq!(s.upload_offset(key).unwrap(), part.len() as u64);
    assert!(s.discard_upload(key));
    s.start_upload(None, "png", 1024).unwrap();
    assert_eq!(s.board.nodes.len(), 0);
    drop(s);
    assert_eq!(
        fs::read_dir(dir.join(paida_core::project::MEDIA))
            .unwrap()
            .count(),
        0
    );
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(feature = "http")]
#[test]
fn local_access_token_is_different_after_reopening() {
    let (endpoint, _inbox) = paida_service::Endpoint::new(access(), None);
    let first = paida_service::LocalLink::open(endpoint.clone()).unwrap();
    let second = paida_service::LocalLink::open(endpoint).unwrap();
    assert!(first.url.starts_with("http://127.0.0.1:"));
    assert_ne!(first.url, second.url);
    assert!(first.token() != second.token() && first.token().len() >= 40);
}
