use super::*;
use paida_core::{audio::AudioAsset, video::Clip};

fn clip(s: &mut Session, name: &str, duration: f64) -> Id {
    let id = create_node(s, "video", [0., 0.], name);
    let mut node = s.node(id).unwrap().clone();
    node.roll.receive(Clip::new(
        id * 10,
        format!("samples/{id}.mp4").into(),
        [768, 448],
        duration,
    ));
    s.board.put(node);
    id
}

fn audio(s: &mut Session, duration_ms: u64) -> Id {
    let id = create_node(s, "audio", [10., 10.], "声音");
    let mut node = s.node(id).unwrap().clone();
    node.audio = Some(AudioAsset::new(
        id * 10,
        format!("samples/{id}.wav").into(),
        duration_ms,
        vec![1, 2, 3, 4],
    ));
    assert!(node.audio.as_ref().unwrap().valid());
    s.board.put(node);
    id
}
fn timeline(s: &mut Session, inputs: &[Id]) -> Id {
    rw(
        s,
        "node_create",
        json!({"kind":"timeline","inputs":inputs,"position":[70.,110.]}),
    )["node_id"]
        .as_u64()
        .unwrap()
}

#[test]
fn timeline_mcp_uses_existing_write_grants_and_preserves_order_and_sound_when_reopened() {
    let temp = TempDir::new("timeline-protocol");
    let mut regular = Session::create_in(&temp.0).unwrap();
    let params = json!({"kind":"timeline","position":[0.,0.]});
    assert_rejected(
        &mut regular,
        access(true, false),
        "node_create",
        params.clone(),
    );
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    assert_rejected(&mut s, Access::default(), "node_create", params);
    let a = clip(&mut s, "远景", 2.5);
    let b = clip(&mut s, "近景", 1.5);
    let voice = audio(&mut s, 3300);
    let bed = audio(&mut s, 5100);
    let id = timeline(&mut s, &[b, a, voice]);
    assert_eq!(s.board.cut_ids(), [b, a]);
    assert_eq!(s.board.inputs(id), [b, a, voice]);
    assert_eq!(s.board.outputs(a), [id]);
    assert!(s.board.has_link(a, id));
    assert_eq!(s.board.link_count(), 3);
    assert_eq!(s.board.links().count(), 3);
    assert_eq!(
        s.board
            .touching(&[a, b, id, voice].into_iter().collect())
            .count(),
        3
    );
    for (tool, input) in [
        ("nodes_move", json!({"node_ids":[id],"delta":[12.,-5.]})),
        ("nodes_disconnect", json!({"from":b,"to":id})),
        ("nodes_connect", json!({"from":bed,"to":id})),
        ("project_set_cut", json!({"node_ids":[a]})),
        ("video_choose", json!({"node_id":a,"take_id":a*10})),
    ] {
        assert_rejected(&mut s, Access::default(), tool, input);
    }
    rw(
        &mut s,
        "nodes_move",
        json!({"node_ids":[id],"delta":[12.,-5.]}),
    );
    rw(&mut s, "nodes_connect", json!({"from":bed,"to":id}));
    let read = call(&mut s, Access::default(), "node_get", json!({"node_id":id})).unwrap();
    assert_eq!(read["kind"], "timeline");
    assert_eq!(read["title"], "多轨剪辑器");
    assert_eq!(read["timeline"]["duration"], 5.1);
    assert_eq!(read["timeline"]["videos"][0]["node_id"], b);
    assert_eq!(read["timeline"]["videos"][1]["start"], 1.5);
    assert_eq!(read["timeline"]["audio"].as_array().unwrap().len(), 2);
    assert!(!read.to_string().contains("samples"));
    let mut s = reopen(s);
    let n = s.node(id).unwrap();
    assert_eq!(n.size, [1200., 232.]);
    assert_eq!(n.pos, [82., 105.]);
    assert_eq!(s.board.inputs(id), [b, a, voice, bed]);
    let info = s.board.timeline(id).unwrap();
    assert_eq!(info.at(1.49).unwrap().node_id, b);
    assert_eq!(info.at(1.5).unwrap().node_id, a);
    assert!(info.at(4.1).is_none());
    assert!(info.at(f64::NAN).is_none());
    rw(&mut s, "nodes_disconnect", json!({"from":b,"to":id}));
    assert_eq!(s.board.cut_ids(), [a]);
    assert!(s.can_undo_timeline(id));
    assert!(s.undo());
    assert_eq!(s.board.cut_ids(), [b, a]);
    assert!(s.can_redo_timeline(id));
    assert!(s.redo());
    assert_eq!(s.board.cut_ids(), [a]);
    rw(&mut s, "nodes_delete", json!({"node_ids":[id]}));
    assert_eq!(s.board.cut_ids(), [a]);
    assert!(s.undo());
    assert_eq!(s.board.inputs(id), [a, voice, bed]);
}

#[test]
fn edit_and_canvas_share_one_sequence_across_pages_and_take_changes() {
    let temp = TempDir::new("timeline-project");
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    let a = clip(&mut s, "镜头 A", 2.);
    let mut n = s.node(a).unwrap().clone();
    n.roll.receive(Clip::new(
        901,
        "samples/take-901.mp4".into(),
        [512, 512],
        3.25,
    ));
    s.board.put(n);
    let id = timeline(&mut s, &[a]);
    rw(&mut s, "video_choose", json!({"node_id":a,"take_id":901}));
    assert_eq!(s.board.timeline(id).unwrap().duration, 3.25);
    let page = new_canvas(&mut s, "插叙");
    let b = clip(&mut s, "镜头 B", 4.);
    let other = timeline(&mut s, &[b]);
    assert_eq!(s.board.cut_ids(), [a, b]);
    assert_eq!(s.board.inputs(other), [b]);
    rw(&mut s, "project_set_cut", json!({"node_ids":[b,a]}));
    let info = s.board.timeline(other).unwrap();
    assert_eq!(info.videos[1].media_id, Some(901));
    assert_eq!(info.at(7.25).unwrap().node_id, a);
    assert_eq!(info.duration, 7.25);
    assert_eq!(s.board.active_canvas_id(), page);
    let mut s = reopen(s);
    s.switch_canvas(0).unwrap();
    assert_eq!(s.board.inputs(id), [a]);
    assert_eq!(s.board.timeline(id).unwrap(), info);
    rw(&mut s, "project_set_cut", json!({"node_ids":[]}));
    assert!(s.board.inputs(id).is_empty());
    assert!(s.node(a).is_ok());
    s.switch_canvas(page).unwrap();
    assert!(s.board.timeline(other).unwrap().videos.is_empty());
    assert!(!s.can_undo_timeline(other));
}

#[test]
fn invalid_links_fail_atomically_and_never_authorize_generation() {
    let temp = TempDir::new("timeline-rejection");
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    let write = access(true, false);
    let a = clip(&mut s, "镜头", 2.);
    let text = create_node(&mut s, "text", [20., 20.], "说明");
    let voice = audio(&mut s, 1500);
    let bed = audio(&mut s, 900);
    let third = audio(&mut s, 700);
    let id = timeline(&mut s, &[voice, bed]);
    for inputs in [
        vec![a, text],
        vec![a, a],
        vec![a, id],
        vec![voice, bed, third],
    ] {
        assert_rejected(
            &mut s,
            write,
            "node_create",
            json!({"kind":"timeline","position":[40.,40.],"inputs":inputs}),
        );
    }
    for from in [text, id, third] {
        assert_rejected(&mut s, write, "nodes_connect", json!({"from":from,"to":id}));
    }
    assert_rejected(&mut s, write, "nodes_connect", json!({"from":id,"to":a}));
    assert_rejected(
        &mut s,
        write,
        "video_generate",
        json!({"node_id":id,"prompt":"镜头","confirm":true}),
    );
    assert!(s.board.cut_ids().is_empty());
    assert_eq!(s.board.inputs(id), [voice, bed]);
    rw(&mut s, "nodes_disconnect", json!({"from":voice,"to":id}));
    assert_eq!(s.board.inputs(id), [bed]);
    assert!(s.undo());
    assert_eq!(s.board.inputs(id), [voice, bed]);
}
