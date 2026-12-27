use paida_core::{
    Session,
    canvas::{Id, ProjectKind},
    project::uid,
};
use paida_service::{
    Access, Permission, catalogue,
    dispatch::{self, Request},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("paida-{tag}-{}", uid()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn access(write: bool, read_media: bool) -> Access {
    Access {
        write,
        read_media,
        ..Default::default()
    }
}
fn call(s: &mut Session, perm: Access, name: &str, params: Value) -> Result<Value, String> {
    dispatch::execute(s, Request::parse(perm, name, params)?)
}
fn rw(s: &mut Session, name: &str, params: Value) -> Value {
    call(s, access(true, false), name, params).unwrap()
}
fn state(s: &mut Session) -> Value {
    call(s, Access::default(), "canvas_state", json!({})).unwrap()
}
fn new_canvas(s: &mut Session, name: &str) -> Id {
    rw(s, "canvas_create", json!({"name": name}))["canvas_id"]
        .as_u64()
        .unwrap()
}
fn reopen(mut s: Session) -> Session {
    let root = s.root.clone();
    rw(&mut s, "project_save", json!({}));
    drop(s);
    Session::open(root).unwrap()
}
fn create_node(s: &mut Session, kind: &str, pos: [f32; 2], title: &str) -> Id {
    rw(
        s,
        "node_create",
        json!({"kind": kind, "position": pos, "title": title}),
    )["node_id"]
        .as_u64()
        .unwrap()
}
fn prompt_of(s: &mut Session, id: Id) -> Value {
    rw(s, "node_get", json!({"node_id": id}))["prompt"].clone()
}

type Snapshot = (Vec<u8>, u64, bool, Vec<Id>, Id, bool, bool);
fn snapshot(s: &Session) -> Snapshot {
    (
        s.board.to_json().unwrap(),
        s.revision,
        s.dirty,
        s.selected.clone(),
        s.board.active_canvas_id(),
        s.can_undo(),
        s.can_redo(),
    )
}
fn assert_rejected(s: &mut Session, perm: Access, name: &str, params: Value) {
    let before = snapshot(s);
    assert!(
        call(s, perm, name, params.clone()).is_err(),
        "{name} {params}"
    );
    assert_eq!(snapshot(s), before, "{name} left side effects");
}
fn reject_all(s: &mut Session, perm: Access, cases: &[(&str, Value)]) {
    for (op, args) in cases {
        assert_rejected(s, perm, op, args.clone());
    }
}
fn assert_mgmt_rejected(s: &mut Session, perm: Access) {
    reject_all(
        s,
        perm,
        &[
            ("canvas_pin", json!({"canvas_id": 0, "pinned": true})),
            (
                "canvas_move",
                json!({"canvas_id": 0, "target_id": 1, "after": false}),
            ),
            (
                "canvas_delete",
                json!({"canvas_id": 0, "confirm_name": "主画布"}),
            ),
            ("canvas_restore", json!({"canvas_id": 0})),
            (
                "canvas_rename",
                json!({"canvas_id": 0, "name": "改名", "expected_name": "主画布"}),
            ),
        ],
    );
}

fn page_list(st: &Value) -> Vec<(Id, bool)> {
    st["canvases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let pinned = c.get("pinned").is_some_and(|v| {
                assert_eq!(v, &json!(true), "pinned must only exist when true");
                true
            });
            (c["id"].as_u64().unwrap(), pinned)
        })
        .collect()
}
fn assert_order(s: &mut Session, expected: &[(Id, bool)]) {
    assert_eq!(page_list(&state(s)).as_slice(), expected);
}
fn find_page<'a>(arr: &'a Value, id: Id) -> Option<&'a Value> {
    arr.as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"].as_u64() == Some(id))
}
fn assert_deleted(st: &Value, id: Id, name: &str, nodes: u64) {
    assert!(find_page(&st["canvases"], id).is_none());
    let entry = find_page(&st["deleted_canvases"], id).unwrap();
    assert_eq!(entry["name"], name);
    assert_eq!(entry["node_count"], nodes);
}
fn setup_page(s: &mut Session, title: &str, color: u8, view: Value, prompt: &str) -> (Id, Id, Id) {
    let text = create_node(s, "text", [10.0, 20.0], title);
    let image = create_node(s, "image", [320.0, 20.0], "参考图");
    rw(s, "nodes_connect", json!({"from": text, "to": image}));
    let group_args = json!({"node_ids": [text, image], "title": title, "color": color});
    let group = rw(s, "nodes_group", group_args)["group_id"]
        .as_u64()
        .unwrap();
    rw(s, "canvas_view", view);
    rw(s, "node_update", json!({"node_id": text, "prompt": prompt}));
    (text, image, group)
}
fn assert_graph(st: &Value, group_id: Id, title: &str, color: u8, view: &Value) {
    assert_eq!((&st["total"], &st["links"]), (&json!(2), &json!(1)));
    assert_eq!(st["groups"][0]["group_id"], group_id);
    assert_eq!(st["groups"][0]["title"], title);
    assert_eq!(st["groups"][0]["color"], color);
    assert_eq!(&st["view"], view);
}

#[test]
fn permissions_schema_and_normal_project_restrictions() {
    let write_only = access(true, false);
    let read_media = access(false, true);
    let read_only = catalogue(Access::default());
    let writable = catalogue(write_only);

    for (op, props) in [
        ("canvas_pin", &["canvas_id", "pinned"][..]),
        ("canvas_move", &["canvas_id", "target_id", "after"][..]),
        ("canvas_delete", &["canvas_id", "confirm_name"][..]),
        ("canvas_restore", &["canvas_id"][..]),
        ("canvas_rename", &["canvas_id", "name", "expected_name"][..]),
    ] {
        assert!(!read_only.iter().any(|s| s.name == op), "ro exposes {op}");
        let spec = writable.iter().find(|s| s.name == op).unwrap();
        assert_eq!(spec.permission, Permission::Write);
        assert_eq!(spec.input_schema["additionalProperties"], false);
        assert!(spec.input_schema["properties"].get("if_revision").is_some());
        for p in props {
            assert!(
                spec.input_schema["properties"].get(*p).is_some(),
                "{op} missing {p}"
            );
        }
    }
    let rename = writable.iter().find(|s| s.name == "canvas_rename").unwrap();
    let req = rename.input_schema["required"].as_array().unwrap();
    assert!(!req.iter().any(|v| v.as_str() == Some("expected_name")));

    let temp = TempDir::new("canvas-mgmt-perms");
    let mut normal = Session::create_in(&temp.0).unwrap();
    let st = state(&mut normal);
    assert!(!st.to_string().contains("paida-canvas-mgmt-perms-"));
    assert_eq!(
        (&st["project_kind"], &st["deleted_canvases"]),
        (&json!("canvas"), &json!([]))
    );
    assert_eq!(page_list(&st), vec![(0, false)]);
    for perm in [Access::default(), read_media, write_only] {
        assert_mgmt_rejected(&mut normal, perm);
    }
    drop(normal);

    let mut drama = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    let st = state(&mut drama);
    assert_eq!(
        (&st["project_kind"], &st["deleted_canvases"]),
        (&json!("drama"), &json!([]))
    );
    assert_eq!(page_list(&st), vec![(0, false)]);
    for perm in [Access::default(), read_media] {
        assert_mgmt_rejected(&mut drama, perm);
    }
}

#[test]
fn pin_order_manual_move_and_reopen_persistence() {
    let write_only = access(true, false);
    let temp = TempDir::new("canvas-mgmt-order");
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    for (idx, name) in [(1, "分镜"), (2, "角色"), (3, "道具")] {
        assert_eq!(new_canvas(&mut s, name), idx);
    }

    let rev = s.revision;
    let out = rw(
        &mut s,
        "canvas_pin",
        json!({"canvas_id": 2, "pinned": true, "if_revision": rev}),
    );
    assert_eq!(out["revision"], s.revision);
    assert_eq!(s.board.active_canvas_id(), 3);
    assert_order(&mut s, &[(2, true), (0, false), (1, false), (3, false)]);

    rw(
        &mut s,
        "canvas_pin",
        json!({"canvas_id": 3, "pinned": true}),
    );
    assert_order(&mut s, &[(3, true), (2, true), (0, false), (1, false)]);

    let rev = s.revision;
    rw(
        &mut s,
        "canvas_move",
        json!({"canvas_id": 3, "target_id": 2, "after": true, "if_revision": rev}),
    );
    assert_order(&mut s, &[(2, true), (3, true), (0, false), (1, false)]);
    rw(
        &mut s,
        "canvas_move",
        json!({"canvas_id": 3, "target_id": 2, "after": false}),
    );
    rw(
        &mut s,
        "canvas_move",
        json!({"canvas_id": 1, "target_id": 0, "after": false}),
    );
    assert_order(&mut s, &[(3, true), (2, true), (1, false), (0, false)]);
    rw(
        &mut s,
        "canvas_move",
        json!({"canvas_id": 1, "target_id": 0, "after": true}),
    );
    assert_order(&mut s, &[(3, true), (2, true), (0, false), (1, false)]);

    let stale = s.revision.wrapping_sub(1);
    reject_all(
        &mut s,
        write_only,
        &[
            (
                "canvas_move",
                json!({"canvas_id": 0, "target_id": 0, "after": false}),
            ),
            (
                "canvas_move",
                json!({"canvas_id": 3, "target_id": 3, "after": true}),
            ),
            (
                "canvas_move",
                json!({"canvas_id": 3, "target_id": 0, "after": false}),
            ),
            (
                "canvas_move",
                json!({"canvas_id": 3, "target_id": 0, "after": true}),
            ),
            (
                "canvas_move",
                json!({"canvas_id": 0, "target_id": 3, "after": true}),
            ),
            (
                "canvas_move",
                json!({"canvas_id": 0, "target_id": 3, "after": false}),
            ),
            (
                "canvas_move",
                json!({"canvas_id": 999, "target_id": 0, "after": false}),
            ),
            (
                "canvas_move",
                json!({"canvas_id": 0, "target_id": 999, "after": true}),
            ),
            ("canvas_pin", json!({"canvas_id": 999, "pinned": true})),
            (
                "canvas_pin",
                json!({"canvas_id": 0, "pinned": true, "if_revision": stale}),
            ),
            (
                "canvas_move",
                json!({"canvas_id": 0, "target_id": 1, "after": false, "if_revision": stale}),
            ),
            ("canvas_pin", json!({"canvas_id": 0, "pinned": "true"})),
            (
                "canvas_pin",
                json!({"canvas_id": 0, "pinned": true, "extra": 1}),
            ),
            (
                "canvas_move",
                json!({"canvas_id": 0, "target_id": 1, "after": true, "path": "/tmp"}),
            ),
            ("canvas_pin", json!({})),
            ("canvas_move", json!({"canvas_id": 0, "target_id": 1})),
        ],
    );

    let mut s = reopen(s);
    assert_order(&mut s, &[(3, true), (2, true), (0, false), (1, false)]);
    rw(
        &mut s,
        "canvas_pin",
        json!({"canvas_id": 3, "pinned": false}),
    );
    assert_order(&mut s, &[(2, true), (3, false), (0, false), (1, false)]);
    rw(
        &mut s,
        "canvas_pin",
        json!({"canvas_id": 2, "pinned": false}),
    );
    assert_order(&mut s, &[(2, false), (3, false), (0, false), (1, false)]);
    let mut s = reopen(s);
    assert_order(&mut s, &[(2, false), (3, false), (0, false), (1, false)]);
}

#[test]
fn rename_inactive_with_expected_name_preserves_active_canvas() {
    let write_only = access(true, false);
    let temp = TempDir::new("canvas-mgmt-rename");
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    new_canvas(&mut s, "分镜");
    new_canvas(&mut s, "角色");
    let n2 = create_node(&mut s, "text", [20.0, 20.0], "角色卡");
    rw(&mut s, "canvas_select", json!({"node_ids": [n2]}));

    let stale = s.revision.wrapping_sub(1);
    for args in [
        json!({"canvas_id": 0, "name": "总览"}),
        json!({"canvas_id": 0, "name": "总览", "expected_name": "不对"}),
        json!({"canvas_id": 0, "name": "总览", "expected_name": " 主画布 "}),
        json!({"canvas_id": 0, "name": "总览", "expected_name": ""}),
        json!({"canvas_id": 0, "name": "分镜", "expected_name": "主画布"}),
        json!({"canvas_id": 0, "name": "   ", "expected_name": "主画布"}),
        json!({"canvas_id": 0, "name": "总览", "expected_name": "主画布", "if_revision": stale}),
        json!({"canvas_id": 0, "name": "总览", "expected_name": 123}),
        json!({"canvas_id": 2, "name": "错名", "expected_name": "角色卡"}),
        json!({"canvas_id": 999, "name": "总览", "expected_name": "主画布"}),
    ] {
        assert_rejected(&mut s, write_only, "canvas_rename", args);
    }

    let rev = s.revision;
    let out = rw(
        &mut s,
        "canvas_rename",
        json!({"canvas_id": 0, "name": "总览", "expected_name": "主画布", "if_revision": rev}),
    );
    assert_eq!(
        (&out["canvas_id"], &out["name"]),
        (&json!(0), &json!("总览"))
    );
    assert_eq!(
        (s.board.active_canvas_id(), s.selected.clone()),
        (2, vec![n2])
    );

    assert_eq!(
        rw(
            &mut s,
            "canvas_rename",
            json!({"canvas_id": 2, "name": "角色定稿"})
        )["name"],
        "角色定稿"
    );
    rw(
        &mut s,
        "canvas_rename",
        json!({"canvas_id": 2, "name": "角色终稿", "expected_name": "角色定稿"}),
    );

    let mut s = reopen(s);
    let st = state(&mut s);
    assert_eq!(st["active_canvas"], 2);
    assert_eq!(find_page(&st["canvases"], 0).unwrap()["name"], "总览");
    assert_eq!(find_page(&st["canvases"], 2).unwrap()["name"], "角色终稿");
}

#[test]
fn soft_delete_restore_node_ownership_main_delete_and_no_id_reuse() {
    let write_only = access(true, false);
    let temp = TempDir::new("canvas-mgmt-recycle");
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    assert_rejected(
        &mut s,
        write_only,
        "canvas_delete",
        json!({"canvas_id": 0, "confirm_name": "主画布"}),
    );
    let view0 = json!({"offset": [40.0, -20.0], "zoom": 1.25});
    let view1 = json!({"offset": [-180.0, 60.0], "zoom": 0.75});
    let (t0, _i0, g0) = setup_page(&mut s, "主组", 1, view0.clone(), "主线剧本");

    assert_eq!(new_canvas(&mut s, "分镜页"), 1);
    let (t1, i1, g1) = setup_page(&mut s, "分镜组", 2, view1.clone(), "分镜提示");
    assert_rejected(&mut s, write_only, "node_get", json!({"node_id": t0}));
    rw(&mut s, "canvas_switch", json!({"canvas_id": 0}));
    rw(&mut s, "canvas_select", json!({"node_ids": [t0]}));
    assert_rejected(&mut s, write_only, "node_get", json!({"node_id": t1}));

    let stale = s.revision.wrapping_sub(1);
    reject_all(
        &mut s,
        write_only,
        &[
            ("canvas_delete", json!({"canvas_id": 1})),
            (
                "canvas_delete",
                json!({"canvas_id": 1, "confirm_name": "分镜"}),
            ),
            (
                "canvas_delete",
                json!({"canvas_id": 1, "confirm_name": " 分镜页 "}),
            ),
            (
                "canvas_delete",
                json!({"canvas_id": 1, "confirm_name": "分镜页", "if_revision": stale}),
            ),
            (
                "canvas_delete",
                json!({"canvas_id": 999, "confirm_name": "分镜页"}),
            ),
            (
                "canvas_delete",
                json!({"canvas_id": 1, "confirm_name": "分镜页", "extra": 1}),
            ),
            ("canvas_restore", json!({"canvas_id": 0})),
            ("canvas_restore", json!({"canvas_id": 999})),
            ("canvas_restore", json!({"canvas_id": 1, "extra": 1})),
        ],
    );

    let rev = s.revision;
    let del = rw(
        &mut s,
        "canvas_delete",
        json!({"canvas_id": 1, "confirm_name": "分镜页", "if_revision": rev}),
    );
    assert_eq!(del["revision"], s.revision);
    assert_eq!(
        (s.board.active_canvas_id(), s.selected.clone()),
        (0, vec![t0])
    );
    assert_rejected(&mut s, write_only, "node_get", json!({"node_id": t1}));
    let st = state(&mut s);
    assert_eq!(page_list(&st), vec![(0, false)]);
    assert_deleted(&st, 1, "分镜页", 2);

    let stale = s.revision.wrapping_sub(1);
    reject_all(
        &mut s,
        write_only,
        &[
            (
                "canvas_delete",
                json!({"canvas_id": 0, "confirm_name": "主画布"}),
            ),
            (
                "canvas_delete",
                json!({"canvas_id": 1, "confirm_name": "分镜页"}),
            ),
            ("canvas_switch", json!({"canvas_id": 1})),
            ("canvas_pin", json!({"canvas_id": 1, "pinned": true})),
            (
                "canvas_move",
                json!({"canvas_id": 1, "target_id": 0, "after": false}),
            ),
            (
                "canvas_move",
                json!({"canvas_id": 0, "target_id": 1, "after": true}),
            ),
            (
                "canvas_rename",
                json!({"canvas_id": 1, "name": "复活", "expected_name": "分镜页"}),
            ),
            (
                "canvas_restore",
                json!({"canvas_id": 1, "if_revision": stale}),
            ),
        ],
    );

    let mut s = reopen(s);
    assert_deleted(&state(&mut s), 1, "分镜页", 2);
    let new_id = new_canvas(&mut s, "补拍页");
    assert!(new_id > 1, "new canvas must not reuse deleted id: {new_id}");

    rw(&mut s, "canvas_switch", json!({"canvas_id": 0}));
    rw(&mut s, "canvas_select", json!({"node_ids": [t0]}));
    let rev = s.revision;
    rw(
        &mut s,
        "canvas_restore",
        json!({"canvas_id": 1, "if_revision": rev}),
    );
    assert_eq!(
        (s.board.active_canvas_id(), s.selected.clone()),
        (0, vec![t0])
    );
    assert_rejected(&mut s, write_only, "node_get", json!({"node_id": t1}));
    assert_eq!(
        (s.board.canvas_for_node(t0), s.board.canvas_for_node(t1)),
        (Some(0), Some(1))
    );
    let st = state(&mut s);
    assert_eq!(st["deleted_canvases"], json!([]));
    assert_eq!(find_page(&st["canvases"], 1).unwrap()["node_count"], 2);

    rw(&mut s, "canvas_switch", json!({"canvas_id": 1}));
    assert_graph(&state(&mut s), g1, "分镜组", 2, &view1);
    assert_eq!(prompt_of(&mut s, t1), "分镜提示");
    assert_eq!(
        rw(&mut s, "node_get", json!({"node_id": i1}))["inputs"],
        json!([t1])
    );
    assert_rejected(&mut s, write_only, "node_get", json!({"node_id": t0}));

    rw(
        &mut s,
        "canvas_delete",
        json!({"canvas_id": new_id, "confirm_name": "补拍页"}),
    );
    rw(&mut s, "canvas_switch", json!({"canvas_id": 0}));
    rw(
        &mut s,
        "canvas_delete",
        json!({"canvas_id": 0, "confirm_name": "主画布"}),
    );
    assert_eq!(s.board.active_canvas_id(), 1);
    assert_rejected(
        &mut s,
        write_only,
        "canvas_delete",
        json!({"canvas_id": 1, "confirm_name": "分镜页"}),
    );

    let mut s = reopen(s);
    let st = state(&mut s);
    assert_eq!(
        (&st["active_canvas"], page_list(&st)),
        (&json!(1), vec![(1, false)])
    );
    assert_deleted(&st, 0, "主画布", 2);
    let next_id = new_canvas(&mut s, "新主线");
    assert!(next_id > new_id, "must not reuse deleted main or page id");

    rw(&mut s, "canvas_restore", json!({"canvas_id": 0}));
    assert_eq!(s.board.active_canvas_id(), next_id);
    rw(&mut s, "canvas_switch", json!({"canvas_id": 0}));
    assert_graph(&state(&mut s), g0, "主组", 1, &view0);
    assert_eq!(prompt_of(&mut s, t0), "主线剧本");
}

#[test]
fn multi_project_isolation_across_management_operations() {
    let write_only = access(true, false);
    let temp = TempDir::new("canvas-mgmt-iso");
    let workspace = temp.0.join("projects");
    let mut drama_a = Session::create_project(&workspace, ProjectKind::Drama).unwrap();
    let mut drama_b = Session::create_project(&workspace, ProjectKind::Drama).unwrap();
    let mut normal_c = Session::create_in(&workspace).unwrap();

    new_canvas(&mut drama_a, "分镜");
    new_canvas(&mut drama_a, "角色");
    rw(
        &mut drama_a,
        "canvas_pin",
        json!({"canvas_id": 2, "pinned": true}),
    );
    rw(
        &mut drama_a,
        "canvas_rename",
        json!({"canvas_id": 0, "name": "总览", "expected_name": "主画布"}),
    );
    rw(
        &mut drama_a,
        "canvas_delete",
        json!({"canvas_id": 1, "confirm_name": "分镜"}),
    );
    rw(&mut drama_a, "project_save", json!({}));

    let sb = state(&mut drama_b);
    assert_eq!(
        (&sb["active_canvas"], &sb["deleted_canvases"]),
        (&json!(0), &json!([]))
    );
    assert_eq!(page_list(&sb), vec![(0, false)]);
    reject_all(
        &mut drama_b,
        write_only,
        &[
            ("canvas_restore", json!({"canvas_id": 1})),
            ("canvas_pin", json!({"canvas_id": 2, "pinned": true})),
            (
                "canvas_move",
                json!({"canvas_id": 2, "target_id": 0, "after": false}),
            ),
            (
                "canvas_delete",
                json!({"canvas_id": 0, "confirm_name": "主画布"}),
            ),
            (
                "canvas_delete",
                json!({"canvas_id": 1, "confirm_name": "分镜"}),
            ),
            (
                "canvas_rename",
                json!({"canvas_id": 0, "name": "串项", "expected_name": "总览"}),
            ),
        ],
    );
    let mut drama_b = reopen(drama_b);
    assert_order(&mut drama_b, &[(0, false)]);
    assert_eq!(state(&mut drama_b)["deleted_canvases"], json!([]));
    assert_eq!(state(&mut normal_c)["deleted_canvases"], json!([]));
    assert_mgmt_rejected(&mut normal_c, write_only);
}

#[test]
fn project_cut_is_explicit_ordered_and_rejects_foreign_deleted_or_nonvideo_sources() {
    let temp = TempDir::new("project-cut");
    let mut regular = Session::create_in(&temp.0).unwrap();
    let write = access(true, false);
    let op = "project_set_cut";
    assert_rejected(&mut regular, write, op, json!({"node_ids":[]}));
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    let a = create_node(&mut s, "video", [40., 38.], "第一段");
    let page = new_canvas(&mut s, "第二场");
    let b = create_node(&mut s, "video", [100., 84.], "第二段");
    let t = create_node(&mut s, "text", [280., 84.], "说明");
    assert_eq!(state(&mut s)["cut_node_ids"], json!([]));
    let version = s.revision;
    assert_rejected(&mut s, Access::default(), op, json!({"node_ids":[b,a]}));
    assert!(
        !catalogue(Access::default())
            .iter()
            .any(|op| op.name == "project_set_cut")
    );
    for bad in [
        json!([0]),
        json!([a, t]),
        json!([a, b, a]),
        json!([b, 123456]),
        json!(["1"]),
    ] {
        assert_rejected(&mut s, write, op, json!({"node_ids":bad}));
    }
    rw(&mut s, op, json!({"node_ids":[b,a],"if_revision":version}));
    assert_eq!(state(&mut s)["cut_node_ids"], json!([b, a]));
    assert_rejected(
        &mut s,
        write,
        op,
        json!({"node_ids":[a,b],"if_revision":version}),
    );
    rw(&mut s, op, json!({"node_ids":[a,b]}));
    assert!(s.undo());
    assert_eq!(s.board.cut_ids(), [b, a]);
    assert!(s.redo());
    assert_eq!(s.board.cut_ids(), [a, b]);
    assert_eq!(s.board.active_canvas_id(), page);
    rw(
        &mut s,
        "canvas_delete",
        json!({"canvas_id":page,"confirm_name":"第二场"}),
    );
    assert_eq!(s.board.cut_ids(), [a]);
    assert_rejected(&mut s, write, op, json!({"node_ids":[a,b]}));
    let mut s = reopen(s);
    assert_eq!(s.board.cut_ids(), [a]);
    rw(&mut s, "canvas_restore", json!({"canvas_id":page}));
    assert_eq!(s.board.cut_ids(), [a, b]);
    rw(&mut s, "nodes_delete", json!({"node_ids":[a]}));
    assert_eq!(s.board.cut_ids(), [b]);
    assert!(s.undo());
    assert_eq!(s.board.cut_ids(), [a, b]);
    rw(&mut s, op, json!({"node_ids":[]}));
    assert_eq!(state(&mut s)["cut_node_ids"], json!([]));
    assert_eq!(s.board.project_nodes().count(), 3);
}

#[path = "canvas_management/timeline.rs"]
mod timeline;
#[path = "canvas_management/geometry.rs"]
mod geometry;
