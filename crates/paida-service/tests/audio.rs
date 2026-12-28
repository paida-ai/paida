use base64::{Engine, engine::general_purpose::STANDARD};
use paida_core::{
    Session,
    audio::{AudioCapability, AudioMetadata, AudioOrigin, NORMALIZED_SAMPLE_RATE},
    media,
    project::uid,
};
use paida_service::{
    Access, Permission, catalogue,
    dispatch::{self, Request},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

struct Sandbox(PathBuf);
impl Sandbox {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("paida-svc-audio-{label}-{}", uid()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn full_access() -> Access {
    Access {
        write: true,
        read_media: true,
        allow_generation: true,
        allow_director: true,
        allow_copy: true,
        desktop: true,
    }
}

fn write_only() -> Access {
    Access {
        write: true,
        ..Default::default()
    }
}

fn write_and_media() -> Access {
    Access {
        write: true,
        read_media: true,
        ..Default::default()
    }
}

fn call(session: &mut Session, access: Access, tool: &str, args: Value) -> Result<Value, String> {
    dispatch::execute(session, Request::parse(access, tool, args)?)
}

fn wait_task(s: &mut Session, task_id: u64) -> Value {
    let start = Instant::now();
    loop {
        s.collect_media();
        let receipt = call(
            s,
            Access::default(),
            "task_get",
            json!({"task_id": task_id}),
        )
        .unwrap();
        let status = receipt["status"].as_str().unwrap();
        if !matches!(status, "running" | "stopping") {
            return receipt;
        }
        assert!(start.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn synth_bytes(dir: &Path, name: &str, args: &[&str]) -> Vec<u8> {
    let path = dir.join(name);
    media::capture(
        Command::new(media::binary("ffmpeg"))
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=520:duration=0.35",
            ])
            .args(args)
            .args(["-y"])
            .arg(&path),
    )
    .unwrap();
    fs::read(&path).unwrap()
}

#[test]
fn catalogue_count_and_audio_permissions_remain_unchanged() {
    let all = catalogue(full_access());
    assert_eq!(all.len(), 78);
    let ro = catalogue(Access::default());
    assert_eq!(ro.len(), 6);
    assert!(ro.iter().all(|s| s.permission == Permission::Read));
    assert_eq!(
        catalogue(Access {
            read_media: true,
            ..Default::default()
        })
        .len(),
        7
    );
    assert_eq!(catalogue(write_only()).len(), 56);
    assert_eq!(catalogue(write_and_media()).len(), 57);

    let create_spec = all.iter().find(|s| s.name == "node_create").unwrap();
    assert_eq!(create_spec.input_schema["additionalProperties"], false);
    assert_eq!(
        create_spec.input_schema["$defs"]["Type"]["enum"],
        json!(["image", "text", "video", "audio", "stage3d", "timeline"])
    );

    // Read-only cannot create/import audio; write-only cannot read audio bytes.
    assert!(
        Request::parse(
            Access::default(),
            "node_create",
            json!({"kind":"audio","position":[0.,0.]})
        )
        .is_err()
    );
    assert!(
        Request::parse(
            Access::default(),
            "media_import",
            json!({"extension":"wav","data_base64":"AAAA"})
        )
        .is_err()
    );
    assert!(Request::parse(write_only(), "media_read", json!({"node_id":1})).is_err());
    assert!(
        Request::parse(
            write_only(),
            "node_create",
            json!({"kind":"audio","position":[0.,0.],"host_path":"/etc/passwd"})
        )
        .is_err()
    );
    assert!(
        Request::parse(
            write_only(),
            "node_create",
            json!({"kind":"audio","position":[0.,0.],"capability":"speech"})
        )
        .is_err()
    );
}

#[test]
fn mcp_audio_create_metadata_import_upload_read_repeat_and_security() {
    let tmp = Sandbox::new("mcp");
    let proj_dir = tmp.0.join("project");
    let src_dir = tmp.0.join("src");
    fs::create_dir_all(&src_dir).unwrap();
    let wav_bytes = synth_bytes(&src_dir, "clip.wav", &["-ac", "1", "-c:a", "pcm_s16le"]);
    let mp3_bytes = synth_bytes(&src_dir, "second.mp3", &["-ac", "2", "-c:a", "libmp3lame"]);

    let (audio_id, second_id);
    {
        let mut s = Session::open(proj_dir.clone()).unwrap();
        let text_id = call(
            &mut s,
            write_only(),
            "node_create",
            json!({"kind":"text","position":[0.,0.],"title":"对白"}),
        )
        .unwrap()["node_id"]
            .as_u64()
            .unwrap();
        audio_id = call(
            &mut s,
            write_only(),
            "node_create",
            json!({"kind":"audio","position":[300.,0.],"inputs":[text_id]}),
        )
        .unwrap()["node_id"]
            .as_u64()
            .unwrap();

        // Audio node rejects incompatible asset_role and generation_plan.
        assert!(
            call(
                &mut s,
                write_only(),
                "node_create",
                json!({"kind":"audio","position":[0.,0.],"asset_role":"character"})
            )
            .is_err()
        );
        assert!(
            call(
                &mut s,
                full_access(),
                "generation_plan",
                json!({"node_id":audio_id,"prompt":"hello"})
            )
            .is_err()
        );

        let empty_node = call(
            &mut s,
            Access::default(),
            "node_get",
            json!({"node_id":audio_id}),
        )
        .unwrap();
        assert_eq!(empty_node["kind"], "audio");
        assert_eq!(empty_node["has_audio"], false);
        assert_eq!(empty_node["audio_available"], false);
        assert!(empty_node["audio"].is_null());
        assert_eq!(empty_node["inputs"], json!([text_id]));

        // Import wav bytes into the empty audio node.
        let task1 = call(
            &mut s,
            write_only(),
            "media_import",
            json!({"node_id":audio_id,"extension":"wav","data_base64":STANDARD.encode(&wav_bytes)}),
        )
        .unwrap()["task_id"]
            .as_u64()
            .unwrap();
        let r1 = wait_task(&mut s, task1);
        assert_eq!(r1["status"], "completed", "{r1}");
        assert_eq!(r1["node_id"], audio_id);

        // node_get and canvas_state expose audio metadata without leaking host or file paths.
        let got = call(
            &mut s,
            Access::default(),
            "node_get",
            json!({"node_id":audio_id}),
        )
        .unwrap();
        assert_eq!(got["kind"], "audio");
        assert_eq!(got["has_audio"], true);
        assert_eq!(got["audio_available"], true);
        assert_eq!(got["audio"]["sample_rate"], NORMALIZED_SAMPLE_RATE);
        assert_eq!(got["audio"]["channels"], 1);
        assert!(got["audio"]["duration_ms"].as_u64().unwrap() > 0);
        assert!(!got["audio"]["peaks"].as_array().unwrap().is_empty());
        assert!(got["audio"].get("file").is_none());
        assert!(!got.to_string().contains("paida-svc-audio-"));
        assert!(!got.to_string().contains("episodes/ep01/assets"));

        let state = call(&mut s, Access::default(), "canvas_state", json!({})).unwrap();
        let listed = state["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["node_id"] == audio_id)
            .unwrap();
        assert_eq!(listed["audio"], got["audio"]);
        assert!(!state.to_string().contains("paida-svc-audio-"));

        // Repeated audio import onto occupied node preserves original and creates a linked sibling.
        let orig_asset_id = got["audio"]["asset_id"].as_u64().unwrap();
        let task2 = call(
            &mut s,
            write_only(),
            "media_import",
            json!({"node_id":audio_id,"extension":"mp3","data_base64":STANDARD.encode(&mp3_bytes)}),
        )
        .unwrap()["task_id"]
            .as_u64()
            .unwrap();
        let r2 = wait_task(&mut s, task2);
        assert_eq!(r2["status"], "completed", "{r2}");
        second_id = r2["node_id"].as_u64().unwrap();
        assert_ne!(second_id, audio_id);
        let first_after = call(
            &mut s,
            Access::default(),
            "node_get",
            json!({"node_id":audio_id}),
        )
        .unwrap();
        assert_eq!(first_after["audio"]["asset_id"], orig_asset_id);
        let second_node = call(
            &mut s,
            Access::default(),
            "node_get",
            json!({"node_id":second_id}),
        )
        .unwrap();
        assert_eq!(second_node["audio"]["channels"], 2);
        assert_eq!(second_node["inputs"], json!([audio_id]));

        // Chunked audio upload enforces the 128 MiB cap.
        assert!(
            call(
                &mut s,
                write_only(),
                "media_upload",
                json!({"transfer":{"step":"begin","extension":"wav","total_bytes":paida_core::audio::MAX_AUDIO_INPUT_BYTES + 1}})
            )
            .is_err()
        );

        // Authorized chunked media_upload for audio works end-to-end.
        let begin = call(
            &mut s,
            write_only(),
            "media_upload",
            json!({"transfer":{"step":"begin","extension":"wav","total_bytes":wav_bytes.len()}}),
        )
        .unwrap();
        let upload_id = begin["upload_id"].as_u64().unwrap();
        call(
            &mut s,
            write_only(),
            "media_upload",
            json!({"transfer":{"step":"part","upload_id":upload_id,"offset":0,"data_base64":STANDARD.encode(&wav_bytes)}}),
        )
        .unwrap();
        let finish_task = call(
            &mut s,
            write_only(),
            "media_upload",
            json!({"transfer":{"step":"finish","upload_id":upload_id}}),
        )
        .unwrap()["task_id"]
            .as_u64()
            .unwrap();
        let rf = wait_task(&mut s, finish_task);
        assert_eq!(rf["status"], "completed", "{rf}");

        // Reject invalid playlist bytes via media_import without creating a node.
        let before_nodes = s.board.nodes.len();
        let bad_task = call(
            &mut s,
            write_only(),
            "media_import",
            json!({"extension":"wav","data_base64":STANDARD.encode(b"#EXTM3U\n/etc/passwd")}),
        )
        .unwrap()["task_id"]
            .as_u64()
            .unwrap();
        let rb = wait_task(&mut s, bad_task);
        assert_eq!(rb["status"], "failed");
        assert_eq!(s.board.nodes.len(), before_nodes);

        // Authorized media_read returns normalized portable WAV bytes in chunks.
        let mut all_bytes = Vec::new();
        let mut offset = 0u64;
        loop {
            let chunk = call(
                &mut s,
                write_and_media(),
                "media_read",
                json!({"node_id":second_id,"asset":"original","offset":offset,"count":4096}),
            )
            .unwrap();
            assert_eq!(chunk["extension"], "wav");
            all_bytes.extend(
                STANDARD
                    .decode(chunk["data_base64"].as_str().unwrap())
                    .unwrap(),
            );
            if chunk["eof"] == true {
                break;
            }
            offset = chunk["next_offset"].as_u64().unwrap();
        }
        assert_eq!(&all_bytes[0..4], b"RIFF");
        assert_eq!(&all_bytes[8..12], b"WAVE");

        // Non-audio asset views fail cleanly on audio nodes.
        for asset in ["poster", "preview", "mask", "source"] {
            assert!(
                call(
                    &mut s,
                    write_and_media(),
                    "media_read",
                    json!({"node_id":audio_id,"asset":asset})
                )
                .is_err()
            );
        }

        // Metadata update keeps audio intact and undoable.
        call(
            &mut s,
            write_only(),
            "node_update",
            json!({"node_id":audio_id,"title":"开场配音","prompt":"轻声"}),
        )
        .unwrap();
        assert_eq!(
            call(
                &mut s,
                Access::default(),
                "node_get",
                json!({"node_id":audio_id})
            )
            .unwrap()["audio"]["asset_id"],
            orig_asset_id
        );
        // Publish audio with explicit capability + provenance metadata and verify node_get exposes it.
        let gen_res = s
            .publish_generated_audio_bytes(
                None,
                "wav",
                &wav_bytes,
                AudioMetadata {
                    capability: Some(AudioCapability::SoundEffect),
                    prompt: Some("rain hit".into()),
                    generation: Some(AudioOrigin {
                        service_id: "svc-sfx".into(),
                        model: Some("sfx-v1".into()),
                        capability: AudioCapability::SoundEffect,
                        references: vec![text_id],
                        seed: Some(42),
                    }),
                },
                &[text_id],
                false,
                &std::sync::atomic::AtomicBool::new(false),
            )
            .unwrap();
        let gen_node = call(
            &mut s,
            Access::default(),
            "node_get",
            json!({"node_id": gen_res.node_id}),
        )
        .unwrap();
        assert_eq!(gen_node["audio"]["capability"], "sound_effect");
        assert_eq!(gen_node["audio"]["prompt"], "rain hit");
        assert_eq!(gen_node["audio"]["generation"]["service_id"], "svc-sfx");
        assert_eq!(gen_node["audio"]["generation"]["seed"], 42);
        assert!(gen_node["audio"].get("file").is_none());
        call(&mut s, write_only(), "project_save", json!({})).unwrap();
    }

    // Reopen and verify media_read rejects symlinked audio file.
    let mut reopened = Session::open(proj_dir.clone()).unwrap();
    assert!(
        call(
            &mut reopened,
            write_and_media(),
            "media_read",
            json!({"node_id":audio_id})
        )
        .is_ok()
    );
    assert!(
        call(
            &mut reopened,
            Access::default(),
            "node_get",
            json!({"node_id":second_id})
        )
        .unwrap()["audio_available"]
            == true
    );
    #[cfg(unix)]
    {
        let rel = reopened
            .node(audio_id)
            .unwrap()
            .audio
            .as_ref()
            .unwrap()
            .file
            .clone();
        let real = proj_dir.join(&rel);
        let moved = tmp.0.join("external.wav");
        fs::rename(&real, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &real).unwrap();
        assert!(
            call(
                &mut reopened,
                write_and_media(),
                "media_read",
                json!({"node_id":audio_id})
            )
            .is_err()
        );
        assert_eq!(
            call(
                &mut reopened,
                Access::default(),
                "node_get",
                json!({"node_id":audio_id})
            )
            .unwrap()["audio_available"],
            false
        );
    }
}
