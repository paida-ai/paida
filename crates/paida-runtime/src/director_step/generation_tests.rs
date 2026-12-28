//! Exercise the embedded JS gate directly too. Step::call rejects invalid Rust
//! inputs before JS sees them, so ordinary end-to-end failures cannot test both.
use super::{Step, arm_deadline, format_caught_error, validate_generation_args};
use rquickjs::CatchResultExt;
use serde_json::{Value, json};

fn video() -> Value {
    json!({
        "kind":"video", "title":"街角的黄昏", "prompt":"日落时分的人行道",
        "reference_ids":[7, 3], "text_reference_ids":[8, 5], "target_node_id":9,
        "video_mode":"first_last_frame", "seconds":1, "generate_audio":false,
        "aspect_ratio":"16:9", "resolution":"1080p"
    })
}

fn js_call(step: &Step, args: &Value) -> Result<(), String> {
    let _guard = arm_deadline(&step.deadline);
    step.ctx.with(|ctx| {
        let func = step.call_fn.clone().restore(&ctx).unwrap();
        func.call(("check", "propose_generation", args.to_string()))
            .catch(&ctx)
            .map_err(format_caught_error)
    })
}

fn reject(step: &Step, args: &Value, field: &str) {
    assert!(
        validate_generation_args(args).is_err(),
        "Rust accepted invalid {field}"
    );
    assert!(js_call(step, args).is_err(), "JS accepted invalid {field}");
}

#[test]
fn generation_fields_kinds_and_video_only_options_must_be_exact() {
    let step = Step::new().unwrap();
    for key in ["kind", "title", "prompt", "reference_ids"] {
        let mut args = video();
        args.as_object_mut().unwrap().remove(key);
        reject(&step, &args, key);
    }
    for key in video().as_object().unwrap().keys() {
        let mut args = video();
        args[key] = Value::Null;
        reject(&step, &args, key);
    }
    for key in [
        "service_id",
        "model",
        "provider",
        "config",
        "profile",
        "token",
        "api_key",
        "price",
        "estimate",
        "confirm",
        "approve",
        "approved",
        "status",
        "task_id",
        "path",
        "url",
        "video",
        "canvas_id",
        "__proto__",
        "extra",
    ] {
        let mut args = video();
        args[key] = json!(true);
        reject(&step, &args, key);
    }
    for key in ["video_mode", "seconds", "generate_audio"] {
        let mut image = json!({"kind":"image","title":"图","prompt":"图","reference_ids":[1]});
        image[key] = video()[key].clone();
        reject(&step, &image, key);
    }
    for (key, value) in [
        ("kind", json!(" audio")),
        ("kind", json!("image ")),
        ("video_mode", json!("last_frame")),
        ("seconds", json!(0)),
        ("seconds", json!(601)),
        ("seconds", json!(1.5)),
        ("seconds", json!("5")),
        ("generate_audio", json!(0)),
        ("generate_audio", json!("true")),
    ] {
        let mut args = video();
        args[key] = value;
        reject(&step, &args, key);
    }
    reject(&step, &json!([]), "root");
    reject(&step, &json!(null), "root");
    let mut nested = video();
    for _ in 0..10 {
        nested = json!({"reference_ids":[nested]});
    }
    reject(&step, &nested, "depth");
    js_call(&step, &video()).unwrap();
}

#[test]
fn generation_ids_are_safe_disjoint_ordered_and_bounded() {
    let step = Step::new().unwrap();
    for key in ["reference_ids", "text_reference_ids"] {
        for bad in [
            json!(1),
            json!([0]),
            json!([-1]),
            json!([1.5]),
            json!(["1"]),
            json!([null]),
            json!([9_007_199_254_740_992_u64]),
            json!([17, 17]),
            json!([11, 12, 13, 14, 15, 16, 17, 18, 19]),
        ] {
            let mut args = video();
            args["video_mode"] = json!("reference");
            args[key] = bad;
            reject(&step, &args, key);
        }
    }
    for (key, value) in [
        ("reference_ids", json!([])),
        ("reference_ids", json!([1, 2, 3])),
        ("text_reference_ids", json!([3])),
        ("target_node_id", json!(0)),
        ("target_node_id", json!(7)),
        ("target_node_id", json!(5)),
        ("target_node_id", json!(9_007_199_254_740_992_u64)),
    ] {
        let mut args = video();
        args[key] = value;
        reject(&step, &args, key);
    }
    let mut one = video();
    one["reference_ids"] = json!([1]);
    validate_generation_args(&one).unwrap();
    js_call(&step, &one).unwrap();
}

#[test]
fn generation_text_validation_counts_utf8_and_serialized_json() {
    let step = Step::new().unwrap();
    for (key, value) in [
        ("title", ""),
        ("title", " 电影"),
        ("title", "电影　"),
        ("title", "电影\n分镜"),
        ("title", "电影\u{2028}分镜"),
        ("title", "\u{feff}电影"),
        ("prompt", "\t \r\n　"),
        ("prompt", "\u{feff}"),
        ("prompt", "文字\0"),
        ("prompt", "文字\u{85}"),
        ("aspect_ratio", " 16:9"),
        ("aspect_ratio", "16\t:9"),
        ("resolution", "1080p "),
        ("resolution", "1\u{2029}2"),
    ] {
        let mut args = video();
        args[key] = json!(value);
        reject(&step, &args, key);
    }
    for (key, limit) in [
        ("title", 512),
        ("prompt", 8192),
        ("aspect_ratio", 32),
        ("resolution", 64),
    ] {
        let mut args = video();
        args[key] = json!(format!("{}x", "🎬".repeat(limit / 4)));
        reject(&step, &args, key);
    }
    let mut escaped = video();
    escaped["prompt"] = json!("\"".repeat(8192));
    reject(&step, &escaped, "serialized byte budget");
    let mut valid = video();
    valid["title"] = json!("🎬".repeat(128));
    valid["prompt"] = json!("🎬".repeat(2048));
    valid["aspect_ratio"] = json!("a".repeat(32));
    valid["resolution"] = json!("b".repeat(64));
    validate_generation_args(&valid).unwrap();
    js_call(&step, &valid).unwrap();
}

#[test]
fn consistency_and_motion_control_fields_match_between_rust_and_quickjs() {
    let step = Step::new().unwrap();
    let hybrid = json!({
        "kind": "video",
        "title": "桌面递文件",
        "prompt": "助理起身走向办公桌，平稳递出蓝色文件夹",
        "reference_ids": [13, 15],
        "video_reference_ids": [3],
        "first_frame_id": 4,
        "last_frame_id": 5,
        "continuity_pack_id": 42,
        "video_mode": "reference",
        "anchor_strength": "balanced",
        "motion_guidance": "semantic_only",
        "negative_prompt": "subtitles, extra folder",
        "no_onscreen_text": true,
        "shot_scale": "中景",
        "seconds": 2,
        "generate_audio": false
    });
    validate_generation_args(&hybrid).unwrap();
    js_call(&step, &hybrid).unwrap();

    let img_pack = json!({
        "kind": "image",
        "title": "第二集红外套",
        "prompt": "保持人脸，换红色风衣",
        "reference_ids": [1],
        "continuity_pack_id": 42,
        "negative_prompt": "watermark",
        "no_onscreen_text": true,
        "shot_scale": "近景"
    });
    validate_generation_args(&img_pack).unwrap();
    let img_step = Step::new().unwrap();
    js_call(&img_step, &img_pack).unwrap();

    // Reject provider-private fields on director proposals.
    for private in [
        "prompt_neg",
        "cfg",
        "keyframe_until",
        "guide_megapixels",
        "prefix_noise_aug",
    ] {
        let mut args = hybrid.clone();
        args[private] = json!(1);
        reject(&step, &args, private);
    }
    // Reject video-only consistency controls on images.
    for key in [
        "first_frame_id",
        "last_frame_id",
        "anchor_strength",
        "motion_guidance",
    ] {
        let mut args = img_pack.clone();
        args[key] = hybrid[key].clone();
        reject(&step, &args, key);
    }
    // Reject last_frame_id without first_frame_id, anchor overlap, or first_last_frame conflict.
    let mut tail_only = hybrid.clone();
    tail_only.as_object_mut().unwrap().remove("first_frame_id");
    reject(&step, &tail_only, "tail_only");

    let mut dup_anchor = hybrid.clone();
    dup_anchor["first_frame_id"] = json!(13);
    reject(&step, &dup_anchor, "dup_anchor");

    let mut same_anchors = hybrid.clone();
    same_anchors["last_frame_id"] = json!(4);
    reject(&step, &same_anchors, "same_anchors");

    let mut flf_with_anchor = video();
    flf_with_anchor["first_frame_id"] = json!(11);
    reject(&step, &flf_with_anchor, "flf_with_anchor");

    let mut strength_no_anchor = hybrid.clone();
    strength_no_anchor
        .as_object_mut()
        .unwrap()
        .remove("first_frame_id");
    strength_no_anchor
        .as_object_mut()
        .unwrap()
        .remove("last_frame_id");
    reject(&step, &strength_no_anchor, "strength_no_anchor");

    let mut guidance_no_video = hybrid.clone();
    guidance_no_video["video_reference_ids"] = json!([]);
    reject(&step, &guidance_no_video, "guidance_no_video");

    let mut bad_strength = hybrid.clone();
    bad_strength["anchor_strength"] = json!("ultra");
    reject(&step, &bad_strength, "bad_strength");

    let mut bad_guidance = hybrid.clone();
    bad_guidance["motion_guidance"] = json!("0.23mp");
    reject(&step, &bad_guidance, "bad_guidance");

    let mut bad_neg = hybrid.clone();
    bad_neg["negative_prompt"] = json!("a".repeat(2049));
    reject(&step, &bad_neg, "bad_neg");

    let mut bad_text_flag = hybrid.clone();
    bad_text_flag["no_onscreen_text"] = json!("true");
    reject(&step, &bad_text_flag, "bad_text_flag");
}

#[test]
fn dialogue_performance_mode_and_lip_sync_window_match_between_rust_and_quickjs() {
    let step = Step::new().unwrap();
    let lip_sync = json!({
        "kind": "video",
        "title": "林岚回应电话",
        "prompt": "林岚抬头开口回答",
        "reference_ids": [10],
        "audio_reference_ids": [21],
        "first_frame_id": 11,
        "video_mode": "reference",
        "performance_mode": "lip_sync",
        "lip_sync_window": {"start_ms": 200, "end_ms": 2400},
        "seconds": 3,
        "generate_audio": true,
        "no_onscreen_text": true
    });
    validate_generation_args(&lip_sync).unwrap();
    js_call(&Step::new().unwrap(), &lip_sync).unwrap();

    let voice_guide = json!({
        "kind": "video",
        "title": "双人办公室对话",
        "prompt": "林岚与许川在窗边交谈",
        "reference_ids": [10],
        "audio_reference_ids": [21, 22],
        "video_mode": "reference",
        "performance_mode": "voice_guide",
        "seconds": 3
    });
    validate_generation_args(&voice_guide).unwrap();
    js_call(&Step::new().unwrap(), &voice_guide).unwrap();

    let silent_listen = json!({
        "kind": "video",
        "title": "林岚听电话",
        "prompt": "林岚握着电话安静倾听",
        "reference_ids": [10],
        "first_frame_id": 11,
        "video_mode": "reference",
        "performance_mode": "silent_listen",
        "seconds": 3,
        "generate_audio": false
    });
    validate_generation_args(&silent_listen).unwrap();
    js_call(&Step::new().unwrap(), &silent_listen).unwrap();

    let ambient = json!({
        "kind": "video",
        "title": "办公室空镜",
        "prompt": "窗边桌面与雨声环境",
        "reference_ids": [10],
        "video_mode": "reference",
        "performance_mode": "ambient_only",
        "seconds": 2
    });
    validate_generation_args(&ambient).unwrap();
    js_call(&Step::new().unwrap(), &ambient).unwrap();

    // Reject provider-private audio fields.
    for private in ["audio", "audio_mode", "forced", "dub"] {
        let mut args = lip_sync.clone();
        args[private] = json!("forced");
        reject(&step, &args, private);
    }
    // Reject on images.
    for key in ["performance_mode", "lip_sync_window"] {
        let mut img = json!({"kind":"image","title":"定妆","prompt":"办公室定妆","reference_ids":[1]});
        img[key] = lip_sync[key].clone();
        reject(&step, &img, key);
    }
    // Reject lip_sync without exactly 1 audio or with generate_audio=false.
    let mut lip_zero = lip_sync.clone();
    lip_zero["audio_reference_ids"] = json!([]);
    reject(&step, &lip_zero, "lip_zero");
    let mut lip_two = lip_sync.clone();
    lip_two["audio_reference_ids"] = json!([21, 22]);
    reject(&step, &lip_two, "lip_two");
    let mut lip_muted = lip_sync.clone();
    lip_muted["generate_audio"] = json!(false);
    reject(&step, &lip_muted, "lip_muted");

    // Reject silent_listen with audio or generate_audio=true.
    let mut silent_audio = silent_listen.clone();
    silent_audio["audio_reference_ids"] = json!([21]);
    reject(&step, &silent_audio, "silent_audio");
    let mut silent_on = silent_listen.clone();
    silent_on["generate_audio"] = json!(true);
    reject(&step, &silent_on, "silent_on");

    // Reject ambient_only with audio or voice_guide without audio.
    let mut amb_audio = ambient.clone();
    amb_audio["audio_reference_ids"] = json!([21]);
    reject(&step, &amb_audio, "amb_audio");
    let mut guide_empty = voice_guide.clone();
    guide_empty["audio_reference_ids"] = json!([]);
    reject(&step, &guide_empty, "guide_empty");

    // Reject invalid lip_sync_window cases.
    let mut win_wrong_mode = silent_listen.clone();
    win_wrong_mode["lip_sync_window"] = json!({"start_ms": 0, "end_ms": 1000});
    reject(&step, &win_wrong_mode, "win_wrong_mode");
    for bad_win in [
        json!({"start_ms": 500, "end_ms": 500}),
        json!({"start_ms": 600, "end_ms": 500}),
        json!({"start_ms": 0, "end_ms": 600_001}),
        json!({"start_ms": -1, "end_ms": 500}),
        json!({"start_ms": 0, "end_ms": 500, "extra": 1}),
        json!("0-500"),
    ] {
        let mut args = lip_sync.clone();
        args["lip_sync_window"] = bad_win;
        reject(&step, &args, "bad_win");
    }
}
