//! Host-only Save As for a completed standalone take. Resolve the cache file
//! from the selected result, never from a reference, poster or project path.
//! Keep its handle across the native picker so an unrelated file replacing
//! the cache entry can never become the source of the copy.
use super::{CreateMode, CreationState, HistoryEntry, HistoryStatus, Studio};
use paida_ui::{controls, tokens::*};
use rune::{El, FileDialogOptions, Tx};
use std::{
    fs::File,
    io::{self, Read, Seek},
    path::{Path, PathBuf},
    thread::JoinHandle,
    time::Duration,
};

const UNAVAILABLE: &str = "原文件不可用，请重新选择生成结果";
const WRITE_FAILED: &str = "原文件未保存，请检查位置与剩余空间";
type Outcome<T> = Result<T, &'static str>;

/// Keep the thumbnail and the two existing groups on the same baseline.
/// The three image role buttons occupy 284 points including the thumbnail.
pub(super) struct Footer {
    pub left: f32,
    pub reuse_x: f32,
    pub reuse_width: f32,
    pub save_x: f32,
    pub save_width: f32,
    pub canvas_x: f32,
    pub canvas_width: f32,
}

pub(super) fn footer(width: f32, stage: f32, image_actions: bool) -> Footer {
    let reserved = if image_actions { 284. } else { 60. };
    let span = if image_actions { 640. } else { stage.max(420.) }.min(width);
    let left = (width - span) * 0.5;
    let gap = ((span - reserved) * 0.03).clamp(6., space::SM);
    let budget = (span - reserved - gap * 3.).min(323.);
    let reuse_width = (budget * 0.28).max(64.);
    let save_width = (budget * 0.33).max(76.);
    let canvas_width = budget - save_width - reuse_width;
    let canvas_x = left + span - canvas_width;
    let save_x = canvas_x - gap - save_width;
    Footer {
        left,
        reuse_x: save_x - gap - reuse_width,
        reuse_width,
        save_x,
        save_width,
        canvas_x,
        canvas_width,
    }
}

fn source<'a>(cs: &'a CreationState, entry: &'a HistoryEntry) -> Option<&'a Path> {
    if entry.status != HistoryStatus::Succeeded
        || entry.byte_len == 0
        || !matches!(
            (entry.mode, entry.extension),
            (CreateMode::Image, "png" | "jpg" | "webp") | (CreateMode::Video, "mp4" | "webm")
        )
    {
        return None;
    }
    let path = entry.temp_path.as_deref()?;
    (path
        == cs
            .temp_dir
            .join(format!("gen-{}.{}", entry.id, entry.extension)))
    .then_some(path)
}

fn selected(s: &Studio, id: u64) -> Option<&HistoryEntry> {
    let cs = &s.gen_ui.creation;
    if cs.wire_open || cs.selected_history != Some(id) || cs.saving_original.is_some() {
        return None;
    }
    cs.history
        .iter()
        .find(|e| e.id == id && Some(e.mode) == s.gen_ui.page() && source(cs, e).is_some())
}

struct Original {
    file: File,
    cache: PathBuf,
    bytes: u64,
    ext: &'static str,
}

fn matches_header(ext: &str, header: &[u8; 12]) -> bool {
    match ext {
        "png" => header.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" => header.starts_with(&[0xff, 0xd8, 0xff]),
        "webp" => header.starts_with(b"RIFF") && &header[8..12] == b"WEBP",
        "mp4" => matches!(&header[4..8], b"ftyp" | b"moov" | b"mdat"),
        "webm" => header.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]),
        _ => false,
    }
}

impl Original {
    fn open(cs: &CreationState, entry: &HistoryEntry) -> Outcome<Self> {
        let path = source(cs, entry).ok_or(UNAVAILABLE)?;
        let directory = cs.temp_dir.symlink_metadata().map_err(|_| UNAVAILABLE)?;
        let before = path.symlink_metadata().map_err(|_| UNAVAILABLE)?;
        if !directory.is_dir() || !before.is_file() || before.len() != entry.byte_len as u64 {
            return Err(UNAVAILABLE);
        }
        let cache = cs.temp_dir.canonicalize().map_err(|_| UNAVAILABLE)?;
        let canonical = path.canonicalize().map_err(|_| UNAVAILABLE)?;
        if canonical.parent() != Some(cache.as_path()) {
            return Err(UNAVAILABLE);
        }
        let mut file = File::open(&canonical).map_err(|_| UNAVAILABLE)?;
        let opened = file.metadata().map_err(|_| UNAVAILABLE)?;
        if !opened.is_file() || opened.len() != before.len() {
            return Err(UNAVAILABLE);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if opened.nlink() != 1 || opened.dev() != before.dev() || opened.ino() != before.ino() {
                return Err(UNAVAILABLE);
            }
        }
        let mut header = [0; 12];
        file.read_exact(&mut header).map_err(|_| UNAVAILABLE)?;
        if !matches_header(entry.extension, &header) {
            return Err(UNAVAILABLE);
        }
        file.rewind().map_err(|_| UNAVAILABLE)?;
        Ok(Self {
            file,
            cache,
            bytes: opened.len(),
            ext: entry.extension,
        })
    }

    fn destination(&self, mut path: PathBuf) -> Outcome<PathBuf> {
        if !path.is_absolute()
            || path
                .file_name()
                .is_none_or(|v| v.to_string_lossy().contains(':'))
        {
            return Err("请选择本机保存位置");
        }
        if path.extension().is_none() {
            path.set_extension(self.ext);
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !ext.eq_ignore_ascii_case(self.ext)
            && !(self.ext == "jpg" && ext.eq_ignore_ascii_case("jpeg"))
        {
            return Err("请保留原文件的扩展名");
        }
        let dir = path
            .parent()
            .ok_or(WRITE_FAILED)?
            .canonicalize()
            .map_err(|_| WRITE_FAILED)?;
        if dir.starts_with(&self.cache) {
            return Err("请选择暂存目录以外的位置");
        }
        Ok(dir.join(path.file_name().ok_or(WRITE_FAILED)?))
    }

    fn write(self, path: PathBuf) -> Outcome<()> {
        let path = self.destination(path)?;
        // Atomic non-replacement also rejects dangling destination symlinks.
        let mut output = File::create_new(&path).map_err(|err| match err.kind() {
            io::ErrorKind::AlreadyExists => "同名文件已存在，请换一个文件名",
            _ => WRITE_FAILED,
        })?;
        let mut input = self.file.take(self.bytes);
        let saved = io::copy(&mut input, &mut output).is_ok_and(|n| n == self.bytes)
            && output.sync_all().is_ok();
        if !saved {
            remove_incomplete(&output, &path);
            return Err(WRITE_FAILED);
        }
        Ok(())
    }
}

// Only unlink a partial file if the name still belongs to our newly-created
// handle. Other platforms keep the failed write rather than deleting by name.
#[cfg(unix)]
fn remove_incomplete(file: &File, path: &Path) {
    use std::os::unix::fs::MetadataExt;
    if let (Ok(ours), Ok(current)) = (file.metadata(), path.symlink_metadata())
        && ours.dev() == current.dev()
        && ours.ino() == current.ino()
    {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(not(unix))]
fn remove_incomplete(_file: &File, _path: &Path) {}

pub(super) struct Pending {
    id: u64,
    worker: JoinHandle<Outcome<()>>,
}

impl Pending {
    pub(super) fn finish(self) -> Outcome<()> {
        self.worker.join().unwrap_or(Err(WRITE_FAILED))
    }
}

fn feedback(cs: &mut CreationState, result: Outcome<()>) {
    cs.error_kind = None;
    match result {
        Ok(()) => {
            cs.error = None;
            cs.handoff_note = Some("已保存原文件".into());
        }
        Err(err) => {
            cs.error = Some(err.into());
            cs.handoff_note = None;
        }
    }
}

pub(super) fn poll(cs: &mut CreationState, tx: Option<&mut Tx>) -> bool {
    let Some(pending) = &cs.saving_original else {
        return false;
    };
    if !pending.worker.is_finished() {
        if let Some(tx) = tx {
            tx.wake_after(Duration::from_millis(100));
        }
        return false;
    }
    if let Some(save) = cs.saving_original.take() {
        feedback(cs, save.finish());
    }
    true
}

fn choose(s: &mut Studio, id: u64, tx: &mut Tx) {
    let Some(entry) = selected(s, id) else { return };
    let original = match Original::open(&s.gen_ui.creation, entry) {
        Ok(v) => v,
        Err(err) => {
            feedback(&mut s.gen_ui.creation, Err(err));
            return;
        }
    };
    let ext = entry.extension;
    let kind = if entry.mode == CreateMode::Video {
        "视频"
    } else {
        "图片"
    };
    let options = FileDialogOptions {
        title: "保存原文件".into(),
        file_name: Some(format!("拍嗒-{kind}-{id}.{ext}")),
        filters: vec![(
            format!("{} {kind}", ext.to_ascii_uppercase()),
            vec![ext.to_owned()],
        )],
        ..Default::default()
    };
    tx.save_file(options, move |s: &mut Studio, reply, tx| {
        if !selected(s, id)
            .is_some_and(|e| e.extension == ext && e.byte_len as u64 == original.bytes)
        {
            return;
        }
        let path = match reply {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(_) => {
                feedback(&mut s.gen_ui.creation, Err("无法打开保存窗口"));
                tx.instant();
                return;
            }
        };
        let cs = &mut s.gen_ui.creation;
        match std::thread::Builder::new()
            .name("paida-save-original".into())
            .spawn(move || original.write(path))
        {
            Ok(worker) => {
                cs.saving_original = Some(Pending { id, worker });
                cs.handoff_note = None;
                tx.wake_after(Duration::from_millis(50));
            }
            Err(_) => feedback(cs, Err(WRITE_FAILED)),
        }
        tx.instant();
    });
}

pub(super) fn button(s: &Studio, entry: &HistoryEntry, w: f32) -> El {
    let id = entry.id;
    let key = format!("create-save-original-{id}");
    let cs = &s.gen_ui.creation;
    let busy = cs.saving_original.is_some();
    let saving = cs.saving_original.as_ref().is_some_and(|v| v.id == id);
    let ready = source(cs, entry).is_some();
    let button = controls::button(
        &key,
        if saving {
            "保存中…"
        } else {
            "保存原文件"
        },
        w,
        metrics::ROW,
        s.session.storage.project.is_none(),
        ready && !busy,
        move |s: &mut Studio, tx| choose(s, id, tx),
    );
    paida_ui::hint::<Studio>(
        button,
        &key,
        if busy {
            "正在保存原文件"
        } else if !ready {
            UNAVAILABLE
        } else {
            "另存本次生成的原文件，无需打开项目"
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::services::media_tests::TINY_PNG;
    use paida_ui::tokens::Appearance;
    use rune::{Env, Runtime};
    use std::{fs, process::Command, time::Instant};

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let dir = std::env::temp_dir()
                .join(format!("paida-save-test-{}", paida_core::project::uid()));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn video(folder: &Folder) -> Vec<u8> {
        let file = folder.0.join("clip.mp4");
        let result = Command::new(paida_core::media::binary("ffmpeg"))
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:s=128x128:r=24:d=0.5",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=24000:cl=mono:d=0.5",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
            ])
            .arg(&file)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        fs::read(file).unwrap()
    }

    fn boot(
        folder: &Folder,
        input: &[u8],
        mode: CreateMode,
        size: (f32, f32),
        dark: bool,
    ) -> Runtime<Studio> {
        let mut s = Studio::home(folder.0.clone());
        s.shell.appearance = if dark {
            Appearance::Night
        } else {
            Appearance::Day
        };
        assert!(s.session.storage.project.is_none());
        s.gen_ui.creation.standalone_loaded = true;
        s.open_creation(mode);
        let cs = &mut s.gen_ui.creation;
        fs::create_dir_all(&cs.temp_dir).unwrap();
        let extension = super::super::runner::detect_extension(input, mode == CreateMode::Video);
        let path = cs.temp_dir.join(format!("gen-42.{extension}"));
        fs::write(&path, input).unwrap();
        let poster = cs.temp_dir.join("poster.png");
        fs::write(&poster, TINY_PNG).unwrap();
        let (poster_path, playback) = if mode == CreateMode::Video {
            super::super::preview::inspect(&cs.temp_dir, &path, 42)
        } else {
            (Some(poster), None)
        };
        cs.history.push(HistoryEntry {
            id: 42,
            mode,
            prompt: "不应出现在导出文件名的提示词".into(),
            model_id: "local-model".into(),
            service_id: "local-service".into(),
            params: cs.params.clone(),
            planned_output: None,
            temp_path: Some(path),
            poster_path,
            playback,
            shot: None,
            extension,
            byte_len: input.len(),
            status: HistoryStatus::Succeeded,
            error: None,
            error_kind: None,
            handed_off_node: None,
        });
        cs.selected_history = Some(42);
        let mut rt = Runtime::new(
            s,
            |s, cx| crate::studio::view(s, cx).key_layer(crate::studio::on_key),
            size,
            Env::new(true, 1.),
        );
        for _ in 0..4 {
            rt.frame(0.04);
        }
        rt
    }

    fn click(rt: &mut Runtime<Studio>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.02);
    }

    fn answer(rt: &mut Runtime<Studio>, path: Option<PathBuf>) {
        rt.resolve_file_dialog(path).unwrap();
        rt.frame(0.03);
        let start = Instant::now();
        while rt.state.gen_ui.creation.saving_original.is_some() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "save did not finish"
            );
            std::thread::sleep(Duration::from_millis(5));
            if rt.state.poll_creation_events() {
                rt.invalidate();
            }
            rt.frame(0.02);
        }
    }

    fn verify_layout(rt: &Runtime<Studio>, size: (f32, f32), mode: CreateMode) {
        let mut keys = vec!["creation-take-0"];
        if mode == CreateMode::Image {
            keys.extend([
                "create-use-first",
                "create-use-last",
                "create-use-reference",
            ]);
        }
        keys.extend([
            "reuse-generation",
            "create-save-original-42",
            "create-to-canvas-42",
        ]);
        let [left, top, w, h] = rt.presented("creation-viewport").unwrap().0;
        if mode == CreateMode::Video {
            let [_, y, _, height] = rt.presented("creation-video-play").unwrap().0;
            assert!(
                rt.presented("creation-take-0").unwrap().0[1] >= y + height,
                "video playback covers the result actions"
            );
        }
        let mut x_end = left;
        for key in keys {
            let [x, y, width, height] = rt
                .presented(key)
                .unwrap_or_else(|| panic!("missing {key}"))
                .0;
            assert!(
                x >= x_end - 0.5
                    && x + width <= left + w + 0.5
                    && y >= top
                    && y + height <= top + h + 0.5,
                "{key} overlaps at {size:?}"
            );
            x_end = x + width;
        }
    }

    #[test]
    fn native_save_without_a_project_keeps_png_and_mp4_bytes_including_audio() {
        let f = Folder::new();
        let movie = video(&f);
        for (i, (size, mode, dark)) in [
            ((840., 560.), CreateMode::Image, false),
            ((840., 560.), CreateMode::Video, true),
            ((1370., 932.), CreateMode::Image, true),
            ((1370., 932.), CreateMode::Video, false),
        ]
        .into_iter()
        .enumerate()
        {
            let (bytes, extension) = if mode == CreateMode::Image {
                (TINY_PNG, "png")
            } else {
                (movie.as_slice(), "mp4")
            };
            let mut rt = boot(&f, bytes, mode, size, dark);
            verify_layout(&rt, size, mode);
            click(&mut rt, "create-save-original-42");
            let (_, options) = rt.file_dialog().expect("missing native Save As");
            assert_eq!(options.title, "保存原文件");
            assert!(options.file_name.as_ref().unwrap().ends_with(extension));
            assert!(!options.file_name.as_ref().unwrap().contains("提示词"));
            assert_eq!(options.filters[0].1, vec![extension]);
            answer(&mut rt, None);
            assert!(rt.state.gen_ui.creation.handoff_note.is_none());
            let target = f.0.join(format!("保存结果-{i}"));
            click(&mut rt, "create-save-original-42");
            answer(&mut rt, Some(target.clone()));
            let saved = target.with_extension(extension);
            assert_eq!(fs::read(&saved).unwrap(), bytes);
            let cs = &rt.state.gen_ui.creation;
            assert_eq!(cs.handoff_note.as_deref(), Some("已保存原文件"));
            assert!(cs.error.is_none());
            assert!(rt.find("create-toast").is_some());
            assert!(cs.history[0].handed_off_node.is_none());
            assert!(rt.state.session.storage.project.is_none());
            let cache = cs.temp_dir.clone();
            drop(rt);
            assert!(!cache.exists());
            assert_eq!(fs::read(saved).unwrap(), bytes);
        }
    }

    #[test]
    fn destination_is_exclusive_extension_preserved_and_stale_picker_discarded() {
        let f = Folder::new();
        let mut rt = boot(&f, TINY_PNG, CreateMode::Image, (840., 560.), false);
        let path = f.0.join("occupied.png");
        fs::write(&path, b"keep existing").unwrap();
        click(&mut rt, "create-save-original-42");
        answer(&mut rt, Some(path.clone()));
        assert_eq!(fs::read(path).unwrap(), b"keep existing");
        assert!(
            rt.state
                .gen_ui
                .creation
                .error
                .as_ref()
                .unwrap()
                .contains("已存在")
        );
        let cache = rt.state.gen_ui.creation.temp_dir.clone();
        for path in [f.0.join("wrong.mp4"), cache.join("will-be-removed.png")] {
            click(&mut rt, "create-save-original-42");
            answer(&mut rt, Some(path.clone()));
            assert!(!path.exists());
        }
        let stale = f.0.join("stale.png");
        click(&mut rt, "create-save-original-42");
        rt.state.gen_ui.creation.selected_history = None;
        answer(&mut rt, Some(stale.clone()));
        assert!(!stale.exists());
    }

    #[test]
    fn compact_success_still_has_a_save_action_and_non_results_do_not() {
        let f = Folder::new();
        let mut rt = boot(&f, TINY_PNG, CreateMode::Image, (840., 560.), true);
        click(&mut rt, "create-expand-toggle");
        click(&mut rt, "create-save-original-42");
        answer(&mut rt, Some(f.0.join("compact.png")));
        assert_eq!(fs::read(f.0.join("compact.png")).unwrap(), TINY_PNG);
        click(&mut rt, "create-expand-toggle");
        for state in [HistoryStatus::Failed, HistoryStatus::Cancelled] {
            rt.state.gen_ui.creation.history[0].status = state;
            rt.invalidate();
            rt.frame(0.02);
            assert!(rt.find("create-save-original-42").is_none());
        }
    }

    #[test]
    fn first_frame_action_remains_available_for_a_two_anchor_only_video_model() {
        use paida_generation::{Capability, Catalogue, Settings};
        let f = Folder::new();
        let mut rt = boot(&f, TINY_PNG, CreateMode::Image, (840., 560.), false);
        let mut profile = super::super::workflow_catalogue().profiles()[0].clone();
        profile.models.retain(|m| m.id == "h3");
        profile.models[0].capabilities = vec![Capability::FirstLastFrame];
        profile
            .workflows
            .retain(|wf| wf.capability == Capability::FirstLastFrame);
        profile.sync_capabilities_from_models();
        rt.state.session.services = Catalogue::new(Settings {
            version: 1,
            services: vec![profile],
            defaults: Default::default(),
        })
        .unwrap();
        rt.invalidate();
        rt.frame(0.04);
        click(&mut rt, "create-use-first");
        let start = Instant::now();
        while rt.state.gen_ui.creation.loading_reference.is_some() {
            assert!(start.elapsed() < Duration::from_secs(10));
            rt.state.poll_creation_events();
            std::thread::yield_now();
        }
        let cs = &mut rt.state.gen_ui.creation;
        assert_eq!(cs.mode, CreateMode::Video);
        assert!(cs.keyframes());
        assert_eq!(cs.refs.len(), 1);
        assert!(cs.last_frame.is_none());
        cs.prompt = rune::TextEdit::new("保持机位");
        rt.invalidate();
        rt.frame(0.08);
        click(&mut rt, "create-send-btn");
        let cs = &rt.state.gen_ui.creation;
        assert!(cs.active_job.is_none());
        assert!(
            cs.error.as_ref().is_some_and(|e| e.contains("尾帧")),
            "{:?}",
            cs.error
        );
    }

    #[test]
    fn source_is_the_original_output_only_not_a_poster_or_user_reference() {
        let f = Folder::new();
        let rt = boot(&f, TINY_PNG, CreateMode::Image, (840., 560.), true);
        let cs = &rt.state.gen_ui.creation;
        let mut entry = cs.history[0].clone();
        let original = entry.temp_path.as_ref().unwrap().clone();
        let local = f.0.join("reference.png");
        fs::write(&local, TINY_PNG).unwrap();
        for other in [Some(local.clone()), entry.poster_path.clone(), None] {
            entry.temp_path = other;
            assert!(Original::open(cs, &entry).is_err());
        }
        entry.temp_path = Some(original.clone());
        entry.byte_len += 1;
        assert!(Original::open(cs, &entry).is_err());
        entry.byte_len -= 1;
        fs::write(&original, vec![b'x'; entry.byte_len]).unwrap();
        assert!(Original::open(cs, &entry).is_err());
        fs::remove_file(&original).unwrap();
        assert!(Original::open(cs, &entry).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&local, &original).unwrap();
            assert!(Original::open(cs, &entry).is_err());
            fs::remove_file(&original).unwrap();
            fs::hard_link(&local, &original).unwrap();
            assert!(Original::open(cs, &entry).is_err());
        }
    }
}
