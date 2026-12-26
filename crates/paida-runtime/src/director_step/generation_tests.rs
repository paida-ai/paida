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
