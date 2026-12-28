use super::*;

#[test]
fn matching_cut_titles_use_the_same_node_label_as_the_canvas() {
    let mut s = Studio::demo();
    let mut receipt = Receipt {
        task_id: 73,
        status: "running",
        node_id: None,
        take_id: None,
        message: String::new(),
        service_id: None,
        external_id: None,
        percent: None,
        kind: Some("image_to_video"),
        model_id: None,
        recoverable: false,
        created_epoch_s: 0,
        updated_epoch_s: 0,
    };
    let title = "补拍 · 8–23 帧";
    let mut labels = Vec::new();
    for _ in 0..2 {
        let id = s.board.add(Kind::Video, [0., 0.], title);
        receipt.node_id = Some(id);
        assert_eq!(task_title(&s, &receipt), title);
        s.board.nodes.get_mut(&id).unwrap().retake_plan = Some(
            serde_json::from_value(serde_json::json!({
                "node_id":3,"take_id":1,"start":8,"end":24,"fps":24,
                "first_frame":7,"last_frame":23,"digest":"f".repeat(64)
            }))
            .unwrap(),
        );
        let label = task_title(&s, &receipt);
        assert_eq!(label, format!("#{id}  {title}"));
        assert_eq!(label, retake::node_label(&s.board.nodes[&id]));
        labels.push(label);
    }
    assert_ne!(labels[0], labels[1]);
}
