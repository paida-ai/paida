use paida_core::{
    Session,
    canvas::{ArrangeMode, Board, Kind},
    project::uid,
    template::TemplateKind,
};
use std::{fs, path::PathBuf};

#[test]
fn legacy_board_json_without_groups_loads_and_omits_empty_groups() {
    let mut b = Board::default();
    let a = b.add(Kind::Text, [10., 20.], "甲");
    let raw = String::from_utf8(b.to_json().unwrap()).unwrap();
    assert!(!raw.contains("\"groups\""), "empty groups must be omitted");

    let mut value: serde_json::Value = serde_json::from_str(&raw).unwrap();
    value.as_object_mut().unwrap().remove("groups");
    let loaded = Board::from_json(&serde_json::to_vec(&value).unwrap()).unwrap();
    assert!(loaded.groups.is_empty());
    assert_eq!(loaded.get(a).unwrap().title, "甲");
}

#[test]
fn invalid_groups_json_is_rejected() {
    let mut s = Session::preview(Board::default(), PathBuf::new());
    let a = s.create(Kind::Text, [0., 0.], "A", "").unwrap();
    let b = s.create(Kind::Image, [300., 0.], "B", "").unwrap();
    let g = s.group_nodes(&[a, b], Some("镜头".into()), Some(1)).unwrap();
    let base: serde_json::Value = serde_json::from_slice(&s.board.to_json().unwrap()).unwrap();
    assert!(Board::from_json(&serde_json::to_vec(&base).unwrap()).is_ok());

    let cases: Vec<Box<dyn Fn(&mut serde_json::Value, u64, u64, u64)>> = vec![
        Box::new(|v, g, _, _| {
            v["groups"][g.to_string()]["title"] = serde_json::json!("   ");
        }),
        Box::new(|v, g, _, _| {
            v["groups"][g.to_string()]["title"] = serde_json::json!("bad\ntitle");
        }),
        Box::new(|v, g, _, _| {
            v["groups"][g.to_string()]["title"] = serde_json::json!("字".repeat(65));
        }),
        Box::new(|v, g, _, _| {
            v["groups"][g.to_string()]["color"] = serde_json::json!(5);
        }),
        Box::new(|v, g, _, _| {
            v["groups"][g.to_string()]["members"] = serde_json::json!([]);
        }),
        Box::new(|v, g, _, _| {
            v["groups"][g.to_string()]["members"] = serde_json::json!([9999]);
        }),
        Box::new(|v, g, _, _| {
            v["groups"][g.to_string()]["id"] = serde_json::json!(g + 99);
        }),
        Box::new(|v, g, a, _| {
            v["groups"][(g + 1).to_string()] = serde_json::json!({
                "id": g + 1, "title": "重复", "members": [a]
            });
            v["next"] = serde_json::json!(g + 1);
        }),
    ];
    for (i, mutate) in cases.into_iter().enumerate() {
        let mut copy = base.clone();
        mutate(&mut copy, g, a, b);
        assert!(
            Board::from_json(&serde_json::to_vec(&copy).unwrap()).is_err(),
            "case {i} must fail"
        );
    }
}

#[test]
fn groups_migrate_dissolve_on_delete_and_restore_atomically() {
    let mut s = Session::preview(Board::default(), PathBuf::new());
    let a = s.create(Kind::Text, [0., 0.], "A", "").unwrap();
    let b = s.create(Kind::Image, [300., 0.], "B", "").unwrap();
    let c = s.create(Kind::Video, [600., 0.], "C", "").unwrap();
    let g1 = s.group_nodes(&[a, b], Some("一组".into()), Some(0)).unwrap();
    assert_eq!(s.board.group_of(a), Some(g1));
    assert_eq!(s.board.group_of(b), Some(g1));

    // Migrating a dissolves nothing yet; migrating both dissolves g1.
    let g2 = s.group_nodes(&[a, c], Some("二组".into()), Some(2)).unwrap();
    assert_eq!(s.board.group_of(a), Some(g2));
    assert_eq!(s.board.group_of(b), Some(g1));
    s.update_group(g2, Some("二组改名".into()), None, true)
        .unwrap();
    assert_eq!(s.board.groups[&g2].color, None);
    assert_eq!(s.board.groups[&g2].title, "二组改名");
    let rev = s.revision;
    s.update_group(g2, Some("二组改名".into()), None, true)
        .unwrap();
    assert_eq!(s.revision, rev, "no-op group update must not bump revision");

    s.delete(&[b]).unwrap();
    assert!(
        !s.board.groups.contains_key(&g1),
        "empty group must dissolve when its last node is deleted"
    );
    assert!(s.undo());
    assert_eq!(s.board.group_of(b), Some(g1));
    assert_eq!(s.board.groups[&g1].title, "一组");
    assert!(s.redo());
    assert!(!s.board.groups.contains_key(&g1));

    s.ungroup(g2).unwrap();
    assert!(!s.board.groups.contains_key(&g2));
    assert!(s.board.get(a).is_some() && s.board.get(c).is_some());
    assert!(s.undo());
    assert_eq!(s.board.group_of(a), Some(g2));
}

#[test]
fn clone_nodes_copies_internal_links_and_fully_selected_groups_only() {
    let mut s = Session::preview(Board::default(), PathBuf::new());
    let ext = s.create(Kind::Text, [-300., 0.], "外部", "").unwrap();
    let a = s.create(Kind::Text, [0., 0.], "A", "").unwrap();
    let b = s.create(Kind::Image, [300., 0.], "B", "").unwrap();
    let c = s.create(Kind::Video, [600., 0.], "C", "").unwrap();
    s.link(ext, a, true).unwrap();
    s.link(a, b, true).unwrap();
    s.link(b, c, true).unwrap();
    let g_full = s
        .group_nodes(&[a, b], Some("全选组".into()), Some(3))
        .unwrap();
    let _g_part = s.group_nodes(&[c], Some("单节点组".into()), Some(4)).unwrap();

    // Clone a and b (full group), omit external input by default.
    let res = s.clone_nodes(&[a, b], Some([0., 300.]), None, false).unwrap();
    assert_eq!(res.node_ids.len(), 2);
    assert_eq!(res.group_ids.len(), 1);
    let (na, nb) = (res.node_ids[0], res.node_ids[1]);
    assert!(s.board.has_link(na, nb));
    assert!(!s.board.has_link(ext, na));
    assert_eq!(s.board.groups[&res.group_ids[0]].title, "全选组");
    assert_eq!(s.board.groups[&res.group_ids[0]].color, Some(3));
    assert_ne!(res.group_ids[0], g_full);
    assert!(s.undo());
    assert_eq!(s.board.nodes.len(), 4);
    assert_eq!(s.board.groups.len(), 2);
    assert!(s.redo());
    assert_eq!(s.board.nodes.len(), 6);
    assert_eq!(s.board.groups.len(), 3);

    // Clone b and c (partial group for g_full, full group for c) with external inputs.
    let res2 = s
        .clone_nodes(&[b, c], None, Some([100., 600.]), true)
        .unwrap();
    assert_eq!(res2.group_ids.len(), 1);
    assert!(s.board.has_link(a, res2.node_ids[0]));
    assert!(s.board.has_link(res2.node_ids[0], res2.node_ids[1]));
    assert_eq!(s.board.group_of(res2.node_ids[0]), None);
    assert_eq!(s.board.group_of(res2.node_ids[1]), Some(res2.group_ids[0]));
}

#[test]
fn arrange_modes_work_and_noop_keeps_revision() {
    let mut s = Session::preview(Board::default(), PathBuf::new());
    let a = s.create(Kind::Image, [10., 10.], "A", "").unwrap();
    let b = s.create(Kind::Image, [110., 80.], "B", "").unwrap();
    let c = s.create(Kind::Image, [510., 190.], "C", "").unwrap();

    assert!(
        s.arrange_nodes(&[a, b], ArrangeMode::DistributeHorizontal, None, None)
            .is_err()
    );
    let moved = s
        .arrange_nodes(&[a, b, c], ArrangeMode::AlignLeft, None, None)
        .unwrap();
    assert_eq!(moved.len(), 2);
    assert_eq!(s.node(b).unwrap().pos[0], 10.);
    assert_eq!(s.node(c).unwrap().pos[0], 10.);
    let rev = s.revision;
    let noop = s
        .arrange_nodes(&[a, b, c], ArrangeMode::AlignLeft, None, None)
        .unwrap();
    assert!(noop.is_empty());
    assert_eq!(s.revision, rev);

    s.arrange_nodes(&[a, b, c], ArrangeMode::AlignCenterX, None, None)
        .unwrap();
    s.arrange_nodes(&[a, b, c], ArrangeMode::AlignRight, None, None)
        .unwrap();
    s.arrange_nodes(&[a, b, c], ArrangeMode::AlignTop, None, None)
        .unwrap();
    s.arrange_nodes(&[a, b, c], ArrangeMode::AlignCenterY, None, None)
        .unwrap();
    s.arrange_nodes(&[a, b, c], ArrangeMode::AlignBottom, None, None)
        .unwrap();
    s.move_nodes(&[b], [10., 40.]).unwrap();
    s.move_nodes(&[c], [600., 300.]).unwrap();
    s.arrange_nodes(&[a, b, c], ArrangeMode::DistributeHorizontal, None, None)
        .unwrap();
    let g1 = s.node(b).unwrap().pos[0] - (s.node(a).unwrap().pos[0] + s.node(a).unwrap().size[0]);
    let g2 = s.node(c).unwrap().pos[0] - (s.node(b).unwrap().pos[0] + s.node(b).unwrap().size[0]);
    assert!((g1 - g2).abs() < 0.05);

    s.arrange_nodes(&[a, b, c], ArrangeMode::DistributeVertical, None, None)
        .unwrap();
    s.arrange_nodes(&[a, b, c], ArrangeMode::TidyGrid, Some(24.), Some(2))
        .unwrap();
    assert_eq!(s.node(a).unwrap().pos[1], s.node(b).unwrap().pos[1]);
    assert!(s.node(c).unwrap().pos[1] > s.node(a).unwrap().pos[1]);
}

#[test]
fn templates_are_pure_structure_and_clear_in_one_undo() {
    for kind in TemplateKind::ALL {
        let mut s = Session::preview(Board::default(), PathBuf::new());
        let res = s.apply_template(kind, Some([400., 300.])).unwrap();
        assert!(!res.node_ids.is_empty());
        assert!(!res.group_ids.is_empty());
        for id in &res.node_ids {
            let n = s.node(*id).unwrap();
            assert!(n.image.is_none());
            assert!(n.roll.is_empty());
        }
        assert!(s.undo());
        assert!(s.board.nodes.is_empty());
        assert!(s.board.groups.is_empty());
        assert_eq!(s.board.link_count(), 0);
        assert!(s.redo());
        assert_eq!(s.board.nodes.len(), res.node_ids.len());
        assert_eq!(s.board.groups.len(), res.group_ids.len());
    }
}

#[test]
fn reconnect_is_idempotent_and_rolls_back_on_cycle_duplicate_or_missing() {
    let mut s = Session::preview(Board::default(), PathBuf::new());
    let a = s.create(Kind::Text, [0., 0.], "A", "").unwrap();
    let b = s.create(Kind::Image, [300., 0.], "B", "").unwrap();
    let c = s.create(Kind::Video, [600., 0.], "C", "").unwrap();
    s.link(a, b, true).unwrap();
    s.link(b, c, true).unwrap();
    let rev = s.revision;
    s.reconnect(a, b, a, b).unwrap();
    assert_eq!(s.revision, rev);

    // Cycle: replacing b->c with c->a forms a->b, c->a. Wait: replacing a->b with c->a forms b->c->a (no cycle);
    // replacing a->b with c->b is valid, while replacing a->b with b->a? Wait: check a->b->c:
    // Reconnecting b->c to b->a creates a->b->a (cycle)!
    assert!(s.reconnect(b, c, b, a).is_err());
    assert!(s.board.has_link(b, c));
    assert_eq!(s.revision, rev);
    // Duplicate link
    s.link(a, c, true).unwrap();
    let rev2 = s.revision;
    assert!(s.reconnect(a, b, a, c).is_err());
    assert!(s.board.has_link(a, b));
    assert_eq!(s.revision, rev2);
    // Missing node
    assert!(s.reconnect(a, b, a, 9999).is_err());
    assert!(s.board.has_link(a, b));
    // Valid reconnect
    let d = s.create(Kind::Image, [300., 300.], "D", "").unwrap();
    s.reconnect(a, b, a, d).unwrap();
    assert!(!s.board.has_link(a, b));
    assert!(s.board.has_link(a, d));
    assert!(s.undo());
    assert!(s.board.has_link(a, b));
    assert!(!s.board.has_link(a, d));
}

#[test]
fn queue_import_at_places_node_at_world_coordinate() {
    let dir = std::env::temp_dir().join(format!("paida-import-at-{}", uid()));
    let mut s = Session::open(dir.clone()).unwrap();
    let png = base64_1x1_png();
    let task = s.upload_at(None, "png", png, Some([640., 480.])).unwrap();
    let start = std::time::Instant::now();
    while s.busy() {
        s.collect_media();
        assert!(start.elapsed().as_secs() < 10);
        std::thread::yield_now();
    }
    let receipt = s.jobs.receipt(task).unwrap();
    let id = receipt
        .node_id
        .unwrap_or_else(|| panic!("import failed: {} ({})", receipt.status, receipt.message));
    let n = s.node(id).unwrap();
    let [dw, dh] = Kind::Image.default_size();
    assert!((n.pos[0] - (640. - dw * 0.5)).abs() < 1.);
    assert!((n.pos[1] - (480. - dh * 0.5)).abs() < 1.);
    drop(s);
    fs::remove_dir_all(dir).unwrap();
}

fn base64_1x1_png() -> Vec<u8> {
    vec![
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 4, 8,
        6, 0, 0, 0, 169, 241, 158, 126, 0, 0, 0, 18, 73, 68, 65, 84, 120, 156, 99, 112, 104, 56,
        240, 31, 25, 51, 144, 46, 0, 0, 58, 135, 39, 241, 177, 107, 143, 10, 0, 0, 0, 0, 73, 69,
        78, 68, 174, 66, 96, 130,
    ]
}
