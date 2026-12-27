//! The progress and completion queues are independent. Reproduce delivery
//! between the initial drain and a second completion without scheduler timing.
use super::*;
use crate::{
    canvas::Kind,
    generation::{Driver, Progress, Receipt as ProviderReceipt},
};
use std::{fs, process::Command, time::Duration};

#[test]
fn many_lookup_results_are_bounded_and_never_evict_the_original_job() {
    let mut session = Session::default();
    let original = Receipt {
        task_id: 1,
        status: "needs_reconciliation",
        node_id: Some(9),
        take_id: None,
        message: String::new(),
        service_id: None,
        external_id: None,
        percent: None,
        kind: Some("video"),
        model_id: None,
        recoverable: true,
        created_epoch_s: 1,
        updated_epoch_s: 1,
    };
    session.jobs.receipts.push_back(original.clone());
    for id in 2..=140 {
        session.jobs.receipts.push_back(Receipt {
            task_id: id,
            status: "pending",
            node_id: None,
            ..original.clone()
        });
        session.jobs.finish_lookup(original.task_id, id);
    }
    assert_eq!(session.jobs.finished_lookups.len(), 64);
    assert_eq!(session.jobs.receipts().count(), 1);
    assert_eq!(session.list_tasks(true, true)[0].task_id, 1);
    assert!(session.jobs.receipt(76).is_none());
    assert_eq!(session.jobs.receipt(77).unwrap().status, "pending");
    assert!(session.dismiss_task(140).unwrap());
    assert!(session.jobs.receipt(140).is_none());
    assert!(session.jobs.receipt(1).unwrap().recoverable);
    assert!(session.dismiss_task(1).unwrap());
    assert!(session.jobs.finished_lookups.is_empty());
    assert!(session.list_tasks(true, true).is_empty());
}

#[test]
fn external_receipt_arriving_during_completion_is_not_lost() {
    let name = thread::current().name().unwrap().to_owned();
    if std::env::var("PAIDA_TEST_RECEIPT_RACE").as_deref() == Ok(&name) {
        check_late_receipt();
        return;
    }
    let root = std::env::temp_dir().join(format!("paida-completion-{}", uid()));
    fs::create_dir(&root).unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &name, "--nocapture"])
        .env("PAIDA_TEST_RECEIPT_RACE", &name)
        .env("PAIDA_TASK_JOURNAL_PATH", root.join("tasks.json"))
        .env("PAIDA_RECEIPTS_PATH", root.join("receipts.json"))
        .env("PAIDA_GENERATION_CONFIG", root.join("unused.json"))
        .env("PAIDA_DIALOGUE_DB", root.join("unused.sqlite"))
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(root);
    assert!(
        result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn check_late_receipt() {
    let path = task_journal_path().unwrap();
    let root = path.parent().unwrap().join("project");
    assert!(root.starts_with(std::env::temp_dir()));
    let mut session = Session::open(root.clone()).unwrap();
    let node = session.create(Kind::Video, [0., 0.], "预演", "").unwrap();
    let task = uid();
    journal::reserve(
        serde_json::from_value(serde_json::json!({
            "task_id":task, "project_key":project_key(&root), "scope":"canvas_node",
            "node_id":node, "kind":"video", "service_id":"fixture",
            "status":"running", "created_epoch_s":1, "updated_epoch_s":1
        }))
        .unwrap(),
    )
    .unwrap();

    let (release, wait) = mpsc::channel();
    let progress = session.jobs.milestones_sender();
    session.jobs.start(
        task,
        Arc::new(AtomicBool::new(false)),
        Destination::Generate(node),
        None,
        move || {
            wait.recv().unwrap();
            let receipt_path = receipts_path().unwrap();
            let mut store = ReceiptStore::load(&receipt_path);
            store.upsert(ProviderReceipt {
                external_id: "accepted-1".into(),
                service_id: "fixture".into(),
                model: "example".into(),
                driver: Driver::Tela,
                account_hash: "fixture-account".into(),
                idempotency_key: "fixture-request".into(),
                status: ReceiptStatus::Succeeded,
                attempts: 1,
                consecutive_unknown: 0,
                needs_reconciliation: false,
                created_epoch_s: 1,
                updated_epoch_s: 1,
            });
            store.save(&receipt_path).unwrap();
            progress
                .send((
                    task,
                    Progress {
                        stage: "服务已接收".into(),
                        percent: Some(0),
                        external_id: Some("accepted-1".into()),
                    },
                ))
                .unwrap();
            Err("回片下载中断".into())
        },
    );
    session.jobs.receipts.back_mut().unwrap().service_id = Some("fixture".into());

    session.collect_media();
    release.send(()).unwrap();
    // At this point another task could be publishing on the session thread.
    // Take the completion precisely as the next iteration of that loop would.
    let done = session
        .jobs
        .receiver
        .recv_timeout(Duration::from_secs(10))
        .unwrap();
    session.finish_media(done);
    session.collect_media();
    let current = session.jobs.receipt(task).unwrap();
    assert_eq!(current.status, "needs_reconciliation");
    assert_eq!(current.percent, None);
    assert_eq!(current.external_id.as_deref(), Some("accepted-1"));
    assert!(current.recoverable);
    drop(session);

    let reopened = Session::open(root).unwrap();
    let saved = reopened.jobs.receipt(task).unwrap();
    assert_eq!(saved.external_id.as_deref(), Some("accepted-1"));
    assert!(saved.recoverable);
    let journal = TaskJournal::load(&path);
    assert_eq!(
        journal.get(task).unwrap().account_hash.as_deref(),
        Some("fixture-account")
    );
}

#[test]
fn live_progress_follows_one_prompt_resets_by_stage_and_preserves_late_ids() {
    let mut session = Session::default();
    session.jobs.note("保留其他任务的通知");
    let tx = session.jobs.milestones_sender();
    for id in [10, 11] {
        session.jobs.waiting.insert(
            id,
            (Destination::Generate(8), Arc::new(AtomicBool::new(false))),
        );
        session.jobs.receipts.push_back(Receipt {
            task_id: id,
            status: "running",
            node_id: Some(8),
            take_id: None,
            message: String::new(),
            service_id: None,
            external_id: None,
            percent: None,
            kind: Some("video"),
            model_id: None,
            recoverable: false,
            created_epoch_s: 1,
            updated_epoch_s: 1,
        });
    }
    let event = |id: u64, stage: &str, percent: Option<u8>, external: Option<&str>| {
        tx.send((
            id,
            Progress {
                stage: stage.into(),
                percent,
                external_id: external.map(str::to_owned),
            },
        ))
        .unwrap();
    };
    event(10, "排队中", None, Some("a"));
    event(11, "提交到生成服务", None, None);
    assert!(session.collect_media());
    assert_eq!(session.jobs.receipt(10).unwrap().percent, None);
    event(10, "采样 3/8 步", Some(37), Some("a"));
    assert!(session.collect_media());
    let first = session.jobs.receipt(10).unwrap();
    assert_eq!(first.message, "采样 3/8 步");
    assert_eq!(first.percent, Some(37));
    assert_eq!(session.jobs.receipt(11).unwrap().percent, None);
    let announced = session.jobs.changed;
    event(10, "采样 3/8 步", Some(37), Some("a"));
    event(10, "采样 7/8 步", Some(87), Some("unrelated"));
    assert!(!session.collect_media());
    assert_eq!(session.jobs.changed, announced);
    assert_eq!(session.jobs.receipt(10).unwrap().percent, Some(37));
    event(10, "同步进度中", None, Some("a"));
    assert!(session.collect_media());
    let first = session.jobs.receipt(10).unwrap();
    assert_eq!(first.message, "同步进度中");
    assert_eq!(first.percent, None);
    event(10, "采样 8/8 步", Some(100), Some("a"));
    assert!(session.collect_media());
    assert_eq!(session.jobs.receipt(10).unwrap().status, "running");
    event(10, "正在获取结果", None, None);
    assert!(session.jobs.cancel(11));
    event(11, "采样 1/8 步", Some(12), Some("b"));
    assert!(session.collect_media());
    let first = session.jobs.receipt(10).unwrap();
    assert_eq!(first.external_id.as_deref(), Some("a"));
    assert_eq!(first.percent, None);
    assert_eq!(first.message, "正在获取结果");
    let second = session.jobs.receipt(11).unwrap();
    assert_eq!(second.external_id.as_deref(), Some("b"));
    assert_eq!(second.percent, None);
    assert_eq!(second.status, "stopping");
    assert_eq!(second.message, "正在停止接收");
    event(11, "正在获取结果", None, Some("b"));
    assert!(!session.collect_media());
    assert_eq!(session.jobs.message, "保留其他任务的通知");
    assert!(!session.jobs.has_work_outside_canvas_generation());
    for work in [Destination::New, Destination::Copy, Destination::Picture(3)] {
        session
            .jobs
            .waiting
            .insert(99, (work, Arc::new(AtomicBool::new(false))));
        assert!(session.jobs.has_work_outside_canvas_generation());
        session.jobs.waiting.remove(&99);
    }
}
