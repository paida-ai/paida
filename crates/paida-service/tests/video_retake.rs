//! The HTTP server and MCP parser share one command registry and write scope.
use paida_core::{
    Session,
    canvas::{Id, Kind},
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
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

const PREPARE: &str = "video_retake_prepare";
const RETAKE: &str = "video_retake";

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("paida-service-retake-{}", uid()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn write() -> Access {
    Access {
        write: true,
        ..Access::default()
    }
}
fn call(s: &mut Session, name: &str, args: Value) -> Result<Value, String> {
    dispatch::execute(s, Request::parse(write(), name, args)?)
}
fn wait(s: &mut Session, id: Id) -> Id {
    let start = Instant::now();
    loop {
        s.collect_media();
        let status = s.jobs.receipt(id).unwrap();
        if !matches!(status.status, "running" | "stopping") {
            assert_eq!(status.status, "completed", "{}", status.message);
            assert!(status.external_id.is_none() && status.service_id.is_none());
            return status.take_id.unwrap();
        }
        assert!(start.elapsed() < Duration::from_secs(50));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn retake_and_preparation_use_write_but_cannot_accept_paths_or_authority() {
    let dir = Temp::new();
    let mut s = Session::open(dir.0.clone()).unwrap();
    for (tool, args) in [
        (
            RETAKE,
            json!({"node_id":1,"take_id":2,"patch_node_id":3,"patch_take_id":4,"start":7,"end":21,"patch_start":9,"patch_end":23,"fps":24}),
        ),
        (
            PREPARE,
            json!({"node_id":1,"take_id":2,"start":7,"end":21,"first_frame":6,"fps":24}),
        ),
    ] {
        for rights in [
            Access::default(),
            Access {
                read_media: true,
                ..Default::default()
            },
            Access {
                allow_generation: true,
                allow_director: true,
                allow_copy: true,
                desktop: true,
                ..Default::default()
            },
        ] {
            assert!(catalogue(rights).iter().all(|v| v.name != tool));
            assert!(Request::parse(rights, tool, args.clone()).is_err());
        }
        let item = catalogue(write())
            .into_iter()
            .find(|v| v.name == tool)
            .unwrap();
        assert_eq!(item.permission, Permission::Write);
        assert_eq!(
            Request::parse(write(), tool, args.clone())
                .unwrap()
                .permission(),
            Permission::Write
        );
        for prop in [
            "path",
            "file",
            "source",
            "patch",
            "source_sha256",
            "credential",
            "confirm",
            "filter",
            "filter_complex",
            "audio_path",
            "service_id",
            "allow_generation",
        ] {
            assert!(
                item.input_schema["properties"].get(prop).is_none(),
                "{tool}: {prop}"
            );
            let mut input = args.clone();
            input[prop] = json!("forbidden");
            assert!(
                Request::parse(write(), tool, input).is_err(),
                "{tool}: {prop}"
            );
        }
        for prop in args.as_object().unwrap().keys() {
            let mut missing = args.clone();
            missing.as_object_mut().unwrap().remove(prop);
            assert!(
                Request::parse(write(), tool, missing).is_err(),
                "{tool}: {prop}"
            );
        }
        let before = s.revision;
        let mut stale = args;
        stale["if_revision"] = json!(before + 1);
        let error = call(&mut s, tool, stale).unwrap_err();
        assert!(error.contains("变化"), "{error}");
        assert_eq!(s.revision, before);
        assert!(s.jobs.receipts().next().is_none());
    }
}

fn material(dir: &Temp, s: &mut Session, color: &str) -> (Id, Id) {
    let file = dir.0.join(format!("source-{color}.mp4"));
    let mut cmd = Command::new(media::binary("ffmpeg"));
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        &format!("color=c={color}:s=80x64:r=24:d=1"),
        "-an",
        "-c:v",
        "libx264",
        "-bf",
        "0",
        "-threads",
        "1",
        "-g",
        "12",
        "-pix_fmt",
        "yuv420p",
    ])
    .arg(&file);
    media::capture_bounded(&mut cmd, Duration::from_secs(30), None).unwrap();
    let n = s.create(Kind::Video, [30., 50.], "一镜", "").unwrap();
    let job = s.upload(Some(n), "mp4", fs::read(&file).unwrap()).unwrap();
    (n, wait(s, job))
}

#[test]
fn node_get_returns_only_edit_roles_and_frame_indices_after_reopen() {
    let dir = Temp::new();
    let mut s = Session::open(dir.0.join("project")).unwrap();
    let (base, chosen) = material(&dir, &mut s, "green");
    let (other, insert) = material(&dir, &mut s, "red");
    let plan = json!({"node_id":base,"take_id":chosen,"patch_node_id":other,"patch_take_id":insert,
        "start":4,"end":13,"patch_start":9,"patch_end":18,"fps":24});
    for (field, bad) in [
        ("patch_start", json!(-1)),
        ("start", json!(0.5)),
        ("end", json!(u64::MAX)),
        ("patch_take_id", json!("/elsewhere.mp4")),
        ("fit", json!("sync-dialogue")),
    ] {
        let mut invalid = plan.clone();
        invalid[field] = bad;
        assert!(Request::parse(write(), RETAKE, invalid).is_err());
    }
    let response = call(&mut s, RETAKE, plan.clone()).unwrap();
    assert_eq!(response["status"], "queued");
    let task = response["task_id"].as_u64().unwrap();
    assert!(call(&mut s, RETAKE, plan).is_err());
    let result = wait(&mut s, task);
    s.flush().unwrap();
    drop(s);
    let mut reopened = Session::open(dir.0.join("project")).unwrap();
    let read = Request::parse(Access::default(), "node_get", json!({"node_id":base})).unwrap();
    let description = dispatch::execute(&mut reopened, read).unwrap();
    assert_eq!(description["main_take"], chosen);
    assert_eq!(description["takes"].as_array().unwrap().len(), 2);
    let movie = &description["takes"][1];
    assert_eq!(movie["take_id"], result);
    assert!(movie["generation"].is_null());
    let record = &movie["retake"];
    assert_eq!(record["source_take_id"], chosen);
    assert_eq!(record["patch_node_id"], other);
    assert_eq!(record["patch_take_id"], insert);
    assert_eq!(record["start"], 4);
    assert_eq!(record["end"], 13);
    assert_eq!(record["fit"], "exact");
    assert_eq!(record["kept_audio"], false);
    let text = description.to_string();
    for private in [
        "sha256",
        "digest",
        "credential",
        "ffmpeg",
        "episodes/",
        ".mp4",
    ] {
        assert!(!text.contains(private), "{private}");
    }
    call(
        &mut reopened,
        "video_choose",
        json!({"node_id":base, "take_id":result}),
    )
    .unwrap();
    assert_eq!(reopened.node(base).unwrap().roll.main().unwrap().id, result);
    assert_eq!(
        call(&mut reopened, "canvas_undo", json!({})).unwrap()["changed"],
        true
    );
    assert_eq!(reopened.node(base).unwrap().roll.main().unwrap().id, chosen);
    assert_eq!(reopened.jobs.message, "已撤销选片，主视频为 V1");
    assert_eq!(
        call(&mut reopened, "canvas_redo", json!({})).unwrap()["changed"],
        true
    );
    assert_eq!(reopened.node(base).unwrap().roll.main().unwrap().id, result);
    assert_eq!(reopened.jobs.message, "已重做选片，主视频为 V2");
}
