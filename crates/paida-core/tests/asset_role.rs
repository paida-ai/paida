use paida_core::{
    Session,
    canvas::{AssetRole, Board, Kind},
    project::uid,
};
use serde_json::json;
use std::{fs, path::PathBuf};

const ALL_ROLES: [(AssetRole, &str); 8] = [
    (AssetRole::Plain, "plain"),
    (AssetRole::Character, "character"),
    (AssetRole::Scene, "scene"),
    (AssetRole::Prop, "prop"),
    (AssetRole::Script, "script"),
    (AssetRole::Dialogue, "dialogue"),
    (AssetRole::Note, "note"),
    (AssetRole::Storyboard, "storyboard"),
];

#[test]
fn asset_role_serde_schema_and_kind_matrix() {
    for (role, wire) in ALL_ROLES {
        assert_eq!(serde_json::to_value(role).unwrap(), json!(wire));
        assert_eq!(serde_json::from_value::<AssetRole>(json!(wire)).unwrap(), role);
        for kind in [Kind::Image, Kind::Text, Kind::Video] {
            let expected = match role {
                AssetRole::Plain => true,
                AssetRole::Character | AssetRole::Scene | AssetRole::Prop => kind == Kind::Image,
                AssetRole::Script | AssetRole::Dialogue | AssetRole::Note | AssetRole::Storyboard => {
                    kind == Kind::Text
                }
            };
            assert_eq!(role.allows(kind), expected, "{role:?} on {kind:?}");
            assert_eq!(role.validate(kind).is_ok(), expected, "{role:?} on {kind:?}");
        }
    }
    let schema = serde_json::to_value(schemars::schema_for!(AssetRole)).unwrap();
    let expected: Vec<&str> = ALL_ROLES.iter().map(|(_, name)| *name).collect();
    assert_eq!(schema["enum"], json!(expected));
}

#[test]
fn legacy_title_inference_and_explicit_override() {
    let cases = [
        (Kind::Image, "角色 01", AssetRole::Character),
        (Kind::Image, "场景 02", AssetRole::Scene),
        (Kind::Image, "道具 03", AssetRole::Prop),
        (Kind::Text, "剧本 04", AssetRole::Script),
        (Kind::Text, "对白与声音 05", AssetRole::Dialogue),
        (Kind::Text, "导演手记 06", AssetRole::Note),
        (Kind::Text, "创作想法 07", AssetRole::Note),
        (Kind::Text, "分镜大纲 08", AssetRole::Storyboard),
        (Kind::Image, "角色  ·  林岚", AssetRole::Character),
        (Kind::Image, "角色 · 造型", AssetRole::Character),
        (Kind::Image, "场景 · 环境", AssetRole::Scene),
        (Kind::Image, "角色 01 · 副本", AssetRole::Character),
        (Kind::Image, "角色  ·  林岚 · 副本", AssetRole::Character),
        (Kind::Text, "剧本 04 · 副本 · 副本", AssetRole::Script),
        (Kind::Image, "角色研究.jpg", AssetRole::Plain),
        (Kind::Image, "角色 01.jpg", AssetRole::Plain),
        (Kind::Image, "角色 01 草稿", AssetRole::Plain),
        (Kind::Image, "角色", AssetRole::Plain),
        (Kind::Image, "角色·林岚", AssetRole::Plain),
        (Kind::Image, "角色  ·  ", AssetRole::Plain),
        (Kind::Image, "角色研究.jpg · 副本", AssetRole::Plain),
        (Kind::Text, "角色 01", AssetRole::Plain),
        (Kind::Image, "剧本 04", AssetRole::Plain),
        (Kind::Video, "角色 01", AssetRole::Plain),
        (Kind::Video, "剧本 04", AssetRole::Plain),
    ];
    for (kind, title, expected) in cases {
        let mut s = Session::preview(Board::default(), PathBuf::new());
        let id = s.create(kind, [0., 0.], title, "角色 01 剧本 04").unwrap();
        let node = s.node(id).unwrap();
        assert!(node.asset_role.is_none());
        assert_eq!(node.role(), expected, "{kind:?} {title:?}");
    }

    let mut s = Session::preview(Board::default(), PathBuf::new());
    let plain_id = s
        .create_with_role(Kind::Image, [0., 0.], "角色 01", "", Some(AssetRole::Plain))
        .unwrap();
    let char_id = s
        .create_with_role(Kind::Image, [0., 0.], "林岚", "", Some(AssetRole::Character))
        .unwrap();
    assert_eq!(s.node(plain_id).unwrap().role(), AssetRole::Plain);
    assert_eq!(s.node(char_id).unwrap().role(), AssetRole::Character);
}

#[test]
fn legacy_json_omits_field_and_rejects_invalid_roles() {
    let mut b = Board::default();
    let img = b.add(Kind::Image, [0., 0.], "角色 01");
    let txt = b.add(Kind::Text, [10., 0.], "剧本 04");
    let vid = b.add(Kind::Video, [20., 0.], "成片");
    let raw = String::from_utf8(b.to_json().unwrap()).unwrap();
    assert!(!raw.contains("asset_role"));

    let loaded = Board::from_json(raw.as_bytes()).unwrap();
    assert_eq!(loaded.get(img).unwrap().asset_role, None);
    assert_eq!(loaded.get(img).unwrap().role(), AssetRole::Character);
    assert_eq!(loaded.get(txt).unwrap().role(), AssetRole::Script);
    assert_eq!(loaded.get(vid).unwrap().role(), AssetRole::Plain);
    assert!(!String::from_utf8(loaded.to_json().unwrap()).unwrap().contains("asset_role"));

    let mut base: serde_json::Value = serde_json::from_str(&raw).unwrap();
    for (node_id, bad_role) in [
        (img, json!("actor")),
        (img, json!("Character")),
        (img, json!("script")),
        (txt, json!("character")),
        (vid, json!("prop")),
        (vid, json!("storyboard")),
    ] {
        let mut copy = base.clone();
        copy["nodes"][node_id.to_string()]["asset_role"] = bad_role.clone();
        assert!(
            Board::from_json(&serde_json::to_vec(&copy).unwrap()).is_err(),
            "node {node_id} with role {bad_role} must fail"
        );
    }

    for node_id in [img, txt, vid] {
        base["nodes"][node_id.to_string()]["asset_role"] = json!("plain");
    }
    let ok = Board::from_json(&serde_json::to_vec(&base).unwrap()).unwrap();
    assert_eq!(ok.get(img).unwrap().role(), AssetRole::Plain);
    assert_eq!(ok.get(txt).unwrap().role(), AssetRole::Plain);
    assert_eq!(ok.get(vid).unwrap().role(), AssetRole::Plain);
}

#[test]
fn rename_duplicate_clone_undo_redo_and_reopen_preserve_roles() {
    let base = std::env::temp_dir().join(format!("paida-asset-role-{}", uid()));
    let source = base.join("source");
    let library = base.join("library");
    {
        let mut s = Session::open(source.clone()).unwrap();
        let legacy = s.create(Kind::Image, [0., 0.], "角色 01", "").unwrap();
        let scene = s.create(Kind::Image, [10., 0.], "场景 02", "").unwrap();
        let explicit_plain = s
            .create_with_role(Kind::Image, [20., 0.], "角色 01", "", Some(AssetRole::Plain))
            .unwrap();
        let explicit_char = s
            .create_with_role(Kind::Image, [30., 0.], "主角图", "", Some(AssetRole::Character))
            .unwrap();
        let rev = s.revision;
        assert!(
            s.create_with_role(Kind::Text, [40., 0.], "坏节点", "", Some(AssetRole::Scene))
                .is_err()
        );
        assert!(
            s.edit_text_with_role(legacy, Some("改名".into()), None, Some(AssetRole::Script))
                .is_err()
        );
        assert_eq!(s.revision, rev);
        assert_eq!(s.node(legacy).unwrap().title, "角色 01");
        assert_eq!(s.node(legacy).unwrap().asset_role, None);

        // Prompt-only or no-op title edit leaves legacy None untouched.
        s.edit_text_with_role(legacy, None, Some("备注".into()), None)
            .unwrap();
        assert_eq!(s.node(legacy).unwrap().asset_role, None);
        s.edit_text_with_role(legacy, Some("角色 01".into()), None, None)
            .unwrap();
        assert_eq!(s.node(legacy).unwrap().asset_role, None);

        // Duplicate legacy node keeps None and infers Character across " · 副本".
        let legacy_copy = s.duplicate(legacy).unwrap();
        assert_eq!(s.node(legacy_copy).unwrap().asset_role, None);
        assert_eq!(s.node(legacy_copy).unwrap().role(), AssetRole::Character);
        s.edit_text_with_role(legacy_copy, Some("林岚副本".into()), None, None)
            .unwrap();
        assert_eq!(s.node(legacy_copy).unwrap().asset_role, Some(AssetRole::Character));

        // Renaming untagged legacy nodes materializes their prior inferred role.
        s.edit_text_with_role(legacy, Some("林岚".into()), None, None)
            .unwrap();
        assert_eq!(s.node(legacy).unwrap().asset_role, Some(AssetRole::Character));
        assert!(s.undo());
        assert_eq!(s.node(legacy).unwrap().title, "角色 01");
        assert_eq!(s.node(legacy).unwrap().asset_role, None);
        assert!(s.redo());
        assert_eq!(s.node(legacy).unwrap().asset_role, Some(AssetRole::Character));

        // Renaming "场景 02" to "角色 01" without explicit role preserves Scene.
        s.edit_text_with_role(scene, Some("角色 01".into()), None, None)
            .unwrap();
        assert_eq!(s.node(scene).unwrap().asset_role, Some(AssetRole::Scene));

        // Explicit Plain stays Plain on rename.
        s.edit_text_with_role(explicit_plain, Some("新图".into()), None, None)
            .unwrap();
        assert_eq!(s.node(explicit_plain).unwrap().asset_role, Some(AssetRole::Plain));

        // Clone preserves explicit roles verbatim (clone_nodes orders ids ascending).
        let cloned = s
            .clone_nodes(&[explicit_char, explicit_plain], Some([0., 200.]), None, false)
            .unwrap();
        assert_eq!(
            s.node(cloned.node_ids[0]).unwrap().asset_role,
            Some(AssetRole::Plain)
        );
        assert_eq!(
            s.node(cloned.node_ids[1]).unwrap().asset_role,
            Some(AssetRole::Character)
        );

        let untouched = s.create(Kind::Text, [50., 0.], "导演手记 06", "").unwrap();
        s.flush().unwrap();
        s.copy_library = Some(library.clone());
        let task = s.duplicate_project(Some("副本项目".into())).unwrap();
        let start = std::time::Instant::now();
        while s.busy() {
            s.collect_media();
            assert!(start.elapsed().as_secs() < 10);
            std::thread::yield_now();
        }
        assert_eq!(s.jobs.receipt(task).unwrap().status, "completed");
        let target = s.jobs.ready_projects.pop().unwrap();
        let copied = Session::open(target).unwrap();
        assert_eq!(copied.node(legacy).unwrap().asset_role, Some(AssetRole::Character));
        assert_eq!(copied.node(scene).unwrap().asset_role, Some(AssetRole::Scene));
        assert_eq!(copied.node(explicit_plain).unwrap().asset_role, Some(AssetRole::Plain));
        assert_eq!(copied.node(untouched).unwrap().asset_role, None);
        assert_eq!(copied.node(untouched).unwrap().role(), AssetRole::Note);
        drop(copied);
    }

    let reopened = Session::open(source).unwrap();
    assert_eq!(reopened.node(1).unwrap().asset_role, Some(AssetRole::Character));
    assert_eq!(reopened.node(2).unwrap().asset_role, Some(AssetRole::Scene));
    assert_eq!(reopened.node(3).unwrap().asset_role, Some(AssetRole::Plain));
    assert_eq!(reopened.node(8).unwrap().asset_role, None);
    assert_eq!(reopened.node(8).unwrap().role(), AssetRole::Note);
    drop(reopened);
    fs::remove_dir_all(base).unwrap();
}
