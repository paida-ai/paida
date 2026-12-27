use super::*;
use paida_generation::WorkflowPreset;
use serde_json::json;

pub(super) fn video(cap: Capability) -> WorkflowPreset {
    let mut data = json!({
        "model_id":"h3", "variant_id":"anchor",
        "label":"H3 首帧", "version":1,"enabled":true,"default":true,
        "capability":"image_to_video",
        "timing":"h3","durations":[5,8,10],"fps":24,
        "dimensions":{"width":768,"height":448},
        "audio":"always_on",
        "slots":[{"kind":"first","target":"10.image"}],
        "parameters":[
            {"key":"seconds","label":"目标时长","default":5,"placement":"common"},
            {"key":"steps","label":"基础步数","default":8,"min":4,"max":12,"step":1,"placement":"fixed"},
            {"key":"seed","label":"种子","default":"random","placement":"more"},
            {"key":"strength","label":"引导强度","default":0.9,"min":0.1,"max":1,"step":0.1,"placement":"more"}
        ],
        "workflow":{
            "output_node":"40",
            "graph":{
                "1":{"class_type":"PrimitiveString","inputs":{"value":"prompt"}},
                "10":{"class_type":"LoadImage","inputs":{"image":""}},
                "20":{"class_type":"MiniMaxH3ImageToVideo","inputs":{
                    "first_frame":["10",0],"positive":["1",0],"length":124,"width":768,"height":448
                }},
                "30":{"class_type":"KSampler","inputs":{"latent":["20",0],"seed":7,"steps":8,"strength":0.9}},
                "40":{"class_type":"SaveVideo","inputs":{"video":["30",0]}}
            },
            "bindings":{"prompt":["1.value"],"frames":["20.length"],"steps":["30.steps"],
                "seed":["30.seed"],"strength":["30.strength"]}
        }
    });
    if cap == Capability::FirstLastFrame {
        data["capability"] = json!("first_last_frame");
        data["variant_id"] = json!("anchors");
        data["label"] = json!("H3 首尾帧");
        data["slots"]
            .as_array_mut()
            .unwrap()
            .push(json!({"kind":"last","target":"11.image"}));
        data["workflow"]["graph"]["11"] = json!({"class_type":"LoadImage","inputs":{"image":""}});
        data["workflow"]["graph"]["20"]["inputs"]["last_frame"] = json!(["11", 0]);
    } else if cap == Capability::ReferenceToVideo {
        data["capability"] = json!("reference_to_video");
        data["variant_id"] = json!("reference");
        data["label"] = json!("SelfLift 双采");
        data["slots"] = json!([
            {"kind":"image","target":"10.image","required":false,"optional_inputs":["20.ref_images.ref_image_0"]},
            {"kind":"image","target":"11.image","required":false,"optional_inputs":["20.ref_images.ref_image_1"]},
            {"kind":"video","target":"12.video","required":false,"optional_inputs":["20.ref_videos.ref_video_0"]},
            {"kind":"audio","target":"13.audio","required":false,"optional_inputs":["20.ref_audios.ref_audio_0"]}
        ]);
        let graph = &mut data["workflow"]["graph"];
        graph["11"] = json!({"class_type":"LoadImage","inputs":{"image":""}});
        graph["12"] = json!({"class_type":"LoadVideo","inputs":{"video":""}});
        graph["13"] = json!({"class_type":"LoadAudio","inputs":{"audio":""}});
        graph["20"] = json!({"class_type":"MiniMaxH3ReferenceToVideo","inputs":{
            "positive":["1",0],"length":124,"width":768,"height":448,
            "ref_images.ref_image_0":["10",0],"ref_images.ref_image_1":["11",0],
            "ref_videos.ref_video_0":["12",0],"ref_audios.ref_audio_0":["13",0]
        }});
    }
    let f: WorkflowPreset = serde_json::from_value(data).unwrap();
    f.validate().unwrap();
    f
}

fn image() -> WorkflowPreset {
    let data = json!({
        "model_id":"z","variant_id":"photo","label":"Z-Image",
        "version":1,"enabled":true,"default":true,
        "capability":"image",
        "formats":[
            {"ratio":"16:9","resolution":"480P","width":864,"height":480},
            {"ratio":"9:16","resolution":"480P","width":480,"height":864}
        ],
        "workflow":{
            "output_node":"4",
            "graph":{
                "1":{"class_type":"CLIPTextEncode","inputs":{"text":""}},
                "2":{"class_type":"EmptyLatentImage","inputs":{"width":864,"height":480}},
                "3":{"class_type":"KSampler","inputs":{"positive":["1",0],"latent":["2",0]}},
                "4":{"class_type":"SaveImage","inputs":{"images":["3",0]}}
            },
            "bindings":{"prompt":["1.text"],"width":["2.width"],"height":["2.height"]}
        }
    });
    let f: WorkflowPreset = serde_json::from_value(data).unwrap();
    f.validate().unwrap();
    f
}

pub(super) fn profile() -> Profile {
    let mut p = Profile::new(Driver::Comfyui, "flow-local".into());
    p.base_url = "http://127.0.0.1:1".into();
    p.name = "ComfyUI".into();
    p.model = "h3".into();
    let mut model = ModelEntry::new("h3".into(), ModelModality::Video);
    model.label = "H3 Singularity V3".into();
    model.capabilities = vec![
        Capability::ImageToVideo,
        Capability::FirstLastFrame,
        Capability::ReferenceToVideo,
    ];
    p.workflows = model.capabilities.iter().copied().map(video).collect();
    let mut still = ModelEntry::new("z".into(), ModelModality::Image);
    still.label = "Z-Image Turbo".into();
    still.capabilities = vec![Capability::Image];
    p.workflows.push(image());
    p.models = vec![model, still];
    p.sync_capabilities_from_models();
    p
}

pub(super) fn catalogue(p: Profile) -> paida_generation::Catalogue {
    let defaults = p
        .capabilities
        .iter()
        .map(|cap| (*cap, p.id.clone()))
        .collect();
    paida_generation::Catalogue::new(paida_generation::Settings {
        version: 1,
        services: vec![p],
        defaults,
    })
    .unwrap()
}

pub(super) fn boot(
    size: (f32, f32),
    dark: bool,
    mode: Option<CreateMode>,
) -> (Temp, Runtime<Studio>) {
    let tmp = Temp(std::env::temp_dir().join(format!(
        "paida-create-workflow-{}",
        paida_core::project::uid()
    )));
    let mut studio = Studio::open_project(tmp.0.clone()).unwrap();
    studio.session.services = catalogue(profile());
    if let Some(mode) = mode {
        studio.open_creation(mode);
    }
    let mut rt = Runtime::new(
        studio,
        |s, cx| crate::studio::view(s, cx).key_layer(crate::studio::on_key),
        size,
        rune::Env::new(dark, 1.),
    );
    for _ in 0..3 {
        rt.frame(0.);
    }
    (tmp, rt)
}
