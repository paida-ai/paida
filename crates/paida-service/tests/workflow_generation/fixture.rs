use super::media::{call, full_access, wait_task};
use base64::{Engine, engine::general_purpose::STANDARD};
use paida_core::{
    Session,
    generation::{
        Capability, Catalogue, Dimensions, Driver, ModelEntry, ModelModality, Profile, Settings,
        WorkflowPreset,
    },
    media,
};
use serde_json::json;
use std::{fs, path::Path, process::Command};

fn fixture() -> WorkflowPreset {
    serde_json::from_value(json!({
        "model_id":"camera","variant_id":"dual","version":2,"enabled":true,"default":true,
        "label":"全能参考","capability":"reference_to_video",
        "fps":24,"timing":"h3","durations":[5,8,10],"audio":"always_on",
        "dimensions":{"width":768,"height":448},
        "parameters":[
            {"key":"seed","label":"种子","default":"random","placement":"more"},
            {"key":"seconds","label":"时长","default":5,"placement":"common"},
            {"key":"steps","label":"基础步数","default":8,"placement":"fixed"},
            {"key":"weight","label":"权重","default":0.8,"placement":"fixed","min":0,"max":1,"step":0.1}
        ],
        "slots":[
            {"kind":"image","target":"1.image","required":false,"optional_inputs":["9.ref_images.ref_image_0"]},
            {"kind":"video","target":"2.video","required":false,"optional_inputs":["9.ref_videos.ref_video_0"]},
            {"kind":"audio","target":"3.audio","required":false,"optional_inputs":["9.ref_audios.ref_audio_0"]}
        ],
        "workflow":{
            "graph":{
                "1":{"class_type":"LoadImage","inputs":{"image":"do_not_send.png"}},
                "2":{"class_type":"VHS_LoadVideo","inputs":{"video":"do_not_send.mp4"}},
                "3":{"class_type":"LoadAudio","inputs":{"audio":"do_not_send.wav"}},
                "9":{"class_type":"MiniMaxH3ReferenceToVideo","inputs":{
                    "prompt":"placeholder","width":768,"height":448,"length":124,
                    "ref_images.ref_image_0":["1",0],"ref_videos.ref_video_0":["2",0],
                    "ref_audios.ref_audio_0":["3",0]}},
                "11":{"class_type":"Sampler","inputs":{"positive":["9",0],"steps":8,"seed":12,"weight":0.6}},
                "12":{"class_type":"VHS_VideoCombine","inputs":{"images":["11",0],"audio":["11",1],"frame_rate":24}}
            },
            "output_node":"12",
            "bindings":{"prompt":["9.prompt"],"frames":["9.length"],"steps":["11.steps"],
                "weight":["11.weight"],"seed":["11.seed"]}
        }
    })).unwrap()
}

pub fn catalogue(base: &str) -> Catalogue {
    let mut model = ModelEntry::new("camera".into(), ModelModality::Video);
    model.capabilities = vec![Capability::ReferenceToVideo];
    let mut profile = Profile::new(Driver::Comfyui, "studio-test".into());
    profile.name = "Studio".into();
    profile.base_url = format!("{base}/api");
    profile.models = vec![model];
    profile.poll_ms = 100;
    profile.workflows = vec![fixture()];
    profile.sync_capabilities_from_models();
    Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults: Default::default(),
    })
    .unwrap()
}

pub fn tela(base: &str) -> Profile {
    let mut profile = Profile::new(Driver::Tela, "local-tela".into());
    profile.name = "Local H3".into();
    profile.base_url = base.into();
    // Legacy device defaults must not override an explicit model/shot choice.
    profile.size = Some(Dimensions {
        width: 640,
        height: 384,
    });
    profile.seconds = Some(2);
    let mut entry = ModelEntry::new("movie".into(), ModelModality::Video);
    entry.enable_tela_h3();
    profile.models = vec![entry];
    profile.poll_ms = 100;
    profile.sync_capabilities_from_models();
    profile
}

pub fn track(dir: &Path, video: bool) -> Vec<u8> {
    let file = dir.join(if video { "source.mp4" } else { "sound.wav" });
    let mut cmd = Command::new(media::binary("ffmpeg"));
    cmd.args([
        "-nostdin",
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=44100:duration=2.25",
    ]);
    if video {
        cmd.args([
            "-f",
            "lavfi",
            "-i",
            "color=c=green:s=256x160:r=30:d=2.25",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ]);
    } else {
        cmd.args(["-c:a", "pcm_s16le"]);
    }
    let result = media::capture(cmd.arg(&file)).unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    fs::read(file).unwrap()
}

pub fn import(s: &mut Session, bytes: &[u8], ext: &str) -> u64 {
    let r = call(
        s,
        full_access(),
        "media_import",
        json!({
            "extension":ext,"data_base64":STANDARD.encode(bytes)
        }),
    )
    .unwrap();
    let receipt = wait_task(s, r["task_id"].as_u64().unwrap());
    assert_eq!(receipt["status"], "completed", "{receipt}");
    receipt["node_id"].as_u64().unwrap()
}
