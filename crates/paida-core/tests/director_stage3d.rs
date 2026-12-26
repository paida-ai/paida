//! Director Assistant `@` mention context, `stage_apply` proposal validation,
//! staleness checks, `Measured` calibration protection, and single-undo approval.
use paida_core::{
    Session,
    conversations::{Delivery, Message, Proposal, Reference, Role, Store, Thread},
    director::preview_proposal,
    director_step::Step,
    project::uid,
    stage3d::{GeometrySource, PropShape, StageOp},
};
use serde_json::json;
use std::{fs, path::PathBuf};

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("paida-dir-stage-{tag}-{}", uid()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn director_step_accepts_stage_apply_and_rejects_malformed() {
    let mut step = Step::new().unwrap();
    step.push_text("建议调整机位并新增角色走位。").unwrap();
    step.call(
        "call_stage_1",
        "stage_apply",
        &json!({
            "node_id": 7,
            "summary": "切为左过肩反打并新增配角",
            "ops": [
                {"op": "apply_camera_preset", "camera_id": "cam-1", "preset_id": "ots_left"}
            ]
        }),
    )
    .unwrap();
    let out = step.finish("tool_calls").unwrap();
    assert_eq!(out.calls.len(), 1);
    assert_eq!(out.calls[0].name, "stage_apply");

    // Reject empty ops or unknown extra field
    let mut bad = Step::new().unwrap();
    assert!(
        bad.call(
            "bad1",
            "stage_apply",
            &json!({"node_id": 7, "summary": "空操作", "ops": []})
        )
        .is_err()
    );
    assert!(
        bad.call(
            "bad2",
            "stage_apply",
            &json!({"node_id": 7, "summary": "越权", "ops": [{"op":"add_actor"}], "override_measured": true})
        )
        .is_err()
    );
}

#[test]
fn director_stage_apply_proposal_protects_measured_and_undoes_in_one_step() {
    let dir = TempDir::new("proposal");
    let mut s = Session::open(dir.0.clone()).unwrap();
    let stage_id = s
        .stage_create([100., 100.], Some("第一场 办公室"), Some("office"))
        .unwrap();

    // Mark room & desk as Measured
    s.stage_apply(
        stage_id,
        &[
            StageOp::SetCalibrationRoom {
                width_m: 6.0,
                depth_m: 4.2,
                height_m: 3.0,
                source: GeometrySource::Measured,
            },
            StageOp::AddProp {
                id: Some("measured-table".into()),
                name: "实测会议桌".into(),
                shape: PropShape::Desk,
                dimensions: Some([2.0, 0.76, 1.0]),
                position: [0.0, 0.0, 0.0],
                rotation_deg: [0.0, 0.0, 0.0],
                source: GeometrySource::Measured,
                model_asset: None,
                material_node: None,
                material_label: Some("白橡木".into()),
            },
        ],
        false,
    )
    .unwrap();

    // Seed a realistic persisted director thread referencing this Stage3D node
    // using the exact fingerprint produced by `director::context` (via store + preview check)
    let store = Store::for_project(&s.root).unwrap();
    let scene_bytes = fs::read(s.root.join(paida_core::stage::stage_scene_rel(
        &s.node(stage_id).unwrap().stage.as_ref().unwrap().stage_id,
    )))
    .unwrap();
    let stage_ref = s.node(stage_id).unwrap().stage.as_ref().unwrap();
    let poster_bytes = fs::read(s.root.join(stage_ref.poster.as_ref().unwrap())).unwrap();
    let expected_fp = {
        let payload = serde_json::to_vec(&json!({
            "domain": "paida-director-ref-v1",
            "id": stage_id,
            "kind": "stage3d",
            "role": "plain",
            "title": s.node(stage_id).unwrap().title,
            "prompt": s.node(stage_id).unwrap().prompt,
            "asset": {
                "stage_id": stage_ref.stage_id,
                "active_camera": stage_ref.active_camera,
                "camera_count": stage_ref.camera_count,
                "latest_snapshot": stage_ref.latest_snapshot,
                "scene_content": paida_core::generation::sha256_hex(&scene_bytes),
                "poster_content": paida_core::generation::sha256_hex(&poster_bytes),
            },
        }))
        .unwrap();
        format!("sha256:{}", paida_core::generation::sha256_hex(&payload))
    };

    let proposal = Proposal {
        call_id: "call_stage_ok".into(),
        name: "stage_apply".into(),
        arguments: json!({
            "node_id": stage_id,
            "summary": "调整为反打机位并尝试改桌子材质与位置",
            "ops": [
                {
                    "op": "update_prop",
                    "id": "measured-table",
                    "position": [4.0, 0.0, 4.0],
                    "source": "measured",
                    "material_label": "深灰岩板"
                },
                {
                    "op": "add_actor",
                    "id": "guest-ai",
                    "name": "导演提议角色",
                    "preset": "adult_male",
                    "position": [1.2, 0.0, 0.4]
                }
            ]
        }),
        status: "pending".into(),
    };

    let user_ref = Reference {
        node_id: stage_id,
        title: "第一场 办公室".into(),
        kind: "stage3d".into(),
        version: expected_fp,
    };

    // Preview detects measured protection and validates cleanly
    let prev = preview_proposal(
        &s.board,
        &s.root,
        std::slice::from_ref(&user_ref),
        &proposal,
    );
    assert!(prev.valid, "preview issue: {:?}", prev.issue);
    assert_eq!(prev.stage_edits.len(), 1);
    assert!(prev.stage_edits[0].measured_protected);
    assert_eq!(prev.stage_edits[0].op_count, 2);

    // Unreferenced node_id is rejected
    let unref_prop = Proposal {
        call_id: "call_unref".into(),
        name: "stage_apply".into(),
        arguments: json!({
            "node_id": stage_id + 99,
            "summary": "未授权节点",
            "ops": [{"op": "apply_camera_preset", "preset_id": "ots_left"}]
        }),
        status: "pending".into(),
    };
    let bad_prev = preview_proposal(
        &s.board,
        &s.root,
        std::slice::from_ref(&user_ref),
        &unref_prop,
    );
    assert!(!bad_prev.valid);

    // Save thread and approve via Session::director_decide
    let mut thread = Thread::new("3D 调度建议".into(), "svc".into(), "mdl".into());
    let mut umsg = Message::new(Role::User, "帮我加一个来客并改桌子材质".into());
    umsg.refs = vec![user_ref.clone()];
    umsg.state = Delivery::Complete;
    let mut amsg = Message::new(Role::Assistant, "已生成 3D 导演台修改提案。".into());
    amsg.state = Delivery::Complete;
    amsg.proposals = vec![proposal.clone()];
    let amsg_id = amsg.id;
    thread.messages = vec![umsg, amsg];
    store.save(&mut thread).unwrap();

    let affected = s
        .director_decide(thread.id, amsg_id, "call_stage_ok", true)
        .unwrap();
    assert_eq!(affected, vec![stage_id]);

    // Verify AI added actor and swapped material label, while Measured position stayed [0,0,0]!
    let after = s.stage_load(stage_id).unwrap();
    assert!(after.actors.iter().any(|a| a.id == "guest-ai"));
    let table = after
        .props
        .iter()
        .find(|p| p.id == "measured-table")
        .unwrap();
    assert_eq!(table.transform.position, [0.0, 0.0, 0.0]);
    assert_eq!(table.material_label.as_deref(), Some("深灰岩板"));

    // Single undo reverts the entire stage_apply proposal!
    assert!(s.undo());
    let undone = s.stage_load(stage_id).unwrap();
    assert!(!undone.actors.iter().any(|a| a.id == "guest-ai"));
    let table_undone = undone
        .props
        .iter()
        .find(|p| p.id == "measured-table")
        .unwrap();
    assert_eq!(table_undone.material_label.as_deref(), Some("白橡木"));
}
