use super::*;
use paida_core::canvas::{AssetRole, Kind};

#[test]
fn short_drama_roles_use_their_stored_creation_size_and_plain_projects_are_unchanged() {
    let temp = TempDir::new("timeline-sizing");
    let plain = Session::create_in(&temp.0).unwrap();
    assert_eq!(
        plain.creative_size(Kind::Image, None),
        Kind::Image.default_size()
    );
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    let cases = [
        (Kind::Video, None, [568., 320.]),
        (Kind::Image, None, [568., 320.]),
        (Kind::Image, Some(AssetRole::Character), [472., 406.]),
        (Kind::Image, Some(AssetRole::Scene), [392., 456.]),
        (Kind::Image, Some(AssetRole::Prop), [360., 360.]),
        (Kind::Text, Some(AssetRole::Script), [480., 320.]),
        (Kind::Text, Some(AssetRole::Storyboard), [1200., 680.]),
        (Kind::Text, None, [360., 270.]),
        (Kind::Stage3D, None, [420., 320.]),
        (Kind::Audio, None, [360., 360.]),
    ];
    let ids = cases.map(|(kind, role, size)| {
        let id = s
            .create_with_role(kind, [40., 40.], "空白", "", role)
            .unwrap();
        assert_eq!(s.node(id).unwrap().size, size);
        id
    });
    let s = reopen(s);
    for (id, (_, _, size)) in ids.into_iter().zip(cases) {
        assert_eq!(s.node(id).unwrap().size, size);
    }
}

#[test]
fn batch_connects_only_earlier_creates_and_undoes_the_storyboard_with_its_input() {
    let temp = TempDir::new("storyboard-pair");
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    let video = json!({"action":"create","kind":"video","position":[10.,12.]});
    let story =
        json!({"action":"create","kind":"text","asset_role":"storyboard","position":[730.,12.]});
    let connect = json!({"action":"connect_created","from_edit":0,"to_edit":1});
    let params = json!({"edits":[video,story,connect]});
    assert_rejected(&mut s, Access::default(), "canvas_batch", params.clone());
    for edits in [
        json!([video, connect, story]),
        json!([video,story,{"action":"connect_created","from_edit":1,"to_edit":1}]),
        json!([video,story,connect,{"action":"connect_created","from_edit":1,"to_edit":2}]),
    ] {
        let prior = s.board.project_nodes().count();
        assert_rejected(
            &mut s,
            access(true, false),
            "canvas_batch",
            json!({"edits":edits}),
        );
        assert_eq!(s.board.project_nodes().count(), prior);
    }
    let res = rw(&mut s, "canvas_batch", params);
    let first = res["results"][0]["node_id"].as_u64().unwrap();
    let second = res["results"][1]["node_id"].as_u64().unwrap();
    assert_eq!(s.board.inputs(second), [first]);
    assert_eq!(s.node(first).unwrap().size, [568., 320.]);
    assert_eq!(s.node(second).unwrap().role(), AssetRole::Storyboard);
    assert_eq!(s.node(second).unwrap().size, [1200., 680.]);
    assert!(s.undo());
    assert!(s.node(first).is_err());
    assert!(s.node(second).is_err());
    assert!(s.redo());
    assert_eq!(reopen(s).board.inputs(second), [first]);
}

#[test]
fn resizing_a_text_card_requires_write_and_preserves_content_wires_and_spatial_index() {
    let temp = TempDir::new("drama-resize");
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    let node = create_node(&mut s, "text", [25., 26.], "线索");
    let other = create_node(&mut s, "text", [600., 800.], "备注");
    rw(
        &mut s,
        "node_update",
        json!({"node_id":node,"prompt":"下一场"}),
    );
    rw(&mut s, "nodes_connect", json!({"from":node,"to":other}));
    let operation = "node_resize";
    let before = s.node(node).unwrap().clone();
    let resize = json!({"node_id":node,"position":[-1800.,-1600.],"size":[456.,222.]});
    let write = access(true, false);
    assert!(
        catalogue(write)
            .iter()
            .any(|op| op.name == operation && op.permission == Permission::Write)
    );
    for perm in [Access::default(), access(false, true)] {
        assert!(!catalogue(perm).iter().any(|op| op.name == operation));
        assert_rejected(&mut s, perm, operation, resize.clone());
        assert_rejected(
            &mut s,
            perm,
            "canvas_batch",
            json!({"edits":[
            {"action":"resize","node_id":node,"size":[270,130]}]}),
        );
    }
    let stale = s.revision;
    let result = rw(&mut s, operation, resize.clone());
    assert_eq!(result["position"], resize["position"]);
    assert_eq!(result["size"], resize["size"]);
    assert_eq!(s.board.inputs(other), [node]);
    assert_eq!(s.node(node).unwrap().prompt, before.prompt);
    assert!(
        s.board
            .in_rect([-1760., -1580.], [-1750., -1560.])
            .contains(&node)
    );
    assert!(!s.board.in_rect([20., 20.], [115., 95.]).contains(&node));
    let after = s.node(node).unwrap().clone();
    let current = s.revision;
    rw(&mut s, operation, resize);
    assert_eq!(s.revision, current);
    assert_rejected(
        &mut s,
        write,
        operation,
        json!({"node_id":node,"if_revision":stale,"size":[120,80]}),
    );
    assert!(s.undo());
    assert_eq!(s.node(node).unwrap(), &before);
    assert!(s.redo());
    assert_eq!(s.node(node).unwrap(), &after);
    let mut s = reopen(s);
    assert_eq!(s.node(node).unwrap(), &after);
    assert_eq!(s.board.inputs(other), [node]);
    rw(
        &mut s,
        "canvas_batch",
        json!({"edits":[{"action":"resize","node_id":node,"size":[120,80]}]}),
    );
    assert_eq!(s.node(node).unwrap().pos, after.pos);
    assert_eq!(s.node(node).unwrap().size, [120., 80.]);
    assert!(s.undo());
    assert_eq!(s.node(node).unwrap(), &after);
}

#[test]
fn resize_rejects_fixed_cards_non_finite_corners_and_out_of_bounds_geometry_without_changes() {
    let temp = TempDir::new("resize-bounds");
    let write = access(true, false);
    let mut regular = Session::create_in(&temp.0).unwrap();
    let normal = create_node(&mut regular, "text", [0., 0.], "文本");
    assert_rejected(
        &mut regular,
        write,
        "node_resize",
        json!({"node_id":normal,"size":[320.,220.]}),
    );
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    let script = s
        .create_with_role(Kind::Text, [0., 0.], "剧本", "", Some(AssetRole::Script))
        .unwrap();
    let movie = create_node(&mut s, "video", [150., 300.], "镜头");
    let plain = create_node(&mut s, "text", [20., 50.], "文本");
    for node in [script, movie, 0, 999_999] {
        assert_rejected(
            &mut s,
            write,
            "node_resize",
            json!({"node_id":node,"size":[320.,220.]}),
        );
    }
    for size in [
        [119., 80.],
        [120., 79.],
        [-240., 180.],
        [8193., 88.],
        [200., 8193.],
    ] {
        assert_rejected(
            &mut s,
            write,
            "node_resize",
            json!({"node_id":plain,"size":size}),
        );
    }
    for position in [[10_000_001., 0.], [9_999_995., 20.], [-10_000_005., 0.]] {
        assert_rejected(
            &mut s,
            write,
            "node_resize",
            json!({"node_id":plain,"position":position,"size":[200.,88.]}),
        );
    }
    assert!(s.resize_node(plain, None, [f32::NAN, 100.]).is_err());
    assert!(
        s.resize_node(plain, Some([0., f32::INFINITY]), [250., 100.])
            .is_err()
    );
    assert_rejected(
        &mut s,
        write,
        "canvas_batch",
        json!({"edits":[
        {"action":"resize","node_id":plain,"size":[255.,175.]},
        {"action":"resize","node_id":script,"size":[255.,175.]}]}),
    );
}

#[test]
fn blank_drama_stage_waits_for_a_real_composition_but_templates_and_regular_projects_have_posters()
{
    let temp = TempDir::new("stage-poster");
    let mut regular = Session::create_in(&temp.0).unwrap();
    let previous = regular.stage_create([0., 0.], None, None).unwrap();
    assert!(
        regular
            .node(previous)
            .unwrap()
            .stage
            .as_ref()
            .unwrap()
            .poster
            .is_some()
    );
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    let blank = s.stage_create([0., 0.], None, Some("blank")).unwrap();
    let template = s.stage_create([550., 0.], None, Some("dialogue")).unwrap();
    let mut s = reopen(s);
    assert!(
        s.node(blank)
            .unwrap()
            .stage
            .as_ref()
            .unwrap()
            .poster
            .is_none()
    );
    assert!(
        s.node(template)
            .unwrap()
            .stage
            .as_ref()
            .unwrap()
            .poster
            .is_some()
    );
    let mut scene = s.stage_load(blank).unwrap();
    scene.title = "调度".into();
    let saved = s.stage_save_scene(blank, scene).unwrap();
    assert!(s.root.join(saved.poster.unwrap()).is_file());
    assert_eq!(s.node(blank).unwrap().size, [420., 320.]);
    assert!(s.undo());
    assert!(
        s.node(blank)
            .unwrap()
            .stage
            .as_ref()
            .unwrap()
            .poster
            .is_none()
    );
}

#[test]
fn timeline_can_be_resized_horizontally_and_a_batch_can_add_an_input_to_an_existing_card() {
    let temp = TempDir::new("timeline-horizontal");
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    let timeline = create_node(&mut s, "timeline", [90., 240.], "粗剪");
    for (position, size) in [
        ([25., 240.], [839., 232.]),
        ([90., 240.], [952., 231.]),
        ([90., 242.], [900., 232.]),
        ([90., 240.], [8193., 232.]),
    ] {
        assert_rejected(
            &mut s,
            access(true, false),
            "node_resize",
            json!({"node_id":timeline,"position":position,"size":size}),
        );
    }
    rw(
        &mut s,
        "node_resize",
        json!({"node_id":timeline,"position":[-200.,240.],"size":[1490.,232.]}),
    );
    assert_eq!(s.node(timeline).unwrap().size, [1490., 232.]);
    assert_eq!(s.node(timeline).unwrap().pos, [-200., 240.]);
    assert!(s.undo());
    assert_eq!(s.node(timeline).unwrap().size, [1200., 232.]);
    assert!(s.redo());
    let create = json!({"action":"create","kind":"video","position":[-920.,0.]});
    let attach = json!({"action":"connect_created_to","from_edit":0,"to":timeline});
    let input = json!({"edits":[create,attach]});
    assert_rejected(&mut s, Access::default(), "canvas_batch", input.clone());
    assert_rejected(
        &mut s,
        access(true, false),
        "canvas_batch",
        json!({"edits":[attach,create]}),
    );
    let result = rw(&mut s, "canvas_batch", input);
    let movie = result["results"][0]["node_id"].as_u64().unwrap();
    assert_eq!(s.board.inputs(timeline), [movie]);
    assert!(s.undo());
    assert!(s.node(movie).is_err());
    assert!(s.board.inputs(timeline).is_empty());
    assert!(s.redo());
    let s = reopen(s);
    assert_eq!(s.board.inputs(timeline), [movie]);
    assert_eq!(s.node(timeline).unwrap().size, [1490., 232.]);
}
