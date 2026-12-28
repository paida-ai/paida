//! Offline regression tests for media creation submit/confirmation integration:
//! - JS plugin dynamic parameter narrowing and legal tuple cascades
//! - Zero hot-draw provider JS evaluation during repeated frames
//! - Metadata-only quote fidelity (`null` vs `free` vs `priced`, multi-item total)
//! - Manual models, masked operation model matching, `Kind::Audio` early return
//! - Frozen seed/parameters, `idempotency_key_with_extras`, and legacy compatibility
//! - Reachable controls and no viewport leaks at 840x560 & 1370x932 in Day/Night
use super::creation::{CreatePopover, RefItem, resolve_selection};
use super::media_options::{
    DynamicLimitsCache, MediaConstraints, MediaTuple, format_quote_for_count,
};
use super::submit::explicit_model_id;
use super::*;
use paida_feature_connect::QuoteState;
use paida_generation::{
    Capability, Catalogue, Driver, ModelSource, Profile, Settings, Workflow, idempotency_key,
    idempotency_key_with_extras, install_plugin,
};
use rune::{Env, Ime, Runtime};

mod picture;

const CREATIVE_PROVIDER_JS: &str =
    include_str!("../../../../../plugins/creative-provider/provider.js");

pub(super) const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08, 0xd7, 0x63, 0xf8, 0xcf, 0xc0, 0x00,
    0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xdd, 0x8d, 0xb0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

const QUOTE_MATRIX_PLUGIN_JS: &str = r#"
(function () {
  "use strict";
  var MODELS = [
    {
      id: "null-quote-vid",
      label: "Null Quote Video",
      modality: "video",
      source: "manual",
      capabilities: ["video", "image_to_video"],
      audio_control: "toggle",
      durations: [5, 10],
      resolutions: ["720p", "1080p"],
      aspect_ratios: ["16:9", "9:16", "1:1"],
      max_input_images: 2,
      video_profiles: [
        { seconds: 5, resolution: "720p", aspect_ratios: ["16:9", "9:16"] },
        { seconds: 5, resolution: "1080p", aspect_ratios: ["16:9"] },
        { seconds: 10, resolution: "720p", aspect_ratios: ["16:9"] }
      ]
    },
    {
      id: "free-vid",
      label: "Free Video",
      modality: "video",
      source: "catalog",
      capabilities: ["video"],
      audio_control: "unsupported",
      durations: [5],
      resolutions: ["720p"],
      aspect_ratios: ["16:9"]
    },
    {
      id: "narrow-vid",
      label: "Narrow Dynamic Video",
      modality: "video",
      source: "catalog",
      capabilities: ["video", "image_to_video"],
      audio_control: "toggle",
      durations: [5, 10],
      resolutions: ["720p", "1080p"],
      aspect_ratios: ["16:9", "9:16"],
      max_input_images: 4,
      video_profiles: [
        { seconds: 5, resolution: "720p", aspect_ratios: ["16:9", "9:16"] },
        { seconds: 10, resolution: "1080p", aspect_ratios: ["16:9"] }
      ]
    }
  ];
  globalThis.paida = {
    apiVersion: 1,
    id: "quote-matrix-test",
    name: "Quote Matrix",
    version: "1.0.0",
    description: "Synthetic test plugin for quotes and dynamic narrowing",
    models: MODELS,
    modelsRequest: function () { return { path: "models", method: "GET" }; },
    parseModels: function () { return MODELS; },
    parameters: function (input) {
      if (input && input.model === "narrow-vid") {
        return {
          model: "narrow-vid",
          modality: "video",
          capabilities: ["video", "image_to_video"],
          audio_control: "unsupported",
          supports_audio_toggle: false,
          max_input_images: 1,
          video_profiles: [
            { seconds: 5, resolution: "720p", aspect_ratios: ["16:9"] }
          ]
        };
      }
      var m = MODELS[0];
      for (var i = 0; i < MODELS.length; i++) {
        if (MODELS[i].id === (input && input.model)) { m = MODELS[i]; }
      }
      return {
        model: m.id,
        modality: m.modality,
        capabilities: m.capabilities,
        audio_control: m.audio_control,
        durations: m.durations,
        resolutions: m.resolutions,
        aspect_ratios: m.aspect_ratios,
        video_profiles: m.video_profiles || [],
        supports_audio_toggle: m.audio_control === "toggle",
        max_input_images: m.max_input_images || 0
      };
    },
    estimate: function (input) {
      if (input && input.model === "null-quote-vid") { return null; }
      if (input && input.model === "free-vid") {
        return { amount: 0, unit: "USD", detail: "promo tier" };
      }
      return { amount: 0.07, unit: "USD", detail: "5s 720p" };
    },
    submit: function (input) {
      return {
        path: "videos/generations",
        method: "POST",
        body: {
          model: input.model,
          prompt: input.prompt,
          seconds: input.seconds,
          resolution: input.resolution,
          aspect_ratio: input.aspect_ratio,
          generate_audio: input.generate_audio
        }
      };
    },
    poll: function (input) { return { path: "tasks/" + input.taskId, method: "GET" }; },
    parse: function () { return { state: "pending" }; }
  };
})();
"#;

fn plugin_profile(source: &str, id: &str, default_model: &str) -> Profile {
    let mut p = install_plugin(source.to_owned(), id.to_owned()).unwrap();
    p.base_url = "http://127.0.0.1:9".into();
    p.model = default_model.to_owned();
    p
}

fn catalogue_with(profiles: Vec<Profile>) -> Catalogue {
    let mut defaults = std::collections::BTreeMap::new();
    for cap in Capability::ALL {
        if let Some(p) = profiles.iter().find(|p| p.supports(cap)) {
            defaults.insert(cap, p.id.clone());
        }
    }
    Catalogue::new(Settings {
        version: 1,
        services: profiles,
        defaults,
    })
    .unwrap()
}

fn click(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing key {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}

fn assert_inside(rt: &Runtime<Studio>, key: &str, size: (f32, f32)) {
    let [x, y, w, h] = rt
        .presented(key)
        .unwrap_or_else(|| panic!("missing presented {key} at {size:?}"))
        .0;
    assert!(
        x >= -0.5 && y >= -0.5 && x + w <= size.0 + 0.5 && y + h <= size.1 + 0.5,
        "{key} out of bounds {size:?}: x={x} y={y} w={w} h={h}"
    );
}

fn demo_with_services(services: Catalogue) -> Studio {
    let mut s = Studio::demo();
    s.session.services = services;
    s
}

#[test]
fn video_cascade_and_image_edit_switch_never_leave_invalid_tuples() {
    let profile = plugin_profile(CREATIVE_PROVIDER_JS, "creative", "generic-video-v1");
    let mut cache = DynamicLimitsCache::default();

    // Video cascade on generic-video-v1.
    let vmodel = profile.find_model("generic-video-v1").unwrap();
    let vdyn = cache
        .ensure(&profile, &vmodel.id, Capability::Video)
        .clone();
    let vc = MediaConstraints::build(&profile, &vmodel, Capability::Video, Some(&vdyn));
    assert!(vc.supports_audio_toggle);
    let mut tuple = vc.reconcile_tuple(MediaTuple::default(), profile.seconds, false);
    assert_eq!(tuple.seconds, Some(5));
    assert_eq!(tuple.resolution.as_deref(), Some("720p"));
    assert_eq!(tuple.aspect_ratio.as_deref(), Some("16:9"));
    assert!(vc.is_valid_tuple(&tuple));

    // Switch to 1080p + 9:16, then switch duration to 10s -> must cascade to 720p + 16:9.
    tuple = vc.apply_resolution(tuple, Some("1080p".into()), false);
    tuple = vc.apply_ratio(tuple, Some("9:16".into()), false);
    assert_eq!(tuple.resolution.as_deref(), Some("1080p"));
    assert_eq!(tuple.aspect_ratio.as_deref(), Some("9:16"));
    tuple = vc.apply_duration(tuple, 10, false);
    assert_eq!(tuple.seconds, Some(10));
    assert_eq!(tuple.resolution.as_deref(), Some("720p"));
    assert_eq!(tuple.aspect_ratio.as_deref(), Some("16:9"));
    assert!(vc.is_valid_tuple(&tuple));

    // Image -> Edit cascade on generic-image-v1.
    let imodel = profile.find_model("generic-image-v1").unwrap();
    let idyn = cache
        .ensure(&profile, &imodel.id, Capability::Image)
        .clone();
    let ic = MediaConstraints::build(&profile, &imodel, Capability::Image, Some(&idyn));
    let img_tuple = MediaTuple {
        seconds: None,
        resolution: Some("1K".into()),
        aspect_ratio: Some("9:16".into()),
        generate_audio: None,
    };
    let img_2k = ic.apply_resolution(img_tuple, Some("2K".into()), false);
    assert_eq!(img_2k.resolution.as_deref(), Some("2K"));
    assert_eq!(img_2k.aspect_ratio.as_deref(), Some("1:1"));

    let edyn = cache.ensure(&profile, &imodel.id, Capability::Edit).clone();
    let ec = MediaConstraints::build(&profile, &imodel, Capability::Edit, Some(&edyn));
    let switched = ec.reconcile_tuple(
        MediaTuple {
            seconds: None,
            resolution: Some("2K".into()),
            aspect_ratio: Some("16:9".into()),
            generate_audio: None,
        },
        None,
        false,
    );
    assert_eq!(switched.resolution.as_deref(), Some("1K"));
    assert_eq!(switched.aspect_ratio.as_deref(), Some("16:9"));
    assert_eq!(ec.max_inputs_for(Some("16:9"), Some("1K")), 4);
    assert!(ec.is_valid_tuple(&switched));
}

#[test]
fn legacy_and_h3_models_on_one_tela_connection_keep_independent_limits() {
    use super::shot_ui::fixtures::tela_profile;
    let mut p = tela_profile();
    let mut legacy = p.models[0].clone();
    legacy.id = "legacy".into();
    legacy.tela = None;
    legacy.max_input_images = None;
    p.models.push(legacy);
    let limit = |p: &Profile, id: &str| {
        let model = p.find_model(id).unwrap();
        MediaConstraints::build(p, &model, Capability::ReferenceToVideo, None)
            .max_inputs_for(None, None)
    };
    p.models[0].max_input_images = Some(1);
    assert_eq!(limit(&p, "legacy"), 8);
    assert_eq!(limit(&p, "shot"), 1);
    p.models[0].max_input_images = None;
    assert_eq!(limit(&p, "legacy"), 8);
    assert_eq!(limit(&p, "shot"), 9);
    p.max_references = Some(2);
    assert_eq!(limit(&p, "shot"), 2);
    assert_eq!(limit(&p, "legacy"), 2);
}

#[test]
fn dynamic_plugin_parameters_narrow_options_and_hide_audio_toggle() {
    let profile = plugin_profile(QUOTE_MATRIX_PLUGIN_JS, "qm", "narrow-vid");
    let mut cache = DynamicLimitsCache::default();
    let model = profile.find_model("narrow-vid").unwrap();
    let dyn_lim = cache
        .ensure(&profile, &model.id, Capability::ImageToVideo)
        .clone();
    let c = MediaConstraints::build(&profile, &model, Capability::ImageToVideo, Some(&dyn_lim));
    assert_eq!(c.legal_durations(), vec![5]);
    assert_eq!(c.legal_resolutions(Some(5)), vec!["720p".to_owned()]);
    assert_eq!(
        c.legal_ratios(Some(5), Some("720p")).0,
        vec!["16:9".to_owned()]
    );
    assert!(!c.supports_audio_toggle);
    assert_eq!(c.max_inputs_for(Some("16:9"), Some("720p")), 1);
    assert!(!c.is_valid_tuple(&MediaTuple {
        seconds: Some(10),
        resolution: Some("1080p".into()),
        aspect_ratio: Some("16:9".into()),
        generate_audio: None,
    }));
    assert!(!c.is_valid_tuple(&MediaTuple {
        seconds: Some(5),
        resolution: Some("720p".into()),
        aspect_ratio: Some("16:9".into()),
        generate_audio: Some(true),
    }));
}

#[test]
fn quote_distinguishes_null_free_priced_and_multi_item_totals() {
    assert_eq!(
        format_quote_for_count(&QuoteState::Unknown, 3, true),
        "费用未知（未提供估算，将提交 3 份请求）"
    );
    assert!(!format_quote_for_count(&QuoteState::Unknown, 1, false).contains("免费"));
    let free = QuoteState::from_estimate(Some((0.0, "USD".into(), Some("promo".into()))));
    assert!(free.is_free());
    assert!(format_quote_for_count(&free, 2, true).contains("估算免费（共 2 份）"));

    let priced = QuoteState::from_estimate(Some((0.07, "USD".into(), Some("5s 720p".into()))));
    assert_eq!(
        format_quote_for_count(&priced, 3, true),
        "估算 0.2100 USD（3 份 × 0.0700 USD） · 5s 720p"
    );
    assert_eq!(
        format_quote_for_count(&priced, 3, false),
        "单次估算 0.0700 USD（当前每次发送 1 份请求） · 5s 720p"
    );

    // Distinct idempotency keys for extras; legacy compatibility when omitted.
    let base = idempotency_key(
        "svc",
        "m1",
        Capability::Video,
        "hi",
        None,
        Some(5),
        Some(7),
        &[],
    );
    let compat = idempotency_key_with_extras(
        "svc",
        "m1",
        Capability::Video,
        "hi",
        None,
        Some(5),
        Some(7),
        &[],
        None,
        None,
        None,
    );
    assert_eq!(base, compat);
    let k_ratio = idempotency_key_with_extras(
        "svc",
        "m1",
        Capability::Video,
        "hi",
        None,
        Some(5),
        Some(7),
        &[],
        Some("16:9"),
        Some("720p"),
        Some(false),
    );
    let k_audio = idempotency_key_with_extras(
        "svc",
        "m1",
        Capability::Video,
        "hi",
        None,
        Some(5),
        Some(7),
        &[],
        Some("16:9"),
        Some("720p"),
        Some(true),
    );
    let k_none_audio = idempotency_key_with_extras(
        "svc",
        "m1",
        Capability::Video,
        "hi",
        None,
        Some(5),
        Some(7),
        &[],
        Some("16:9"),
        Some("720p"),
        None,
    );
    assert_ne!(k_ratio, compat);
    assert_ne!(k_ratio, k_audio);
    assert_ne!(k_ratio, k_none_audio);
}

#[test]
fn canvas_review_caches_js_evals_reaches_controls_both_themes_and_blocks_invalid() {
    let p_creative = plugin_profile(CREATIVE_PROVIDER_JS, "creative", "generic-video-v1");
    let p_qm = plugin_profile(QUOTE_MATRIX_PLUGIN_JS, "qm", "null-quote-vid");
    let services = catalogue_with(vec![p_creative, p_qm]);

    for dark in [false, true] {
        for size in [(840., 560.), (1370., 932.)] {
            let mut rt = Runtime::new(
                demo_with_services(services.clone()),
                view,
                size,
                Env::new(dark, 1.),
            );
            for _ in 0..3 {
                rt.frame(0.);
            }
            let start_view = rt.state.board.view;
            let start_rev = rt.state.session.revision;
            click(&mut rt, "node-params-trigger");
            click(&mut rt, "node-generation-options");
            assert!(rt.find("generation-options").is_some());
            // Node 3 has 2 linked images; creative supports 4, so confirm is enabled.
            for key in [
                "generation-options",
                "review-close",
                "review-prompt",
                "next-provider",
                "review-count-1",
                "review-count-4",
                "review-sec-5",
                "review-sec-10",
                "review-audio-toggle",
                "review-res-0",
                "review-res-1",
                "review-ratio-0",
                "review-ratio-1",
                "back-canvas",
                "generation-options-submit",
            ] {
                assert_inside(&rt, key, size);
            }

            // Ensure repeated frames never re-evaluate provider JS.
            let evals_before = rt.state.gen_ui.review.as_ref().unwrap().quote_evals();
            let lim_before = rt
                .state
                .gen_ui
                .review
                .as_ref()
                .unwrap()
                .limits_cache
                .evals();
            for _ in 0..10 {
                rt.invalidate();
                rt.frame(0.02);
            }
            assert_eq!(
                rt.state.gen_ui.review.as_ref().unwrap().quote_evals(),
                evals_before
            );
            assert_eq!(
                rt.state
                    .gen_ui
                    .review
                    .as_ref()
                    .unwrap()
                    .limits_cache
                    .evals(),
                lim_before
            );

            // Wheel & typing inside review must not leak to canvas viewport or re-eval quote.
            rt.wheel(size.0 * 0.5, size.1 * 0.5, -180.);
            rt.frame(0.02);
            assert_eq!(rt.state.board.view, start_view);
            assert_eq!(rt.state.session.revision, start_rev);
            click(&mut rt, "review-prompt");
            rt.ime(Ime::Commit(" 缓慢推近".into()));
            rt.frame(0.02);
            assert_eq!(
                rt.state.gen_ui.review.as_ref().unwrap().quote_evals(),
                evals_before
            );

            // Duration cascade updates resolution & ratio in live UI.
            click(&mut rt, "review-res-1"); // 1080p
            click(&mut rt, "review-ratio-1"); // 9:16
            click(&mut rt, "review-sec-10");
            let rev = rt.state.gen_ui.review.as_ref().unwrap();
            assert_eq!(rev.seconds, Some(10));
            assert_eq!(rev.resolution.as_deref(), Some("720p"));
            assert_eq!(rev.aspect_ratio.as_deref(), Some("16:9"));
            assert!(rt.find("review-res-1").is_none());

            // Switching to audio-toggle updates quote state without sending network requests.
            click(&mut rt, "review-audio-toggle");
            assert_eq!(
                rt.state.gen_ui.review.as_ref().unwrap().generate_audio,
                Some(true)
            );
            assert!(rt.state.gen_ui.review.as_ref().unwrap().quote_evals() > evals_before);

            // Switching to narrow-vid via next-provider + model switcher blocks >1 refs.
            click(&mut rt, "next-provider");
            let qm_rev = rt.state.gen_ui.review.as_ref().unwrap();
            assert_eq!(qm_rev.model.as_deref(), Some("null-quote-vid"));
            assert_eq!(
                qm_rev.plan_cache.as_ref().unwrap().quote,
                QuoteState::Unknown
            );
            click(&mut rt, "review-model-next"); // narrow-vid (max_input_images=1, 2 linked!)
            assert_inside(&rt, "generation-options-disabled", size);
            assert!(rt.find("review-audio-toggle").is_none());
            assert_eq!(rt.state.session.jobs.receipts().count(), 0);
        }
    }
}

#[test]
fn masked_review_needs_an_explicit_choice_when_ambiguous_and_audio_keeps_early_return() {
    let mut p = plugin_profile(CREATIVE_PROVIDER_JS, "creative", "generic-image-v1");
    let mut second = p.find_model("generic-image-v1").unwrap();
    second.id = "generic-image-v2".into();
    second.source = ModelSource::Manual;
    p.models.push(second);
    p.model = String::new(); // ambiguous default across 2 inpaint models
    let services = catalogue_with(vec![p]);

    let mut studio = demo_with_services(services);
    studio.review_picture(1, Capability::Inpaint, "补全背景".into());
    let rev = studio.gen_ui.review.as_ref().unwrap();
    assert!(rev.model_error.is_some());
    assert!(rev.model.is_none());
    let err = studio.submit_review().unwrap_err();
    assert!(err.contains("显式选择模型") || err.contains("默认模型"));

    // Ambiguity is resolved in this review, without editing the connection.
    let mut picker = Runtime::new(studio, view, (840., 560.), Env::new(true, 1.));
    picker.frame(0.02);
    assert!(picker.find("generation-options-submit").is_none());
    for key in [
        "review-model-prev",
        "review-model-next",
        "generation-options-disabled",
    ] {
        assert_inside(&picker, key, (840., 560.));
    }
    click(&mut picker, "review-model-next");
    let chosen = picker.state.gen_ui.review.as_ref().unwrap();
    assert_eq!(chosen.model.as_deref(), Some("generic-image-v1"));
    assert!(chosen.model_error.is_none());
    assert_inside(&picker, "generation-options-submit", (840., 560.));
    assert!(picker.state.session.services.profiles()[0].model.is_empty());
    assert_eq!(picker.state.session.jobs.receipts().count(), 0);

    // The only compatible model shows its exact quote without redundant arrows.
    let p_ok = plugin_profile(CREATIVE_PROVIDER_JS, "creative-ok", "generic-image-v1");
    let mut rt_mask = Runtime::new(
        demo_with_services(catalogue_with(vec![p_ok])),
        view,
        (840., 560.),
        Env::new(false, 1.),
    );
    rt_mask
        .state
        .review_picture(1, Capability::Inpaint, "补全背景".into());
    rt_mask.frame(0.02);
    let rev_ok = rt_mask.state.gen_ui.review.as_ref().unwrap();
    assert!(rev_ok.model_error.is_none());
    assert_eq!(rev_ok.model.as_deref(), Some("generic-image-v1"));
    assert_eq!(
        rev_ok.plan_cache.as_ref().unwrap().quote,
        QuoteState::from_estimate(Some((0.03, "USD".into(), Some("1x 1K image".into()))))
    );
    assert!(rt_mask.find("review-model-prev").is_none());
    assert!(rt_mask.find("review-model-next").is_none());
    assert_inside(&rt_mask, "generation-options-submit", (840., 560.));

    // Tampered plugin SHA-256 is rejected before executing parameters hook.
    let mut tampered = plugin_profile(CREATIVE_PROVIDER_JS, "tampered", "generic-video-v1");
    tampered.plugin.as_mut().unwrap().source.push_str("\n//x");
    let mut cache = DynamicLimitsCache::default();
    let lim = cache.ensure(&tampered, "generic-video-v1", Capability::Video);
    assert!(lim.error.is_some());

    // Audio early return stays intact.
    let studio = &mut picker.state;
    studio.gen_ui.review = None;
    let audio_id = studio
        .session
        .board
        .add(Kind::Audio, [200., 200.], "配音".into());
    studio.open_generation(audio_id);
    assert!(studio.gen_ui.review.is_none());
}

#[test]
fn legacy_profiles_stay_valid_without_bogus_controls_or_model_override() {
    let mut comfy = Profile::new(Driver::Comfyui, "legacy-comfy".into());
    comfy.name = "旧版工作流".into();
    comfy.base_url = "http://127.0.0.1:9".into();
    comfy.model = String::new();
    comfy.capabilities = vec![Capability::Image];
    comfy.workflow = Some(
        Workflow::import(serde_json::json!({
            "graph": {
                "1": { "class_type": "CLIPTextEncode", "inputs": { "text": "{{prompt}}" } },
                "8": { "class_type": "SaveImage", "inputs": { "images": ["1", 0] } }
            },
            "output_node": "8"
        }))
        .unwrap(),
    );
    assert_eq!(explicit_model_id(&comfy, "ComfyUI"), None);

    let mut old_vid = Profile::new(Driver::Openai, "legacy-vid".into());
    old_vid.name = "旧版视频".into();
    old_vid.base_url = "http://127.0.0.1:9".into();
    old_vid.model = "old-v".into();
    old_vid.seconds = Some(4);
    old_vid.capabilities = vec![Capability::Video, Capability::ImageToVideo];
    old_vid.max_references = Some(1);

    let services = catalogue_with(vec![comfy, old_vid]);
    let mut rt = Runtime::new(
        demo_with_services(services),
        view,
        (840., 560.),
        Env::new(false, 1.),
    );
    rt.frame(0.);
    click(&mut rt, "node-params-trigger");
    click(&mut rt, "node-generation-options");
    assert_inside(&rt, "generation-options-disabled", (840., 560.));
    click(&mut rt, "ref-2");
    assert_inside(&rt, "generation-options-submit", (840., 560.));
    assert!(rt.find("review-audio-toggle").is_none());
    assert!(rt.find("review-res-0").is_none());
    assert!(rt.find("review-ratio-0").is_none());
    let rev = rt.state.gen_ui.review.as_ref().unwrap();
    assert_eq!(rev.seconds, Some(4));
    assert!(rev.resolution.is_none());
    assert!(rev.aspect_ratio.is_none());
    assert!(rev.generate_audio.is_none());
}

#[test]
fn standalone_creation_smart_ratio_frozen_seed_zero_hot_draw_eval_and_layout() {
    let p_creative = plugin_profile(CREATIVE_PROVIDER_JS, "creative", "generic-video-v1");
    let services = catalogue_with(vec![p_creative]);

    for dark in [false, true] {
        for size in [(840., 560.), (1370., 932.)] {
            let tmp = std::env::temp_dir().join(format!(
                "paida-media-view-standalone-{}-{}",
                std::process::id(),
                paida_core::project::uid()
            ));
            let _ = std::fs::create_dir_all(&tmp);
            let mut studio = Studio::home(tmp.clone());
            studio.session.services = services.clone();
            studio.open_creation(CreateMode::Video);
            let mut rt = Runtime::new(studio, view, size, Env::new(dark, 1.));
            for _ in 0..3 {
                rt.frame(0.);
            }
            for key in [
                "create-mode-btn",
                "create-model-btn",
                "create-ratio-btn",
                "create-count-btn",
                "create-duration-btn",
                "create-audio-toggle",
                "create-send-btn",
            ] {
                assert_inside(&rt, key, size);
            }

            let evals_before = rt.state.gen_ui.creation.quote_evals;
            let lim_before = rt.state.gen_ui.creation.dynamic_cache.evals();
            for _ in 0..10 {
                rt.invalidate();
                rt.frame(0.02);
            }
            assert_eq!(rt.state.gen_ui.creation.quote_evals, evals_before);
            assert_eq!(rt.state.gen_ui.creation.dynamic_cache.evals(), lim_before);

            // Ratio popover maps "智能" to None (never sends literal "智能").
            click(&mut rt, "create-ratio-btn");
            assert_inside(&rt, "create-ratio-0", size);
            assert_inside(&rt, "create-res-0", size);
            click(&mut rt, "create-ratio-0");
            assert!(rt.state.gen_ui.creation.params.aspect_ratio.is_none());
            click(&mut rt, "create-ratio-btn"); // close popover before clicking prompt

            // Running the same preparation as the send button does not contact a provider.
            click(&mut rt, "create-prompt");
            rt.ime(Ime::Commit("雨夜海港".into()));
            rt.frame(0.02);
            let fr = rt.state.prepare_creation().unwrap();
            assert_eq!(fr.model_id, "generic-video-v1");
            assert_eq!(fr.params.aspect_ratio, None);
            assert!(fr.prepared.request.seed.is_some());
            assert!(rt.state.gen_ui.creation.active_job.is_none());

            // Adding a ref reconciles capability cleanly to ImageToVideo.
            rt.state.gen_ui.creation.refs.push(RefItem {
                id: 99,
                label: "ref".into(),
                kind: super::creation::RefKind::Image,
                hint: None,
                bytes: TINY_PNG.to_vec().into(),
                preview: None,
            });
            rt.state.on_creation_refs_changed();
            assert_eq!(
                rt.state.gen_ui.creation.params.capability,
                Capability::ImageToVideo
            );
            assert!(resolve_selection(&rt.state).is_some());
            // Ensure toggle popover stays within viewport.
            rt.state.gen_ui.creation.popover = Some(CreatePopover::Duration);
            rt.invalidate();
            rt.frame(0.02);
            assert_inside(&rt, "create-popover-duration", size);
            drop(rt);
            let _ = std::fs::remove_dir_all(&tmp);
        }
    }
}

#[test]
fn wire_tuple_and_idempotency_bind_through_review_plan_and_plugin_submit() {
    let tmp = std::env::temp_dir().join(format!(
        "paida-media-wire-{}-{}",
        std::process::id(),
        paida_core::project::uid()
    ));
    let _ = std::fs::create_dir_all(&tmp);
    let p_creative = plugin_profile(CREATIVE_PROVIDER_JS, "creative", "generic-video-v1");
    let plugin = p_creative.plugin.as_ref().unwrap().clone();
    let services = catalogue_with(vec![p_creative.clone()]);

    let mut studio = Studio::home(tmp.clone());
    studio.session.services = services;
    // Create a real temp project so `Session::generation_plan` executes full preflight.
    let mut created = paida_core::Session::create_in(&tmp).unwrap();
    created.services = studio.session.services.clone();
    let node_id = created
        .board
        .add(Kind::Video, [120., 120.], "镜头一".into());
    created.board.nodes.get_mut(&node_id).unwrap().prompt = "海面微风".into();
    studio.session = created;

    studio.open_generation_options(node_id);
    let services_clone = studio.session.services.clone();
    {
        let r = studio.gen_ui.review.as_mut().unwrap();
        r.set_duration(10, &services_clone);
        r.toggle_audio(&services_clone);
        assert_eq!(r.seconds, Some(10));
        assert_eq!(r.resolution.as_deref(), Some("720p"));
        assert_eq!(r.aspect_ratio.as_deref(), Some("16:9"));
        assert_eq!(r.generate_audio, Some(true));
    }
    studio.refresh_review_plan();

    // Verify `generation_plan` returns exact selected tuple and priced estimate (10s * (0.07 + 0.02)).
    let rev = studio.gen_ui.review.as_ref().unwrap();
    let opts = paida_core::render::Options {
        service_id: Some("creative".into()),
        model: rev.model.clone(),
        references: Some(vec![]),
        text_reference_ids: Vec::new(),
        video_reference_ids: Vec::new(),
        audio_reference_ids: Vec::new(),
        video_mode: None,
        size: None,
        seconds: rev.seconds,
        seed: Some(rev.frozen_seed),
        aspect_ratio: rev.aspect_ratio.clone(),
        resolution: rev.resolution.clone(),
        generate_audio: rev.generate_audio,
        ..Default::default()
    };
    let est = studio
        .session
        .generation_plan(node_id, Kind::Video, "海面微风", opts)
        .unwrap();
    assert_eq!(est.model.as_deref(), Some("generic-video-v1"));
    assert_eq!(est.seconds, Some(10));
    assert_eq!(est.resolution.as_deref(), Some("720p"));
    assert_eq!(est.aspect_ratio.as_deref(), Some("16:9"));
    assert_eq!(est.generate_audio, Some(true));
    assert_eq!(est.estimate.as_ref().map(|q| q.amount), Some(0.9));
    assert_eq!(est.estimate.as_ref().map(|q| q.unit.as_str()), Some("USD"));

    // Verify cached quote in Review matches `generation_plan` and distinct idempotency keys.
    assert_eq!(
        rev.plan_cache.as_ref().unwrap().quote,
        QuoteState::from_estimate(Some((0.9, "USD".into(), Some("10s 720p + audio".into()))))
    );
    let k_on = idempotency_key_with_extras(
        "creative",
        "generic-video-v1",
        Capability::Video,
        "海面微风",
        None,
        est.seconds,
        Some(rev.frozen_seed),
        &[],
        est.aspect_ratio.as_deref(),
        est.resolution.as_deref(),
        est.generate_audio,
    );
    let k_off = idempotency_key_with_extras(
        "creative",
        "generic-video-v1",
        Capability::Video,
        "海面微风",
        None,
        est.seconds,
        Some(rev.frozen_seed),
        &[],
        est.aspect_ratio.as_deref(),
        est.resolution.as_deref(),
        Some(false),
    );
    assert_ne!(k_on, k_off);

    // Verify plugin `submit` hook receives the exact tuple without network access.
    let stop = std::sync::atomic::AtomicBool::new(false);
    let req_plan = paida_generation::provider_js::invoke_pinned(
        &plugin.source,
        &plugin.sha256,
        "submit",
        &serde_json::json!({
            "model": est.model,
            "capability": "video",
            "prompt": "海面微风",
            "seconds": est.seconds,
            "resolution": est.resolution,
            "aspect_ratio": est.aspect_ratio,
            "generate_audio": est.generate_audio,
        }),
        &stop,
    )
    .unwrap();
    assert_eq!(req_plan["body"]["model"], "generic-video-v1");
    assert_eq!(req_plan["body"]["seconds"], 10);
    assert_eq!(req_plan["body"]["resolution"], "720p");
    assert_eq!(req_plan["body"]["aspect_ratio"], "16:9");
    assert_eq!(req_plan["body"]["generate_audio"], true);

    // Tampered invalid combo rejected by `generation_plan` before enqueue.
    let bad = studio.session.generation_plan(
        node_id,
        Kind::Video,
        "海面微风",
        paida_core::render::Options {
            service_id: Some("creative".into()),
            model: Some("generic-video-v1".into()),
            references: Some(vec![]),
            text_reference_ids: Vec::new(),
            video_reference_ids: Vec::new(),
            audio_reference_ids: Vec::new(),
            video_mode: None,
            size: None,
            seconds: Some(10),
            seed: Some(rev.frozen_seed),
            aspect_ratio: Some("9:16".into()),
            resolution: Some("1080p".into()),
            generate_audio: Some(true),
            ..Default::default()
        },
    );
    assert!(bad.is_err());

    drop(studio);
    let _ = std::fs::remove_dir_all(&tmp);
}
