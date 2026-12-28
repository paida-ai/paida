use paida_core::director_step::{Step, tools, validate_generation_args};
use serde_json::{Value, json};

const MAX_NODE_ID: u64 = 9_007_199_254_740_991;

fn sample_draft(kind: &str, title: &str, prompt: &str, inputs: Value, role: Option<&str>) -> Value {
    let mut node = json!({
        "kind": kind,
        "title": title,
        "prompt": prompt,
        "inputs": inputs,
    });
    if let Some(role) = role {
        node["role"] = json!(role);
    }
    json!({ "nodes": [node] })
}

fn sample_revise(node_id: Value, prompt: &str, title: Option<&str>) -> Value {
    let mut obj = json!({
        "node_id": node_id,
        "prompt": prompt,
    });
    if let Some(title) = title {
        obj["title"] = json!(title);
    }
    obj
}

#[test]
fn tool_schemas_are_strict_and_minimal() {
    let defs = tools();
    assert_eq!(defs.len(), 4);

    let names: Vec<&str> = defs
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool name"))
        .collect();
    assert_eq!(
        names,
        vec![
            "draft_nodes",
            "revise_prompt",
            "stage_apply",
            "propose_generation"
        ]
    );

    for tool in &defs {
        let obj = tool.as_object().expect("tool object");
        assert_eq!(obj.len(), 3);
        assert!(obj["description"].is_string());
        assert_eq!(obj["parameters"]["type"], "object");
        assert_eq!(obj["parameters"]["additionalProperties"], false);
    }

    let draft_params = &defs[0]["parameters"];
    assert_eq!(draft_params["properties"]["nodes"]["minItems"], 1);
    assert_eq!(draft_params["properties"]["nodes"]["maxItems"], 6);
    assert_eq!(
        draft_params["properties"]["nodes"]["items"]["additionalProperties"],
        false
    );
    assert_eq!(
        draft_params["properties"]["nodes"]["items"]["properties"]["inputs"]["items"]["minimum"],
        1
    );
    assert_eq!(
        draft_params["properties"]["nodes"]["items"]["properties"]["inputs"]["items"]["maximum"],
        MAX_NODE_ID
    );

    let revise_params = &defs[1]["parameters"];
    assert_eq!(revise_params["properties"]["node_id"]["minimum"], 1);
    assert_eq!(
        revise_params["properties"]["node_id"]["maximum"],
        MAX_NODE_ID
    );

    let generation = &defs[3]["parameters"];
    assert_eq!(
        generation["required"],
        json!(["kind", "title", "prompt", "reference_ids"])
    );
    let props = &generation["properties"];
    assert_eq!(props.as_object().unwrap().len(), 23);
    for key in ["video_reference_ids", "audio_reference_ids"] {
        assert_eq!(props[key]["maxItems"], 3);
        assert_eq!(props[key]["uniqueItems"], true);
        assert_eq!(props[key]["items"]["maximum"], MAX_NODE_ID);
    }
    assert_eq!(props["kind"]["enum"], json!(["image", "video"]));
    assert_eq!(props["title"]["maxLength"], 512);
    assert_eq!(props["prompt"]["maxLength"], 8192);
    for key in ["reference_ids", "text_reference_ids"] {
        assert_eq!(props[key]["maxItems"], 8);
        assert_eq!(props[key]["uniqueItems"], true);
        assert_eq!(props[key]["items"]["maximum"], MAX_NODE_ID);
    }
    assert_eq!(props["target_node_id"]["maximum"], MAX_NODE_ID);
    assert_eq!(props["first_frame_id"]["maximum"], MAX_NODE_ID);
    assert_eq!(props["last_frame_id"]["maximum"], MAX_NODE_ID);
    assert_eq!(props["continuity_pack_id"]["maximum"], MAX_NODE_ID);
    assert_eq!(props["seconds"]["maximum"], 600);
    assert_eq!(props["generate_audio"]["type"], "boolean");
    assert_eq!(
        props["video_mode"]["enum"],
        json!(["reference", "first_last_frame"])
    );
    assert_eq!(
        props["anchor_strength"]["enum"],
        json!(["strict", "balanced", "loose"])
    );
    assert_eq!(
        props["performance_mode"]["enum"],
        json!(["auto", "lip_sync", "voice_guide", "silent_listen", "ambient_only"])
    );
    assert_eq!(props["lip_sync_window"]["additionalProperties"], false);
    assert_eq!(
        props["motion_guidance"]["enum"],
        json!(["balanced", "semantic_only", "full"])
    );
    assert_eq!(props["negative_prompt"]["maxLength"], 2048);
    assert_eq!(props["no_onscreen_text"]["type"], "boolean");
    assert_eq!(props["shot_scale"]["maxLength"], 32);

    let schema_text = serde_json::to_string(&defs).expect("serialize schemas");
    for forbidden in [
        "\"shell\"",
        "\"command\"",
        "\"exec\"",
        "\"cwd\"",
        "\"env\"",
        "\"config\"",
        "\"api_key\"",
        "\"token\"",
        "\"url\"",
        "\"endpoint\"",
        "\"approved\"",
        "\"auto_approve\"",
        "\"permission\"",
        "\"prompt_neg\"",
        "\"cfg\"",
        "\"keyframe_until\"",
        "\"guide_megapixels\"",
        "\"prefix_noise_aug\"",
    ] {
        assert!(
            !schema_text.contains(forbidden),
            "unexpected schema field {forbidden}"
        );
    }
}

#[test]
fn chinese_incremental_stream_and_interleaved_calls() {
    let mut step = Step::new().expect("step init");
    for delta in [
        "",
        "导演",
        "构思：",
        "雨夜",
        "巷口",
        "，",
        "霓虹倒影",
        "🎬",
        "\n",
        "继续。",
    ] {
        step.push_text(delta).expect("push chinese delta");
    }
    let out = step.finish("stop").expect("finish stop");
    assert_eq!(out.text, "导演构思：雨夜巷口，霓虹倒影🎬\n继续。");
    assert!(out.calls.is_empty());
    assert!(!out.needs_continuation);

    let mut interleaved = Step::new().expect("step init");
    interleaved.push_text("先草拟").expect("text 1");
    interleaved
        .call(
            "call_1",
            "draft_nodes",
            &sample_draft("text", "剧本 01", "开场对白", json!([]), Some("script")),
        )
        .expect("call 1");
    interleaved.push_text("，再微调。").expect("text 2");
    interleaved
        .call(
            "call_2",
            "revise_prompt",
            &sample_revise(json!(12), "镜头推进到人物眼神", None),
        )
        .expect("call 2");
    let out = interleaved.finish("tool_calls").expect("finish tool_calls");
    assert_eq!(out.text, "先草拟，再微调。");
    assert!(out.needs_continuation);
    assert_eq!(out.calls.len(), 2);
    assert_eq!(out.calls[0].id, "call_1");
    assert_eq!(out.calls[1].id, "call_2");
}

#[test]
fn empty_and_whitespace_stop_turns() {
    let mut empty = Step::new().expect("step init");
    let out = empty.finish("stop").expect("empty stop");
    assert_eq!(out.text, "");
    assert!(out.calls.is_empty());
    assert!(!out.needs_continuation);

    let mut ws = Step::new().expect("step init");
    ws.push_text("  \n\t ").expect("whitespace");
    let out = ws.finish("stop").expect("ws stop");
    assert_eq!(out.text, "  \n\t ");
    assert!(out.calls.is_empty());
    assert!(!out.needs_continuation);
}

#[test]
fn multi_tool_ordering_and_role_compatibility() {
    let mut step = Step::new().expect("step init");
    let six_nodes = json!({
        "nodes": [
            { "kind": "text", "title": "剧本", "prompt": "第一场雨夜", "inputs": [], "role": "script" },
            { "kind": "text", "title": "对白", "prompt": "轻声回答", "inputs": [1], "role": "dialogue" },
            { "kind": "text", "title": "分镜", "prompt": "远景切特写", "inputs": [1, 2], "role": "storyboard" },
            { "kind": "image", "title": "角色", "prompt": "红衣旅人", "inputs": [1, MAX_NODE_ID], "role": "character" },
            { "kind": "image", "title": "场景", "prompt": "湿滑石板路", "inputs": [], "role": "scene" },
            { "kind": "video", "title": "镜头一", "prompt": "慢推运镜\n保留环境音", "inputs": [4, 5], "role": "plain" }
        ]
    });

    step.call("first", "draft_nodes", &six_nodes)
        .expect("draft 6 nodes");
    step.call(
        "second",
        "revise_prompt",
        &sample_revise(json!(4), "增加雨滴反光细节", Some("  主角特写  ")),
    )
    .expect("revise with title");
    step.call(
        "third",
        "draft_nodes",
        &sample_draft("video", "转场镜头", "渐暗切入", json!([6]), None),
    )
    .expect("draft without role");

    let out = step.finish("tool_calls").expect("finish tool_calls");
    assert!(out.needs_continuation);
    let ids: Vec<&str> = out.calls.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, vec!["first", "second", "third"]);
    assert_eq!(out.calls[0].name, "draft_nodes");
    assert_eq!(out.calls[0].arguments["nodes"].as_array().unwrap().len(), 6);
    assert_eq!(out.calls[1].name, "revise_prompt");
    assert_eq!(out.calls[1].arguments["title"], "主角特写");
    assert!(out.calls[2].arguments["nodes"][0].get("role").is_none());

    let valid_pairs = [
        ("text", "plain"),
        ("text", "script"),
        ("text", "dialogue"),
        ("text", "note"),
        ("text", "storyboard"),
        ("image", "plain"),
        ("image", "character"),
        ("image", "scene"),
        ("image", "prop"),
        ("video", "plain"),
    ];
    for (kind, role) in valid_pairs {
        let mut s = Step::new().expect("step init");
        s.call(
            "ok",
            "draft_nodes",
            &sample_draft(kind, "标题", "内容", json!([]), Some(role)),
        )
        .unwrap_or_else(|e| panic!("expected ({kind}, {role}) to pass: {e}"));
    }

    let invalid_pairs = [
        ("video", "character"),
        ("video", "scene"),
        ("video", "prop"),
        ("video", "script"),
        ("image", "script"),
        ("image", "dialogue"),
        ("image", "note"),
        ("image", "storyboard"),
        ("text", "character"),
        ("text", "scene"),
        ("text", "prop"),
    ];
    for (kind, role) in invalid_pairs {
        let mut s = Step::new().expect("step init");
        assert!(
            s.call(
                "bad",
                "draft_nodes",
                &sample_draft(kind, "标题", "内容", json!([]), Some(role)),
            )
            .is_err(),
            "expected ({kind}, {role}) to fail"
        );
    }
}

#[test]
fn rejected_mutations_do_not_corrupt_valid_state() {
    let mut step = Step::new().expect("step init");
    let valid = sample_revise(json!(7), "保留原有镜头光影", None);
    step.call("valid_1", "revise_prompt", &valid)
        .expect("initial valid call");

    for bad_name in ["shell", "exec", "read_file", "config_get", "__proto__", ""] {
        assert!(step.call("bad_name", bad_name, &valid).is_err());
    }

    assert!(step.call("valid_1", "revise_prompt", &valid).is_err());

    for bad_id in ["", " ", " id", "id ", "id\n", "id\0", "id\u{2028}"] {
        assert!(step.call(bad_id, "revise_prompt", &valid).is_err());
    }
    let long_id = "a".repeat(129);
    assert!(step.call(&long_id, "revise_prompt", &valid).is_err());

    for bad_args in [
        json!({}),
        json!(null),
        json!([]),
        json!("{ \"nodes\": ["),
        json!(42),
        json!({ "nodes": [] }),
        json!({
            "nodes": [
                { "kind": "text", "title": "1", "prompt": "p", "inputs": [] },
                { "kind": "text", "title": "2", "prompt": "p", "inputs": [] },
                { "kind": "text", "title": "3", "prompt": "p", "inputs": [] },
                { "kind": "text", "title": "4", "prompt": "p", "inputs": [] },
                { "kind": "text", "title": "5", "prompt": "p", "inputs": [] },
                { "kind": "text", "title": "6", "prompt": "p", "inputs": [] },
                { "kind": "text", "title": "7", "prompt": "p", "inputs": [] }
            ]
        }),
        json!({ "nodes": [{ "kind": "text", "title": "缺inputs", "prompt": "p" }] }),
        json!({ "nodes": [{ "kind": "text", "title": "多字段", "prompt": "p", "inputs": [], "approved": true }] }),
        json!({ "nodes": [{ "kind": "text", "title": "越权", "prompt": "p", "inputs": [] }], "command": "ls" }),
        json!({ "nodes": [{ "kind": "text", "title": "外联", "prompt": "p", "inputs": [], "url": "https://example.invalid" }] }),
        json!({ "nodes": [{ "kind": "text", "title": "配置", "prompt": "p", "inputs": [], "api_key": "mock" }] }),
        json!({ "nodes": [{ "kind": "text", "title": "空role", "prompt": "p", "inputs": [], "role": null }] }),
        json!({ "nodes": [{ "kind": "text", "title": "重input", "prompt": "p", "inputs": [2, 2] }] }),
        json!({ "nodes": [{ "kind": "text", "title": "零id", "prompt": "p", "inputs": [0] }] }),
        json!({ "nodes": [{ "kind": "text", "title": "负id", "prompt": "p", "inputs": [-1] }] }),
        json!({ "nodes": [{ "kind": "text", "title": "浮点", "prompt": "p", "inputs": [1.5] }] }),
        json!({ "nodes": [{ "kind": "text", "title": "浮点整", "prompt": "p", "inputs": [1.0] }] }),
        json!({ "nodes": [{ "kind": "text", "title": "越界", "prompt": "p", "inputs": [MAX_NODE_ID + 1] }] }),
        json!({ "nodes": [{ "kind": "text", "title": "超大", "prompt": "p", "inputs": [u64::MAX] }] }),
        json!({ "nodes": [{ "kind": "text", "title": "字符串id", "prompt": "p", "inputs": ["1"] }] }),
        json!({ "nodes": [{ "kind": "text", "title": "太多引用", "prompt": "p", "inputs": (1..=33).collect::<Vec<u64>>() }] }),
        json!({ "nodes": [{ "kind": "audio", "title": "错kind", "prompt": "p", "inputs": [] }] }),
        json!({ "nodes": [{ "kind": "text", "title": "   ", "prompt": "p", "inputs": [] }] }),
        json!({ "nodes": [{ "kind": "text", "title": "换行\n标题", "prompt": "p", "inputs": [] }] }),
        json!({ "nodes": [{ "kind": "text", "title": "字".repeat(171), "prompt": "p", "inputs": [] }] }),
        json!({ "nodes": [{ "kind": "text", "title": "空p", "prompt": "   \t", "inputs": [] }] }),
        json!({ "nodes": [{ "kind": "text", "title": "NULp", "prompt": "abc\0def", "inputs": [] }] }),
        json!({ "nodes": [{ "kind": "text", "title": "超长p", "prompt": "x".repeat(32_769), "inputs": [] }] }),
    ] {
        assert!(
            step.call("bad_draft", "draft_nodes", &bad_args).is_err(),
            "expected draft_nodes rejection for {bad_args}"
        );
    }

    for bad_revise in [
        json!({}),
        json!({ "node_id": 0, "prompt": "p" }),
        json!({ "node_id": -5, "prompt": "p" }),
        json!({ "node_id": 1.0, "prompt": "p" }),
        json!({ "node_id": 1.5, "prompt": "p" }),
        json!({ "node_id": MAX_NODE_ID + 1, "prompt": "p" }),
        json!({ "node_id": u64::MAX, "prompt": "p" }),
        json!({ "node_id": "3", "prompt": "p" }),
        json!({ "node_id": 3, "prompt": "p", "title": null }),
        json!({ "node_id": 3, "prompt": "p", "auto_approve": true }),
        json!({ "node_id": 3, "prompt": "p", "config": {} }),
        serde_json::from_str(r#"{"node_id":3,"prompt":"p","__proto__":{}}"#).unwrap(),
        serde_json::from_str(r#"{"node_id":3,"prompt":"p","constructor":{}}"#).unwrap(),
        serde_json::from_str(r#"{"node_id":3,"prompt":"p","prototype":{}}"#).unwrap(),
    ] {
        assert!(
            step.call("bad_rev", "revise_prompt", &bad_revise).is_err(),
            "expected revise_prompt rejection for {bad_revise}"
        );
    }

    // Excessively nested JSON payload is rejected before entering JS.
    let mut nested = json!(1);
    for _ in 0..10 {
        nested = json!({ "a": nested });
    }
    let err = step.call("deep", "draft_nodes", &nested).unwrap_err();
    assert!(err.contains("nesting depth"), "unexpected error: {err}");

    let out = step.finish("tool_calls").expect("finish keeps valid call");
    assert_eq!(out.calls.len(), 1);
    assert_eq!(out.calls[0].id, "valid_1");
    assert_eq!(out.calls[0].arguments, valid);
}

#[test]
fn call_count_and_text_size_bounds() {
    let mut step = Step::new().expect("step init");
    for i in 1..=16 {
        step.call(
            &format!("c{i}"),
            "revise_prompt",
            &sample_revise(json!(i), "更新提示词", None),
        )
        .expect("call within bound");
    }
    assert!(
        step.call(
            "c17",
            "revise_prompt",
            &sample_revise(json!(17), "超出上限", None),
        )
        .is_err()
    );
    let out = step.finish("tool_calls").expect("finish 16 calls");
    assert_eq!(out.calls.len(), 16);

    let mut text_step = Step::new().expect("step init");
    assert!(text_step.push_text("含\0空字节").is_err());
    assert!(text_step.push_text(&"a".repeat(32_769)).is_err());
    for _ in 0..4 {
        text_step
            .push_text(&"a".repeat(32_768))
            .expect("chunk within total");
    }
    assert!(text_step.push_text("x").is_err());
}

#[test]
fn stopped_error_and_length_never_emit_usable_tools() {
    for reason in ["stop", "error", "length"] {
        let mut step = Step::new().expect("step init");
        step.push_text("已生成文案").expect("push text");
        step.call(
            "pending",
            "draft_nodes",
            &sample_draft("image", "海报", "霓虹雨夜", json!([]), Some("scene")),
        )
        .expect("valid call");
        let out = step.finish(reason).expect("finish");
        assert!(out.calls.is_empty(), "{reason} must drop tool calls");
        assert!(!out.needs_continuation, "{reason} must not continue");
        assert_eq!(out.text, "已生成文案");
    }

    let mut empty_tools = Step::new().expect("step init");
    assert!(empty_tools.finish("tool_calls").is_err());
    assert!(empty_tools.finish("stop").is_err());

    let mut bad_reason = Step::new().expect("step init");
    assert!(bad_reason.finish("unknown").is_err());
    assert!(bad_reason.interrupt().is_ok());
}

#[test]
fn interrupt_and_double_terminal_transitions() {
    let mut step = Step::new().expect("step init");
    step.push_text("中断前内容").expect("push text");
    step.call(
        "c1",
        "revise_prompt",
        &sample_revise(json!(1), "尚未提交", None),
    )
    .expect("call");
    step.interrupt().expect("interrupt");

    assert!(step.push_text("晚到文本").is_err());
    assert!(
        step.call(
            "c2",
            "revise_prompt",
            &sample_revise(json!(2), "晚到调用", None),
        )
        .is_err()
    );
    assert!(step.finish("stop").is_err());
    assert!(step.finish("tool_calls").is_err());
    assert!(step.interrupt().is_err());

    let mut finished = Step::new().expect("step init");
    finished.finish("stop").expect("first finish");
    assert!(finished.finish("stop").is_err());
    assert!(finished.finish("error").is_err());
    assert!(finished.interrupt().is_err());
    assert!(finished.push_text("after").is_err());
    assert!(
        finished
            .call(
                "after",
                "revise_prompt",
                &sample_revise(json!(1), "after", None),
            )
            .is_err()
    );
}

#[test]
fn symbol_injection_and_prototype_keys_remain_inert_data() {
    let injection_text = "引号'\"\\模板${globalThis.pwned=1}闭合\"); globalThis.pwned = true; //<script>alert(1)</script>";
    let mut step = Step::new().expect("step init");
    step.push_text(injection_text).expect("inject delta");

    let proto_ids = [
        "__proto__",
        "constructor",
        "prototype",
        "toString",
        "hasOwnProperty",
        "x\"); globalThis.pwned = true; //",
    ];
    for (idx, id) in proto_ids.iter().enumerate() {
        let args = sample_draft(
            "text",
            injection_text,
            injection_text,
            json!([idx as u64 + 1]),
            Some("note"),
        );
        step.call(id, "draft_nodes", &args)
            .unwrap_or_else(|e| panic!("failed safe id {id}: {e}"));
        assert!(step.call(id, "draft_nodes", &args).is_err());
    }

    assert!(
        step.call(
            "bad_name",
            "draft_nodes\"); //",
            &sample_revise(json!(1), "x", None),
        )
        .is_err()
    );

    let out = step.finish("tool_calls").expect("finish");
    assert_eq!(out.text, injection_text);
    assert_eq!(out.calls.len(), proto_ids.len());
    for (call, expected_id) in out.calls.iter().zip(proto_ids.iter()) {
        assert_eq!(call.id, *expected_id);
        assert_eq!(call.arguments["nodes"][0]["title"], injection_text);
        assert_eq!(call.arguments["nodes"][0]["prompt"], injection_text);
    }

    let mut bad_finish = Step::new().expect("step init");
    assert!(
        bad_finish
            .finish("stop\"); globalThis.pwned=1; //")
            .is_err()
    );
}

fn generation(kind: &str) -> Value {
    json!({"kind":kind, "title":"车站分镜", "prompt":" 保留原文\n重新布光 ", "reference_ids":[]})
}

#[test]
fn generation_calls_are_separate_and_preserve_upload_order_and_text() {
    let image = generation("image");
    let video = json!({
        "kind":"video", "title":"向前推镜", "prompt":"平移\n切至近景",
        "reference_ids":[MAX_NODE_ID, 1], "text_reference_ids":[7, 4],
        "target_node_id":9, "aspect_ratio":"16:9", "resolution":"1080p",
        "video_mode":"first_last_frame", "seconds":600, "generate_audio":false
    });
    let mut step = Step::new().unwrap();
    step.call("image_1", "propose_generation", &image).unwrap();
    step.call("video_2", "propose_generation", &video).unwrap();
    let out = step.finish("tool_calls").unwrap();
    assert_eq!(out.calls.len(), 2);
    assert_eq!(out.calls[0].id, "image_1");
    assert_eq!(out.calls[0].arguments, image);
    assert_eq!(out.calls[1].id, "video_2");
    assert_eq!(out.calls[1].arguments, video);
}

#[test]
fn generation_host_and_step_agree_on_optional_and_excess_fields() {
    let mut step = Step::new().unwrap();
    let mut image = generation("image");
    image["reference_ids"] = json!([1, 2, 3, 4, 5, 6, 7, 8]);
    image["text_reference_ids"] = json!([18, 17, 16, 15, 14, 13, 12, 11]);
    for (field, value) in [
        ("confirm", json!(true)),
        ("model", json!("other")),
        ("target_node_id", json!(1)),
        ("text_reference_ids", json!([1])),
        ("reference_ids", json!([1, 1])),
        ("seconds", json!(3)),
        ("video_mode", json!("reference")),
        ("audio_reference_ids", json!([20])),
        ("video_reference_ids", json!([21])),
        ("flow", json!({"version":1})),
        ("seed", json!(123)),
        ("generate_audio", json!(false)),
        ("resolution", Value::Null),
    ] {
        let mut bad = image.clone();
        bad[field] = value;
        assert!(validate_generation_args(&bad).is_err(), "{field}");
        assert!(
            step.call("new", "propose_generation", &bad).is_err(),
            "{field}"
        );
    }
    validate_generation_args(&image).unwrap();
    step.call("new", "propose_generation", &image).unwrap();
    let out = step.finish("tool_calls").unwrap();
    assert_eq!(out.calls.len(), 1);
    assert_eq!(out.calls[0].arguments, image);
}
