//! Temporary, local-only binding across the two independent atomic writes.
//! Keep both existing JSON schemas readable by older clients. Never infer
//! ownership from a prompt, seed, or an idempotency key alone.
use super::{Id, JournalEntry, project_key, sha256_hex, task_journal_path};
use crate::generation::{Receipt, ReceiptStore, receipts_path};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn marker(journal: &Path, project: &str, task: Id) -> PathBuf {
    let name = sha256_hex(format!("paida-task-owner-v1/{project}/{task}").as_bytes());
    journal.with_file_name(format!(".paida-{name}.pending"))
}

fn digest(project: &str, task: Id, receipt: &Receipt) -> Option<String> {
    // Exclude mutable poll status and progress. Any change to the provider,
    // account, exact request or acceptance invalidates this local binding.
    let bytes = serde_json::to_vec(&(
        "paida-accepted-v1",
        project,
        task,
        &receipt.service_id,
        receipt.driver,
        &receipt.model,
        &receipt.account_hash,
        &receipt.idempotency_key,
        &receipt.external_id,
        receipt.created_epoch_s,
    ))
    .ok()?;
    Some(sha256_hex(&bytes))
}

/// Runs synchronously when a provider ID is first accepted, immediately
/// before the receipt store commits it. A partial marker cannot match.
pub(crate) fn prepare(root: &Path, task: Id, receipt: &Receipt) {
    let Ok(path) = task_journal_path() else {
        return;
    };
    let project = project_key(root);
    let Some(tag) = digest(&project, task, receipt) else {
        return;
    };
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    if let Ok(mut file) = opts.open(marker(&path, &project, task)) {
        let _ = file.write_all(tag.as_bytes()).and_then(|_| file.sync_all());
    }
}

/// A previous client has no marker. Keep such cases unconfirmed, even when
/// the receipt store contains an apparently identical request.
pub(super) fn restore(path: &Path, project: &str, entry: &mut JournalEntry) {
    let marker = marker(path, project, entry.task_id);
    if !fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && m.len() == 64) {
        return;
    }
    let (Ok(tag), Ok(receipts), Some(key)) = (
        fs::read_to_string(marker),
        receipts_path(),
        entry.idempotency_key.as_deref(),
    ) else {
        return;
    };
    let store = ReceiptStore::load(&receipts);
    let mut matching = store.receipts.iter().filter(|r| {
        r.service_id == entry.service_id
            && r.model == entry.model_id.as_deref().unwrap_or_default()
            && !key.is_empty()
            && r.idempotency_key == key
            && r.created_epoch_s >= entry.created_epoch_s
            && !r.external_id.is_empty()
            && !r.account_hash.is_empty()
            && entry
                .account_hash
                .as_ref()
                .is_none_or(|a| a == &r.account_hash)
            && digest(project, entry.task_id, r).as_deref() == Some(tag.as_str())
    });
    if let Some(receipt) = matching.next()
        && matching.next().is_none()
    {
        entry.external_id = Some(receipt.external_id.clone());
        entry.account_hash = Some(receipt.account_hash.clone());
    }
}

pub(crate) fn clear(path: &Path, project: &str, task: Id) {
    let _ = fs::remove_file(marker(path, project, task));
}
