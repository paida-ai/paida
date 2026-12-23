use super::*;
use std::sync::atomic::AtomicUsize;

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("paida-test-{tag}-{}", crate::project::uid()));
        fs::create_dir(&dir).expect("exclusive temp dir");
        Self(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn poll_uses_wake_after_only_without_waker_and_cancels_on_wrong_context() {
    let mut files = FileList::default();
    let (_send_no_wake, rx_no_wake) = mpsc::channel();
    let cancel_no_wake = Arc::new(AtomicBool::new(false));
    files.pending = Some(PendingScan {
        id: 1,
        cancel: Arc::clone(&cancel_no_wake),
        has_waker: false,
        context: None,
        rx: rx_no_wake,
    });
    let mut wakes = 0;
    assert!(!files.poll_with(true, || wakes += 1));
    assert_eq!(wakes, 1);
    assert!(files.loading());

    let (_send_with_wake, rx_with_wake) = mpsc::channel();
    let cancel_with_wake = Arc::new(AtomicBool::new(false));
    files.pending = Some(PendingScan {
        id: 2,
        cancel: Arc::clone(&cancel_with_wake),
        has_waker: true,
        context: None,
        rx: rx_with_wake,
    });
    assert!(cancel_no_wake.load(Ordering::Acquire));
    wakes = 0;
    assert!(!files.poll_with(true, || wakes += 1));
    assert_eq!(wakes, 0);
    assert!(files.loading());

    assert!(files.poll_with(false, || wakes += 1));
    assert!(cancel_with_wake.load(Ordering::Acquire));
    assert!(!files.loading());
    assert!(files.root.is_none());
    assert!(files.paths.is_empty());
}

#[test]
fn scan_invokes_waker_ignores_hidden_and_stale_id() {
    let tmp = TempDir::new("waker");
    fs::write(tmp.0.join("a.png"), b"").expect("write image");
    fs::write(tmp.0.join(".hidden.png"), b"").expect("write hidden");
    fs::write(tmp.0.join("notes.txt"), b"txt").expect("write text");

    let mut files = FileList::default();
    let (send_stale, rx_stale) = mpsc::channel();
    let stale_cancel = Arc::new(AtomicBool::new(false));
    files.pending = Some(PendingScan {
        id: 99,
        cancel: Arc::clone(&stale_cancel),
        has_waker: true,
        context: None,
        rx: rx_stale,
    });
    send_stale
        .send(ScanOutcome {
            id: 98,
            result: Ok((PathBuf::from("/wrong"), vec![PathBuf::from("/wrong/x.png")])),
        })
        .expect("send stale outcome");
    assert!(files.poll_with(true, || {}));
    assert!(stale_cancel.load(Ordering::Acquire));
    assert!(files.root.is_none());

    let (old_send, old_rx) = mpsc::channel();
    let old_cancel = Arc::new(AtomicBool::new(false));
    files.pending = Some(PendingScan {
        id: 100,
        cancel: Arc::clone(&old_cancel),
        has_waker: true,
        context: None,
        rx: old_rx,
    });

    let waked = Arc::new(AtomicUsize::new(0));
    let waked_cb = Arc::clone(&waked);
    let waker: Waker = Arc::new(move || {
        waked_cb.fetch_add(1, Ordering::Release);
    });
    files.scan(tmp.0.clone(), Some(waker));
    assert!(old_cancel.load(Ordering::Acquire));
    assert!(
        old_send
            .send(ScanOutcome {
                id: 100,
                result: Ok((PathBuf::from("/old"), vec![])),
            })
            .is_err()
    );

    let start = Instant::now();
    while waked.load(Ordering::Acquire) == 0 && start.elapsed() < Duration::from_secs(5) {
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(waked.load(Ordering::Acquire), 1);

    let mut fallback_wakes = 0;
    assert!(files.poll_with(true, || fallback_wakes += 1));
    assert_eq!(fallback_wakes, 0);
    assert!(!files.loading());
    assert_eq!(files.root, Some(tmp.0.clone()));
    assert_eq!(files.paths, vec![tmp.0.join("a.png")]);
    assert!(!files.limited);
}

#[test]
fn media_files_caps_scan_at_max_files_and_honors_cancel() {
    let tmp = TempDir::new("cap");
    for i in 0..(MAX_FILES + 2) {
        fs::write(tmp.0.join(format!("f_{i:04}.png")), b"").expect("write dummy");
    }
    assert!(media_files(&tmp.0, &AtomicBool::new(true)).is_none());

    let list = media_files(&tmp.0, &AtomicBool::new(false))
        .expect("not cancelled")
        .expect("read dir");
    assert_eq!(list.len(), MAX_FILES + 1);

    let mut files = FileList::default();
    files.set_scan_result(tmp.0.clone(), list);
    assert_eq!(files.paths.len(), MAX_FILES);
    assert!(files.limited);
}

#[test]
fn scan_context_rejects_mismatched_project_tab_stage_section_or_dialog() {
    let mut s = Studio::home(PathBuf::from("/tmp"));
    s.session.root = PathBuf::from("/virtual/a");
    s.shell.desk.active = Some(PathBuf::from("/virtual/a"));
    s.shell.home_visible = false;
    s.shell.work.stage = Stage::Canvas;
    s.shell.shelf.open = true;
    let ctx = ScanContext::capture(&s, Source::Canvas);
    assert!(ctx.matches(&s, true));
    assert!(ctx.matches(&s, false));

    s.session.root = PathBuf::from("/virtual/b");
    assert!(!ctx.matches(&s, false));
    s.session.root = PathBuf::from("/virtual/a");

    s.shell.desk.active = Some(PathBuf::from("/virtual/b"));
    assert!(!ctx.matches(&s, false));
    s.shell.desk.active = Some(PathBuf::from("/virtual/a"));

    s.shell.home_visible = true;
    assert!(!ctx.matches(&s, false));
    s.shell.home_visible = false;

    s.shell.work.stage = Stage::Script;
    assert!(!ctx.matches(&s, false));
    s.shell.work.stage = Stage::Canvas;

    s.shell.hub.dialog = Some(Dialog::Files(Source::Director));
    assert!(!ctx.matches(&s, false));
    s.shell.hub.dialog = Some(Dialog::Pick(Source::Canvas));
    assert!(ctx.matches(&s, true));
    assert!(!ctx.matches(&s, false));
    s.shell.hub.dialog = Some(Dialog::Files(Source::Canvas));
    assert!(ctx.matches(&s, false));
    s.shell.hub.dialog = None;

    s.shell.shelf.open = false;
    assert!(!ctx.matches(&s, false));
    s.shell.shelf.open = true;
    assert!(ctx.matches(&s, false));

    s.shell.home_visible = true;
    s.shell.hub.section = Section::Create;
    let home_ctx = ScanContext::capture(&s, Source::Home);
    assert!(home_ctx.matches(&s, false));
    s.shell.hub.section = Section::Drama;
    assert!(!home_ctx.matches(&s, false));
}
