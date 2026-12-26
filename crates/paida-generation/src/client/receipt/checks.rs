//! Exercise provider callbacks directly with private files. These tests never
//! send requests, read a configured profile, or resolve a device credential.
use super::*;
use crate::{Profile, client::Wire};
use std::{sync::Barrier, thread};

struct Fixture {
    dir: PathBuf,
    path: PathBuf,
    profile: Profile,
}

impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "paida-provider-receipts-{}",
            crate::settings::nonce().unwrap()
        ));
        fs::create_dir(&dir).unwrap();
        let mut profile = Profile::new(Driver::Tela, "fixture".into());
        profile.base_url = "http://127.0.0.1:1".into();
        profile.model = "mock".into();
        Self {
            path: dir.join("receipts.json"),
            dir,
            profile,
        }
    }

    fn wire(&self, id: usize) -> Wire<'_> {
        Wire::new(
            &self.profile,
            true,
            &|_| {},
            Some("synthetic-only"),
            None,
            format!("request-{id}"),
            Some(self.path.clone()),
            None,
        )
        .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn simultaneous_provider_updates_keep_every_external_id() {
    let fixture = Fixture::new();
    fixture.wire(99).accepted("dismissed".into()).unwrap();
    let barrier = Barrier::new(7);
    thread::scope(|scope| {
        scope.spawn(|| {
            barrier.wait();
            barrier.wait();
            ReceiptStore::remove_saved(&fixture.path, "fixture", "dismissed").unwrap();
        });
        for i in 0..6 {
            let fixture = &fixture;
            let barrier = &barrier;
            scope.spawn(move || {
                let wire = fixture.wire(i);
                barrier.wait();
                wire.accepted(format!("provider-{i}")).unwrap();
                barrier.wait();
                wire.mark_succeeded();
            });
        }
    });
    let disk = ReceiptStore::load(&fixture.path);
    assert_eq!(disk.receipts.len(), 6);
    assert!(disk.get("fixture", "dismissed").is_none());
    for i in 0..6 {
        let receipt = disk.get("fixture", &format!("provider-{i}")).unwrap();
        assert_eq!(receipt.status, ReceiptStatus::Succeeded);
        assert_eq!(receipt.attempts, 2);
        assert_eq!(receipt.idempotency_key, format!("request-{i}"));
        assert_eq!(receipt.account_hash, fixture.wire(i).account);
    }
}

#[test]
fn damaged_receipts_are_not_replaced_with_a_new_store() {
    let fixture = Fixture::new();
    for bytes in [b"not JSON".as_slice(), br#"{"version":42,"receipts":[]}"#] {
        fs::write(&fixture.path, bytes).unwrap();
        let wire = fixture.wire(1);
        let blocked =
            crate::client::ensure_no_pending_duplicate(&wire, "mock", "request-1").unwrap_err();
        assert_eq!(blocked.code, "receipt_store_unavailable");
        assert!(ReceiptStore::remove_saved(&fixture.path, "fixture", "old").is_err());
        assert!(ReceiptStore::default().save(&fixture.path).is_err());
        // A task may already have been accepted before a local write fails.
        wire.accepted("provider-1".into()).unwrap();
        wire.mark_succeeded();
        assert_eq!(fs::read(&fixture.path).unwrap(), bytes);
    }
}
