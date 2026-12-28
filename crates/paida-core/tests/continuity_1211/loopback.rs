//! Loopback Tela H3 wire verification, `#16` motion-guidance default,
//! cross-canvas publish/copy, and mid-flight tamper protection.
use super::*;

#[test]
fn tela_loopback_anchored_ref_motion_guidance_default_cross_canvas_publish_and_copy() {
    isolated(|dir| {
        let mut s = Session::create_project(dir, ProjectKind::Drama).unwrap();
        let (_rel_mp4, returned_mp4) = make_tiny_mp4(&s.root, "server-output.mp4");

        // Start single-shot loopback Tela server capturing exact wire JSON.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let captured: Arc<Mutex<Vec<(String, Value)>>> = Arc::new(Mutex::new(Vec::new()));
        let cap_clone = captured.clone();
        let mp4_clone = returned_mp4.clone();
        let server = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let (path, body) = read_http_json(&mut stream);
                cap_clone.lock().unwrap().push((path, body));
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    mp4_clone.len()
                );
                stream.write_all(header.as_bytes()).unwrap();
                stream.write_all(&mp4_clone).unwrap();
            }
        });

        // Episode 1 (canvas 0): Character + Prop assets + ContinuityPack.
        let hero = add_image_node(
            &mut s,
            "助理",
            AssetRole::Character,
            "hero-ep1.png",
            [180, 80, 60, 255],
        );
        let prop = add_image_node(
            &mut s,
            "蓝色文件夹",
            AssetRole::Prop,
            "folder-ep1.png",
            [210, 220, 240, 255],
        );
        let pack = s
            .continuity_pack_create(ContinuityPackCreate {
                name: "桌面递文件锁定包".into(),
                character_node_ids: vec![hero],
                prop_node_ids: vec![prop],
                style_constraints: vec!["冷白窗光".into()],
                negative_prompt: Some("floating folder".into()),
                no_onscreen_text: Some(true),
                ..Default::default()
            })
            .unwrap();

        // Episode 2 (canvas 1): Shot with local first/last anchors + 3D guide video,
        // referencing Episode 1's ContinuityPack across canvases!
        let ep2 = s.create_canvas("第二集").unwrap();
        let first = add_image_node(
            &mut s,
            "起幅01",
            AssetRole::Plain,
            "first01.png",
            [50, 90, 120, 255],
        );
        let last = add_image_node(
            &mut s,
            "收幅02",
            AssetRole::Plain,
            "last02.png",
            [120, 90, 50, 255],
        );
        let guide_vid = s.create(Kind::Video, [0., 220.], "3D动作预演", "").unwrap();
        let (guide_rel, _) = make_tiny_mp4(&s.root, "guide3d.mp4");
        let guide_clip = media::inspect_video(&s.root, guide_rel, uid()).unwrap();
        assert!(s.board.receive(guide_vid, guide_clip));

        let shot = s
            .create(Kind::Video, [340., 0.], "桌面递文件补拍", "")
            .unwrap();
        s.link(first, shot, true).unwrap();
        s.link(last, shot, true).unwrap();
        s.link(guide_vid, shot, true).unwrap();

        let prompt = format!(
            "@图片[{hero}] 沿 @视频[{guide_vid}] 递出 @图片[{prop}]，从 @图片[{first}] 衔接到 @图片[{last}]"
        );
        s.edit_text(shot, None, Some(prompt.clone())).unwrap();
        s.services = tela_catalogue(&format!("http://{addr}"), Some(2.0));

        // Notice motion_guidance is None -> #16 memo defaults Tela H3 to Balanced (0.23mp)!
        let opts = Options {
            continuity_pack_id: Some(pack.id),
            references: Some(vec![]),
            first_frame_id: Some(first),
            last_frame_id: Some(last),
            video_reference_ids: vec![guide_vid],
            video_mode: Some(VideoMode::Reference),
            anchor_strength: Some(AnchorStrength::Balanced),
            generate_audio: Some(false),
            seconds: Some(2),
            ..Default::default()
        };
        let est = s
            .generation_plan(shot, Kind::Video, &prompt, opts.clone())
            .unwrap();
        assert_eq!(est.capability, Capability::ReferenceToVideo);
        assert_eq!(est.reference_ids, vec![hero, prop]);
        assert_eq!(est.pack_asset_ids, vec![hero, prop]);
        assert_eq!(est.first_frame_id, Some(first));
        assert_eq!(est.last_frame_id, Some(last));
        assert_eq!(est.motion_guidance, Some(MotionGuidance::Balanced));
        assert!(est.cfg_active);
        assert!(
            est.wire_prompt
                .contains("<Picture 1> 沿 <Video 1> 递出 <Picture 2>，从 <Picture 3> 衔接到 <Picture 4>")
        );

        // Async generation_probe must produce an identical Estimate across canvases.
        let probed = s.generation_probe(shot, Kind::Video, &prompt, opts.clone())().unwrap();
        assert_eq!(probed.input_fingerprint, est.input_fingerprint);
        assert_eq!(probed.pack_asset_ids, est.pack_asset_ids);

        // Submit reviewed generation and wait for cross-canvas publish_generation!
        let task = s
            .generate_reviewed(
                shot,
                Kind::Video,
                &prompt,
                opts,
                Some(&est.input_fingerprint),
            )
            .unwrap();
        let receipt = wait_task(&mut s, task);
        assert_eq!(receipt.status, "completed", "msg: {}", receipt.message);
        server.join().unwrap();

        // Verify exact Tela v0.6.1 wire payload.
        let log = captured.lock().unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].0, "/v1/videos");
        let body = &log[0].1;
        assert!(
            body.get("negative_prompt").is_none(),
            "must NEVER send negative_prompt to Tela"
        );
        assert!(body["prompt_neg"].as_str().unwrap().contains("floating folder"));
        assert_eq!(body["cfg"], json!(2.0));
        assert_eq!(body["keyframe_until"], json!(0.72));
        assert!(
            body["first_frame"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
        assert!(
            body["last_frame"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
        let refs = body["refs"].as_array().unwrap();
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0]["size"], json!("match"));
        assert_eq!(refs[1]["size"], json!("match"));
        let vids = body["videos"].as_array().unwrap();
        assert_eq!(vids.len(), 1);
        assert_eq!(vids[0]["size"], json!("0.23mp"));

        // Verify Origin.continuity provenance is immutable even after updating pack.
        let clip = s.node(shot).unwrap().roll.main().unwrap().clone();
        let origin = clip.generation.as_ref().unwrap();
        let cont = origin.continuity.as_deref().unwrap();
        assert_eq!(cont.pack_id, Some(pack.id));
        assert_eq!(cont.pack_name.as_deref(), Some("桌面递文件锁定包"));
        assert_eq!(cont.pack_asset_ids, vec![hero, prop]);
        assert_eq!(cont.first_frame_id, Some(first));
        assert_eq!(cont.last_frame_id, Some(last));
        assert_eq!(cont.anchor_strength, Some(AnchorStrength::Balanced));
        assert_eq!(cont.motion_guidance, Some(MotionGuidance::Balanced));
        let draft = s.node(shot).unwrap().shot.as_deref().unwrap();
        assert_eq!(draft.continuity_pack_id, Some(pack.id));
        assert_eq!(draft.keyframes, Some((Some(first), Some(last))));

        s.continuity_pack_update(ContinuityPackUpdate {
            pack_id: pack.id,
            name: Some("改名后的锁定包".into()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            s.node(shot)
                .unwrap()
                .roll
                .main()
                .unwrap()
                .generation
                .as_ref()
                .unwrap()
                .continuity
                .as_deref()
                .unwrap()
                .pack_name
                .as_deref(),
            Some("桌面递文件锁定包")
        );

        // Cross-canvas copy from Episode 2 -> Episode 3 succeeds without duplicating
        // Episode 1's Character/Prop cards and preserves continuity_pack_id!
        let ep3 = s.create_canvas("第三集").unwrap();
        s.switch_canvas(ep2).unwrap();
        let copied = s.copy_to_canvas(&[shot], ep3, true, None).unwrap();
        assert!(!copied.included_upstream.contains(&hero));
        assert!(!copied.included_upstream.contains(&prop));
        assert!(copied.included_upstream.contains(&first));
        assert!(copied.included_upstream.contains(&last));
        s.switch_canvas(ep3).unwrap();
        let copied_shot = s.node(copied.node_map[&shot]).unwrap();
        assert_eq!(
            copied_shot.shot.as_deref().unwrap().continuity_pack_id,
            Some(pack.id)
        );
        assert_eq!(
            copied_shot
                .roll
                .main()
                .unwrap()
                .generation
                .as_ref()
                .unwrap()
                .continuity
                .as_deref()
                .unwrap()
                .pack_asset_ids,
            vec![hero, prop]
        );
    });
}

#[test]
fn cross_canvas_pack_asset_tamper_mid_flight_rejects_publish_and_shot_settings_roundtrip() {
    isolated(|dir| {
        let mut s = Session::create_project(dir, ProjectKind::Drama).unwrap();
        let (_rel_mp4, returned_mp4) = make_tiny_mp4(&s.root, "tamper-out.mp4");

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let server = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let _ = read_http_json(&mut stream);
                // Hold response until main thread overwrites Episode 1's asset image.
                let _ = rx.recv_timeout(Duration::from_secs(5));
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    returned_mp4.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&returned_mp4);
            }
        });

        let hero = add_image_node(
            &mut s,
            "角色甲",
            AssetRole::Character,
            "tamper-hero.png",
            [200, 100, 100, 255],
        );
        let pack = s
            .continuity_pack_create(ContinuityPackCreate {
                name: "防篡改锁定包".into(),
                character_node_ids: vec![hero],
                ..Default::default()
            })
            .unwrap();
        let _ep2 = s.create_canvas("第二集").unwrap();
        let shot = s.create(Kind::Video, [0., 0.], "镜头", "动作").unwrap();
        s.services = tela_catalogue(&format!("http://{addr}"), None);
        let opts = Options {
            continuity_pack_id: Some(pack.id),
            references: Some(vec![]),
            video_mode: Some(VideoMode::Reference),
            generate_audio: Some(false),
            seconds: Some(2),
            ..Default::default()
        };
        let est = s
            .generation_plan(shot, Kind::Video, "动作", opts.clone())
            .unwrap();
        let task = s
            .generate_reviewed(shot, Kind::Video, "动作", opts, Some(&est.input_fingerprint))
            .unwrap();
        // Tamper with Episode 1's character PNG bytes while Episode 2's job is in flight!
        write_png(&s.root, "tamper-hero.png", [10, 240, 10, 255]);
        let _ = tx.send(());
        let receipt = wait_task(&mut s, task);
        assert_eq!(receipt.status, "failed");
        assert!(
            receipt.message.contains("原图或参考已改变"),
            "unexpected msg: {}",
            receipt.message
        );
        assert!(s.node(shot).unwrap().roll.is_empty());
        server.join().unwrap();

        // ShotSettings with Reference + keyframes + continuity fields round-trips cleanly.
        let draft = ShotSettings {
            video_mode: VideoMode::Reference,
            keyframes: Some((Some(hero), None)),
            continuity_pack_id: Some(pack.id),
            anchor_strength: Some(AnchorStrength::Loose),
            motion_guidance: Some(MotionGuidance::SemanticOnly),
            negative_prompt: Some("watermark".into()),
            no_onscreen_text: Some(true),
            shot_scale: Some("特写".into()),
            ..Default::default()
        };
        draft.validate(Kind::Video).unwrap();
        let raw = serde_json::to_string(&draft).unwrap();
        let decoded: ShotSettings = serde_json::from_str(&raw).unwrap();
        assert_eq!(decoded, draft);
    });
}

#[test]
fn non_motion_guidance_model_keeps_none_and_rejects_explicit_motion_guidance() {
    let tmp = Temp::new();
    let mut s = Session::create_project(&tmp.0, ProjectKind::Drama).unwrap();
    let f1 = add_image_node(
        &mut s,
        "参考",
        AssetRole::Plain,
        "comfy-ref.png",
        [120, 120, 120, 255],
    );
    let vid = s.create(Kind::Video, [200., 0.], "视频", "推进").unwrap();
    s.link(f1, vid, true).unwrap();

    // Non-routed legacy Tela/Plugin/OpenAI: supports_motion_guidance == false.
    let mut profile = Profile::new(Driver::Tela, "legacy-video".into());
    profile.name = "Legacy Video".into();
    profile.base_url = "http://127.0.0.1:1".into();
    profile.model = "legacy-v1".into();
    profile.capabilities = vec![Capability::ImageToVideo];
    s.services = Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults: [(Capability::ImageToVideo, "legacy-video".into())].into(),
    })
    .unwrap();

    // Omitted motion_guidance stays None on unsupported model.
    let ok = s
        .generation_plan(
            vid,
            Kind::Video,
            "推进",
            Options {
                references: Some(vec![f1]),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(ok.motion_guidance, None);

    // Explicitly passing motion_guidance on unsupported model must be rejected honestly.
    let err = s
        .generation_plan(
            vid,
            Kind::Video,
            "推进",
            Options {
                references: Some(vec![f1]),
                motion_guidance: Some(MotionGuidance::SemanticOnly),
                ..Default::default()
            },
        )
        .unwrap_err();
    assert!(err.contains("动作视频引导"), "unexpected err: {err}");
}

#[test]
fn creation_request_prepare_defaults_motion_guidance_when_model_and_profile_model_are_unset() {
    let tmp = Temp::new();
    let (_, guide_bytes) = make_tiny_mp4(&tmp.0, "standalone-guide.mp4");
    let mut entry = ModelEntry::new("h3-multi-default".into(), ModelModality::Video);
    entry.enable_tela_h3();
    let mut profile = Profile::new(Driver::Tela, "tela-multi".into());
    profile.name = "Tela Multi".into();
    profile.base_url = "http://127.0.0.1:1".into();
    profile.model = String::new(); // Multi-model profile with empty legacy profile.model!
    profile.models = vec![entry];
    profile.sync_capabilities_from_models();

    let req = paida_core::render::CreationRequest {
        capability: Capability::ReferenceToVideo,
        prompt: "沿参考动作走近".into(),
        model: None, // Direct caller (e.g. standalone creation) omitting model
        aspect_ratio: None,
        resolution: None,
        generate_audio: Some(false),
        size: None,
        seconds: Some(2),
        seed: None,
        negative_prompt: None,
        anchor_strength: None,
        motion_guidance: None,
        performance_mode: None,
        lip_sync_window: None,
    };
    let prepared = req
        .prepare(
            &profile,
            0,
            paida_core::render::CreationMedia {
                videos: vec![guide_bytes],
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        prepared.request.motion_guidance,
        Some(MotionGuidance::Balanced)
    );
    assert_eq!(
        prepared.extras.motion_guidance,
        Some(MotionGuidance::Balanced)
    );
    assert_eq!(
        prepared.workflow.as_ref().unwrap().motion_guidance,
        Some(MotionGuidance::Balanced)
    );
}
