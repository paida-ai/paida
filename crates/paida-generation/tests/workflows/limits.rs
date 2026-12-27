//! Model metadata and signed workflow settings constrain the same shot.
use super::fixtures::{multi, profile};
use paida_generation::*;
use serde_json::json;

const CAP: Capability = Capability::ReferenceToVideo;

fn row(seconds: u32, res: &str, ratio: &str) -> VideoProfile {
    VideoProfile {
        seconds,
        resolution: res.into(),
        aspect_ratios: vec![ratio.into()],
    }
}

#[test]
fn catalogue_and_shot_share_the_model_workflow_intersection() {
    let mut wf = multi();
    wf.durations = vec![5, 8, 10];
    wf.parameters[0].choices = vec![json!(5), json!(8), json!(10)];
    wf.parameters[1].choices = vec![json!("480P"), json!("720P")];
    wf.parameters[2].choices = vec![json!("9:16"), json!("16:9")];
    let original = wf.fingerprint();
    let mut p = profile(wf);
    let unrestricted = p.creation_spec("h3", CAP, 1).unwrap().unwrap();
    assert_eq!(unrestricted.durations, [5, 8, 10]);
    assert_eq!(unrestricted.formats.len(), 3);
    p.models[0].durations = vec![5];
    p.models[0].resolutions = vec!["720P".into()];
    p.models[0].aspect_ratios = vec!["16:9".into()];
    let spec = p.creation_spec("h3", CAP, 1).unwrap().unwrap();
    assert_eq!(spec.durations, [5]);
    assert_eq!(spec.formats.len(), 1);
    assert_eq!(spec.frames_default(), Some(124));
    assert_eq!(spec.parameter("seconds").unwrap().choices, [json!(5)]);
    assert_eq!(
        spec.parameter("resolution").unwrap().choices,
        [json!("720P")]
    );
    assert_eq!(
        spec.parameter("aspect_ratio").unwrap().choices,
        [json!("16:9")]
    );
    assert_eq!(
        p.summary()["models"][0]["creation_specs"][0]["durations"],
        json!([5])
    );
    let defaults = RequestExtras::default();
    let plan = flow::resolve_plan(&p, CAP, 1, None, None, &defaults)
        .unwrap()
        .unwrap();
    assert_eq!(spec.seconds_default(), plan.seconds);
    assert_eq!(
        spec.choose_format(None, None).unwrap().dimensions(),
        plan.dimensions.unwrap()
    );
    assert!(flow::resolve_plan(&p, CAP, 1, None, Some(8), &defaults).is_err());
    assert_eq!(p.workflows[0].fingerprint(), original);
}

#[test]
fn incompatible_defaults_never_become_new_implicit_defaults() {
    let mut p = profile(multi());
    p.models[0].durations = vec![8];
    assert!(
        p.creation_spec("h3", CAP, 1)
            .unwrap_err()
            .contains("默认值")
    );
    assert!(!p.supports_model_route("h3", CAP));
    assert_eq!(p.summary()["models"], json!([]));
    assert_eq!(p.summary()["capabilities"], json!([]));
    assert!(flow::resolve_plan(&p, CAP, 1, None, None, &RequestExtras::default()).is_err());
    // An old confirmed shot which explicitly selected a legal duration
    // must still be resolvable against its original version.
    let pinned = RequestExtras {
        flow: Some(p.workflows[0].selection()),
        ..Default::default()
    };
    assert!(flow::resolve_plan(&p, CAP, 1, None, Some(8), &pinned).is_ok());
    p.models[0].durations.clear();
    p.models[0].resolutions = vec!["480P".into()];
    assert!(
        p.preview_workflow(&p.workflows[0])
            .unwrap_err()
            .contains("720P")
    );
    assert!(flow::resolve_plan(&p, CAP, 1, None, None, &RequestExtras::default()).is_err());
}

#[test]
fn video_profiles_do_not_create_fictitious_duration_format_pairs() {
    let mut p = profile(multi());
    p.models[0].video_profiles = vec![row(5, "720P", "16:9"), row(8, "480P", "16:9")];
    let error = p.check_workflow_options("h3").unwrap_err();
    assert!(error.contains("8 秒") && error.contains("720P"), "{error}");
    assert!(p.creation_spec("h3", CAP, 1).is_err());
    p.models[0]
        .video_profiles
        .extend([row(8, "720P", "16:9"), row(5, "480P", "16:9")]);
    let spec = p.creation_spec("h3", CAP, 1).unwrap().unwrap();
    assert_eq!(spec.durations, [5, 8]);
    assert_eq!(spec.formats.len(), 2);
    assert!(spec.formats.iter().all(|f| f.ratio == "16:9"));
}

#[test]
fn a_single_explicit_axis_resolves_to_the_same_advertised_pair_at_preflight() {
    let mut wf = multi();
    let mut portrait = wf.formats[2].clone();
    portrait.ratio = "9:16".into();
    portrait.width = 480;
    portrait.height = 864;
    wf.formats.push(portrait);
    let mut p = profile(wf);
    p.models[0].video_profiles = vec![row(5, "720P", "16:9"), row(5, "480P", "9:16")];
    let spec = p.creation_spec("h3", CAP, 1).unwrap().unwrap();
    let mut shot = RequestExtras {
        aspect_ratio: Some("9:16".into()),
        ..Default::default()
    };
    let plan = flow::resolve_plan(&p, CAP, 1, None, None, &shot)
        .unwrap()
        .unwrap();
    assert_eq!(
        spec.choose_format(Some("9:16"), None).unwrap().dimensions(),
        plan.dimensions.unwrap()
    );
    assert_eq!(plan.resolution.as_deref(), Some("480P"));
    shot.resolution = Some("720P".into());
    assert!(flow::resolve_plan(&p, CAP, 1, None, None, &shot).is_err());
}
