use super::*;
use paida_generation::{AudioControl, ModelModality, Settings, flow::SlotKind};
use paida_ui::tokens::Appearance;
use rune::{Env, Tx};
use std::time::{Duration, Instant};

pub(super) fn image() -> WorkflowPreset {
    let p:WorkflowPreset=serde_json::from_value(json!({
        "model_id":"z-image",
        "variant_id":"z-base",
        "version":1,
        "label":"文生图",
        "capability":"image",
        "enabled":true,
        "default":true,
        "dimensions":{"width":768,"height":448},
        "parameters":[
            {"key":"steps","label":"基础步数","placement":"fixed","default":8,"min":5,"max":32,"step":1},
            {"key":"seed","label":"随机种子","placement":"more","default":"random"}
        ],
        "workflow":{
            "graph":{
                "1":{"class_type":"CLIPTextEncode","inputs":{"text":""}},
                "2":{"class_type":"KSampler","inputs":{"positive":["1",0],"steps":8,"seed":1}},
                "3":{"class_type":"SaveImage","inputs":{"images":["2",0],"filename_prefix":"paida"}}
            },
            "output_node":"3",
            "bindings":{"prompt":["1.text"],"seed":["2.seed"],"steps":["2.steps"]}
        }
    })).unwrap();
    p.validate().unwrap();
    p
}

pub(super) fn reference() -> WorkflowPreset {
    let p: WorkflowPreset=serde_json::from_value(json!({
        "model_id":"h3",
        "variant_id":"all",
        "version":1,
        "label":"全能参考",
        "capability":"reference_to_video",
        "enabled":true,
        "default":true,
        "timing":"h3",
        "durations":[5,8,10],
        "fps":24,
        "audio":"always_on",
        "formats":[{"ratio":"16:9","resolution":"480P","width":864,"height":480,
            "megapixels":0.4,"ratio_label":"16:9 (Widescreen)"}],
        "parameters":[{"key":"seconds","label":"时长","placement":"common","default":5}],
        "slots":[
            {"kind":"image","target":"170.image"},
            {"kind":"video","target":"178.video","required":false,
                "optional_inputs":["56.ref_videos.ref_video_0"]},
            {"kind":"audio","target":"175.audio","required":false,
                "optional_inputs":["56.ref_audios.ref_audio_0"]}
        ],
        "workflow":{
            "graph":{
                "170":{"class_type":"LoadImage","inputs":{"image":""}},
                "178":{"class_type":"LoadVideo","inputs":{"video":""}},
                "175":{"class_type":"LoadAudio","inputs":{"audio":""}},
                "73":{"class_type":"AspectRatio","inputs":{"aspect_ratio":"16:9 (Widescreen)","megapixels":0.4}},
                "74":{"class_type":"PrimitiveInt","inputs":{"value":5}},
                "84":{"class_type":"PrimitiveString","inputs":{"value":""}},
                "56":{"class_type":"MiniMaxH3ReferenceToVideo","inputs":{
                    "positive":["84",0],"seconds":["74",0],"width":["73",0],"height":["73",1],
                    "ref_images.ref_image_0":["170",0],"ref_videos.ref_video_0":["178",0],
                    "ref_audios.ref_audio_0":["175",0]}},
                "204":{"class_type":"SaveVideo","inputs":{"video":["56",0]}}
            },
            "output_node":"204",
            "bindings":{"prompt":["84.value"],"seconds":["74.value"],"ratio_label":["73.aspect_ratio"],
                "megapixels":["73.megapixels"]}
        }
    })).unwrap();
    p.validate().unwrap();
    assert_eq!(p.slot_limit(SlotKind::Image), 1);
    assert_eq!(p.audio, AudioControl::AlwaysOn);
    p
}

pub(super) fn profile(preset: WorkflowPreset) -> Profile {
    let mut p = Profile::new(Driver::Comfyui, "comfy-local".into());
    p.kind = Some(ProviderKind::Media);
    p.name = "ComfyUI".into();
    p.base_url = "http://127.0.0.1:8188".into();
    p.model = preset.model_id.clone();
    let modality = if preset.capability.video() {
        ModelModality::Video
    } else {
        ModelModality::Image
    };
    let mut model = ModelEntry::new(p.model.clone(), modality);
    model.capabilities = vec![preset.capability];
    p.models = vec![model];
    p.sync_capabilities_from_models();
    p.workflows = vec![preset];
    p
}

pub(super) fn test_view(s: &Studio, cx: &mut rune::Cx<Studio>) -> rune::El {
    let base = crate::studio::view(s, cx);
    let [_, _, w, h] = cx.visible_viewport();
    rune::el().size(w, h).child(base).child(
        rune::el()
            .key("workflow-test-tick")
            .size(6., 6.)
            .absolute(0., 0.)
            .hit()
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                s.services_tick(tx);
            }),
    )
}

pub(super) fn boot(
    device: &TestDevice,
    p: Profile,
    size: (f32, f32),
    managed: bool,
    dark: bool,
) -> Runtime<Studio> {
    let mut studio = Studio::home(device.dir.clone());
    let id = p.id.clone();
    let model = p.model.clone();
    let catalogue = Catalogue::new(Settings {
        version: 1,
        services: vec![p],
        defaults: Default::default(),
    })
    .unwrap();
    studio.session.services = bind_fixture(catalogue, &device.dir);
    studio.session.services.managed = managed;
    studio.shell.appearance = if dark {
        Appearance::Night
    } else {
        Appearance::Day
    };
    studio.open_media_model_settings(Some(id), Some(model));
    let mut rt = Runtime::new(studio, test_view, size, Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }
    assert_eq!(editor(&rt).tab, Tab::Basic);
    click(&mut rt, "cfg-flow-tab-workflow");
    rt
}

pub(super) fn click(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.025);
}

pub(super) fn reveal(rt: &mut Runtime<Studio>, scroll: &str, key: &str) {
    for _ in 0..32 {
        let [x, y, w, h] = rt.presented(scroll).unwrap().0;
        let delta = if let Some((rect, _)) = rt.presented(key) {
            let end = rect[1] + rect[3];
            if rect[1] >= y - 0.5 && end <= y + h + 0.5 {
                return;
            }
            if rect[1] < y { 120. } else { -120. }
        } else {
            -120.
        };
        rt.wheel(x + w / 2., y + h / 2., delta);
        rt.frame(0.04);
    }
    panic!("cannot reveal {key}");
}

pub(super) fn wait_for_save(rt: &mut Runtime<Studio>) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        click(rt, "workflow-test-tick");
        if rt.state.gen_ui.saving.is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    panic!("settings write timed out");
}
