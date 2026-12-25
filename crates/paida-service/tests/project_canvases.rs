use paida_core::{
    Session,
    canvas::{Id, Kind, ProjectKind},
    project::{MEDIA, uid},
    video::Clip,
};
use paida_service::{
    Access, Permission, catalogue,
    dispatch::{self, Request},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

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

fn access(write: bool, read_media: bool, allow_copy: bool) -> Access {
    Access {
        write,
        read_media,
        allow_copy,
        ..Default::default()
    }
}
fn call(session: &mut Session, perm: Access, name: &str, params: Value) -> Result<Value, String> {
    dispatch::execute(session, Request::parse(perm, name, params)?)
}
fn rw(session: &mut Session, name: &str, params: Value) -> Value {
    call(session, access(true, false, false), name, params).unwrap()
}
fn ro(session: &mut Session, name: &str, params: Value) -> Value {
    call(session, Access::default(), name, params).unwrap()
}
fn create_node(session: &mut Session, kind: &str, pos: [f32; 2], title: &str) -> Id {
    let args = json!({"kind": kind, "position": pos, "title": title});
    rw(session, "node_create", args)["node_id"]
        .as_u64()
        .unwrap()
}
fn prompt_of(session: &mut Session, id: Id) -> Value {
    rw(session, "node_get", json!({"node_id": id}))["prompt"].clone()
}

fn run_duplicate(session: &mut Session, perm: Access) -> Id {
    let task = call(session, perm, "project_duplicate", json!({})).unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let start = Instant::now();
    while session.busy() {
        session.collect_media();
        assert!(start.elapsed().as_secs() < 10);
        std::thread::yield_now();
    }
    task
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

fn assert_canvas_writes_rejected(s: &mut Session, perm: Access) {
    assert_rejected(s, perm, "canvas_create", json!({"name": "第二页"}));
    assert_rejected(s, perm, "canvas_switch", json!({"canvas_id": 0}));
    assert_rejected(s, perm, "canvas_switch", json!({"canvas_id": 1}));
    assert_rejected(
        s,
        perm,
        "canvas_rename",
        json!({"canvas_id": 0, "name": "改名"}),
    );
}

fn assert_empty_main(st: &Value, kind: &str) {
    assert_eq!(st["project_kind"], kind);
    assert_eq!(st["active_canvas"], 0);
    assert_eq!(
        st["canvases"],
        json!([{"id": 0, "name": "主画布", "active": true, "node_count": 0}])
    );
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
    rw(s, "canvas_select", json!({"node_ids": [text]}));
    rw(s, "node_update", json!({"node_id": text, "prompt": prompt}));
    (text, image, group)
}

fn assert_page_graph(st: &Value, group_id: Id, title: &str, color: u8, view: &Value) {
    assert_eq!(st["total"], 2);
    assert_eq!(st["links"], 1);
    assert_eq!(st["groups"][0]["group_id"], group_id);
    assert_eq!(st["groups"][0]["title"], title);
    assert_eq!(st["groups"][0]["color"], color);
    assert_eq!(&st["view"], view);
}

fn assert_media_read(s: &mut Session, perm: Access, id: Id, ext: &str, bytes: &[u8]) {
    let reply = call(s, perm, "media_read", json!({"node_id": id})).unwrap();
    assert_eq!(reply["extension"], ext);
    assert_eq!(reply["size"], bytes.len());
    assert_eq!(reply["eof"], true);
}

#[test]
fn permissions_schema_and_normal_project_reject_canvas_mutations() {
    let write_only = access(true, false, false);
    let read_only = catalogue(Access::default());
    let writable = catalogue(write_only);
    assert!(
        read_only
            .iter()
            .any(|s| s.name == "canvas_state" && s.permission == Permission::Read)
    );
    for op in ["canvas_create", "canvas_switch", "canvas_rename"] {
        assert!(!read_only.iter().any(|s| s.name == op), "ro exposes {op}");
        let spec = writable.iter().find(|s| s.name == op).unwrap();
        assert_eq!(spec.permission, Permission::Write);
        assert_eq!(spec.input_schema["additionalProperties"], false);
        assert!(spec.input_schema["properties"].get("if_revision").is_some());
    }

    let temp = TempDir::new("canvas-perms");
    let mut normal = Session::create_in(&temp.0).unwrap();
    let state = ro(&mut normal, "canvas_state", json!({}));
    assert!(!state.to_string().contains("paida-canvas-perms-"));
    assert_empty_main(&state, "canvas");

    let read_media = access(false, true, false);
    for perm in [Access::default(), read_media, write_only] {
        assert_canvas_writes_rejected(&mut normal, perm);
    }
    drop(normal);

    let mut drama = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    assert_empty_main(&ro(&mut drama, "canvas_state", json!({})), "drama");
    for perm in [Access::default(), read_media] {
        assert_canvas_writes_rejected(&mut drama, perm);
    }
    drop(drama);
}

#[test]
fn drama_canvas_validation_revision_and_illegal_commands_have_no_side_effects() {
    let write_only = access(true, false, false);
    let temp = TempDir::new("canvas-validate");
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();

    let rev = s.revision;
    let created = rw(
        &mut s,
        "canvas_create",
        json!({"name": " 分镜 ", "if_revision": rev}),
    );
    assert_eq!(created["canvas_id"], 1);
    assert_eq!(created["name"], "分镜");
    assert_eq!(s.board.active_canvas_id(), 1);

    let long_name = "画".repeat(51);
    for bad in [
        "",
        "   ",
        "甲\n乙",
        "甲\t乙",
        long_name.as_str(),
        "主画布",
        " 主画布 ",
    ] {
        assert_rejected(&mut s, write_only, "canvas_create", json!({"name": bad}));
        assert_rejected(
            &mut s,
            write_only,
            "canvas_rename",
            json!({"canvas_id": 1, "name": bad}),
        );
    }
    assert_rejected(&mut s, write_only, "canvas_create", json!({"name": "分镜"}));

    let stale = s.revision.wrapping_sub(1);
    for (op, args) in [
        (
            "canvas_create",
            json!({"name": "过期", "if_revision": stale}),
        ),
        (
            "canvas_switch",
            json!({"canvas_id": 0, "if_revision": stale}),
        ),
        (
            "canvas_rename",
            json!({"canvas_id": 1, "name": "过期", "if_revision": stale}),
        ),
        ("canvas_create", json!({"name": "越界", "path": "/tmp"})),
        (
            "canvas_rename",
            json!({"canvas_id": 1, "name": "越界", "project_kind": "canvas"}),
        ),
        (
            "canvas_switch",
            json!({"canvas_id": 0, "host_path": "/etc/passwd"}),
        ),
        ("canvas_state", json!({"project_kind": "drama"})),
        ("canvas_switch", json!({"canvas_id": 999})),
        ("canvas_rename", json!({"canvas_id": 999, "name": "无此页"})),
        ("canvas_rename", json!({"canvas_id": 0, "name": "非当前页"})),
        ("canvas_delete", json!({"canvas_id": 1})),
        ("workspace_switch", json!({"project_kind": "canvas"})),
        ("canvas_switch", json!([])),
        (
            "canvas_create",
            json!({"name": "坏版本", "if_revision": "bad"}),
        ),
        ("canvas_create", json!({})),
        ("canvas_switch", json!({})),
        ("canvas_rename", json!({"canvas_id": 1})),
        ("canvas_switch", json!({"canvas_id": "0"})),
    ] {
        assert_rejected(&mut s, write_only, op, args);
    }

    let rev = s.revision;
    let rename_args = json!({"canvas_id": 1, "name": " 场次一 ", "if_revision": rev});
    let renamed = rw(&mut s, "canvas_rename", rename_args);
    assert_eq!(renamed["canvas_id"], 1);
    assert_eq!(renamed["name"], "场次一");
    assert_eq!(s.revision, rev + 1);

    let after = s.revision;
    rw(
        &mut s,
        "canvas_rename",
        json!({"canvas_id": 1, "name": "场次一"}),
    );
    assert_eq!(s.revision, after);
    rw(&mut s, "canvas_switch", json!({"canvas_id": 1}));
    assert_eq!(s.revision, after);

    rw(
        &mut s,
        "canvas_switch",
        json!({"canvas_id": 0, "if_revision": after}),
    );
    assert_eq!(s.board.active_canvas_id(), 0);
    assert_eq!(s.revision, after + 1);
    drop(s);
}

#[test]
fn drama_canvases_isolate_graph_view_history_and_persist_across_reopen() {
    let write_only = access(true, false, false);
    let temp = TempDir::new("canvas-isolate");
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    let root = s.root.clone();

    let view0 = json!({"offset": [120.0, -40.0], "zoom": 1.5});
    let view1 = json!({"offset": [-260.0, 88.0], "zoom": 0.75});
    let (a0, b0, g0) = setup_page(&mut s, "场次组", 1, view0.clone(), "开场雨夜");

    assert_eq!(
        rw(&mut s, "canvas_create", json!({"name": "美术画布"}))["canvas_id"],
        1
    );
    let st1 = rw(&mut s, "canvas_state", json!({}));
    assert_eq!(st1["active_canvas"], 1);
    assert_eq!(st1["selected"], json!([]));
    assert_eq!(st1["total"], 0);
    assert_eq!(st1["groups"], json!([]));
    assert_eq!(st1["links"], 0);
    assert_eq!(st1["view"], json!({"offset": [0.0, 0.0], "zoom": 1.0}));
    assert_eq!(st1["undo"], false);
    assert_eq!(st1["redo"], false);
    assert_rejected(&mut s, write_only, "node_get", json!({"node_id": a0}));
    assert_rejected(&mut s, write_only, "nodes_group", json!({"node_ids": [a0]}));

    let (a1, b1, g1) = setup_page(&mut s, "美术组", 3, view1.clone(), "冷色灯光");
    assert!(a1 != a0 && a1 != b0 && b1 != a0 && b1 != b0 && g1 != g0);
    rw(
        &mut s,
        "canvas_rename",
        json!({"canvas_id": 1, "name": "美术定稿"}),
    );

    rw(&mut s, "canvas_undo", json!({}));
    rw(&mut s, "canvas_undo", json!({}));
    assert_eq!(s.board.active_canvas_name(), "美术画布");
    assert_eq!(prompt_of(&mut s, a1), "");

    rw(&mut s, "canvas_switch", json!({"canvas_id": 0}));
    let st0 = rw(&mut s, "canvas_state", json!({}));
    assert_eq!(st0["active_canvas"], 0);
    assert_eq!(st0["selected"], json!([]));
    assert_page_graph(&st0, g0, "场次组", 1, &view0);
    assert_eq!(st0["undo"], true);
    assert_eq!(st0["redo"], false);
    assert_eq!(prompt_of(&mut s, a0), "开场雨夜");

    rw(&mut s, "canvas_undo", json!({}));
    assert_eq!(prompt_of(&mut s, a0), "");

    rw(&mut s, "canvas_switch", json!({"canvas_id": 1}));
    assert_eq!(s.board.active_canvas_name(), "美术画布");
    rw(&mut s, "canvas_redo", json!({}));
    rw(&mut s, "canvas_redo", json!({}));
    assert_eq!(s.board.active_canvas_name(), "美术定稿");
    assert_eq!(prompt_of(&mut s, a1), "冷色灯光");

    rw(&mut s, "canvas_switch", json!({"canvas_id": 0}));
    rw(&mut s, "canvas_redo", json!({}));
    assert_eq!(prompt_of(&mut s, a0), "开场雨夜");

    rw(&mut s, "canvas_switch", json!({"canvas_id": 1}));
    rw(&mut s, "project_save", json!({}));
    drop(s);

    let mut reopened = Session::open(root.clone()).unwrap();
    let r1 = rw(&mut reopened, "canvas_state", json!({}));
    assert_eq!(r1["project_kind"], "drama");
    assert_eq!(r1["active_canvas"], 1);
    assert_eq!(
        r1["canvases"],
        json!([
            {"id": 0, "name": "主画布", "active": false, "node_count": 2},
            {"id": 1, "name": "美术定稿", "active": true, "node_count": 2}
        ])
    );
    assert_page_graph(&r1, g1, "美术组", 3, &view1);
    assert_eq!(prompt_of(&mut reopened, a1), "冷色灯光");

    rw(&mut reopened, "canvas_switch", json!({"canvas_id": 0}));
    assert_page_graph(
        &rw(&mut reopened, "canvas_state", json!({})),
        g0,
        "场次组",
        1,
        &view0,
    );
    assert_eq!(prompt_of(&mut reopened, a0), "开场雨夜");
    rw(&mut reopened, "project_save", json!({}));
    drop(reopened);

    let mut reopened_main = Session::open(root).unwrap();
    assert_eq!(
        ro(&mut reopened_main, "canvas_state", json!({}))["active_canvas"],
        0
    );
    drop(reopened_main);
}

#[test]
fn multi_project_isolation_and_cross_page_duplicate_with_media() {
    let temp = TempDir::new("canvas-multi");
    let workspace = temp.0.join("projects");
    let library = temp.0.join("library");

    let mut drama_a = Session::create_project(&workspace, ProjectKind::Drama).unwrap();
    let mut drama_b = Session::create_project(&workspace, ProjectKind::Drama).unwrap();
    let mut normal_c = Session::create_in(&workspace).unwrap();
    assert!(
        drama_a.root != drama_b.root
            && drama_a.root != normal_c.root
            && drama_b.root != normal_c.root
    );

    rw(&mut drama_a, "project_rename", json!({"title": "短剧甲"}));
    let img0 = create_node(&mut drama_a, "image", [0.0, 0.0], "角色图");
    let img_rel = Path::new(MEDIA).join("page0.png");
    fs::write(drama_a.root.join(&img_rel), b"page0-png").unwrap();
    drama_a.board.nodes.get_mut(&img0).unwrap().image = Some(img_rel.clone());

    rw(&mut drama_a, "canvas_create", json!({"name": "第二页"}));
    let vid1 = drama_a
        .create(Kind::Video, [40.0, 20.0], "分镜视频", "")
        .unwrap();
    let vid_rel = Path::new(MEDIA).join("page1.mp4");
    let poster_rel = vid_rel.with_extension("poster.png");
    fs::write(drama_a.root.join(&vid_rel), b"page1-mp4").unwrap();
    fs::write(drama_a.root.join(&poster_rel), b"page1-poster").unwrap();
    fs::write(drama_a.root.join(MEDIA).join("unregistered.png"), b"stray").unwrap();
    assert!(
        drama_a
            .board
            .receive(vid1, Clip::new(1, vid_rel.clone(), [16, 9], 2.0))
    );
    rw(&mut drama_a, "project_save", json!({}));

    let sb = ro(&mut drama_b, "canvas_state", json!({}));
    assert_empty_main(&sb, "drama");
    assert!(sb["project_title"].is_null());
    let root_b = drama_b.root.clone();
    drop(drama_b);
    let mut drama_b = Session::open(root_b).unwrap();
    assert_empty_main(&ro(&mut drama_b, "canvas_state", json!({})), "drama");
    drop(drama_b);

    assert_empty_main(&ro(&mut normal_c, "canvas_state", json!({})), "canvas");
    assert_rejected(
        &mut normal_c,
        access(true, false, false),
        "canvas_create",
        json!({"name": "禁止"}),
    );
    drop(normal_c);

    let copy_access = access(true, true, true);
    drama_a.copy_library = Some(library.clone());
    let task = run_duplicate(&mut drama_a, copy_access);
    let receipt = drama_a.jobs.receipt(task).unwrap();
    assert_eq!(receipt.status, "completed", "{}", receipt.message);
    let target = drama_a.jobs.ready_projects.pop().unwrap();
    assert_eq!(fs::read(target.join(&img_rel)).unwrap(), b"page0-png");
    assert_eq!(fs::read(target.join(&vid_rel)).unwrap(), b"page1-mp4");
    assert_eq!(fs::read(target.join(&poster_rel)).unwrap(), b"page1-poster");
    assert!(!target.join(MEDIA).join("unregistered.png").exists());

    let mut cloned = Session::open(target.clone()).unwrap();
    let media_rw = access(true, true, false);
    let cs = call(&mut cloned, media_rw, "canvas_state", json!({})).unwrap();
    assert_eq!(cs["project_kind"], "drama");
    assert_eq!(cs["project_title"], "短剧甲 副本");
    assert_eq!(cs["active_canvas"], 1);
    assert_eq!(
        cs["canvases"],
        json!([
            {"id": 0, "name": "主画布", "active": false, "node_count": 1},
            {"id": 1, "name": "第二页", "active": true, "node_count": 1}
        ])
    );
    assert_media_read(&mut cloned, media_rw, vid1, "mp4", b"page1-mp4");
    call(
        &mut cloned,
        media_rw,
        "canvas_switch",
        json!({"canvas_id": 0}),
    )
    .unwrap();
    assert_media_read(&mut cloned, media_rw, img0, "png", b"page0-png");

    fs::write(target.join(&img_rel), b"isolated-copy").unwrap();
    assert_eq!(fs::read(drama_a.root.join(&img_rel)).unwrap(), b"page0-png");
    drop(cloned);

    fs::remove_file(drama_a.root.join(&img_rel)).unwrap();
    let broken = run_duplicate(&mut drama_a, copy_access);
    assert_eq!(drama_a.jobs.receipt(broken).unwrap().status, "failed");
    assert!(drama_a.jobs.ready_projects.is_empty());
    assert_eq!(library.read_dir().unwrap().count(), 1);
    drop(drama_a);
}
