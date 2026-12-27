//! The model can propose work. Only a separately authorized client can review
//! its actual inputs and consent to a specific billable request.
use paida_service::{
    Access, Operation, Permission, catalogue, dispatch::Request,
    operations::DirectorGenerationSubmit,
};
use serde_json::{Value, json};

const PLAN: &str = "director_generation_plan";
const SUBMIT: &str = "director_generation_submit";

fn proposal() -> Value {
    json!({"thread_id":1, "message_id":2, "call_id":"candidate"})
}

fn submit_args(proposal: &Value, id: &str) -> Value {
    let mut args = proposal.clone();
    args["plan_id"] = json!(id);
    args["confirm"] = json!(true);
    args
}

#[test]
fn director_generation_has_a_closed_schema_and_requires_separate_consent() {
    for flags in 0u8..32 {
        let access = Access {
            write: flags & 1 != 0,
            read_media: flags & 2 != 0,
            allow_generation: flags & 4 != 0,
            allow_director: flags & 8 != 0,
            desktop: flags & 16 != 0,
            ..Access::default()
        };
        let allowed = access.write && access.allow_generation && access.allow_director;
        let ops = catalogue(access);
        for (name, args) in [
            (PLAN, proposal()),
            (SUBMIT, submit_args(&proposal(), "ticket")),
        ] {
            let spec = ops.iter().find(|op| op.name == name);
            assert_eq!(spec.is_some(), allowed, "{name} {access:?}");
            let parsed = Request::parse(access, name, args.clone());
            assert_eq!(parsed.is_ok(), allowed);
            let native = Operation::parse(name, args).unwrap();
            assert_eq!(Request::checked(access, native, None).is_ok(), allowed);
            if let Some(spec) = spec {
                let parsed = parsed.unwrap();
                assert_eq!(parsed.is_director_generation_plan(), name == PLAN);
                assert_eq!(spec.permission, Permission::Director);
                let schema = &spec.input_schema;
                assert_eq!(schema["additionalProperties"], false);
                let required = schema["required"].as_array().unwrap();
                for key in ["thread_id", "message_id", "call_id"] {
                    assert!(required.contains(&json!(key)));
                }
                for key in ["plan_id", "confirm"] {
                    assert_eq!(required.contains(&json!(key)), name == SUBMIT);
                }
                assert!(!required.contains(&json!("accept_unknown_cost")));
            }
        }
    }

    let grant = Access {
        write: true,
        allow_director: true,
        allow_generation: true,
        ..Access::default()
    };
    for name in [PLAN, SUBMIT] {
        for field in [
            "base_url",
            "credential",
            "api_key",
            "reference_ids",
            "kind",
            "target_node_id",
            "approve",
        ] {
            let mut args = if name == PLAN {
                proposal()
            } else {
                submit_args(&proposal(), "ticket")
            };
            args[field] = json!("unexpected");
            assert!(
                Request::parse(grant, name, args).is_err(),
                "accepted {field} on {name}"
            );
        }
    }
    let mut plan = proposal();
    plan["prompt"] = json!("人工编辑");
    plan["service_id"] = json!("configured");
    plan["model"] = json!("declared");
    plan["parameters"] = json!({
        "aspect_ratio": "16:9", "resolution": "720p", "seconds": 5, "generate_audio": false
    });
    assert!(Request::parse(grant, PLAN, plan.clone()).is_ok());
    assert!(Request::parse(grant, SUBMIT, submit_args(&plan, "ticket")).is_err());
    for field in [
        "reference_ids",
        "text_reference_ids",
        "video_mode",
        "target_node_id",
        "model",
        "credential",
        "confirm",
        "accept_unknown_cost",
    ] {
        let mut changed = plan.clone();
        changed["parameters"][field] = json!("unexpected");
        assert!(
            Request::parse(grant, PLAN, changed).is_err(),
            "accepted nested {field}"
        );
    }
    let mut changed = submit_args(&proposal(), "ticket");
    changed["parameters"] = json!({});
    assert!(Request::parse(grant, SUBMIT, changed).is_err());
    assert!(Request::parse(grant, PLAN, submit_args(&proposal(), "ticket")).is_err());
    for key in ["plan_id", "confirm"] {
        let mut payload = submit_args(&proposal(), "ticket");
        payload.as_object_mut().unwrap().remove(key);
        assert!(Request::parse(grant, SUBMIT, payload).is_err());
    }
    let typed = Operation::DirectorGenerationSubmit(DirectorGenerationSubmit {
        thread_id: 1,
        message_id: 2,
        call_id: "candidate".into(),
        plan_id: "ticket".into(),
        confirm: false,
        accept_unknown_cost: true,
    });
    assert!(Request::checked(grant, typed, None).is_err());
    let mut unconfirmed = submit_args(&proposal(), "ticket");
    unconfirmed["confirm"] = json!(false);
    unconfirmed["accept_unknown_cost"] = json!(true);
    assert!(Request::parse(grant, SUBMIT, unconfirmed).is_err());
    assert!(Request::parse(grant, SUBMIT, submit_args(&proposal(), " ")).is_err());
}

#[cfg(feature = "http")]
#[path = "director_generation/lifecycle.rs"]
mod lifecycle;
#[cfg(feature = "http")]
#[allow(dead_code)]
#[path = "media_plan/support.rs"]
mod media;
#[cfg(feature = "http")]
#[allow(dead_code)]
#[path = "director_mcp/support.rs"]
mod support;
#[cfg(feature = "http")]
#[path = "director_generation/transport.rs"]
mod transport;
#[cfg(feature = "http")]
#[path = "workflow_generation/fixture.rs"]
mod workflow_fixture;
