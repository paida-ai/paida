//! A media review takes a small, project-local snapshot on the owner thread.
//! Transcoding can then happen without blocking input or sharing project locks.
use super::{
    Estimate, Id, Kind, Options, Result, Session, prepare_reference_audio, prepare_reference_video,
};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    fs::File,
    io::Read,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const MAX_CACHE: usize = 96 * 1024 * 1024;
const FRESH: Duration = Duration::from_secs(300);

struct Entry {
    video: bool,
    digest: [u8; 32],
    bytes: Arc<Vec<u8>>,
    when: Instant,
}

#[derive(Clone, Default)]
pub(crate) struct ReferenceCache(Arc<Mutex<VecDeque<Entry>>>);

pub(super) fn digest(path: &Path, limit: u64) -> Result<[u8; 32]> {
    let mut file = File::open(path)
        .map_err(|_| "参考素材不可读")?
        .take(limit + 1);
    let mut hash = Sha256::new();
    let size = std::io::copy(&mut file, &mut hash).map_err(|_| "无法核对参考素材")?;
    if size == 0 || size > limit {
        return Err("参考素材为空或超过大小上限".into());
    }
    Ok(hash.finalize().into())
}

impl ReferenceCache {
    pub(super) fn normalized(&self, path: &Path, video: bool) -> Result<(Vec<u8>, String)> {
        let limit = if video { 512 } else { 64 } * 1024 * 1024;
        let key = digest(path, limit)?;
        let hex = format!("{:x}", sha2::digest::Output::<Sha256>::from(key));
        let hit = self.0.lock().ok().and_then(|mut q| {
            q.retain(|e| e.when.elapsed() < FRESH);
            q.iter()
                .find(|e| e.video == video && e.digest == key)
                .map(|e| e.bytes.clone())
        });
        if let Some(bytes) = hit {
            return Ok(((*bytes).clone(), hex));
        }
        let bytes = if video {
            prepare_reference_video(path)?
        } else {
            prepare_reference_audio(path)?
        };
        if key != digest(path, limit)? {
            return Err("参考素材在读取时已变化，请重新预检".into());
        }
        if bytes.len() <= MAX_CACHE
            && let Ok(mut q) = self.0.lock()
        {
            q.retain(|e| e.when.elapsed() < FRESH && (e.digest != key || e.video != video));
            let mut size = q.iter().map(|e| e.bytes.len()).sum::<usize>() + bytes.len();
            while q.len() >= 6 || size > MAX_CACHE {
                let Some(stale) = q.pop_front() else {
                    break;
                };
                size -= stale.bytes.len();
            }
            q.push_back(Entry {
                video,
                digest: key,
                bytes: Arc::new(bytes.clone()),
                when: Instant::now(),
            });
        }
        Ok((bytes, hex))
    }
}

impl Session {
    pub fn generation_probe(
        &self,
        id: Id,
        kind: Kind,
        prompt: &str,
        options: Options,
    ) -> impl FnOnce() -> Result<Estimate> + Send + 'static {
        let local = prompt.to_owned();
        let ready = self.storage.project.is_some();
        let root = self.root.clone();
        let services = self.services.clone();
        let target = self.board.get(id).cloned();
        let cache = self.reference_cache.clone();
        let links = self.board.inputs(id);
        let mut source_ids = links.clone();
        source_ids.extend(options.references.iter().flatten().copied());
        source_ids.extend(options.first_frame_id);
        source_ids.extend(options.last_frame_id);
        let pack = options
            .continuity_pack_id
            .and_then(|pid| self.board.continuity_packs.get(&pid).cloned());
        if let Some(p) = &pack {
            source_ids.extend(p.ordered_assets().into_iter().map(|(aid, _)| aid));
            if let Some(anchor) = &p.stage_anchor {
                source_ids.push(anchor.stage_node_id);
            }
        }
        source_ids.sort_unstable();
        source_ids.dedup();
        let nodes = source_ids
            .iter()
            .filter_map(|source| self.board.project_node(*source).cloned())
            .collect::<Vec<_>>();
        move || {
            if !ready {
                return Err("请先打开项目".into());
            }
            let mut probe = Session::default();
            probe.root = root;
            probe.services = services;
            probe.reference_cache = cache;
            if let Some(p) = pack {
                probe.board.continuity_packs.insert(p.id, p);
            }
            probe.board.put(target.ok_or("生成节点不存在")?);
            for node in nodes {
                probe.board.put(node);
            }
            for source in links {
                probe.board.connect(source, id);
            }
            probe
                .plan_from_inputs(id, kind, &local, options)?
                .estimate()
        }
    }
}
