use super::*;
use schemars::schema_for;
use serde_json::json;

fn assert_reasoning(cases: &[(Value, Option<u64>)], responses: bool) {
    for (payload, expected) in cases {
        assert_eq!(
            parse_openai_usage(payload, responses)
                .unwrap()
                .reasoning_tokens,
            *expected
        );
    }
}

#[test]
fn openai_completions_reasoning_tokens_valid_zero_and_fallback() {
    let with_details = parse_openai_usage(
        &json!({
            "prompt_tokens": 100,
            "completion_tokens": 20,
            "prompt_tokens_details": { "cached_tokens": 30, "cache_write_tokens": 10 },
            "completion_tokens_details": { "reasoning_tokens": 12 }
        }),
        false,
    )
    .unwrap();
    assert_eq!(
        with_details,
        ChatUsage {
            input_tokens: 60,
            output_tokens: 20,
            cache_read_tokens: 30,
            cache_write_tokens: 10,
            reasoning_tokens: Some(12),
        }
    );
    assert_eq!(with_details.total_tokens(), 120);

    let cases = [
        (
            json!({
                "prompt_tokens": 10,
                "completion_tokens": 20,
                "completion_tokens_details": { "reasoning_tokens": 20 }
            }),
            Some(20),
        ),
        (
            json!({
                "prompt_tokens": 10,
                "completion_tokens": 0,
                "completion_tokens_details": { "reasoning_tokens": 0 },
                "reasoning_tokens": 4
            }),
            Some(0),
        ),
        (
            json!({
                "prompt_tokens": 10,
                "completion_tokens": 10,
                "completion_tokens_details": { "reasoning_tokens": 6 },
                "reasoning_tokens": 4
            }),
            Some(6),
        ),
        (
            json!({ "prompt_tokens": 10, "completion_tokens": 8, "reasoning_tokens": 7 }),
            Some(7),
        ),
        (
            json!({
                "prompt_tokens": 10,
                "completion_tokens": 8,
                "completion_tokens_details": null,
                "reasoning_tokens": 7
            }),
            Some(7),
        ),
        (
            json!({
                "prompt_tokens": 10,
                "completion_tokens": 8,
                "completion_tokens_details": {},
                "reasoning_tokens": 7
            }),
            Some(7),
        ),
        (
            json!({
                "prompt_tokens": 10,
                "completion_tokens": 8,
                "completion_tokens_details": { "reasoning_tokens": null },
                "reasoning_tokens": 7
            }),
            Some(7),
        ),
        (
            json!({ "prompt_tokens": 10, "completion_tokens": 5, "reasoning_tokens": 0 }),
            Some(0),
        ),
        (json!({ "prompt_tokens": 10, "completion_tokens": 5 }), None),
        (
            json!({
                "prompt_tokens": 10,
                "completion_tokens": 5,
                "completion_tokens_details": { "audio_tokens": 1 }
            }),
            None,
        ),
        (
            json!({
                "prompt_tokens": 10,
                "completion_tokens": 5,
                "completion_tokens_details": null,
                "reasoning_tokens": null
            }),
            None,
        ),
        (
            json!({
                "prompt_tokens": 10,
                "completion_tokens": 5,
                "output_tokens_details": { "reasoning_tokens": 3 }
            }),
            None,
        ),
    ];
    assert_reasoning(&cases, false);
}

#[test]
fn openai_responses_reasoning_tokens_valid_zero_and_fallback() {
    let with_details = parse_openai_usage(
        &json!({
            "input_tokens": 40,
            "output_tokens": 15,
            "input_tokens_details": { "cached_tokens": 10 },
            "output_tokens_details": { "reasoning_tokens": 9 }
        }),
        true,
    )
    .unwrap();
    assert_eq!(
        with_details,
        ChatUsage {
            input_tokens: 30,
            output_tokens: 15,
            cache_read_tokens: 10,
            cache_write_tokens: 0,
            reasoning_tokens: Some(9),
        }
    );
    assert_eq!(with_details.total_tokens(), 55);

    let cases = [
        (
            json!({
                "input_tokens": 5,
                "output_tokens": 0,
                "output_tokens_details": { "reasoning_tokens": 0 }
            }),
            Some(0),
        ),
        (
            json!({
                "input_tokens": 5,
                "output_tokens": 15,
                "output_tokens_details": { "reasoning_tokens": 15 }
            }),
            Some(15),
        ),
        (
            json!({ "input_tokens": 5, "output_tokens": 10, "reasoning_tokens": 6 }),
            Some(6),
        ),
        (
            json!({
                "input_tokens": 5,
                "output_tokens": 10,
                "output_tokens_details": null,
                "reasoning_tokens": 6
            }),
            Some(6),
        ),
        (
            json!({
                "input_tokens": 5,
                "output_tokens": 10,
                "output_tokens_details": {},
                "reasoning_tokens": 6
            }),
            Some(6),
        ),
        (
            json!({
                "input_tokens": 5,
                "output_tokens": 10,
                "output_tokens_details": { "reasoning_tokens": null },
                "reasoning_tokens": 6
            }),
            Some(6),
        ),
        (
            json!({
                "input_tokens": 5,
                "output_tokens": 10,
                "output_tokens_details": null,
                "reasoning_tokens": 0
            }),
            Some(0),
        ),
        (
            json!({
                "input_tokens": 5,
                "output_tokens": 10,
                "completion_tokens_details": { "reasoning_tokens": 4 }
            }),
            None,
        ),
    ];
    assert_reasoning(&cases, true);
}

#[test]
fn openai_reasoning_tokens_malformed_or_excessive_preserves_other_usage() {
    let bad_values = [
        json!("3"),
        json!(-1),
        json!(2.5),
        json!(3.0),
        json!(true),
        json!({}),
        json!([]),
        json!(6),
        json!(u64::MAX),
    ];
    let bad_containers = [json!("bad"), json!(12), json!(true), json!([])];
    let expected = ChatUsage {
        input_tokens: 7,
        output_tokens: 5,
        cache_read_tokens: 3,
        cache_write_tokens: 0,
        reasoning_tokens: None,
    };
    let specs = [
        (
            false,
            "prompt_tokens",
            "completion_tokens",
            "prompt_tokens_details",
            "completion_tokens_details",
        ),
        (
            true,
            "input_tokens",
            "output_tokens",
            "input_tokens_details",
            "output_tokens_details",
        ),
    ];
    for (responses, in_key, out_key, in_det_key, out_det_key) in specs {
        let base = || {
            let mut m = serde_json::Map::new();
            m.insert(in_key.into(), json!(10));
            m.insert(out_key.into(), json!(5));
            m.insert(in_det_key.into(), json!({ "cached_tokens": 3 }));
            m
        };
        for bad in &bad_values {
            let mut with_detail = base();
            with_detail.insert(out_det_key.into(), json!({ "reasoning_tokens": bad }));
            with_detail.insert("reasoning_tokens".into(), json!(2));
            assert_eq!(
                parse_openai_usage(&Value::Object(with_detail), responses),
                Some(expected)
            );

            let mut with_fallback = base();
            with_fallback.insert("reasoning_tokens".into(), bad.clone());
            assert_eq!(
                parse_openai_usage(&Value::Object(with_fallback), responses),
                Some(expected)
            );
        }
        for bad_container in &bad_containers {
            let mut obj = base();
            obj.insert(out_det_key.into(), bad_container.clone());
            obj.insert("reasoning_tokens".into(), json!(2));
            assert_eq!(
                parse_openai_usage(&Value::Object(obj), responses),
                Some(expected)
            );
        }
        let mut over_zero = serde_json::Map::new();
        over_zero.insert(in_key.into(), json!(4));
        over_zero.insert(out_key.into(), json!(0));
        over_zero.insert(out_det_key.into(), json!({ "reasoning_tokens": 1 }));
        assert_eq!(
            parse_openai_usage(&Value::Object(over_zero), responses),
            Some(ChatUsage {
                input_tokens: 4,
                output_tokens: 0,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                reasoning_tokens: None,
            })
        );
    }
}

#[test]
fn anthropic_usage_sets_reasoning_tokens_none() {
    let standard = parse_anthropic_usage(&json!({
        "input_tokens": 40,
        "output_tokens": 18,
        "cache_read_input_tokens": 5,
        "cache_creation_input_tokens": 2
    }))
    .unwrap();
    assert_eq!(standard.reasoning_tokens, None);
    assert_eq!(standard.total_tokens(), 65);

    let extra_fields = parse_anthropic_usage(&json!({
        "input_tokens": 9,
        "output_tokens": 4,
        "reasoning_tokens": 2,
        "thinking_tokens": 2,
        "output_tokens_details": { "reasoning_tokens": 2 }
    }))
    .unwrap();
    assert_eq!(extra_fields.reasoning_tokens, None);
    assert_eq!(extra_fields.total_tokens(), 13);
}

#[test]
fn chat_usage_serde_default_skip_none_and_schema() {
    assert_eq!(ChatUsage::default().reasoning_tokens, None);
    let base = ChatUsage {
        input_tokens: 10,
        output_tokens: 5,
        cache_read_tokens: 2,
        cache_write_tokens: 1,
        reasoning_tokens: None,
    };
    let encoded_none = serde_json::to_value(base).unwrap();
    assert!(encoded_none.get("reasoning_tokens").is_none());
    assert_eq!(
        serde_json::from_value::<ChatUsage>(encoded_none).unwrap(),
        base
    );

    for reasoning in [0, 4] {
        let usage = ChatUsage {
            reasoning_tokens: Some(reasoning),
            ..base
        };
        let encoded = serde_json::to_value(usage).unwrap();
        assert_eq!(encoded.get("reasoning_tokens"), Some(&json!(reasoning)));
        assert_eq!(serde_json::from_value::<ChatUsage>(encoded).unwrap(), usage);
        assert_eq!(usage.total_tokens(), 18);
    }

    let legacy: ChatUsage =
        serde_json::from_value(json!({ "input_tokens": 3, "output_tokens": 2 })).unwrap();
    assert_eq!(legacy.reasoning_tokens, None);
    let explicit_null: ChatUsage = serde_json::from_value(json!({
        "input_tokens": 3,
        "output_tokens": 2,
        "reasoning_tokens": null
    }))
    .unwrap();
    assert_eq!(explicit_null.reasoning_tokens, None);

    let saturating = ChatUsage {
        input_tokens: u64::MAX,
        output_tokens: 10,
        cache_read_tokens: 10,
        cache_write_tokens: 10,
        reasoning_tokens: Some(5),
    };
    assert_eq!(saturating.total_tokens(), u64::MAX);

    let schema = serde_json::to_value(schema_for!(ChatUsage)).unwrap();
    assert!(schema["properties"].get("reasoning_tokens").is_some());
}
