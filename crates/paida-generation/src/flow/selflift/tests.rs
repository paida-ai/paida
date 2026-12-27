use super::*;

/// A small, synthetic editor document. IDs are allocated here. No downloaded
/// workflows, example prompts, paths, real weights or third-party node code.
#[derive(Default)]
struct Document {
    nodes: Vec<Value>,
    edges: Vec<Value>,
}

impl Document {
    fn node(&mut self, class: &str, fields: &str, values: Value) -> usize {
        let id = self.nodes.len() + 1;
        let ports = fields
            .split_whitespace()
            .map(|key| json!({"name":key,"widget":{"name":key},"type":"TEST","link":null}))
            .collect::<Vec<_>>();
        self.nodes.push(json!({
            "id":id,"type":class,"mode":0,"inputs":ports,"widgets_values":values,
            "outputs":[{"type":"TEST","links":[]},{"type":"TEST","links":[]}]
        }));
        id
    }
    fn connect(&mut self, from: usize, output: usize, to: usize, label: &str) {
        let id = self.edges.len() + 1;
        self.nodes[from - 1]["outputs"][output]["links"]
            .as_array_mut()
            .unwrap()
            .push(json!(id));
        let ports = self.nodes[to - 1]["inputs"].as_array_mut().unwrap();
        let at = ports
            .iter()
            .position(|p| p["name"] == label)
            .unwrap_or_else(|| {
                ports.push(json!({"type":"TEST","name":label}));
                ports.len() - 1
            });
        ports[at]["link"] = json!(id);
        self.edges.push(json!([id, from, output, to, at, "TEST"]));
    }
}

fn document() -> Value {
    let mut doc = Document::default();
    let source = doc.node("LoadImage", "", json!(["unused-private-picture.png"]));
    let setter = doc.node("SetNode", "", json!(["asset-alias"]));
    doc.connect(source, 0, setter, "TEST");
    let reader = doc.node("GetNode", "", json!(["asset-alias"]));
    let text = doc.node(
        "PrimitiveStringMultiline",
        "value",
        json!(["irrelevant-private-prompt"]),
    );
    let seconds = doc.node("PrimitiveFloat", "value", json!([8]));
    let formula = doc.node(
        "ComfyMathExpression",
        "expression",
        json!(["max(5,round(a*24))+(5-(max(5,round(a*24))%17))%17"]),
    );
    doc.connect(seconds, 0, formula, "values.a");
    let sizes = doc.node(
        "ResolutionSelector",
        "aspect_ratio megapixels multiple preview",
        json!(["16:9 (Widescreen)", 0.9, 32]),
    );
    let vae = doc.node("VAELoader", "vae_name", json!(["stub"]));
    let model = doc.node(
        "UNETLoader",
        "unet_name weight_dtype",
        json!(["stub", "default"]),
    );
    let clip = doc.node(
        "CLIPLoader",
        "clip_name type device",
        json!(["stub", "test", "cpu"]),
    );
    let schedule = doc.node(
        "BasicScheduler",
        "scheduler steps denoise",
        json!(["simple", 12, 1]),
    );
    doc.connect(model, 0, schedule, "model");
    let sampler = doc.node("KSamplerSelect", "sampler_name", json!(["test"]));
    let conditioning = doc.node(
        "MiniMaxH3ReferenceToVideo",
        "prompt width height length ref_image_size",
        json!(["not-the-prompt", 256, 256, 1, "max"]),
    );
    for (id, out, key) in [
        (text, 0, "prompt"),
        (sizes, 0, "width"),
        (sizes, 1, "height"),
        (formula, 1, "length"),
        (clip, 0, "clip"),
        (vae, 0, "vae"),
        (vae, 0, "audio_vae"),
        (reader, 0, "ref_images.ref_image_0"),
    ] {
        doc.connect(id, out, conditioning, key);
    }
    let step=doc.node("SelfLiftAvatarH3Sampler",
        "seed cfg transition_step lowres_scale rho w_min w_max upscaler_model highres_tiling tiling_mode tiling_tiles tiling_axis highres_tiling_mode highres_token_chunk highres_weight_cache_gb",
        json!([908,"fixed",2,5,0.5,0.5,0.4,0.7,"stub",false,"auto",2,"auto","test",2048,1,"",""]));
    for (id, out, key) in [
        (model, 0, "low_res_model"),
        (conditioning, 0, "positive"),
        (conditioning, 0, "negative"),
        (conditioning, 1, "latent_image"),
        (vae, 0, "vae"),
        (sampler, 0, "sampler"),
        (schedule, 0, "sigmas"),
    ] {
        doc.connect(id, out, step, key);
    }
    let image = doc.node("VAEDecode", "", Value::Null);
    let audio = doc.node("VAEDecodeAudio", "", Value::Null);
    for id in [image, audio] {
        doc.connect(vae, 0, id, "vae");
        doc.connect(step, 0, id, "samples");
    }
    let output = doc.node(
        "VHS_VideoCombine",
        "",
        json!({
            "frame_rate":24,"loop_count":0,"filename_prefix":"private-folder",
            "format":"video/h264-mp4","pix_fmt":"yuv420p","crf":15,
            "save_metadata":true,"trim_to_audio":false,"pingpong":false,"save_output":true
        }),
    );
    doc.connect(image, 0, output, "images");
    doc.connect(audio, 0, output, "audio");
    json!({"version":0.4,"nodes":doc.nodes,"links":doc.edges})
}

fn node<'a>(doc: &'a mut Value, kind: &str) -> &'a mut Value {
    doc["nodes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|node| node["type"] == kind)
        .unwrap()
}

fn imported(doc: Value) -> WorkflowPreset {
    WorkflowPreset::import(doc, "synthetic", Capability::ReferenceToVideo).unwrap()
}

#[test]
fn recognized_editor_layout_is_a_disabled_model_draft_with_real_defaults() {
    let mut p = imported(document());
    assert!(!p.enabled);
    assert!(!p.default);
    assert!(p.workflow.is_some());
    assert_eq!(p.slots.len(), 1);
    assert_eq!(p.slots[0].kind, SlotKind::Image);
    assert_eq!(p.parameter("steps").unwrap().default, 12);
    assert_eq!(p.parameter("steps").unwrap().placement, Placement::Fixed);
    assert_eq!(p.parameter("seconds").unwrap().default, 8);
    assert_eq!(p.parameter("resolution").unwrap().default, "720P");
    assert!(p.durations.contains(&5));
    assert!(
        p.formats
            .iter()
            .any(|row| row.width == 1280 && row.height == 736)
    );
    p.enabled = true;
    p.validate().unwrap();
    let wf = p.workflow.as_ref().unwrap();
    let output = wf.output_node.as_ref().unwrap();
    assert_eq!(wf.graph[output]["inputs"]["save_metadata"], false);
    assert_eq!(wf.graph[output]["inputs"]["filename_prefix"], "Paida");
    let json = serde_json::to_string(&p).unwrap();
    for text in [
        "private",
        "asset-alias",
        "not-the-prompt",
        "GetNode",
        "SetNode",
    ] {
        assert!(!json.contains(text));
    }
}

#[test]
fn unfamiliar_editor_layouts_stay_in_review_instead_of_guessing_a_graph() {
    for change in [
        "schema", "class", "relay", "math", "output", "edge", "disabled", "url", "control",
        "fields",
    ] {
        let mut doc = document();
        match change {
            "schema" => doc["version"] = json!(1),
            "class" => node(&mut doc, "VAEDecode")["type"] = json!("NewDecoder"),
            "relay" => node(&mut doc, "GetNode")["widgets_values"][0] = json!("missing"),
            "math" => node(&mut doc, "ComfyMathExpression")["widgets_values"][0] = json!("a*60"),
            "output" => {
                node(&mut doc, "VHS_VideoCombine")["widgets_values"]["pingpong"] = json!(true)
            }
            "edge" => doc["links"][0][2] = json!(7),
            "disabled" => node(&mut doc, "BasicScheduler")["mode"] = json!(4),
            "url" => {
                node(&mut doc, "UNETLoader")["widgets_values"][0] = json!("https://invalid.test/a")
            }
            "control" => {
                node(&mut doc, "SelfLiftAvatarH3Sampler")["widgets_values"][1] = json!("changed")
            }
            "fields" => node(&mut doc, "SelfLiftAvatarH3Sampler")["inputs"]
                .as_array_mut()
                .unwrap()
                .swap(1, 2),
            _ => unreachable!(),
        }
        let p = imported(doc);
        assert!(p.analysis.is_some(), "{change}");
        assert!(p.workflow.is_none(), "{change}");
        assert!(!p.ready());
    }
    let mode = WorkflowPreset::import(document(), "synthetic", Capability::FirstLastFrame).unwrap();
    assert!(mode.workflow.is_none());
}
