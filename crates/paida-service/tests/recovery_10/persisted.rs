//! Reattach, validation and dismissal of persisted tasks.
use super::*;

#[test]
fn drift_refuses_overwrite_then_attach_as_new_creates_undoable_node() {
    let env = IsolatedEnv::new("drift");
    let mp4 = Arc::new(sample_mp4());
    let mp4_c = mp4.clone();
    let mock_url = spawn_mock(move |head, _| {
        let line = head.lines().next().unwrap_or("");
        if line.starts_with("GET /v1/videos/job_del ")
            || line.starts_with("GET /v1/videos/job_ref ")
        {
            (
                200,
                "application/json",
                vec![],
                br#"{"status":"succeeded"}"#.to_vec(),
            )
        } else if line.starts_with("GET /v1/videos/") && line.contains("/content") {
            (200, "video/mp4", vec![], mp4_c.as_ref().clone())
        } else {
            (404, "application/json", vec![], br#"{}"#.to_vec())
        }
    });

    let (dir, mut s) = env.open_project("proj");
    s.services = video_catalogue(mock_url.clone(), false);
    let ref_img_a = PathBuf::from(paida_core::project::MEDIA).join("ref-a.jpg");
    let ref_img_b = PathBuf::from(paida_core::project::MEDIA).join("ref-b.jpg");
    fs::write(dir.join(&ref_img_a), sample_png()).unwrap();
    fs::write(dir.join(&ref_img_b), sample_png()).unwrap();

    let img_node = s.create(Kind::Image, [0., 0.], "参考", "").unwrap();
    s.board.nodes.get_mut(&img_node).unwrap().image = Some(ref_img_a.clone());
    let vid_ref = s.create(Kind::Video, [300., 0.], "引用变动", "").unwrap();
    s.link(img_node, vid_ref, true).unwrap();
    let vid_del = s.create(Kind::Video, [300., 350.], "待删除", "").unwrap();
    let linked = s
        .create(Kind::Text, [10., 560.], "运镜", "镜头前推")
        .unwrap();
    let removed = s
        .create(Kind::Text, [10., 720.], "旧指令", "已断开")
        .unwrap();
    for id in [vid_ref, vid_del] {
        s.link(linked, id, true).unwrap();
        s.link(removed, id, true).unwrap();
    }
    s.flush().unwrap();

    let acct = account_hash(
        &mock_url,
        "Authorization",
        &paida_core::generation::sha256_hex(b"sk-test-secret-paida-10"),
    );
    let mut rstore = ReceiptStore::load(&env.receipts_path);
    let mut journal = TaskJournal::default();
    let pkey = project_key(&dir);
    for (task_id, ext_id, node_id, cap, originals) in [
        (
            1001u64,
            "job_ref",
            vid_ref,
            Capability::ImageToVideo,
            vec![paida_core::jobs::OriginalRef {
                node_id: img_node,
                path: ref_img_a.clone(),
            }],
        ),
        (1002u64, "job_del", vid_del, Capability::Video, vec![]),
    ] {
        rstore.upsert(paida_core::generation::Receipt {
            external_id: ext_id.into(),
            service_id: "mock-svc".into(),
            model: "vid-v1".into(),
            driver: Driver::Openai,
            account_hash: acct.clone(),
            idempotency_key: format!("k-{task_id}"),
            status: ReceiptStatus::NeedsReconciliation,
            attempts: 1,
            consecutive_unknown: 3,
            needs_reconciliation: true,
            created_epoch_s: 1,
            updated_epoch_s: 1,
        });
        journal.upsert(JournalEntry {
            task_id,
            project_key: Some(pkey.clone()),
            scope: TaskScope::CanvasNode,
            node_id: Some(node_id),
            kind: Some("video".into()),
            capability: Some(cap),
            service_id: "mock-svc".into(),
            model_id: Some("vid-v1".into()),
            external_id: Some(ext_id.into()),
            account_hash: Some(acct.clone()),
            idempotency_key: Some(format!("k-{task_id}")),
            prompt: "drifted".into(),
            seed: None,
            originals,
            workflow: None,
            continuity: None,
            text_sources: vec![removed, linked],
            prior: None,
            previous_prompt: String::new(),
            status: "needs_reconciliation".into(),
            result_node_id: None,
            result_take_id: None,
            message: String::new(),
            created_epoch_s: 1,
            updated_epoch_s: 1,
        });
    }
    rstore.save(&env.receipts_path).unwrap();
    journal.save(&env.journal_path).unwrap();
    drop(s);

    // Mutate reference image and delete second video node, then reopen.
    let mut s = Session::open(dir).unwrap();
    s.services = video_catalogue(mock_url, false);
    s.board.nodes.get_mut(&img_node).unwrap().image = Some(ref_img_b);
    s.delete(&[vid_del]).unwrap();
    s.link(removed, vid_ref, false).unwrap();
    let rev_before = s.revision;
    let access = full_gen_access();

    for tid in [1001u64, 1002u64] {
        let rt = call(
            &mut s,
            access,
            "task_reconcile",
            json!({"task_id": tid, "attach_as_new": false}),
        )
        .unwrap()["task_id"]
            .as_u64()
            .unwrap();
        wait_idle(&mut s);
        let res = call(
            &mut s,
            Access::default(),
            "task_get",
            json!({"task_id": rt}),
        )
        .unwrap();
        assert_eq!(res["status"], "failed", "{res}");
        assert!(res["message"].as_str().unwrap().contains("作为新节点导入"));
        assert_eq!(s.revision, rev_before, "drift must not dirty canvas");
    }

    // Reconciling with attach_as_new=true succeeds and is undoable.
    let before_count = s.board.nodes.len();
    let ok_t = call(
        &mut s,
        access,
        "task_reconcile",
        json!({"task_id": 1002, "attach_as_new": true}),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    wait_idle(&mut s);
    let ok_res = call(
        &mut s,
        Access::default(),
        "task_get",
        json!({"task_id": ok_t}),
    )
    .unwrap();
    assert_eq!(ok_res["status"], "completed", "{ok_res}");
    assert_eq!(s.board.nodes.len(), before_count + 1);
    let orphan = ok_res["node_id"].as_u64().unwrap();
    assert!(s.linked_texts(orphan).is_empty());
    assert!(ok_res["message"].as_str().unwrap().contains("未重连"));
    assert!(s.undo());
    assert_eq!(s.board.nodes.len(), before_count);

    let job = call(
        &mut s,
        access,
        "task_reconcile",
        json!({"task_id":1001,"attach_as_new":true}),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    wait_idle(&mut s);
    let done = call(
        &mut s,
        Access::default(),
        "task_get",
        json!({"task_id":job}),
    )
    .unwrap();
    assert_eq!(done["status"], "completed", "{done}");
    let recovered = done["node_id"].as_u64().unwrap();
    assert_eq!(s.ordered_text_inputs(recovered), [linked]);
    assert!(!s.board.has_link(removed, recovered));
    assert!(!s.board.has_link(img_node, recovered));
    assert!(s.undo());
    assert_eq!(s.board.nodes.len(), before_count);
    assert!(s.redo());
    assert_eq!(s.ordered_text_inputs(recovered), [linked]);
}

#[test]
fn account_hash_mismatch_dismiss_rules_and_model_validation() {
    let env = IsolatedEnv::new("guards");
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_c = hits.clone();
    let mock_url = spawn_mock(move |_, _| {
        hits_c.fetch_add(1, Ordering::SeqCst);
        (
            200,
            "application/json",
            vec![],
            br#"{"status":"succeeded"}"#.to_vec(),
        )
    });

    let (dir, mut s) = env.open_project("proj");
    let pkey = project_key(&dir);
    let vid = s.create(Kind::Video, [0., 0.], "V", "").unwrap();
    s.flush().unwrap();
    drop(s);

    // Seed: (1) account_hash mismatch, (2) running+external_id -> interrupted, (3) running+no ext -> failed.
    let mut rstore = ReceiptStore::load(&env.receipts_path);
    rstore.upsert(paida_core::generation::Receipt {
        external_id: "job_bad_acct".into(),
        service_id: "mock-svc".into(),
        model: "vid-v1".into(),
        driver: Driver::Openai,
        account_hash: "0000000000000000".into(),
        idempotency_key: "k-bad".into(),
        status: ReceiptStatus::NeedsReconciliation,
        attempts: 1,
        consecutive_unknown: 3,
        needs_reconciliation: true,
        created_epoch_s: 1,
        updated_epoch_s: 1,
    });
    rstore.upsert(paida_core::generation::Receipt {
        external_id: "job_int".into(),
        service_id: "mock-svc".into(),
        model: "vid-v1".into(),
        driver: Driver::Openai,
        account_hash: "1111111111111111".into(),
        idempotency_key: "k-int".into(),
        status: ReceiptStatus::Polling,
        attempts: 1,
        consecutive_unknown: 0,
        needs_reconciliation: false,
        created_epoch_s: 2,
        updated_epoch_s: 2,
    });
    rstore.save(&env.receipts_path).unwrap();

    let mut journal = TaskJournal::default();
    for (tid, ext, status, acct) in [
        (
            2001u64,
            Some("job_bad_acct"),
            "needs_reconciliation",
            Some("0000000000000000"),
        ),
        (
            2002u64,
            Some("job_int"),
            "running",
            Some("1111111111111111"),
        ),
        (2003u64, None, "running", None),
    ] {
        journal.upsert(JournalEntry {
            task_id: tid,
            project_key: Some(pkey.clone()),
            scope: TaskScope::CanvasNode,
            node_id: Some(vid),
            kind: Some("video".into()),
            capability: Some(Capability::Video),
            service_id: "mock-svc".into(),
            model_id: Some("vid-v1".into()),
            external_id: ext.map(str::to_owned),
            account_hash: acct.map(str::to_owned),
            idempotency_key: None,
            prompt: "p".into(),
            seed: None,
            originals: vec![],
            workflow: None,
            continuity: None,
            text_sources: Vec::new(),
            prior: None,
            previous_prompt: String::new(),
            status: status.into(),
            result_node_id: None,
            result_take_id: None,
            message: String::new(),
            created_epoch_s: tid,
            updated_epoch_s: tid,
        });
    }
    journal.save(&env.journal_path).unwrap();

    let mut s = Session::open(dir).unwrap();
    s.services = video_catalogue(mock_url, true);
    let access = full_gen_access();

    // Restart transition checks.
    let t_int = call(
        &mut s,
        Access::default(),
        "task_get",
        json!({"task_id": 2002}),
    )
    .unwrap();
    assert_eq!(t_int["status"], "interrupted");
    assert_eq!(t_int["recoverable"], true);
    let t_lost = call(
        &mut s,
        Access::default(),
        "task_get",
        json!({"task_id": 2003}),
    )
    .unwrap();
    assert_eq!(t_lost["status"], "failed");
    assert_eq!(t_lost["recoverable"], false);
    assert!(
        t_lost["message"]
            .as_str()
            .unwrap()
            .contains("尚未取得外部任务号")
    );

    // Account hash mismatch must reject with 0 HTTP hits.
    let rec_bad =
        call(&mut s, access, "task_reconcile", json!({"task_id": 2001})).unwrap()["task_id"]
            .as_u64()
            .unwrap();
    wait_idle(&mut s);
    let res_bad = call(
        &mut s,
        Access::default(),
        "task_get",
        json!({"task_id": rec_bad}),
    )
    .unwrap();
    assert_eq!(res_bad["status"], "failed");
    assert!(
        res_bad["message"]
            .as_str()
            .unwrap()
            .contains("凭据或服务地址已变更")
    );
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    // Model validation via generation_plan.
    assert!(
        call(
            &mut s,
            access,
            "generation_plan",
            json!({"node_id": vid, "prompt": "hi", "model": "vid-v1"})
        )
        .is_ok()
    );
    for bad_model in ["img-only", "nonexistent"] {
        let err = call(
            &mut s,
            access,
            "generation_plan",
            json!({"node_id": vid, "prompt": "hi", "model": bad_model}),
        )
        .unwrap_err();
        assert!(
            err.contains("服务未声明此模型或不支持该能力"),
            "{bad_model}: {err}"
        );
    }

    // Dismissing interrupted task succeeds and removes from journal & receipts.
    assert!(Request::parse(Access::default(), "task_dismiss", json!({"task_id": 2002})).is_err());
    let dis = call(&mut s, access, "task_dismiss", json!({"task_id": 2002})).unwrap();
    assert_eq!(dis["dismissed"], true);
    assert!(
        call(
            &mut s,
            Access::default(),
            "task_get",
            json!({"task_id": 2002})
        )
        .is_err()
    );
    assert!(TaskJournal::load(&env.journal_path).get(2002).is_none());
    assert!(
        ReceiptStore::load(&env.receipts_path)
            .get("mock-svc", "job_int")
            .is_none()
    );

    // Running task cannot be dismissed (block mock POST until assertion finishes).
    let release = Arc::new(AtomicBool::new(false));
    let rel_c = release.clone();
    let slow_url = spawn_mock(move |head, _| {
        let line = head.lines().next().unwrap_or("");
        if line.starts_with("POST /v1/videos") {
            let start = Instant::now();
            while !rel_c.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(3) {
                thread::sleep(Duration::from_millis(10));
            }
            (
                400,
                "application/json",
                vec![],
                br#"{"error":{"code":"cancelled","message":"stopped"}}"#.to_vec(),
            )
        } else {
            (404, "application/json", vec![], br#"{}"#.to_vec())
        }
    });
    s.services = video_catalogue(slow_url, true);
    let running_task = call(
        &mut s,
        access,
        "video_generate",
        json!({"node_id": vid, "prompt": "slow-job", "confirm": true}),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let dis_err = call(
        &mut s,
        access,
        "task_dismiss",
        json!({"task_id": running_task}),
    )
    .unwrap_err();
    assert!(dis_err.contains("仍在执行中"), "unexpected err: {dis_err}");
    release.store(true, Ordering::Release);
    wait_idle(&mut s);

    // Unknown fields rejected on new operations.
    for (name, bad) in [
        ("task_list", json!({"host_path": "/tmp"})),
        ("task_reconcile", json!({"task_id": 2001, "extra": true})),
        ("task_dismiss", json!({"task_id": 2001, "extra": true})),
    ] {
        assert!(Request::parse(access, name, bad).is_err(), "{name}");
    }
}
