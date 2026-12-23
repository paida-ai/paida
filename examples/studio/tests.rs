use super::*;

fn suite() -> Desk {
    let mut s = Desk::new();
    s.visit(Page::Canvas(0));
    s.visit(Page::Drama(0));
    s
}
#[test]
fn director_can_move_a_shot_while_two_takes_arrive_out_of_order() {
    let mut s = suite();
    s.open_shot(2);
    let old = s.shot().id;
    s.quote(18);
    s.set_draft("保留对白，只换运镜");
    s.next_clip(1);
    s.send();
    assert_eq!(s.state().thread.sent_ref, Some(18));
    assert_eq!(s.state().thread.target, Target::Shot(0, 0, old));
    s.queue(&[s.state().thread.target]);
    s.change_stage(Stage::Cut);
    s.shift_clip(-1);
    assert_ne!(s.shot().id, old);
    assert_eq!(s.sequence().shots[3].id, old);
    assert!(!s.tick_jobs(40.));
    assert!(!s.tick_jobs(41.6));
    assert!(s.tick_jobs(41.8));
    assert_eq!(s.shot().choices.len(), 1);
    assert_eq!(s.sequence().shots[3].choices.len(), 4);
    s.visit(Page::Home);
    assert!(s.tick_jobs(43.4));
    assert_eq!(s.tabs.active, Page::Home);
    s.find_job(0);
    assert_eq!(s.shot().id, old);
    assert_eq!(s.shot().preview, 4);
    assert_eq!(s.shot().picture(), 18);
    assert_eq!(s.shot().sample(), 19);
    s.find_job(1);
    assert_eq!(s.shot().id, old);
    assert_eq!(s.shot().preview, 3);
    assert_eq!(s.shot().picture(), 18);
    assert_eq!(s.shot().sample(), 20);
    s.adopt();
    assert_eq!(s.shot().picture(), 20);
    assert_eq!(s.sequence().duration(), 18.);
}
#[test]
fn two_canvas_views_share_media_and_do_not_share_pan_or_drafts() {
    let mut s = suite();
    s.visit(Page::Canvas(0));
    s.zoom(1.5, 130., 212.);
    let pan = s.state().pan;
    s.pick_node(11);
    s.main_take(1);
    s.node_ref(11);
    s.set_draft("把光线改成暖色");
    assert_eq!(s.state().thread.quoted, Some(19));
    s.join_drama();
    assert_eq!(s.board().nodes[11].art, 19);
    assert_eq!(s.state().zoom, 1.);
    assert!(s.state().thread.input.text.is_empty());
    s.open_shot(2);
    assert_eq!(s.shot().picture(), 18);
    s.select_version(1);
    s.visit(Page::Home);
    s.visit(Page::Canvas(0));
    assert_eq!(s.state().pan, pan);
    assert_eq!(s.state().zoom, 1.5);
    assert_eq!(s.state().thread.input.text, "把光线改成暖色");
    s.close_page(Page::Canvas(0));
    s.visit(Page::Drama(0));
    assert_eq!(s.shot().sample(), 19);
    assert_eq!(s.shot().picture(), 18);
    s.change_stage(Stage::Cut);
    assert_eq!(s.shot().picture(), 18);
    assert_eq!(s.state().cursor, 0.);
}
#[test]
fn no_cyclic_reference_or_cross_session_overwrite() {
    let mut b = graph::sample().remove(0);
    assert!(!b.toggle(11, 0));
    assert!(!b.toggle(11, 11));
    assert!(b.toggle(0, 7));
    assert!(!b.wires.contains(&(0, 7)));
    assert!(!b.toggle(99, 0));
    assert!(b.toggle(0, 7));
}
#[test]
fn export_is_limited_to_the_trimmed_active_takes() {
    let mut s = suite();
    s.open_shot(2);
    s.select_version(2);
    s.change_stage(Stage::Cut);
    s.trim_frame(0, 0.25);
    s.trim_frame(1, 0.75);
    s.active().thread.input = TextEdit::new("not in output");
    s.projects[0].memory = TextEdit::new("not in output");
    let content = s.manifest();
    assert_eq!(content["duration_frames"], 408);
    assert_eq!(content["shots"][2]["version"], 1);
    assert_eq!(content["shots"][2]["timeline_start_frame"], 132);
    assert_eq!(content["shots"][2]["in_frame"], 12);
    assert_eq!(content["shots"][2]["out_frame_exclusive"], 36);
    assert_eq!(content["shots"][3]["timeline_start_frame"], 156);
    assert_eq!(content["shots"][3]["speaker"], "许川");
    assert!(!content.to_string().contains("not in output"));
}

#[test]
fn references_in_the_assistant_never_add_unrequested_nodes() {
    let mut s = suite();
    s.change_stage(Stage::Graph);
    s.active().selected = Some(11);
    let before = s.board().nodes.len();
    s.dialog = Dialog::ChatReference;
    s.pick_art(4);
    assert_eq!(s.state().thread.quoted, Some(4));
    assert_eq!(s.state().thread.bound, Some(Target::Node(0, 11)));
    assert_eq!(s.board().nodes.len(), before);
    s.settings[2..5].fill(true);
    s.visit(Page::Home);
    assert_eq!(&s.settings[2..5], &[false, false, false]);
    s.home.writing = 0;
    s.home.script = TextEdit::new("新项目\n雨后的车站");
    s.open_story();
    assert_eq!(s.sequence().scenes[0].2.text, "新项目\n雨后的车站");
    assert_eq!(s.book().memory.text, "");
    assert!(s.state().thread.quoted.is_none());
    assert_eq!(s.board().nodes.len(), 0);
}
#[test]
fn local_folder_is_only_a_shortcut_and_unsupported_files_are_skipped() {
    let mut s = suite();
    s.visit(Page::Canvas(1));
    let before = s.board().nodes.len();
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    s.attach(&[path.join("samples"), path.join("Cargo.toml")]);
    assert!(s.pics.local.is_empty());
    assert_eq!(before, s.board().nodes.len());
    assert_eq!(s.dialog, Dialog::None);
}
#[test]
fn a_standalone_board_never_becomes_the_demo_drama_by_accident() {
    let mut s = Desk::new();
    s.start();
    let i = s.board_id();
    let original = s.projects[0].board;
    s.add_node(3, "我的场景");
    s.join_drama();
    assert_ne!(s.book_id(), 0);
    assert_eq!(s.board_id(), i);
    assert_eq!(s.projects[0].board, original);
    assert!(s.sequence().shots.is_empty());
    assert!(s.book().assets.contains(&3));
    let film = s.book_id();
    s.visit(Page::Home);
    s.start();
    let other = s.board_id();
    s.add_node(18, "另一个项目");
    s.put_shot(18, false);
    assert_eq!(s.board_id(), other);
    assert_ne!(s.book_id(), film);
    assert_eq!(s.sequence().shots.len(), 1);
    assert_eq!(s.projects[0].episodes[0].shots.len(), 7);
    s.visit(Page::Canvas(i));
    s.join_drama();
    assert_eq!(s.book_id(), film);
}
#[test]
fn new_nodes_do_not_refit_an_existing_viewport() {
    let mut s = Desk::new();
    s.start();
    s.zoom(1.4, 100., 60.);
    let before = (s.state().zoom, s.state().pan);
    s.add_node(4, "人物");
    assert_eq!((s.state().zoom, s.state().pan), before);
    s.add_node(7, "场景");
    assert_eq!((s.state().zoom, s.state().pan), before);
}
#[test]
fn undoing_reference_after_a_trial_keeps_every_result_and_new_prompt() {
    let mut s = Desk::new();
    s.start();
    let i = s.insert(s.draft(graph::Kind::Video, "车窗".into()));
    s.attach_ref(i, 4);
    s.board_mut().nodes[i].prompt = TextEdit::new("保留雨声");
    s.queue(&[Target::Node(s.board_id(), i)]);
    assert!(!s.tick_jobs(1.));
    assert!(s.tick_jobs(4.3));
    let results = s.board().nodes[i].versions.clone();
    assert_eq!(results.len(), 2);
    s.undo_board(false);
    let node = &s.board().nodes[i];
    assert!(node.refs.is_empty());
    assert_eq!(node.versions, results);
    assert_eq!(node.prompt.text, "保留雨声");
    s.undo_board(true);
    assert_eq!(s.board().nodes[i].refs, vec![4]);
    assert_eq!(s.board().nodes[i].versions, results);
}
#[test]
fn completing_a_hidden_node_keeps_it_hidden_until_undo_and_never_steals_focus() {
    let mut s = Desk::new();
    s.start();
    let i = s.insert(s.draft(graph::Kind::Video, "车窗".into()));
    let b = s.board_id();
    s.queue(&[Target::Node(b, i)]);
    s.delete_nodes();
    s.start();
    let active = s.tabs.active;
    assert!(!s.tick_jobs(1.));
    assert!(s.tick_jobs(4.3));
    assert_eq!(s.tabs.active, active);
    assert!(s.board().is_empty());
    assert!(!s.boards[b].alive(i));
    s.visit(Page::Canvas(b));
    s.undo_board(false);
    assert!(s.boards[b].alive(i));
    assert_eq!(s.boards[b].nodes[i].versions.len(), 2);
    assert!(s.jobs.iter().all(|job| job.candidate.is_some()));
}
