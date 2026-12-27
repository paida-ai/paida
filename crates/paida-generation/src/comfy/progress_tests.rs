use super::progress::{Meter, Signal, Update};
use serde_json::{Value, json};

fn meter() -> Meter {
    Meter::new(&json!({
        "1":{"class_type":"UNETLoader"},
        "2":{"class_type":"VAEDecodeAudio"},
        "201":{"class_type":"SelfLiftAvatarH3Sampler"},
        "204":{"class_type":"VHS_VideoCombine"}
    }))
}

fn decode(m: &mut Meter, kind: &str, mut body: Value) -> Option<Signal> {
    body["prompt_id"] = json!("one");
    m.decode("one", &json!({"type": kind, "data":body}))
}

fn stage(s: &str, percent: Option<u8>) -> Option<Signal> {
    Some(Signal::Progress(Update {
        text: s.to_string(),
        percent,
    }))
}

#[test]
fn h3_preparation_distinguishes_reference_encoding_from_loading_and_sampling() {
    let mut m = Meter::new(&json!({
        "155":{"class_type":"VHS_LoadVideo"},
        "56":{"class_type":"MiniMaxH3ReferenceToVideo"},
        "201":{"class_type":"SelfLiftAvatarH3Sampler"},
        "27":{"class_type":"MiniMaxH3AddGuide"}
    }));
    assert_eq!(
        decode(
            &mut m,
            "progress",
            json!({"node":"155","value":31,"max":100})
        ),
        stage("处理输入", Some(31))
    );
    for (id, label) in [
        ("56", "处理全能参考"),
        ("201", "采样中"),
        ("27", "处理引导帧"),
    ] {
        assert_eq!(
            decode(&mut m, "executing", json!({"node":id})),
            stage(label, None)
        );
    }
}

#[test]
fn filters_unscoped_foreign_and_malformed_updates() {
    let mut m = meter();
    for event in [
        json!({"type":"executing","data":{"node":null}}),
        json!({"type":"executing","data":{"prompt_id":"one"}}),
        json!({"type":"progress","data":{"max":3,"value":2}}),
        json!({"type":"progress","data":{"prompt_id":"two","value":2,"max":3}}),
        json!({"type":"progress_state","data":{"prompt_id":"one","nodes":{
            "201":{"state":"running","prompt_id":"two","value":1,"max":4}
        }}}),
        json!({"type":"status","data":{"prompt_id":"one","queue_remaining":38}}),
        json!({"type":"executed","data":{"prompt_id":"one","output":{"images":[]}}}),
        json!({"type":"execution_success","data":{"prompt_id":"two"}}),
    ] {
        assert_eq!(m.decode("one", &event), None);
    }
    for (value, max) in [(1., 0.), (-1., 9.), (6., 3.), (2., -1.)] {
        assert_eq!(
            decode(
                &mut m,
                "progress",
                json!({"node":"201","value":value,"max":max})
            ),
            None
        );
    }
    assert_eq!(
        decode(
            &mut m,
            "progress",
            json!({"node":"201","value":"8","max":9})
        ),
        None
    );
}

#[test]
fn actual_sampler_stages_replace_unknown_values_and_are_not_total_job_progress() {
    let mut m = meter();
    assert_eq!(
        decode(&mut m, "progress", json!({"max":1.,"value":0.5})),
        stage("执行工作流", Some(50))
    );
    assert_eq!(
        decode(&mut m, "executing", json!({"node":"1"})),
        stage("加载模型", None)
    );
    assert_eq!(
        decode(
            &mut m,
            "progress_state",
            json!({"nodes":{
                "1":{"state":"finished","value":1,"max":1},
                "201":{"state":"running","value":0.0,"max":1.0},
            }})
        ),
        stage("采样中", None)
    );
    assert_eq!(
        decode(&mut m, "progress", json!({"node":201,"value":3.,"max":8})),
        stage("采样 3/8 步", Some(38))
    );
    assert_eq!(
        decode(&mut m, "progress", json!({"value":8,"max":8})),
        stage("采样 8/8 步", Some(100))
    );
    assert_eq!(
        decode(&mut m, "executing", json!({"node":"2"})),
        stage("解码声音", None)
    );
    assert_eq!(
        decode(&mut m, "executing", json!({"node":"204"})),
        stage("合成视频", None)
    );
    assert_eq!(
        decode(&mut m, "execution_success", json!({})),
        Some(Signal::CheckHistory)
    );
}

#[test]
fn multiple_nodes_prefer_the_current_one_and_keep_dynamic_children_scoped() {
    let mut m = meter();
    decode(&mut m, "executing", json!({"node":"201"}));
    assert_eq!(
        decode(
            &mut m,
            "progress_state",
            json!({"nodes":{
                "1":{"state":"running","value":1,"max":2},
                "201":{"state":"running","value":1,"max":8}
            }})
        ),
        stage("采样 1/8 步", Some(13))
    );
    assert_eq!(
        decode(
            &mut m,
            "progress_state",
            json!({"nodes":{
                "201:child":{"state":"running","display_node_id":"201","value":5,"max":8},
            }})
        ),
        stage("采样 5/8 步", Some(63))
    );
    assert_eq!(
        decode(
            &mut m,
            "progress",
            json!({"node":"201:child","value":6,"max":8})
        ),
        stage("采样 6/8 步", Some(75))
    );
    assert_eq!(
        decode(
            &mut m,
            "executing",
            json!({"node":"201:second","display_node":"201"})
        ),
        stage("采样中", None)
    );
    assert_eq!(
        decode(
            &mut m,
            "progress",
            json!({"node":"201:second","value":1,"max":4})
        ),
        stage("采样 1/4 步", Some(25))
    );
    assert_eq!(
        decode(
            &mut m,
            "progress",
            json!({"node":"do not expose this","value":0.9999,"max":1})
        ),
        stage("执行节点", Some(99))
    );
}
