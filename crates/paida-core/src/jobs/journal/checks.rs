//! Child processes exercise the actual device path and locks with private
//! settings, receipt and journal files. No global test environment mutation.
use super::*;
use crate::Session;
use std::{
    process::Command,
    thread,
    time::{Duration, Instant},
};

const MODE: &str = "PAIDA_TEST_JOURNAL_CASE";

fn entry(task: Id, project: &Path) -> JournalEntry {
    JournalEntry {
        task_id: task,
        project_key: Some(project_key(project)),
        scope: TaskScope::CanvasNode,
        node_id: Some(1),
        kind: Some("image".into()),
        capability: Some(Capability::Image),
        service_id: "fixture".into(),
        model_id: None,
        external_id: None,
        account_hash: None,
        idempotency_key: None,
        prompt: "街景".into(),
        seed: None,
        originals: vec![],
        workflow: None,
        continuity: None,
        text_sources: vec![],
        prior: None,
        previous_prompt: String::new(),
        status: "running".into(),
        result_node_id: None,
        result_take_id: None,
        message: String::new(),
        created_epoch_s: 1,
        updated_epoch_s: 1,
    }
}

fn wait_for(path: &Path) {
    let until = Instant::now() + Duration::from_secs(20);
    while !path.exists() {
        assert!(Instant::now() < until, "child process stalled on {path:?}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn worker(mode: &str) {
    let path = task_journal_path().unwrap();
    let base = path.parent().unwrap();
    assert!(base.starts_with(std::env::temp_dir()));
    match mode {
        "reopen" => {
            let mut standalone = entry(4, base);
            standalone.scope = TaskScope::StandaloneCreation;
            standalone.project_key = None;
            standalone.node_id = None;
            update_journal_entry(|journal| {
                journal.upsert(standalone);
                true
            });
            let mut session = Session::open(base.join("project-1")).unwrap();
            let only: Vec<_> = session.jobs.receipts().collect();
            assert_eq!(only.len(), 1);
            assert_eq!(only[0].task_id, 1);
            assert_eq!(only[0].status, "interrupted");
            assert!(session.dismiss_task(2).is_err());
            let saved = TaskJournal::load(&path);
            assert_eq!(saved.get(1).unwrap().status, "interrupted");
            assert_eq!(saved.get(2).unwrap().status, "running");
            assert_eq!(saved.get(3).unwrap().status, "running");
            assert_eq!(saved.get(4).unwrap().status, "running");
            let resumed = TaskJournal::load_after_restart(&path, None).unwrap();
            for id in 1..=3 {
                assert_eq!(resumed.get(id), saved.get(id));
            }
            assert_eq!(resumed.get(4).unwrap().status, "failed");
        }
        "damaged" => {
            let project = base.join("project-1");
            let mut invalid = TaskJournal::default();
            let mut bad_path = entry(7, &project);
            bad_path.prior = Some("../invalid.png".into());
            invalid.entries.push(bad_path);
            for bytes in [
                b"unreadable JSON".to_vec(),
                br#"{"version":2,"entries":[]}"#.to_vec(),
                serde_json::to_vec(&invalid).unwrap(),
            ] {
                fs::write(&path, &bytes).unwrap();
                assert!(reserve(entry(9, &project)).is_err());
                assert!(TaskJournal::load_after_restart(&path, None).is_err());
                assert!(TaskJournal::default().save(&path).is_err());
                update_journal_entry(|journal| {
                    journal.upsert(entry(10, &project));
                    true
                });
                assert_eq!(fs::read(&path).unwrap(), bytes);
            }
        }
        _ => {
            let task = mode.parse().unwrap();
            reserve(entry(task, &base.join(format!("project-{task}")))).unwrap();
            fs::write(base.join(format!("ready-{task}")), []).unwrap();
            wait_for(&base.join("go"));
            update_journal_entry(|journal| {
                let item = journal
                    .get_mut(task)
                    .expect("lost a concurrent reservation");
                item.external_id = Some(format!("provider-{task}"));
                // Widen the read/replace interval to exercise overlap even on
                // a single-core CI runner.
                thread::sleep(Duration::from_millis(50));
                true
            });
        }
    }
}

fn child(base: &Path, mode: &str) -> std::process::Child {
    Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "jobs::journal::checks::shared_journal_is_serialized_and_project_scoped",
            "--nocapture",
        ])
        .env(MODE, mode)
        .env("PAIDA_TASK_JOURNAL_PATH", base.join("tasks.json"))
        .env("PAIDA_RECEIPTS_PATH", base.join("receipts.json"))
        .env("PAIDA_DIALOGUE_DB", base.join("messages.sqlite"))
        .env("PAIDA_GENERATION_CONFIG", base.join("model-catalogue.json"))
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap()
}

#[test]
fn shared_journal_is_serialized_and_project_scoped() {
    if let Ok(mode) = std::env::var(MODE) {
        worker(&mode);
        return;
    }
    let dir = std::env::temp_dir().join(format!("paida-locked-journal-{}", uid()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("tasks.json");
    let empty = TaskJournal::load_after_restart(&path, Some("no-project")).unwrap();
    assert!(empty.entries.is_empty());
    assert!(!path.exists() && !dir.join("tasks.json.lock").exists());
    let mut children = Vec::new();
    for task in 1..=3 {
        fs::create_dir(dir.join(format!("project-{task}"))).unwrap();
        children.push(child(&dir, &task.to_string()));
    }
    for id in 1..=3 {
        wait_for(&dir.join(format!("ready-{id}")));
    }
    fs::write(dir.join("go"), []).unwrap();
    for mut writer in children {
        assert!(writer.wait().unwrap().success());
    }
    let journal = TaskJournal::load(&dir.join("tasks.json"));
    assert_eq!(journal.entries.len(), 3);
    for task in 1..=3 {
        assert_eq!(
            journal.get(task).unwrap().external_id,
            Some(format!("provider-{task}"))
        );
    }
    for mode in ["reopen", "damaged"] {
        assert!(child(&dir, mode).wait().unwrap().success(), "{mode}");
    }
    fs::remove_dir_all(dir).unwrap();
}
