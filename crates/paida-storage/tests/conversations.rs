use paida_storage::{
    conversations::{Delivery, Message, Proposal, Reference, Role, Store, Summary, Thread},
    uid,
};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    thread,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let base = std::env::temp_dir().join(format!("paida-conv-{label}-{}", uid()));
        fs::create_dir_all(&base).unwrap();
        Self(base)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn dir(&self, name: &str) -> PathBuf {
        let p = self.0.join(name);
        fs::create_dir_all(&p).unwrap();
        p
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(())).lock().unwrap()
}

fn assert_send_sync_clone<T: Clone + Send + Sync>() {}

fn valid_ref(node_id: u64) -> Reference {
    Reference {
        node_id,
        title: "主角设定 01 / 侧面".into(),
        kind: "character".into(),
        version: "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into(),
    }
}

fn valid_proposal(call_id: &str) -> Proposal {
    Proposal {
        call_id: call_id.into(),
        name: "image_generate".into(),
        arguments: json!({
            "node_id": 42,
            "prompt": "Warm sunrise lighting, a golden key on a wooden desk, 16/9 framing",
            "service_id": "demo-svc",
            "model": "demo/model:v1",
            "confirm": false
        }),
        status: "pending".into(),
    }
}

#[test]
fn store_handle_traits_and_serde_roundtrip() {
    assert_send_sync_clone::<Store>();
    let mut thread = Thread::new(
        "镜头讨论 🎬".into(),
        "svc-a".into(),
        "openai/gpt-demo".into(),
    );
    let mut msg = Message::new(
        Role::Assistant,
        "A basic lighting setup with soft rim light.\n白天/暗夜对比清晰。".into(),
    );
    msg.refs.push(valid_ref(101));
    msg.proposals.push(valid_proposal("call_001"));
    thread.messages.push(msg);

    let encoded = serde_json::to_string(&thread).unwrap();
    let decoded: Thread = serde_json::from_str(&encoded).unwrap();
    assert_eq!(thread, decoded);
}

#[test]
fn crud_unicode_multiple_threads_and_settings_changes() {
    let tmp = TempDir::new("crud");
    let project = tmp.dir("project-alpha");
    let db = tmp.path().join("device").join("conversations.sqlite");
    let store = Store::open(&db, &project).unwrap();

    assert!(store.list().unwrap().is_empty());
    assert!(store.get(uid()).unwrap().is_none());

    let mut t1 = Thread::new(
        "第一幕 · 晨光镜头 🌅".into(),
        "svc-1".into(),
        "model-1".into(),
    );
    let mut m1 = Message::new(Role::User, "帮我整理角色和场景，保持 16/9 构图。".into());
    m1.refs.push(valid_ref(11));
    let mut m2 = Message::new(Role::Assistant, "建议先创建分镜节点，确认后再生成。".into());
    m2.proposals.push(valid_proposal("call_alpha_1"));
    let m3 = Message::new(Role::Tool, "已记录待确认提案，未自动执行。".into());
    t1.messages = vec![m1, m2, m3];

    assert_eq!(t1.version, 0);
    store.save(&mut t1).unwrap();
    assert_eq!(t1.version, 1);
    let saved_ms = t1.updated_ms;

    // Settings change + rename + append message.
    t1.title = "第一幕 · 更新版".into();
    t1.service = "svc-2".into();
    t1.model = "vendor/model-v2:latest".into();
    t1.messages.push(Message::new(
        Role::User,
        "切换到第二个模型继续讨论。".into(),
    ));
    store.save(&mut t1).unwrap();
    assert_eq!(t1.version, 2);
    assert!(t1.updated_ms >= saved_ms);

    let mut t2 = Thread::new("第二幕 · 追逐戏".into(), "svc-2".into(), "model-2".into());
    t2.messages
        .push(Message::new(Role::User, "设计三个连贯镜头。".into()));
    store.save(&mut t2).unwrap();
    assert_eq!(t2.version, 1);

    let list: Vec<Summary> = store.list().unwrap();
    assert_eq!(list.len(), 2);
    assert!(
        list.iter()
            .any(|s| s.id == t1.id && s.service == "svc-2" && s.version == 2)
    );
    assert!(
        list.iter()
            .any(|s| s.id == t2.id && s.title == "第二幕 · 追逐戏")
    );

    let loaded = store.get(t1.id).unwrap().unwrap();
    assert_eq!(loaded, t1);

    // Delete requires matching version.
    assert!(store.delete(t1.id, 1).is_err());
    assert!(store.get(t1.id).unwrap().is_some());
    store.delete(t1.id, 2).unwrap();
    assert!(store.get(t1.id).unwrap().is_none());
    assert_eq!(store.list().unwrap().len(), 1);
}

#[test]
fn cas_optimistic_concurrency_and_rollback_on_failure() {
    let tmp = TempDir::new("cas");
    let project = tmp.dir("proj");
    let db = tmp.path().join("conv.sqlite");
    let store = Store::open(&db, &project).unwrap();

    let mut t = Thread::new("并发测试".into(), "svc".into(), "mdl".into());
    t.messages.push(Message::new(Role::User, "初始消息".into()));
    store.save(&mut t).unwrap();
    assert_eq!(t.version, 1);

    // Version 0 must insert only and refuse overwriting an existing thread ID.
    let mut dup = t.clone();
    dup.version = 0;
    let dup_ts = dup.updated_ms;
    assert!(store.save(&mut dup).is_err());
    assert_eq!(dup.version, 0);
    assert_eq!(dup.updated_ms, dup_ts);

    let mut stale = t.clone();
    t.messages
        .push(Message::new(Role::Assistant, "新版本已写入".into()));
    store.save(&mut t).unwrap();
    assert_eq!(t.version, 2);

    stale.title = "过期写入".into();
    let stale_ts = stale.updated_ms;
    assert!(store.save(&mut stale).is_err());
    assert_eq!(stale.version, 1);
    assert_eq!(stale.updated_ms, stale_ts);
    assert_eq!(store.get(t.id).unwrap().unwrap().title, "并发测试");

    // Validation failure leaves version & updated_ms untouched and DB unchanged.
    let mut bad = t.clone();
    let before_ts = bad.updated_ms;
    bad.messages.push(Message::new(
        Role::User,
        "data:image/png;base64,AAAA".into(),
    ));
    assert!(store.save(&mut bad).is_err());
    assert_eq!(bad.version, 2);
    assert_eq!(bad.updated_ms, before_ts);
    assert_eq!(store.get(t.id).unwrap().unwrap().messages.len(), 2);

    // Concurrent writers from cloned handles: exactly one wins the CAS race.
    let mut a = t.clone();
    let mut b = t.clone();
    a.title = "线程A".into();
    b.title = "线程B".into();
    let s1 = store.clone();
    let s2 = store.clone();
    let h1 = thread::spawn(move || (s1.save(&mut a), a.version));
    let h2 = thread::spawn(move || (s2.save(&mut b), b.version));
    let (r1, v1) = h1.join().unwrap();
    let (r2, v2) = h2.join().unwrap();
    assert_ne!(r1.is_ok(), r2.is_ok());
    assert_eq!(if r1.is_ok() { v1 } else { v2 }, 3);
    assert_eq!(if r1.is_err() { v1 } else { v2 }, 2);
}

#[test]
fn streaming_reopens_as_interrupted_but_live_turn_can_finish() {
    let tmp = TempDir::new("streaming");
    let project = tmp.dir("proj");
    let db = tmp.path().join("conv.sqlite");
    let store = Store::open(&db, &project).unwrap();

    let mut live = Thread::new("流式回复".into(), "svc".into(), "mdl".into());
    let mut msg = Message::new(Role::Assistant, "正在生成前半段…".into());
    msg.state = Delivery::Streaming;
    msg.proposals.push(valid_proposal("call_pending_1"));
    live.messages.push(msg);
    store.save(&mut live).unwrap();
    assert_eq!(live.version, 1);

    drop(store);
    let reopened = Store::open(&db, &project).unwrap();
    let after = reopened.get(live.id).unwrap().unwrap();
    assert_eq!(after.version, 1);
    assert_eq!(after.messages[0].state, Delivery::Interrupted);
    assert_eq!(after.messages[0].proposals[0].status, "pending");

    // In-memory turn holding version 1 can still save completion cleanly.
    live.messages[0].text.push_str("完成。");
    live.messages[0].state = Delivery::Complete;
    reopened.save(&mut live).unwrap();
    assert_eq!(live.version, 2);

    let done = reopened.get(live.id).unwrap().unwrap();
    assert_eq!(done.messages[0].state, Delivery::Complete);
    assert_eq!(done.messages[0].text, "正在生成前半段…完成。");
}

#[test]
fn project_isolation_no_plaintext_paths_and_canonical_key() {
    let tmp = TempDir::new("isolation");
    let secret_name = "ultra-unique-project-folder-marker-9981";
    let p1 = tmp.dir(secret_name);
    let p2 = tmp.dir("other-project");
    let db = tmp.path().join("conv.sqlite");

    let s1 = Store::open(&db, &p1).unwrap();
    let s2 = Store::open(&db, &p2).unwrap();

    let mut t1 = Thread::new("项目一对话".into(), "svc".into(), "mdl".into());
    t1.messages
        .push(Message::new(Role::User, "仅属于项目一".into()));
    s1.save(&mut t1).unwrap();

    assert_eq!(s1.list().unwrap().len(), 1);
    assert!(s2.list().unwrap().is_empty());
    assert!(s2.get(t1.id).unwrap().is_none());
    assert!(s2.delete(t1.id, t1.version).is_err());

    let mut forged = t1.clone();
    forged.title = "越权修改".into();
    assert!(s2.save(&mut forged).is_err());
    assert_eq!(s1.get(t1.id).unwrap().unwrap().title, "项目一对话");

    // Same thread ID in project 2 is isolated and does not clobber project 1.
    let mut same_id = Thread::new("项目二同名编号".into(), "svc".into(), "mdl".into());
    same_id.id = t1.id;
    s2.save(&mut same_id).unwrap();
    assert_eq!(s1.get(t1.id).unwrap().unwrap().title, "项目一对话");
    assert_eq!(s2.get(t1.id).unwrap().unwrap().title, "项目二同名编号");

    // Plaintext project folder name must never appear in the SQLite bytes.
    let raw = fs::read(&db).unwrap();
    assert!(
        !raw.windows(secret_name.len())
            .any(|w| w == secret_name.as_bytes())
    );

    // Canonical symlink path resolves to the exact same project scope.
    #[cfg(unix)]
    {
        let alias = tmp.path().join("alias-to-p1");
        std::os::unix::fs::symlink(&p1, &alias).unwrap();
        let s1_alias = Store::open(&db, &alias).unwrap();
        assert_eq!(s1_alias.get(t1.id).unwrap().unwrap().title, "项目一对话");
    }
}

#[test]
fn env_override_and_path_security_checks() {
    let tmp = TempDir::new("paths");
    let project = tmp.dir("proj");

    // Empty and missing project identity must fail.
    let db = tmp.path().join("ok.sqlite");
    assert!(Store::open(&db, Path::new("")).is_err());
    assert!(Store::open(&db, &tmp.path().join("missing-dir")).is_err());
    let not_a_dir = tmp.path().join("plain.txt");
    fs::write(&not_a_dir, "x").unwrap();
    assert!(Store::open(&db, &not_a_dir).is_err());

    // Never under project tree.
    assert!(Store::open(&project.join("conv.sqlite"), &project).is_err());
    assert!(Store::open(&project.join("sub/conv.sqlite"), &project).is_err());
    // Relative path or parent navigation rejected.
    assert!(Store::open(Path::new("relative.sqlite"), &project).is_err());
    assert!(Store::open(&tmp.path().join("a/../b.sqlite"), &project).is_err());

    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};

        // Symlink dir pointing into project rejected.
        let link_in = tmp.path().join("link-into-proj");
        symlink(&project, &link_in).unwrap();
        assert!(Store::open(&link_in.join("conv.sqlite"), &project).is_err());

        // Symlink dir inside project pointing outside rejected.
        let outside = tmp.dir("outside");
        let link_out = project.join("link-out");
        symlink(&outside, &link_out).unwrap();
        assert!(Store::open(&link_out.join("conv.sqlite"), &project).is_err());

        // Symlink DB file and dangling symlink DB file rejected.
        let target = outside.join("real.sqlite");
        fs::write(&target, "").unwrap();
        let sym_db = outside.join("sym.sqlite");
        symlink(&target, &sym_db).unwrap();
        assert!(Store::open(&sym_db, &project).is_err());

        let dangling_db = outside.join("dangling.sqlite");
        symlink(outside.join("nonexistent-target.sqlite"), &dangling_db).unwrap();
        assert!(Store::open(&dangling_db, &project).is_err());

        let dir_db = outside.join("dir-not-file.sqlite");
        fs::create_dir(&dir_db).unwrap();
        assert!(Store::open(&dir_db, &project).is_err());

        // Symlink side files (-wal, -shm, dangling -journal) rejected and Unix 0600 enforced.
        let real_db = outside.join("private.sqlite");
        let store = Store::open(&real_db, &project).unwrap();
        let mode = fs::symlink_metadata(&real_db).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        fs::set_permissions(&real_db, fs::Permissions::from_mode(0o644)).unwrap();
        let _ = store.list().unwrap();
        let fixed_mode = fs::symlink_metadata(&real_db).unwrap().permissions().mode() & 0o777;
        assert_eq!(fixed_mode, 0o600);

        let side_target = outside.join("side-target");
        fs::write(&side_target, "").unwrap();
        for (suffix, exists) in [("-wal", true), ("-shm", true), ("-journal", false)] {
            let mut side = real_db.as_os_str().to_os_string();
            side.push(suffix);
            let side_path = PathBuf::from(&side);
            let link_to = if exists {
                side_target.clone()
            } else {
                outside.join("missing-journal-target")
            };
            symlink(&link_to, &side_path).unwrap();
            assert!(
                store.list().is_err(),
                "symlink side file {suffix} must fail"
            );
            fs::remove_file(&side_path).unwrap();
        }

        // Hard-linked DB file rejected.
        let hard = outside.join("hard.sqlite");
        fs::hard_link(&real_db, &hard).unwrap();
        assert!(store.list().is_err());
        fs::remove_file(&hard).unwrap();

        // Explicit PAIDA_DIALOGUE_DB override works and rejects invalid relative/empty values.
        let _guard = env_lock();
        let prev = std::env::var_os("PAIDA_DIALOGUE_DB");
        let override_db = outside.join("override.sqlite");
        unsafe { std::env::set_var("PAIDA_DIALOGUE_DB", &override_db) };
        let via_env = Store::for_project(&project).unwrap();
        let mut t = Thread::new("环境变量路径".into(), "svc".into(), "mdl".into());
        via_env.save(&mut t).unwrap();
        assert!(override_db.is_file());
        assert_eq!(
            fs::symlink_metadata(&override_db)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );

        unsafe { std::env::set_var("PAIDA_DIALOGUE_DB", "relative/bad.sqlite") };
        assert!(Store::for_project(&project).is_err());
        unsafe { std::env::set_var("PAIDA_DIALOGUE_DB", "") };
        assert!(Store::for_project(&project).is_err());

        match prev {
            Some(v) => unsafe { std::env::set_var("PAIDA_DIALOGUE_DB", v) },
            None => unsafe { std::env::remove_var("PAIDA_DIALOGUE_DB") },
        }
    }
}

#[test]
fn rejects_secrets_media_urls_paths_and_unsafe_proposals() {
    let tmp = TempDir::new("validate");
    let project = tmp.dir("proj");
    let db = tmp.path().join("conv.sqlite");
    let store = Store::open(&db, &project).unwrap();

    // Synthesize pattern strings dynamically so no secret-shaped literals live in tests.
    let fake_prefix_tok = format!("{}-{}{}", "s".to_owned() + "k", "mock", "00001111");
    let fake_bearer = format!("{} {}", "Bear".to_owned() + "er", "opaqueValue0123");
    let fake_header = format!("{}: {}", "X-API".to_owned() + "-Key", "placeholder");
    let fake_png_b64 = format!("{}AAAA{}", "iVBORw0KGgo", "BBBBCCCCDDDD");
    let fake_pem = format!("-----{} PRIVATE {}-----", "BEGIN", "KEY");
    let fake_data_url = format!("data:{}/{};base64,AAAA", "image", "png");
    let huge_b64 = "Ab12".repeat(140);

    for bad_text in [
        fake_prefix_tok,
        fake_bearer,
        fake_header,
        fake_png_b64,
        fake_pem,
        fake_data_url,
        huge_b64,
        "bad\0byte".into(),
        "x".repeat(65 * 1024),
    ] {
        let mut t = Thread::new("安全校验".into(), "svc".into(), "mdl".into());
        t.messages.push(Message::new(Role::User, bad_text));
        assert!(store.save(&mut t).is_err());
    }

    // Unsafe reference versions / titles / kinds rejected.
    for bad_ref in [
        Reference {
            node_id: 0,
            title: "ok".into(),
            kind: "image".into(),
            version: "0123456789abcdef".into(),
        },
        Reference {
            node_id: 1,
            title: "/Users/alice/frame.png".into(),
            kind: "image".into(),
            version: "0123456789abcdef".into(),
        },
        Reference {
            node_id: 1,
            title: "ok".into(),
            kind: "image".into(),
            version: "/tmp/not-a-digest.png".into(),
        },
        Reference {
            node_id: 1,
            title: "ok".into(),
            kind: "BadKind".into(),
            version: "0123456789abcdef".into(),
        },
    ] {
        let mut t = Thread::new("引用校验".into(), "svc".into(), "mdl".into());
        let mut m = Message::new(Role::User, "hi".into());
        m.refs.push(bad_ref);
        t.messages.push(m);
        assert!(store.save(&mut t).is_err());
    }

    // Unsafe proposals (disallowed action, forbidden keys, nested paths, bad status, bad shape).
    for bad_prop in [
        Proposal {
            call_id: "c1".into(),
            name: "shell_exec".into(),
            arguments: json!({}),
            status: "pending".into(),
        },
        Proposal {
            call_id: "c1".into(),
            name: "media_import".into(),
            arguments: json!({}),
            status: "pending".into(),
        },
        Proposal {
            call_id: "c1".into(),
            name: "node_create".into(),
            arguments: json!({ "prompt": "ok", "headers": { "x": "y" } }),
            status: "pending".into(),
        },
        Proposal {
            call_id: "c1".into(),
            name: "canvas_batch".into(),
            arguments: json!({ "edits": [{ "action": "text", "prompt": "/Users/alice/a.png" }] }),
            status: "pending".into(),
        },
        Proposal {
            call_id: "c1".into(),
            name: "node_create".into(),
            arguments: json!({ "prompt": "ok" }),
            status: "running".into(),
        },
        Proposal {
            call_id: "c1".into(),
            name: "node_create".into(),
            arguments: json!(["not", "an", "object"]),
            status: "pending".into(),
        },
        Proposal {
            call_id: "c1".into(),
            name: "canvas_batch".into(),
            arguments: json!({
                "a": { "b": { "c": { "d": { "e": { "f": { "g": { "h": { "i": 1 } } } } } } } }
            }),
            status: "pending".into(),
        },
    ] {
        let mut t = Thread::new("提案校验".into(), "svc".into(), "mdl".into());
        let mut m = Message::new(Role::Assistant, String::new());
        m.proposals.push(bad_prop);
        t.messages.push(m);
        assert!(store.save(&mut t).is_err());
    }

    // Oversized message count rejected.
    let mut big = Thread::new("超限".into(), "svc".into(), "mdl".into());
    for i in 0..501 {
        big.messages.push(Message::new(Role::User, format!("m{i}")));
    }
    assert!(store.save(&mut big).is_err());
    assert!(store.list().unwrap().is_empty());
}

#[test]
fn generation_proposals_preserve_canvas_and_approval_when_reopened() {
    let tmp = TempDir::new("generation");
    let project = tmp.dir("project");
    let db = tmp.path().join("device").join("conversations.sqlite");
    let store = Store::open(&db, &project).unwrap();
    let mut thread = Thread::new("分镜预演".into(), "text".into(), "demo".into());
    let mut reply = Message::new(Role::Assistant, "请逐笔确认".into());
    reply.canvas_id = Some(42);
    for (id, status) in [("shot_1", "pending"), ("shot_2", "rejected")] {
        reply.proposals.push(Proposal {
            call_id: id.into(),
            name: "propose_generation".into(),
            arguments: json!({
                "kind":"video", "title":"车站", "prompt":"晨光\n推镜",
                "reference_ids":[7, 3], "text_reference_ids":[8], "target_node_id":9,
                "video_mode":"first_last_frame", "seconds":5, "generate_audio":false
            }),
            status: status.into(),
        });
    }
    thread.messages.push(reply);
    store.save(&mut thread).unwrap();
    let mut stale = thread.clone();
    thread.messages[0].proposals[0].status = "approved".into();
    store.save(&mut thread).unwrap();
    let reopened = Store::open(&db, &project).unwrap();
    assert!(reopened.save(&mut stale).is_err());
    assert_eq!(reopened.get(thread.id).unwrap().unwrap(), thread);
    thread.messages[0].proposals[0].arguments["token"] = json!("forbidden");
    assert!(reopened.save(&mut thread).is_err());
}
