//! Masked edits traverse the public service host, the image preparation
//! code and the ComfyUI client. All inputs and outputs are synthetic PNGs.
use super::{media::*, payload};
use paida_core::{
    Session,
    generation::{
        Capability, Catalogue, Driver, ModelEntry, ModelModality, Profile, Settings, Workflow,
        WorkflowPreset,
    },
    imagery::{self, Lens},
};
use paida_service::Access;
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

const SERVICE: &str = "paint-test";
const STILL: &str = "plain-still";
const NO_SEED: &str = "maintain-size";
const CUSTOM_SEED: &str = "custom-seed";
const PANORAMA: &str = "sphere";
const PROMPT: &str = "PRIVATE_PATCH_INSTRUCTIONS";
const ORIGINAL: [u32; 2] = [96, 64];
const MAP: [u32; 2] = [1024, 512];
const BLUE: [u8; 4] = [14, 38, 196, 255];
const RED: [u8; 4] = [219, 40, 23, 255];

fn image_model(id: &str, cap: Capability) -> ModelEntry {
    let mut m = ModelEntry::new(id.into(), ModelModality::Image);
    m.capabilities = vec![cap];
    if cap != Capability::Image {
        m.max_input_images = Some(1);
    }
    m
}

// The different class names let the wire assertions detect a fallback to a
// different model even if the task record names the one that was requested.
fn workflow(model: &str, version: u32) -> WorkflowPreset {
    let (cap, class) = match model {
        STILL => ("image", "FixtureTextImage"),
        NO_SEED => ("inpaint", "FixtureOriginalSize"),
        CUSTOM_SEED => ("inpaint", "FixtureSeededPatch"),
        PANORAMA => ("panorama", "FixtureSphere"),
        _ => unreachable!(),
    };
    let mut paired = json!({
        "model_id":model,"variant_id":"paint-route","version":version,
        "label":"本机图像操作","enabled":true,"default":true,"capability":cap,
        "workflow":{"output_node":"4","bindings":{"prompt":["3.prompt"]},"graph":{
            "3":{"class_type":class,"inputs":{"prompt":""}},
            "4":{"class_type":"SaveImage","inputs":{"images":["3",0]}}
        }}
    });
    if model != STILL {
        paired["slots"] = json!([
            {"kind":"image","target":"1.image"},
            {"kind":"mask","target":"2.image"}
        ]);
        let graph = &mut paired["workflow"]["graph"];
        graph["1"] = json!({"class_type":"LoadImage","inputs":{"image":""}});
        graph["2"] = json!({"class_type":"LoadImageMask","inputs":{"image":"","channel":"red"}});
        graph["3"]["inputs"]["image"] = json!(["1", 0]);
        graph["3"]["inputs"]["mask"] = json!(["2", 0]);
    }
    if matches!(model, CUSTOM_SEED | PANORAMA) {
        paired["workflow"]["bindings"]["seed"] = json!(["3.seed"]);
        paired["workflow"]["graph"]["3"]["inputs"]["seed"] = json!(19);
        paired["parameters"] = if model == PANORAMA {
            json!([{"key":"seed","label":"固定种子","placement":"fixed","default":u32::MAX}])
        } else {
            json!([{"key":"seed","label":"种子","placement":"more","default":"random"}])
        };
    }
    if model == PANORAMA {
        paired["dimensions"] = json!({"width":MAP[0],"height":MAP[1]});
        for (key, extent) in [("width", MAP[0]), ("height", MAP[1])] {
            paired["workflow"]["bindings"][key] = json!([format!("3.{key}")]);
            paired["workflow"]["graph"]["3"]["inputs"][key] = json!(extent);
        }
    }
    serde_json::from_value(paired).unwrap()
}

fn services(base: &str, version: u32) -> Catalogue {
    let mut profile = profile(base);
    profile.model = STILL.into();
    profile.models = vec![
        image_model(STILL, Capability::Image),
        image_model(NO_SEED, Capability::Inpaint),
        image_model(CUSTOM_SEED, Capability::Inpaint),
        image_model(PANORAMA, Capability::Panorama),
    ];
    profile.workflows = profile
        .models
        .iter()
        .map(|m| workflow(&m.id, version))
        .collect();
    finish_service(profile)
}

fn profile(base: &str) -> Profile {
    let mut profile = Profile::new(Driver::Comfyui, SERVICE.into());
    profile.name = "Loopback image editor".into();
    profile.base_url = format!("{base}/api");
    profile.poll_ms = 100;
    profile
}
fn finish_service(mut profile: Profile) -> Catalogue {
    profile.sync_capabilities_from_models();
    Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults: Default::default(),
    })
    .unwrap()
}

/// Use the project's image reader and writer so this service test requires
/// no direct image dependency, command-line codecs or checked-in media.
fn solid(dir: &Path, rgba: [u8; 4], size: [u32; 2]) -> Vec<u8> {
    let input = dir.join("swatch.png");
    fs::write(&input, solid_png(rgba)).unwrap();
    let source = imagery::load(&input).unwrap();
    let path = dir.join("expanded-swatch.png");
    imagery::panorama::project(&source, Lens::default(), size[0], size[1])
        .save(&path)
        .unwrap();
    fs::read(path).unwrap()
}

#[derive(Default)]
struct Wire {
    calls: Vec<String>,
    uploaded: Vec<Vec<u8>>,
    graphs: Vec<Value>,
}
struct Fixture {
    session: Session,
    original: u64,
    server: MockServer,
    wire: Arc<Mutex<Wire>>,
    env: IsolatedEnv,
}

impl Fixture {
    fn new(tag: &str, size: [u32; 2]) -> Self {
        let env = IsolatedEnv::new(tag);
        let returned = solid(&env.base, RED, size);
        let wire = Arc::new(Mutex::new(Wire::default()));
        let log = wire.clone();
        let server = spawn_mock(move |method, path, body| {
            let mut log = log.lock().unwrap();
            log.calls.push(format!("{method} {path}"));
            let reply = match (method, path) {
                ("POST", "/api/upload/image") => {
                    let i = log.uploaded.len();
                    log.uploaded.push(payload(body).to_vec());
                    json!({"name":format!("input-{i}.png"),"type":"input","subfolder":""})
                }
                ("POST", "/api/prompt") => {
                    let request: Value = serde_json::from_slice(body).unwrap();
                    log.graphs.push(request["prompt"].clone());
                    json!({"prompt_id":format!("edit-{}",log.graphs.len())})
                }
                ("GET", p) if p.starts_with("/api/history/edit-") => {
                    let job = p.strip_prefix("/api/history/").unwrap();
                    json!({(job):{"status":{"status_str":"success","completed":true},"outputs":{
                        "4":{"images":[{"filename":"result.png","type":"output","subfolder":""}]}
                    }}})
                }
                ("GET", p) if p.starts_with("/api/view?") => {
                    return (200, "image/png", returned.clone());
                }
                _ => return (404, "application/json", b"{}".to_vec()),
            };
            (200, "application/json", serde_json::to_vec(&reply).unwrap())
        });
        let mut session = Session::open(env.base.join("project")).unwrap();
        session.services = services(&server.url, 1);
        let original = import_png(&mut session, &solid(&env.base, BLUE, ORIGINAL));
        Self {
            session,
            original,
            server,
            wire,
            env,
        }
    }

    fn request(&self, capability: &str, model: &str) -> Value {
        json!({"node_id":self.original,"service_id":SERVICE,"model":model,
            "prompt":PROMPT,"capability":capability})
    }

    fn review(&mut self, args: &Value, size: [u32; 2]) -> Value {
        let plan = call(
            &mut self.session,
            gen_access(),
            "generation_plan",
            args.clone(),
        )
        .unwrap();
        assert_eq!(plan["model"], args["model"]);
        assert_eq!(plan["capability"], args["capability"]);
        assert_eq!(plan["reference_ids"], json!([self.original]));
        assert_eq!(plan["service_id"], SERVICE);
        assert_eq!(plan["size"], json!({"width":size[0],"height":size[1]}));
        let key = plan["input_fingerprint"]
            .as_str()
            .expect("typed preflight must identify the reviewed input");
        assert_eq!(key.len(), 64);
        assert!(key.bytes().all(|c| c.is_ascii_hexdigit()));
        let public = plan.to_string();
        for hidden in [
            PROMPT,
            "127.0.0.1",
            "paint-route",
            "FixtureSphere",
            "FixtureOriginalSize",
            "LoadImageMask",
            "3.seed",
        ] {
            assert!(!public.contains(hidden), "preflight exposed {hidden}");
        }
        json!(key)
    }

    fn blocked(&mut self, access: Access, tool: &str, args: Value) {
        let revision = self.session.revision;
        let count = self.session.jobs.receipts().count();
        let request_count = self.wire.lock().unwrap().calls.len();
        assert!(
            call(&mut self.session, access, tool, args.clone()).is_err(),
            "unexpected acceptance of {tool} {args}"
        );
        assert_eq!(
            self.session.revision, revision,
            "rejection changed the project"
        );
        assert_eq!(
            self.session.jobs.receipts().count(),
            count,
            "rejection queued a local task"
        );
        assert_eq!(
            self.wire.lock().unwrap().calls.len(),
            request_count,
            "validation contacted ComfyUI"
        );
    }

    fn check_approval_boundary(&mut self, tool: &str, args: &Value) {
        for access in [
            Access::default(),
            Access {
                write: true,
                read_media: true,
                ..Default::default()
            },
            Access {
                allow_generation: true,
                ..Default::default()
            },
        ] {
            self.blocked(access, tool, args.clone());
        }
        for (name, value) in [
            ("confirm", json!(false)),
            ("if_input_fingerprint", json!("0".repeat(64))),
            ("if_input_fingerprint", json!("not-a-review")),
            ("prompt", json!("changed after review")),
            ("model", json!(STILL)),
            ("model", json!("unlisted")),
        ] {
            let mut edited = args.clone();
            edited[name] = value;
            self.blocked(gen_access(), tool, edited);
        }
        for field in ["confirm", "model", "if_input_fingerprint"] {
            let mut missing = args.clone();
            missing.as_object_mut().unwrap().remove(field);
            self.blocked(gen_access(), tool, missing);
        }
        assert!(self.wire.lock().unwrap().calls.is_empty());
    }

    fn run(
        &mut self,
        tool: &str,
        args: Value,
        model: &str,
        seed: Option<u32>,
        size: [u32; 2],
    ) -> u64 {
        let prior = self.wire.lock().unwrap().graphs.len();
        let submitted = call(&mut self.session, gen_access(), tool, args).unwrap();
        let receipt = wait_task(&mut self.session, submitted["task_id"].as_u64().unwrap());
        assert_eq!(receipt["status"], "completed", "{receipt}");
        assert_eq!(receipt["service_id"], SERVICE);
        assert_eq!(receipt["model_id"], model);
        let id = receipt["node_id"].as_u64().unwrap();
        assert_ne!(id, self.original);
        assert_eq!(self.session.board.inputs(id), [self.original]);
        let result = call(
            &mut self.session,
            Access::default(),
            "node_get",
            json!({"node_id":id}),
        )
        .unwrap();
        let origin = &result["generation"];
        assert_eq!(origin["model"], model);
        assert_eq!(origin["service_id"], SERVICE);
        assert_eq!(origin["seed"], json!(seed));
        assert_eq!(
            origin["capability"],
            if tool == "image_retouch" {
                "inpaint"
            } else {
                "panorama"
            }
        );
        assert!(origin.get("graph").is_none());
        let path = self.session.node(id).unwrap().image.as_ref().unwrap();
        let actual = imagery::load(&self.session.root.join(path)).unwrap();
        assert_eq!(actual.dimensions(), (size[0], size[1]));
        let center = actual.get_pixel(size[0] / 2, size[1] / 2);
        let edge = actual.get_pixel(4, size[1] / 2);
        if tool == "image_retouch" {
            assert!(
                center[0] > 190 && edge[2] > 150,
                "patch must only replace the painted region"
            );
        } else {
            assert!(
                center[2] > 150 && edge[0] > 190,
                "panorama must preserve the source at its centre"
            );
        }
        let wire = self.wire.lock().unwrap();
        assert_eq!(wire.graphs.len(), prior + 1);
        assert_eq!(wire.uploaded.len(), (prior + 1) * 2);
        let graph = &wire.graphs[prior];
        assert_eq!(
            graph["1"]["inputs"]["image"],
            format!("input-{}.png", 2 * prior)
        );
        assert_eq!(
            graph["2"]["inputs"]["image"],
            format!("input-{}.png", 2 * prior + 1)
        );
        let fields = &graph["3"]["inputs"];
        assert!(fields["prompt"].as_str().unwrap().contains(PROMPT));
        if let Some(seed) = seed {
            assert_eq!(fields["seed"], seed);
        } else {
            assert!(fields.get("seed").is_none());
        }
        for (index, bytes) in wire.uploaded[prior * 2..].iter().enumerate() {
            let file = self.env.base.join(format!("upload-{prior}-{index}.png"));
            fs::write(&file, bytes).unwrap();
            let image = imagery::load(&file).unwrap();
            assert_eq!(
                image.dimensions(),
                (size[0], size[1]),
                "wrong upload extent"
            );
            let centre = image.get_pixel(size[0] / 2, size[1] / 2);
            if index == 0 {
                assert!(centre[2] > 150, "source picture must reach the first slot");
            } else {
                let corner = image.get_pixel(4, size[1] / 2);
                if tool == "image_retouch" {
                    assert_eq!(centre.0, [255, 255, 255, 0]);
                    assert_eq!(corner.0, [0, 0, 0, 255]);
                } else {
                    assert_eq!(centre.0, [0, 0, 0, 255]);
                    assert_eq!(corner.0, [255, 255, 255, 0]);
                }
            }
        }
        id
    }
}

fn submission(plan_args: &Value, fingerprint: Value) -> Value {
    let mut request = plan_args.clone();
    let cap = request
        .as_object_mut()
        .unwrap()
        .remove("capability")
        .unwrap();
    if cap == "inpaint" {
        request["mode"] = json!("inpaint");
        request["strokes"] = json!([{"points":[[0.41,0.5],[0.59,0.5]],"diameter":0.38}]);
    } else {
        request["method"] = json!("extend");
    }
    request["confirm"] = json!(true);
    request["if_input_fingerprint"] = fingerprint;
    request
}

#[test]
fn inpaint_honours_the_explicit_product_and_original_extent_without_inventing_a_seed() {
    let mut test = Fixture::new("unseeded-paint", ORIGINAL);
    let plan = test.request("inpaint", NO_SEED);
    let mut implicit = plan.clone();
    implicit.as_object_mut().unwrap().remove("model");
    test.blocked(gen_access(), "generation_plan", implicit);
    let mut seeded = plan.clone();
    seeded["seed"] = json!(42);
    test.blocked(gen_access(), "generation_plan", seeded);
    let token = test.review(&plan, ORIGINAL);
    let args = submission(&plan, token.clone());
    test.check_approval_boundary("image_retouch", &args);
    let mut alternate = args.clone();
    alternate["model"] = json!(CUSTOM_SEED);
    test.blocked(gen_access(), "image_retouch", alternate);
    let mut invalid = args.clone();
    invalid["seed"] = json!(0);
    test.blocked(gen_access(), "image_retouch", invalid);

    // Same node, same filename, same dimensions. Actual image bytes changed.
    let file = test.session.root.join(
        test.session
            .node(test.original)
            .unwrap()
            .image
            .as_deref()
            .unwrap(),
    );
    let original = fs::read(&file).unwrap();
    fs::write(&file, solid(&test.env.base, [11, 95, 87, 255], ORIGINAL)).unwrap();
    assert_ne!(test.review(&plan, ORIGINAL), token);
    test.blocked(gen_access(), "image_retouch", args.clone());
    fs::write(&file, &original).unwrap();
    // A newly deployed graph behind the same product also needs a fresh review.
    test.session.services = services(&test.server.url, 2);
    assert_ne!(test.review(&plan, ORIGINAL), token);
    test.blocked(gen_access(), "image_retouch", args.clone());
    test.session.services = services(&test.server.url, 1);
    assert_eq!(test.review(&plan, ORIGINAL), token);
    assert!(test.wire.lock().unwrap().calls.is_empty());
    let result = test.run("image_retouch", args, NO_SEED, None, ORIGINAL);
    assert_eq!(fs::read(file).unwrap(), original);
    let wire = test.wire.lock().unwrap();
    let paint = &wire.graphs[0]["3"];
    assert_eq!(paint["class_type"], "FixtureOriginalSize");
    for key in ["width", "height", "seed"] {
        assert!(
            paint["inputs"].get(key).is_none(),
            "unbound {key} was injected"
        );
    }
    drop(wire);
    test.session.flush().unwrap();
    let disk = test
        .session
        .storage
        .project
        .as_ref()
        .unwrap()
        .load()
        .unwrap()
        .unwrap();
    let generation = disk.get(result).unwrap().generation.as_ref().unwrap();
    assert_eq!(generation.model.as_deref(), Some(NO_SEED));
    assert_eq!(generation.seed, None);
}

#[test]
fn panorama_uses_workflow_extent_and_accepts_the_full_unsigned_fixed_seed_with_or_without_an_override()
 {
    let mut test = Fixture::new("fixed-panorama", MAP);
    let plan = test.request("panorama", PANORAMA);
    let mut implicit = plan.clone();
    implicit.as_object_mut().unwrap().remove("model");
    test.blocked(gen_access(), "generation_plan", implicit);
    let mut conflict = plan.clone();
    conflict["seed"] = json!(u32::MAX - 1);
    test.blocked(gen_access(), "generation_plan", conflict);
    let token = test.review(&plan, MAP);
    let args = submission(&plan, token);
    test.check_approval_boundary("panorama_create", &args);
    let mut conflict = args.clone();
    conflict["seed"] = json!(u32::MAX - 1);
    test.blocked(gen_access(), "panorama_create", conflict);
    let mut explicit = plan.clone();
    explicit["seed"] = json!(u32::MAX);
    let explicit_token = test.review(&explicit, MAP);
    assert!(test.wire.lock().unwrap().calls.is_empty());

    for input in [args, submission(&explicit, explicit_token)] {
        let target = test.run("panorama_create", input, PANORAMA, Some(u32::MAX), MAP);
        assert!(test.session.node(target).unwrap().camera().is_some());
    }
    let wire = test.wire.lock().unwrap();
    assert_eq!(wire.graphs.len(), 2);
    for graph in &wire.graphs {
        let sphere = &graph["3"];
        assert_eq!(sphere["class_type"], "FixtureSphere");
        assert_eq!(sphere["inputs"]["width"], 1024);
        assert_eq!(sphere["inputs"]["height"], 512);
        assert_eq!(sphere["inputs"]["seed"], u32::MAX);
    }
}

#[test]
fn a_caller_supplied_inpaint_seed_is_part_of_the_review_and_is_sent_verbatim() {
    let mut test = Fixture::new("chosen-seed", ORIGINAL);
    let mut plan = test.request("inpaint", CUSTOM_SEED);
    plan["seed"] = json!(8765);
    let token = test.review(&plan, ORIGINAL);
    let args = submission(&plan, token.clone());
    let mut changed = plan.clone();
    changed["seed"] = json!(8766);
    assert_ne!(test.review(&changed, ORIGINAL), token);
    test.blocked(gen_access(), "image_retouch", submission(&changed, token));
    let mut omitted = args.clone();
    omitted.as_object_mut().unwrap().remove("seed");
    test.blocked(gen_access(), "image_retouch", omitted);
    assert!(test.wire.lock().unwrap().calls.is_empty());
    test.run("image_retouch", args, CUSTOM_SEED, Some(8765), ORIGINAL);
    assert_eq!(
        test.wire.lock().unwrap().graphs[0]["3"]["class_type"],
        "FixtureSeededPatch"
    );
}

#[test]
fn legacy_single_graph_inpaint_still_accepts_a_confirmed_request_without_the_new_fields() {
    let mut test = Fixture::new("legacy-paint", ORIGINAL);
    let mut legacy = profile(&test.server.url);
    legacy.model = CUSTOM_SEED.into();
    legacy.models = vec![image_model(CUSTOM_SEED, Capability::Inpaint)];
    let mut graph: Workflow = workflow(CUSTOM_SEED, 1).workflow.unwrap();
    graph
        .bindings
        .insert("image".into(), vec!["1.image".into()]);
    graph.bindings.insert("mask".into(), vec!["2.image".into()]);
    legacy.workflow = Some(graph);
    test.session.services = finish_service(legacy);
    let mut plan = test.request("inpaint", CUSTOM_SEED);
    plan.as_object_mut().unwrap().remove("model");
    plan["seed"] = json!(621);
    let mut args = submission(&plan, Value::Null);
    args.as_object_mut().unwrap().remove("if_input_fingerprint");
    test.run("image_retouch", args, CUSTOM_SEED, Some(621), ORIGINAL);
}
