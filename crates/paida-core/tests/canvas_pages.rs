//! Documents with multiple canvases still have a single writer and a single
//! project cursor. A worker owns the canvas it was started from.
use paida_core::{
    Session,
    canvas::{Board, Kind, ProjectKind},
    project::{Project, uid},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("paida-book-{}", uid()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn drama(&self) -> Session {
        Session::create_project(&self.0, ProjectKind::Drama).unwrap()
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn legacy_graph_keeps_its_shape_until_an_explicit_second_page() {
    let old = br#"{"view":{"offset":[3,5],"zoom":0.5},"next":0,"nodes":{},"links":[]}"#;
    let board = Board::from_json(old).unwrap();
    assert_eq!(board.stored_kind(), None);
    assert_eq!(board.active_canvas_name(), "主画布");
    let mut s = Session::preview(board, PathBuf::new());
    s.bind_legacy_kind(true);
    assert!(!s.dirty);
    let single = serde_json::to_value(&s.board).unwrap();
    assert_eq!(single["project_kind"], "drama");
    assert!(single.get("canvases").is_none());
    assert!(single["nodes"].is_object());
    s.create_canvas("角色").unwrap();
    let book = serde_json::to_value(&s.board).unwrap();
    assert!(
        book.get("nodes").is_none(),
        "legacy builds must not overwrite a partial project"
    );
    assert_eq!(book["canvases"][0]["view"], single["view"]);
    assert_eq!(book["canvases"][1]["id"], 1);
    assert_eq!(book["active_canvas"], 1);
    s.bind_legacy_kind(false);
    assert_eq!(s.board.project_kind(), ProjectKind::Drama);
    let mut normal = Session::default();
    normal.bind_legacy_kind(false);
    normal.bind_legacy_kind(true);
    assert_eq!(normal.board.project_kind(), ProjectKind::Canvas);
    assert!(normal.create_canvas("另一张").is_err());
}

#[test]
fn inactive_page_is_validated_in_full_and_never_supplies_external_media() {
    let tmp = Folder::new();
    let mut s = tmp.drama();
    s.create(Kind::Text, [30., 30.], "剧本", "").unwrap();
    let page = s.create_canvas("分镜").unwrap();
    let a = s.create(Kind::Image, [25., 25.], "镜头一", "").unwrap();
    let b = s.create(Kind::Video, [330., 25.], "镜头二", "").unwrap();
    s.link(a, b, true).unwrap();
    s.switch_canvas(0).unwrap();
    s.flush().unwrap();
    let dir = s.root.clone();
    let good = serde_json::to_value(&s.board).unwrap();
    drop(s);
    let valid = |v: &Value| Board::from_json(&serde_json::to_vec(v).unwrap()).is_ok();
    assert!(valid(&good));
    for (field, value) in [
        ("name", json!("主画布")),
        ("name", json!("  ")),
        ("id", json!(0)),
        ("links", json!([[a, b], [b, a]])),
        ("links", json!([[1, b]])),
        ("view", json!({"zoom":0,"offset":[0,0]})),
    ] {
        let mut bad = good.clone();
        bad["canvases"][1][field] = value;
        assert!(!valid(&bad), "{field}");
    }
    let mut duplicate = good.clone();
    duplicate["canvases"][1]["nodes"]["1"] = good["canvases"][0]["nodes"]["1"].clone();
    assert!(!valid(&duplicate));
    for (field, value) in [
        ("active_canvas", json!(page + 1)),
        ("project_kind", json!("canvas")),
        ("canvas_format", json!("future")),
        ("nodes", json!({})),
    ] {
        let mut bad = good.clone();
        bad[field] = value;
        assert!(!valid(&bad), "{field}");
    }
    let project = Project::open(dir).unwrap();
    let mut outside = good;
    outside["canvases"][1]["nodes"][a.to_string()]["image"] = json!("../outside.jpg");
    project
        .write(&serde_json::to_vec(&outside).unwrap())
        .unwrap();
    assert!(project.load().is_err());
}

fn wait(s: &mut Session) {
    let now = Instant::now();
    while s.busy() {
        s.collect_media();
        assert!(now.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(3));
    }
}

#[test]
fn image_jobs_and_chunked_import_return_to_their_original_canvas() {
    let tmp = Folder::new();
    let mut s = tmp.drama();
    let bytes = include_bytes!("../../../samples/tram.jpg");
    let target = s.create(Kind::Image, [28., 30.], "站台", "").unwrap();
    let into = s.upload(Some(target), "jpg", bytes.to_vec()).unwrap();
    let fresh = s
        .upload_at(None, "jpg", bytes.to_vec(), Some([390., 450.]))
        .unwrap();
    let upload = s.start_upload(None, "jpg", bytes.len() as u64).unwrap();
    let other = s.create_canvas("道具").unwrap();
    assert!(s.delete_canvas(0, "主画布").is_err());
    let unused = s.create_canvas("待整理").unwrap();
    s.switch_canvas(other).unwrap();
    s.delete_canvas(unused, "待整理").unwrap();
    let item = s.create(Kind::Text, [320., 32.], "行李", "").unwrap();
    s.selected = vec![item];
    s.upload_part(upload, 0, bytes).unwrap();
    let later = s.finish_upload(upload).unwrap();
    wait(&mut s);
    assert_eq!(s.board.active_canvas_id(), other);
    assert_eq!(s.board.nodes.len(), 1);
    assert_eq!(s.selected, [item]);
    for task in [into, fresh, later] {
        let receipt = s.jobs.receipt(task).unwrap();
        assert_eq!(receipt.status, "completed", "{}", receipt.message);
        assert_eq!(s.board.canvas_for_node(receipt.node_id.unwrap()), Some(0));
    }
    assert!(s.undo());
    assert!(s.board.nodes.is_empty());
    s.switch_canvas(0).unwrap();
    assert_eq!(s.board.nodes.len(), 3);
    assert!(s.node(target).unwrap().image.is_some());
    s.flush().unwrap();
    let root = s.root.clone();
    drop(s);
    let mut resumed = Session::open(root).unwrap();
    assert_eq!(resumed.board.project_nodes().count(), 3);
    resumed.switch_canvas(other).unwrap();
    assert!(resumed.board.nodes.is_empty());
}

#[test]
fn transactions_cannot_move_an_edit_or_revive_a_reused_title() {
    let folder = Folder::new();
    let mut s = folder.drama();
    let first = s.create_canvas("车辆").unwrap();
    let id = s.create(Kind::Text, [0., 0.], "清单", "").unwrap();
    s.rename_canvas(first, "电车").unwrap();
    let rev = s.revision;
    assert!(s.transaction(|s| s.switch_canvas(0)).is_err());
    assert!(s.transaction(|s| s.create_canvas("角色")).is_err());
    assert_eq!(s.revision, rev);
    s.create_canvas("车辆").unwrap();
    s.switch_canvas(first).unwrap();
    assert!(s.undo());
    assert!(s.board.get(id).is_none());
    assert_eq!(s.board.active_canvas_name(), "电车");
    assert!(Board::from_json(&s.board.to_json().unwrap()).is_ok());
}

#[test]
fn ordered_canvases_guard_sequence_number_and_recoverable_data() {
    let tmp = Folder::new();
    let mut s = tmp.drama();
    let v = s.create(Kind::Video, [60., 120.], "车站", "").unwrap();
    s.pin_canvas(0, true).unwrap();
    s.set_project_cut(vec![v]).unwrap();
    let one = serde_json::to_value(&s.board).unwrap();
    assert_eq!(one["canvas_format"], "paida.canvases.v2");
    let restored = Board::from_json(&serde_json::to_vec(&one).unwrap()).unwrap();
    assert!(restored.canvas_pages()[0].pinned);
    assert_eq!(restored.cut_ids(), [v]);
    let new_id = s.create_canvas("分镜").unwrap();
    let n = s.create(Kind::Image, [90., 90.], "站台", "").unwrap();
    let ticket = s.start_upload(Some(n), "jpg", 128).unwrap();
    assert!(s.delete_canvas(new_id, "分镜").is_err());
    assert!(s.discard_upload(ticket));
    s.delete_canvas(new_id, "分镜").unwrap();
    assert_eq!(s.board.project_nodes().count(), 1);
    assert_eq!(s.board.stored_nodes().count(), 2);
    assert!(s.board.project_node(n).is_none());
    let data = serde_json::to_value(&s.board).unwrap();
    for (field, value) in [
        ("canvas_format", json!("paida.canvases.v1")),
        ("active_canvas", json!(new_id)),
        ("cut", json!([v, v])),
        ("cut", json!([n])),
        ("cut", json!([100])),
    ] {
        let mut broken = data.clone();
        broken[field] = value;
        assert!(
            Board::from_json(&serde_json::to_vec(&broken).unwrap()).is_err(),
            "{field}"
        );
    }
    let mut bad = data.clone();
    bad["canvases"][1]["nodes"][n.to_string()]["image"] = json!("../outside.jpg");
    let project = s.root.clone();
    drop(s);
    let project = Project::open(project).unwrap();
    project.write(&serde_json::to_vec(&bad).unwrap()).unwrap();
    assert!(project.load().is_err());
}

#[test]
fn cannot_reorder_or_erase_a_page_inside_an_uncommitted_graph_edit() {
    let tmp = Folder::new();
    let mut s = tmp.drama();
    s.create_canvas("夜景").unwrap();
    let saved = s.board.to_json().unwrap();
    s.transaction(|session| {
        assert!(session.pin_canvas(1, true).is_err());
        assert!(session.move_canvas(1, 0, false).is_err());
        assert!(session.delete_canvas(0, "主画布").is_err());
        assert!(session.set_project_cut(vec![]).is_err());
        Ok(())
    })
    .unwrap();
    assert_eq!(s.board.to_json().unwrap(), saved);
}
