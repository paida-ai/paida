//! The second stage of the edit uses independent project media. Preparation
//! must not silently generate, alter the master or smuggle a host path.
use super::*;
use paida_core::{
    render::{ShotSettings, VideoMode},
    retake_plan::PrepareRetake,
};

fn request(edit: &Retake) -> PrepareRetake {
    PrepareRetake {
        node_id: edit.node_id,
        take_id: edit.take_id,
        start: 8,
        end: 39,
        fps: 24,
        first_frame: 7,
        last_frame: Some(38),
        reference: false,
        anchored_reference: false,
        inherit_continuity: true,
        continuity_pack_id: None,
        anchor_strength: None,
        no_onscreen_text: None,
        dialogue_line_id: None,
        lip_sync: false,
        lip_sync_audio_node_id: None,
        performance_mode: None,
        prompt: "只改变最后一次抬手".into(),
        source: None,
    }
}
fn draft(s: &mut Session, q: PrepareRetake) -> Id {
    let id = s.video_retake_prepare(q).unwrap();
    let done = done(s, id);
    assert_eq!(done.take_id, None);
    done.node_id.unwrap()
}
fn picture_bytes(s: &Session, id: Id) -> Vec<u8> {
    let path = s.node(id).unwrap().image.as_ref().unwrap();
    let img = image::open(s.root.join(path)).unwrap().into_rgb8();
    assert_eq!(img.dimensions(), (96, 64));
    img.into_raw()
}

#[test]
fn preparation_is_local_and_an_atomic_undoable_pair_with_exact_frame_order() {
    let tmp = Temp::new();
    let (mut s, edit) = setup(&tmp);
    s.update_node_with_shot(
        edit.node_id,
        None,
        None,
        None,
        None,
        None,
        Some(ShotSettings {
            service_id: Some("configured".into()),
            model_id: Some("video".into()),
            seed: Some(82),
            resolution: Some("576P".into()),
            aspect_ratio: Some("16:9".into()),
            generate_audio: Some(true),
            seconds: Some(5),
            video_reference_ids: vec![edit.patch_node_id],
            ..Default::default()
        }),
    )
    .unwrap();
    let base = s.node(edit.node_id).unwrap().clone();
    let n = draft(&mut s, request(&edit));
    let prepared = s.node(n).unwrap().clone();
    assert!(prepared.roll.is_empty() && prepared.generation.is_none());
    let link = prepared.retake_plan.as_ref().unwrap();
    assert_eq!((link.start, link.end, link.take_id), (8, 39, edit.take_id));
    assert_eq!(s.node(edit.node_id).unwrap(), &base);
    assert_eq!(prepared.prompt, "只改变最后一次抬手");
    let params = prepared.shot.as_ref().unwrap();
    assert_eq!(params.seconds, Some(2));
    assert_eq!(params.generate_audio, Some(false));
    assert_eq!(params.video_mode, VideoMode::FirstLastFrame);
    assert_eq!(params.service_id.as_deref(), Some("configured"));
    assert_eq!(params.model_id.as_deref(), Some("video"));
    assert_eq!(params.resolution.as_deref(), Some("576P"));
    assert_eq!(params.aspect_ratio.as_deref(), Some("16:9"));
    assert!(params.video_reference_ids.is_empty() && params.seed.is_none());
    let (Some(a), Some(b)) = params.keyframes.unwrap() else {
        panic!("pair missing")
    };
    assert!(s.board.has_link(a, n) && s.board.has_link(b, n));
    assert!(!s.board.has_link(edit.node_id, n));
    // Check actual decoder output, including quantisation in the H.264
    // fixture. Decode all 48 frames continuously, without any trim/select
    // expression or project playback proxy, then compare every RGB byte.
    let original = root_of(&s, edit.node_id, edit.take_id);
    let rgb = run(Command::new(media::binary("ffmpeg"))
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(original)
        .args([
            "-map",
            "0:v:0",
            "-threads",
            "1",
            "-pix_fmt",
            "rgb24",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "pipe:1",
        ]));
    assert_eq!(rgb.len(), 48 * PIXELS * 3);
    let image = |index: usize| &rgb[index * PIXELS * 3..(index + 1) * PIXELS * 3];
    assert!(image(7) != image(38));
    assert!(picture_bytes(&s, a) == image(7));
    assert!(picture_bytes(&s, b) == image(38));
    assert!(s.undo());
    assert!([a, b, n].iter().all(|&id| s.board.get(id).is_none()));
    assert!(s.redo());
    assert_eq!(s.node(n).unwrap(), &prepared);
    s.flush().unwrap();
    drop(s);
    let s = Session::open(tmp.0.clone()).unwrap();
    assert_eq!(s.node(n).unwrap(), &prepared);
    assert_eq!(s.node(edit.node_id).unwrap(), &base);
}

#[test]
fn single_anchor_and_reference_have_distinct_roles_and_copy_never_targets_an_unrelated_master() {
    let tmp = Temp::new();
    let (mut s, edit) = drama(&tmp);
    let a = draft(
        &mut s,
        PrepareRetake {
            last_frame: None,
            ..request(&edit)
        },
    );
    let ka = s.node(a).unwrap().shot.as_ref().unwrap().keyframes;
    assert!(matches!(ka, Some((Some(_), None))));
    let b = draft(
        &mut s,
        PrepareRetake {
            reference: true,
            ..request(&edit)
        },
    );
    let params = s.node(b).unwrap().shot.as_ref().unwrap();
    assert_eq!(params.video_mode, VideoMode::Reference);
    assert_eq!(params.keyframes, None);
    assert_eq!(params.image_reference_ids.as_ref().unwrap().len(), 2);
    let here = s.board.active_canvas_id();
    let there = s.create_canvas("测试副本").unwrap();
    s.switch_canvas(here).unwrap();
    let single = s.copy_to_canvas(&[a], there, true, None).unwrap();
    let both = s
        .copy_to_canvas(&[b, edit.node_id], there, true, None)
        .unwrap();
    s.switch_canvas(there).unwrap();
    assert!(s.node(single.node_map[&a]).unwrap().retake_plan.is_none());
    let new = s.node(both.node_map[&b]).unwrap();
    let dest = new.retake_plan.as_ref().unwrap();
    assert_eq!(dest.node_id, both.node_map[&edit.node_id]);
    assert_eq!(dest.take_id, edit.take_id);
}

#[test]
fn malformed_stale_and_cancelled_plans_create_neither_files_nor_nodes() {
    let tmp = Temp::new();
    let (mut s, edit) = setup(&tmp);
    let original = s.board.nodes.clone();
    let before = assets(&s);
    let q = request(&edit);
    let mut raw = serde_json::to_value(&q).unwrap();
    raw["source"] = serde_json::json!({"file":"unauthorised.mp4"});
    assert!(serde_json::from_value::<PrepareRetake>(raw).is_err());
    for bad in [
        PrepareRetake {
            last_frame: Some(q.first_frame),
            ..q.clone()
        },
        PrepareRetake {
            last_frame: Some(0),
            ..q.clone()
        },
        PrepareRetake {
            end: q.start,
            ..q.clone()
        },
        PrepareRetake {
            end: u32::MAX,
            ..q.clone()
        },
        PrepareRetake {
            take_id: 0,
            ..q.clone()
        },
    ] {
        assert!(s.video_retake_prepare(bad).is_err());
    }
    for bad in [
        PrepareRetake {
            end: 49,
            ..q.clone()
        },
        PrepareRetake {
            fps: 30,
            ..q.clone()
        },
        PrepareRetake {
            last_frame: Some(48),
            ..q.clone()
        },
        PrepareRetake {
            source: Some(
                probe_retake_source(
                    &s.root,
                    clip(&s, edit.patch_node_id, edit.patch_take_id),
                    &AtomicBool::new(false),
                )
                .unwrap(),
            ),
            ..q.clone()
        },
    ] {
        let t = s.video_retake_prepare(bad).unwrap();
        assert_eq!(wait(&mut s, t).status, "failed");
    }
    let t = s.video_retake_prepare(q).unwrap();
    assert!(s.jobs.cancel(t));
    assert_eq!(wait(&mut s, t).status, "cancelled");
    assert_eq!(s.board.nodes, original);
    assert_eq!(assets(&s), before);
}

#[test]
fn anchored_reference_retake_inherits_continuity_pack_and_defaults_anti_text() {
    let tmp = Temp::new();
    let (mut s, edit) = setup(&tmp);
    let pack = s
        .continuity_pack_create(paida_core::continuity::ContinuityPackCreate {
            name: "办公室锁定包".into(),
            style_constraints: vec!["冷暖对照光".into()],
            negative_prompt: Some("extra hands".into()),
            no_onscreen_text: Some(true),
            ..Default::default()
        })
        .unwrap();
    s.update_node_with_shot(
        edit.node_id,
        None,
        None,
        None,
        None,
        None,
        Some(ShotSettings {
            continuity_pack_id: Some(pack.id),
            shot_scale: Some("中景".into()),
            negative_prompt: Some("distorted folder".into()),
            ..Default::default()
        }),
    )
    .unwrap();
    // Mutually exclusive reference + anchored_reference must be rejected.
    assert!(
        s.video_retake_prepare(PrepareRetake {
            reference: true,
            anchored_reference: true,
            ..request(&edit)
        })
        .is_err()
    );
    // Missing explicit continuity_pack_id must be rejected.
    assert!(
        s.video_retake_prepare(PrepareRetake {
            continuity_pack_id: Some(999_999),
            ..request(&edit)
        })
        .is_err()
    );

    let anchored = draft(
        &mut s,
        PrepareRetake {
            anchored_reference: true,
            anchor_strength: Some(paida_core::generation::AnchorStrength::Balanced),
            ..request(&edit)
        },
    );
    let shot = s.node(anchored).unwrap().shot.as_ref().unwrap();
    assert_eq!(shot.video_mode, VideoMode::Reference);
    assert_eq!(shot.image_reference_ids.as_deref(), Some(&[][..]));
    assert!(matches!(shot.keyframes, Some((Some(_), Some(_)))));
    assert_eq!(shot.continuity_pack_id, Some(pack.id));
    assert_eq!(
        shot.anchor_strength,
        Some(paida_core::generation::AnchorStrength::Balanced)
    );
    assert_eq!(shot.shot_scale.as_deref(), Some("中景"));
    assert_eq!(shot.negative_prompt.as_deref(), Some("distorted folder"));
    assert_eq!(shot.no_onscreen_text, Some(true));

    let opt_out = draft(
        &mut s,
        PrepareRetake {
            anchored_reference: true,
            inherit_continuity: false,
            no_onscreen_text: Some(false),
            ..request(&edit)
        },
    );
    let opt_shot = s.node(opt_out).unwrap().shot.as_ref().unwrap();
    assert_eq!(opt_shot.continuity_pack_id, None);
    assert_eq!(opt_shot.shot_scale, None);
    assert_eq!(opt_shot.negative_prompt, None);
    assert_eq!(opt_shot.no_onscreen_text, Some(false));
}
