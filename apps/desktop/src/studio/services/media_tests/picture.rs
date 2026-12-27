//! Exercise model choices, local planning and one-click submission against isolated targets.
use super::*;
use crate::studio::lab::Entry;
use paida_generation::{
    Dimensions, ModelEntry, ModelModality,
    flow::{Placement, WorkflowPreset},
};
use paida_service::Operation;
use serde_json::json;
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Copy)]
enum Seed {
    Unbound,
    Fixed(u32),
    Random,
}

fn mask_profile(models: &[(&str, Capability, Seed)], default: &str) -> Profile {
    let mut profile = Profile::new(Driver::Comfyui, "studio".into());
    profile.name = "本地图片".into();
    profile.base_url = "http://127.0.0.1:9".into();
    profile.model = default.to_owned();
    for &(id, op, seed) in models {
        let mut entry = ModelEntry::new(id.into(), ModelModality::Image);
        entry.label = "场景修复".into();
        entry.capabilities = vec![op];
        profile.models.push(entry);
        let graph = json!({
            "1":{"class_type":"LoadImage","inputs":{"image":"source.png"}},
            "2":{"class_type":"LoadImageMask","inputs":{"image":"mask.png","channel":"alpha"}},
            "3":{"class_type":"CheckpointLoaderSimple","inputs":{"ckpt_name":"fixture.safetensors"}},
            "4":{"class_type":"VAEEncodeForInpaint","inputs":{
                "pixels":["1",0],"mask":["2",0],"vae":["3",2],"grow_mask_by":6}},
            "5":{"class_type":"CLIPTextEncode","inputs":{"clip":["3",1],"text":"description"}},
            "6":{"class_type":"CLIPTextEncode","inputs":{"clip":["3",1],"text":""}},
            "7":{"class_type":"KSampler","inputs":{
                "seed":37,"steps":20,"cfg":6.0,"sampler_name":"euler","scheduler":"normal","denoise":1.0,
                "latent_image":["4",0],"model":["3",0],"positive":["5",0],"negative":["6",0]}},
            "8":{"class_type":"VAEDecode","inputs":{"samples":["7",0],"vae":["3",2]}},
            "9":{"class_type":"SaveImage","inputs":{"images":["8",0],"filename_prefix":"local"}}
        });
        let mut wf = WorkflowPreset::import(graph, id, op).unwrap();
        match seed {
            Seed::Unbound => {
                wf.workflow.as_mut().unwrap().bindings.remove("seed");
                wf.parameters.retain(|v| v.key != "seed");
            }
            Seed::Fixed(value) => {
                let p = wf.parameters.iter_mut().find(|p| p.key == "seed").unwrap();
                p.placement = Placement::Fixed;
                p.default = json!(value);
            }
            Seed::Random => {}
        }
        // Inpainting follows its input. A panorama owns a 2:1 projection at
        // the model's dimensions, regardless of the connection's fallback.
        if op == Capability::Panorama {
            wf.dimensions = Some(Dimensions {
                width: 1024,
                height: 512,
            });
        }
        wf.enabled = true;
        wf.default = true;
        wf.validate().unwrap();
        profile.workflows.push(wf);
    }
    profile.sync_capabilities_from_models();
    profile
}

fn drag(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 42., y + 21.);
    rt.frame(0.02);
    rt.pointer_up(x + 42., y + 21.);
    rt.frame(0.02);
}

fn enter(
    profile: Profile,
    op: Capability,
    pin: Option<&str>,
    size: (f32, f32),
    dark: bool,
) -> (Scratch, Runtime<Studio>) {
    let scratch = Scratch(std::env::temp_dir().join(format!(
        "paida-picture-choice-{}",
        paida_core::project::uid()
    )));
    let mut s = Studio::open_sample(scratch.0.clone()).unwrap();
    if let Some(model) = pin {
        let prefs = s.draft.prefs_mut(1);
        prefs.service_id = Some(profile.id.clone());
        prefs.model_id = Some(model.to_owned());
    }
    s.session.services = catalogue_with(vec![profile]);
    let inpaint = op == Capability::Inpaint;
    let entry = if inpaint {
        Entry::Inpaint
    } else {
        Entry::Scene
    };
    s.open_sheet(1, entry, true);
    let mut rt = Runtime::new(s, view, size, Env::new(dark, 1.));
    let ready = if inpaint {
        "mask-surface"
    } else {
        "scene-method-2"
    };
    let start = Instant::now();
    while rt.find(ready).is_none() {
        rt.state.refresh_pictures();
        rt.invalidate();
        rt.frame(0.02);
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "waiting for {ready}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    if inpaint {
        drag(&mut rt, "mask-surface");
        click(&mut rt, "image-instruction");
        rt.ime(Ime::Commit("补全车窗上的雨滴".into()));
        rt.frame(0.02);
    } else {
        click(&mut rt, "scene-method-2");
    }
    click(&mut rt, "lab-generation-options");
    assert_inside(&rt, "generation-options", size);
    (scratch, rt)
}

#[test]
fn configured_mask_or_panorama_starts_from_the_editor_without_a_second_dialog() {
    for op in [Capability::Inpaint, Capability::Panorama] {
        let mut profile = mask_profile(&[("one", op, Seed::Fixed(173))], "one");
        let sink = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        sink.set_nonblocking(true).unwrap();
        profile.base_url = format!("http://{}", sink.local_addr().unwrap());
        let (_scratch, mut rt) = enter(profile, op, None, (1370., 932.), true);
        click(&mut rt, "back-canvas");
        assert!(rt.state.gen_ui.review.is_none());
        assert!(sink.accept().is_err());
        assert!(!rt.state.lab.has_status());

        click(&mut rt, "confirm-picture");
        assert!(rt.state.gen_ui.review.is_none());
        assert!(rt.state.lab.has_status(), "{}", rt.state.jobs.message);
        assert!(rt.find("generation-options").is_none());
        // The service is entirely local. It never needs to run a workflow to check the dispatch.
        drop(sink);
        let start = Instant::now();
        while rt.state.busy() && start.elapsed() < Duration::from_secs(10) {
            rt.state.collect_media();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!rt.state.busy());
    }
}

/// Stop at the exact Operation which would be passed to Studio::enqueue.
fn checked_command(s: &Studio) -> Result<Operation, String> {
    let r = s.gen_ui.review.as_ref().unwrap();
    let op = r.operation.unwrap();
    let provider = s.session.services.resolve(op, r.selected.as_deref())?;
    let grant = r.approve_picture(&s.session, provider, op)?;
    s.picture_command(false, Some(&grant))
}

#[test]
fn masked_same_name_models_send_only_the_chosen_graph_and_its_effective_seed() {
    for (size, dark) in [((840., 560.), false), ((1370., 932.), true)] {
        let profile = mask_profile(
            &[
                ("locked", Capability::Inpaint, Seed::Fixed(u32::MAX)),
                ("unbound", Capability::Inpaint, Seed::Unbound),
                ("random", Capability::Inpaint, Seed::Random),
            ],
            "",
        );
        let (_tmp, mut rt) = enter(profile, Capability::Inpaint, None, size, dark);
        assert_inside(&rt, "generation-options-disabled", size);
        assert!(rt.find("generation-options-submit").is_none());
        assert!(checked_command(&rt.state).is_err());
        let random = rt.state.gen_ui.review.as_ref().unwrap().frozen_seed;
        let mut keys = Vec::new();
        for (model, seed) in [
            ("locked", Some(u32::MAX)),
            ("unbound", None),
            ("random", Some(random)),
        ] {
            click(&mut rt, "review-model-next");
            for key in [
                "review-model-prev",
                "review-model-label",
                "review-model-next",
                "review-summary",
                "generation-options-submit",
            ] {
                assert_inside(&rt, key, size);
            }
            let r = rt.state.gen_ui.review.as_ref().unwrap();
            assert_eq!(r.model.as_deref(), Some(model));
            assert_eq!(r.selected.as_deref(), Some("studio"));
            let cached = r.cached_quote(&rt.state.session.services).unwrap();
            assert_eq!(
                cached.plan_size,
                Some(Dimensions {
                    width: 512,
                    height: 288
                })
            );
            assert_eq!(cached.workflow.as_ref().unwrap().model_id, model);
            let Operation::Retouch(cmd) = checked_command(&rt.state).unwrap() else {
                panic!("expected retouch")
            };
            assert!(cmd.confirm && !cmd.strokes.is_empty());
            assert_eq!(cmd.model.as_deref(), Some(model));
            assert_eq!(cmd.service_id.as_deref(), Some("studio"));
            assert_eq!(cmd.seed, seed);
            let fp = cmd.if_input_fingerprint.unwrap();
            assert!(!fp.is_empty() && !keys.contains(&fp));
            keys.push(fp);
        }
        assert_eq!(rt.state.session.jobs.receipts().count(), 0);
    }
}

#[test]
fn masked_selection_preserves_a_pinned_model_and_discards_a_stale_configuration() {
    let mut profile = mask_profile(
        &[
            ("first", Capability::Inpaint, Seed::Fixed(9)),
            ("second", Capability::Inpaint, Seed::Fixed(15)),
        ],
        "first",
    );
    let (_tmp, mut rt) = enter(
        profile.clone(),
        Capability::Inpaint,
        Some("second"),
        (840., 560.),
        true,
    );
    let Operation::Retouch(cmd) = checked_command(&rt.state).unwrap() else {
        panic!("expected retouch")
    };
    assert_eq!(cmd.model.as_deref(), Some("second"));
    assert_eq!(cmd.seed, Some(15));
    profile.workflows[1]
        .parameters
        .iter_mut()
        .find(|p| p.key == "seed")
        .unwrap()
        .default = json!(88);
    rt.state.session.services = catalogue_with(vec![profile]);
    assert!(checked_command(&rt.state).is_err());
    let services = rt.state.session.services.clone();
    rt.state
        .gen_ui
        .review
        .as_mut()
        .unwrap()
        .on_services_changed(&services);
    rt.invalidate();
    rt.frame(0.02);
    assert!(rt.find("generation-options-submit").is_none());
    click(&mut rt, "review-refresh-plan");
    let Operation::Retouch(updated) = checked_command(&rt.state).unwrap() else {
        panic!("expected retouch")
    };
    assert_eq!(updated.model, cmd.model);
    assert_eq!(updated.seed, Some(88));
    assert_ne!(updated.if_input_fingerprint, cmd.if_input_fingerprint);
    assert_eq!(rt.state.session.jobs.receipts().count(), 0);
}

#[test]
fn masked_source_bytes_and_uncommitted_brush_edits_are_part_of_consent() {
    let profile = mask_profile(&[("paint", Capability::Inpaint, Seed::Random)], "paint");
    let (tmp, mut rt) = enter(profile, Capability::Inpaint, None, (1370., 932.), false);
    assert!(checked_command(&rt.state).is_ok());
    let source = tmp.0.join("samples/portrait.jpg");
    let old = fs::read(&source).unwrap();
    let revision = rt.state.session.revision;
    fs::copy(tmp.0.join("samples/tram.jpg"), &source).unwrap();
    assert_eq!(rt.state.session.revision, revision);
    assert!(checked_command(&rt.state).is_err());
    fs::write(&source, &old).unwrap();
    let r = rt.state.gen_ui.review.take().unwrap();
    let session = &rt.state.session;
    let approval = r
        .approve_picture(
            session,
            &session.services.profiles()[0],
            Capability::Inpaint,
        )
        .unwrap();
    rt.invalidate();
    rt.frame(0.02);
    drag(&mut rt, "mask-surface");
    assert!(rt.state.picture_command(false, Some(&approval)).is_err());
    click(&mut rt, "mask-undo");
    assert!(rt.state.picture_command(false, Some(&approval)).is_ok());
    click(&mut rt, "image-instruction");
    rt.ime(Ime::Commit("换成雪花".into()));
    rt.frame(0.02);
    assert!(rt.state.picture_command(false, Some(&approval)).is_err());
    assert_eq!(rt.state.session.jobs.receipts().count(), 0);
}

#[test]
fn masked_panorama_overrides_an_incompatible_default_and_checks_projection_changes() {
    let profile = mask_profile(
        &[
            ("paint", Capability::Inpaint, Seed::Random),
            ("extend", Capability::Panorama, Seed::Fixed(81)),
        ],
        "paint",
    );
    let (_tmp, mut rt) = enter(profile, Capability::Panorama, None, (840., 560.), false);
    assert!(rt.find("review-model-next").is_none());
    assert_inside(&rt, "review-summary", (840., 560.));
    assert!(rt.find("generation-options-submit").is_some());
    let Operation::Scene(cmd) = checked_command(&rt.state).unwrap() else {
        panic!("expected panorama")
    };
    assert_eq!(cmd.model.as_deref(), Some("extend"));
    assert_eq!(cmd.seed, Some(81));
    assert!(cmd.confirm && cmd.if_input_fingerprint.is_some());
    let r = rt.state.gen_ui.review.take().unwrap();
    let session = &rt.state.session;
    let plan = r.cached_quote(&session.services).unwrap();
    assert_eq!(
        plan.plan_size,
        Some(Dimensions {
            width: 1024,
            height: 512
        })
    );
    let approval = r
        .approve_picture(
            session,
            &session.services.profiles()[0],
            Capability::Panorama,
        )
        .unwrap();
    rt.invalidate();
    rt.frame(0.02);
    drag(&mut rt, "panorama-view");
    assert!(rt.state.picture_command(false, Some(&approval)).is_err());
    assert_eq!(rt.state.session.jobs.receipts().count(), 0);
}
