//! Some integration tests drive real background workers. A process-local
//! environment prevents direct `cargo test --test …` from sharing any state
//! with the desktop or the other libtest threads.
use std::{env, fs, process::Command, time::SystemTime};

pub fn in_private_device(case: &str) -> bool {
    const CHILD: &str = "PAIDA_FIXTURE_PROCESS";
    if env::var(CHILD).as_deref() == Ok(case) {
        return true;
    }
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    // macOS can report the same timestamp for simultaneous test threads.
    let dir = env::temp_dir().join(format!(
        "paida-device-{}-{nonce}-{case}",
        std::process::id()
    ));
    fs::create_dir(&dir).unwrap();
    let mut cmd = Command::new(env::current_exe().unwrap());
    cmd.args(["--exact", case, "--nocapture", "--test-threads=1"]);
    cmd.env_remove("PAIDA_GENERATION_CONFIG")
        .env_remove("PAIDA_PROJECT_DIR")
        .env(CHILD, case)
        .env("HOME", &dir)
        .env("USERPROFILE", &dir)
        .env("APPDATA", &dir)
        .env("LOCALAPPDATA", &dir)
        .env("XDG_CONFIG_HOME", &dir)
        .env("XDG_DATA_HOME", &dir)
        .env("PAIDA_NO_KEYCHAIN", "1")
        .env("PAIDA_LIBRARY_DIR", dir.join("projects"))
        .env("PAIDA_DESKTOP_STATE", dir.join("desktop.json"))
        .env("PAIDA_DIALOGUE_DB", dir.join("conversations.sqlite"))
        .env("PAIDA_RECEIPTS_PATH", dir.join("receipts.json"))
        .env("PAIDA_TASK_JOURNAL_PATH", dir.join("tasks.json"));
    let output = cmd.output();
    let _ = fs::remove_dir_all(&dir);
    let output = output.unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{case} failed in a private device\n{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    false
}
