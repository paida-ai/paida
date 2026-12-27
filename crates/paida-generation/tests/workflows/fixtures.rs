use paida_generation::*;
use serde_json::{Value, json};

pub fn profile(wf: WorkflowPreset) -> Profile {
    let mut model = ModelEntry::new(
        wf.model_id.clone(),
        if wf.capability.image() {
            ModelModality::Image
        } else {
            ModelModality::Video
        },
    );
    model.capabilities = vec![wf.capability];
    let mut p = Profile::new(Driver::Comfyui, "studio-local".into());
    p.name = "Test studio".into();
    p.poll_ms = 50;
    p.timeout_seconds = 10;
    p.models = vec![model];
    p.workflows = vec![wf];
    p.sync_capabilities_from_models();
    p
}

pub fn multi() -> WorkflowPreset {
    serde_json::from_value(json!({
        "model_id":"h3","variant_id":"dual","label":"双采","version":1,
        "capability":"reference_to_video","enabled":true,"default":true,
        "timing":"h3","fps":24,"audio":"always_on","durations":[5,8,10,14],
        "slots":[
            {"kind":"image","target":"90.image","required":false,"optional_inputs":["6.ref_images.ref_image_0"]},
            {"kind":"image","target":"19.image","required":false,"optional_inputs":["6.ref_images.ref_image_1"]},
            {"kind":"video","target":"18.video","required":false,"optional_inputs":["6.ref_videos.ref_video_0"]},
            {"kind":"audio","target":"11.audio","required":false,"optional_inputs":["6.ref_audios.ref_audio_0"]}
        ],
        "formats":[
            {"ratio":"16:9","resolution":"720P","width":1280,"height":736},
            {"ratio":"9:16","resolution":"720P","width":736,"height":1280},
            {"ratio":"16:9","resolution":"480P","width":864,"height":480}
        ],
        "parameters":[
            {"key":"seconds","label":"时长","placement":"common","default":5},
            {"key":"resolution","label":"分辨率","placement":"common","default":"720P"},
            {"key":"aspect_ratio","label":"画幅比例","placement":"common","default":"16:9"},
            {"key":"seed","label":"种子","placement":"more","default":"random"},
            {"key":"steps","label":"步数","placement":"fixed","default":8,"min":7,"max":32,"step":1},
            {"key":"strength","label":"强度","placement":"more","default":0.6,"min":0.0,"max":1.0,"step":0.1},
            {"key":"quality","label":"画质","placement":"common","default":"fast","choices":["fast","full"]}
        ],
        "workflow":{
            "output_node":"99",
            "bindings":{
                "prompt":["4.value"],"width":["6.width"],"height":["6.height"],
                "frames":["6.length"],"seed":["8.seed"],"steps":["7.steps"],
                "strength":["8.strength"],"quality":["8.quality"]
            },
            "graph":{
                "1":{"class_type":"UNETLoader","inputs":{"unet_name":"special-v3.safetensors"}},
                "4":{"class_type":"PrimitiveStringMultiline","inputs":{"value":"ignored sample"}},
                "6":{"class_type":"MiniMaxH3ReferenceToVideo","inputs":{
                    "prompt":["4",0],"width":768,"height":448,"length":124,
                    "ref_images.ref_image_0":["90",0],"ref_images.ref_image_1":["19",0],
                    "ref_videos.ref_video_0":["18",0],"ref_audios.ref_audio_0":["11",0]
                }},
                "7":{"class_type":"BasicScheduler","inputs":{"model":["1",0],"steps":2}},
                "8":{"class_type":"SelfLiftAvatarH3Sampler","inputs":{
                    "positive":["6",0],"sigmas":["7",0],"strength":1.0,"seed":42,"quality":"full"
                }},
                "90":{"class_type":"LoadImage","inputs":{"image":"sample1.png"}},
                "19":{"class_type":"LoadImage","inputs":{"image":"sample2.png"}},
                "18":{"class_type":"VHS_LoadVideo","inputs":{"video":"unused.mp4"}},
                "11":{"class_type":"LoadAudio","inputs":{"audio":"unused.wav"}},
                "99":{"class_type":"VHS_VideoCombine","inputs":{"images":["8",0],"audio":["8",1],"frame_rate":24}},
                "101":{"class_type":"PreviewImage","inputs":{"images":["8",0]}},
                "102":{"class_type":"RandomNoise","inputs":{"noise_seed":0}}
            }
        }
    })).unwrap()
}

pub fn anchors() -> WorkflowPreset {
    serde_json::from_value(json!({
        "model_id":"h3","variant_id":"anchors","label":"首尾帧","enabled":true,
        "capability":"first_last_frame","frames":124,"fps":24,"durations":[5],
        "slots":[{"kind":"first","target":"4.image"},{"kind":"last","target":"2.image"}],
        "workflow":{
            "output_node":"7",
            "bindings":{"prompt":["1.prompt"],"last_index":["5.frame_idx"],"seed":["6.seed"]},
            "graph":{
                "1":{"class_type":"MiniMaxH3ReferenceToVideo","inputs":{"prompt":"","length":124}},
                "2":{"class_type":"LoadImage","inputs":{"image":""}},
                "3":{"class_type":"MiniMaxH3AddGuide","inputs":{"positive":["1",0],"image":["4",0],"frame_idx":0}},
                "4":{"class_type":"LoadImage","inputs":{"image":""}},
                "5":{"class_type":"MiniMaxH3AddGuide","inputs":{"positive":["3",0],"image":["2",0],"frame_idx":63}},
                "6":{"class_type":"KSampler","inputs":{"seed":0,"positive":["5",0]}},
                "7":{"class_type":"SaveVideo","inputs":{"video":["6",0]}}
            }
        }
    })).unwrap()
}

pub fn single() -> WorkflowPreset {
    let mut p = WorkflowPreset::import(json!({
        "1":{"class_type":"CLIPTextEncode","inputs":{"text":"private sample"}},
        "2":{"class_type":"KSampler","inputs":{"positive":["1",0],"seed":9,"steps":8}},
        "3":{"class_type":"SaveImage","inputs":{"images":["2",0],"filename_prefix":"local/path"}}
    }), "z-image", Capability::Image).unwrap();
    p.enabled = true;
    p
}

pub fn plain_input(capability: Capability) -> Input {
    Input {
        capability,
        prompt: "shot {{untrusted}}".into(),
        dimensions: None,
        seconds: None,
        seed: Some(31),
        images: vec![],
        mask: None,
    }
}

pub fn node<'a>(wf: &'a mut WorkflowPreset, id: &str) -> &'a mut Value {
    &mut wf.workflow.as_mut().unwrap().graph[id]["inputs"]
}

pub fn png() -> Vec<u8> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=").unwrap()
}

pub fn wav() -> Vec<u8> {
    let mut v = b"RIFF".to_vec();
    v.extend(40u32.to_le_bytes());
    v.extend(b"WAVEfmt ");
    v.extend(16u32.to_le_bytes());
    v.extend([1, 0, 1, 0]);
    v.extend(24_000u32.to_le_bytes());
    v.extend(48_000u32.to_le_bytes());
    v.extend([2, 0, 16, 0]);
    v.extend(b"data");
    v.extend(4u32.to_le_bytes());
    v.extend([2, 0, 1, 0]);
    v
}

fn atom(kind: &[u8; 4], data: Vec<u8>) -> Vec<u8> {
    let mut block = ((data.len() + 8) as u32).to_be_bytes().to_vec();
    block.extend(kind);
    block.extend(data);
    block
}

/// Minimal structural fixture. This exercises container validation, not a codec.
pub fn mp4(fps: u32, seconds: u32, extra_track: bool) -> Vec<u8> {
    let n = fps * seconds;
    let mut stts = vec![0; 4];
    stts.extend(1u32.to_be_bytes());
    stts.extend(n.to_be_bytes());
    stts.extend(1u32.to_be_bytes());
    let mut stsz = vec![0; 4];
    stsz.extend(1u32.to_be_bytes());
    stsz.extend(n.to_be_bytes());
    let mut stsd = vec![0; 4];
    stsd.extend(1u32.to_be_bytes());
    let mut sample = vec![0; 24];
    sample.extend([0, 64, 0, 64]);
    stsd.extend(atom(b"avc1", sample));
    let mut mdhd = vec![0; 12];
    mdhd.extend(fps.to_be_bytes());
    mdhd.extend(n.to_be_bytes());
    let mut hdlr = vec![0; 8];
    hdlr.extend(b"vide");
    let table = [
        atom(b"stts", stts),
        atom(b"stsd", stsd),
        atom(b"stsz", stsz),
    ]
    .concat();
    let minf = atom(b"minf", atom(b"stbl", table));
    let mdia = atom(
        b"mdia",
        [atom(b"hdlr", hdlr), atom(b"mdhd", mdhd), minf].concat(),
    );
    let mut tracks = atom(b"trak", mdia);
    if extra_track {
        tracks.extend(atom(b"trak", vec![]));
    }
    [
        atom(b"ftyp", b"isom0000".to_vec()),
        atom(b"moov", tracks),
        atom(b"mdat", vec![1; n as usize]),
    ]
    .concat()
}
