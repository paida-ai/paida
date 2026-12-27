//! The user selects a folder. Only leaf media names are indexed, off the
//! render thread. Importing one file never links or copies the whole folder.
use super::*;
use rune::{FileDialogOptions, SurfaceFit, Waker};
use std::{
    cell::RefCell,
    fs,
    io::Read,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};
pub(super) const MAX_SCRIPT: usize = 32768;
const MAX_FILES: usize = 2048;
pub(super) const PAGE: usize = 12;
const FILE_PROBE_TTL: Duration = Duration::from_secs(2);

pub(super) fn multiline(s: &str) -> TextEdit {
    TextEdit::new(s).with_return_inserts_newline(true)
}

#[derive(Clone)]
pub(in crate::studio::shell) struct Attachment {
    pub path: PathBuf,
}
impl Attachment {
    pub(super) fn preview(&self, s: &Studio, w: f32, h: f32, r: f32) -> El {
        let plate = el().size(w, h).radius(r).clip_rounded(r).fill(c(CARD));
        if !image(&self.path) {
            return plate
                .center()
                .child(icon("video", metrics::TOOL_ICON, LESS));
        }
        let image = s.pictures.file_resized(
            &self.path,
            [(w * 2.).ceil(), (h * 2.).ceil()],
            1.,
            SurfaceFit::Fill,
        );
        if s.snapshot {
            let _ = image.wait();
        }
        plate
            .fill(c(MEDIA_TILE))
            .child(el().size(w, h).pixels_fit(image.pixels(), SurfaceFit::Fill))
    }
    pub(super) fn remove_button(&self, s: &Studio, source: Source) -> El {
        let button = controls::action(
            "remove-idea",
            "移除参考",
            36.,
            30.,
            move |s: &mut Studio, _| {
                if source == Source::Drama {
                    s.shell.hub.script_asset = None;
                } else {
                    s.shell.hub.asset = None;
                }
            },
        )
        .radius(radius::SMALL)
        .hover(c(TOOL.hover))
        .press(c(TOOL.pressed))
        .child(self.preview(s, 36., 30., radius::SMALL))
        .child(
            rect(23., -3., 15., 15., 8., PAPER)
                .center()
                .child(icon("close", 11., INK)),
        );
        paida_ui::hint::<Studio>(button, "remove-idea", "移除参考")
    }
}

#[derive(Clone, PartialEq, Eq)]
struct ScanContext {
    project: PathBuf,
    active_tab: Option<PathBuf>,
    home_visible: bool,
    source: Source,
    section: Section,
    stage: Stage,
    origin_shelf_open: bool,
}
impl ScanContext {
    fn capture(s: &Studio, source: Source) -> Self {
        Self {
            project: s.session.root.clone(),
            active_tab: s.shell.desk.active.clone(),
            home_visible: s.shell.home_visible,
            source,
            section: s.shell.hub.section,
            stage: s.shell.work.stage,
            origin_shelf_open: s.shell.shelf.open
                || (s.shell.work.stage == Stage::Assets && s.shell.work.production.open),
        }
    }
    fn matches(&self, s: &Studio, allow_pick: bool) -> bool {
        if s.project_transition_pending()
            || s.session.root != self.project
            || s.shell.desk.active != self.active_tab
            || s.shell.home_visible != self.home_visible
        {
            return false;
        }
        if self.home_visible && s.shell.hub.section != self.section {
            return false;
        }
        if !self.home_visible && s.shell.work.stage != self.stage {
            return false;
        }
        if self.origin_shelf_open
            && !s.shell.shelf.open
            && !(s.shell.work.stage == Stage::Assets && s.shell.work.production.open)
        {
            return false;
        }
        match s.shell.hub.dialog {
            Some(Dialog::Files(src)) => src == self.source,
            Some(Dialog::Pick(src)) => allow_pick && src == self.source,
            Some(_) => false,
            None => true,
        }
    }
}

struct ScanOutcome {
    id: u64,
    result: Result<(PathBuf, Vec<PathBuf>), String>,
}

struct PendingScan {
    id: u64,
    cancel: Arc<AtomicBool>,
    has_waker: bool,
    context: Option<ScanContext>,
    rx: Receiver<ScanOutcome>,
}
impl Drop for PendingScan {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[derive(Clone, PartialEq, Eq)]
struct FilterKey {
    kind: Option<Kind>,
    only_pano: bool,
    query: String,
}

struct FileEntry {
    name: String,
    name_lower: String,
    ext_upper: String,
    is_image: bool,
    is_video: bool,
    is_audio: bool,
    safe_file: Option<(bool, Instant)>,
}
impl FileEntry {
    fn from_path(path: &Path) -> Self {
        let ext_raw = path.extension().and_then(|x| x.to_str()).unwrap_or("");
        let is_image = is_image_ext(ext_raw);
        let is_video = !is_image && is_video_ext(ext_raw);
        let is_audio = !is_image && !is_video && paida_core::audio::is_audio_extension(ext_raw);
        let ext_upper = ext_raw.to_ascii_uppercase();
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let name_lower = name.to_lowercase();
        Self {
            name,
            name_lower,
            ext_upper,
            is_image,
            is_video,
            is_audio,
            safe_file: None,
        }
    }
    fn matches(&self, kind: Option<Kind>, only_pano: bool, query: &str) -> bool {
        if only_pano {
            return false;
        }
        let kind_ok = match kind {
            None => true,
            Some(Kind::Image) => self.is_image,
            Some(Kind::Video) => self.is_video,
            Some(Kind::Audio) => self.is_audio,
            Some(Kind::Text | Kind::Stage3D | Kind::Timeline) => false,
        };
        kind_ok && (query.is_empty() || self.name_lower.contains(query))
    }
}

#[derive(Default)]
struct FolderCache {
    revision: u64,
    root: Option<PathBuf>,
    len: usize,
    first_path: Option<PathBuf>,
    last_path: Option<PathBuf>,
    entries: Vec<FileEntry>,
    filter_key: Option<FilterKey>,
    matched: Vec<usize>,
    #[cfg(test)]
    rebuild_count: usize,
    #[cfg(test)]
    filter_count: usize,
    #[cfg(test)]
    probe_count: usize,
}
impl FolderCache {
    fn clear(&mut self, revision: u64) {
        self.revision = revision;
        self.root = None;
        self.len = 0;
        self.first_path = None;
        self.last_path = None;
        self.entries.clear();
        self.filter_key = None;
        self.matched.clear();
    }
    fn header_matches(&self, revision: u64, root: &Option<PathBuf>, paths: &[PathBuf]) -> bool {
        self.revision == revision
            && self.root == *root
            && self.len == paths.len()
            && self.first_path.as_deref() == paths.first().map(PathBuf::as_path)
            && self.last_path.as_deref() == paths.last().map(PathBuf::as_path)
            && self.entries.len() == paths.len()
    }
    fn rebuild(&mut self, revision: u64, root: &Option<PathBuf>, paths: &[PathBuf]) {
        self.revision = revision;
        self.root.clone_from(root);
        self.len = paths.len();
        self.first_path = paths.first().cloned();
        self.last_path = paths.last().cloned();
        self.entries.clear();
        self.entries
            .extend(paths.iter().map(|p| FileEntry::from_path(p)));
        self.filter_key = None;
        self.matched.clear();
        #[cfg(test)]
        {
            self.rebuild_count += 1;
        }
    }
    fn apply_filter(&mut self, kind: Option<Kind>, only_pano: bool, query: &str) {
        let same = self.filter_key.as_ref().is_some_and(|key| {
            key.kind == kind && key.only_pano == only_pano && key.query == query
        });
        if same {
            return;
        }
        self.matched.clear();
        if !only_pano && kind != Some(Kind::Text) {
            for (idx, entry) in self.entries.iter().enumerate() {
                if entry.matches(kind, only_pano, query) {
                    self.matched.push(idx);
                }
            }
        }
        match &mut self.filter_key {
            Some(key) => {
                key.kind = kind;
                key.only_pano = only_pano;
                key.query.clear();
                key.query.push_str(query);
            }
            None => {
                self.filter_key = Some(FilterKey {
                    kind,
                    only_pano,
                    query: query.to_owned(),
                });
            }
        }
        #[cfg(test)]
        {
            self.filter_count += 1;
        }
    }
}

pub(in crate::studio::shell) struct FolderPageItem {
    pub path: PathBuf,
    pub name: String,
    pub ext_upper: String,
    pub is_image: bool,
    pub is_video: bool,
    pub is_audio: bool,
    pub safe_image: bool,
}

pub(in crate::studio::shell) struct FolderPage {
    pub total: usize,
    pub page: usize,
    pub total_pages: usize,
    pub items: Vec<FolderPageItem>,
}

#[derive(Default)]
pub(in crate::studio::shell) struct FileList {
    pub root: Option<PathBuf>,
    pub paths: Vec<PathBuf>,
    pub first: usize,
    pub limited: bool,
    pending: Option<PendingScan>,
    pub message: Option<String>,
    next_scan: u64,
    revision: u64,
    cache: RefCell<FolderCache>,
}
impl FileList {
    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }
    pub(in crate::studio::shell) fn cancel(&mut self) {
        if let Some(pending) = self.pending.take() {
            pending.cancel.store(true, Ordering::Release);
        }
    }
    pub(in crate::studio::shell) fn clear(&mut self) {
        self.cancel();
        self.root = None;
        self.paths.clear();
        self.first = 0;
        self.limited = false;
        self.message = None;
        self.revision = self.revision.wrapping_add(1);
        self.cache.borrow_mut().clear(self.revision);
    }
    fn set_scan_result(&mut self, path: PathBuf, mut list: Vec<PathBuf>) {
        self.root = Some(path);
        self.limited = list.len() > MAX_FILES;
        list.truncate(MAX_FILES);
        self.paths = list;
        self.first = 0;
        self.message = None;
        self.revision = self.revision.wrapping_add(1);
        self.cache.borrow_mut().clear(self.revision);
    }
    #[cfg(test)]
    fn scan(&mut self, path: PathBuf, waker: Option<Waker>) {
        self.scan_with_context(path, waker, None);
    }
    fn scan_with_context(
        &mut self,
        path: PathBuf,
        waker: Option<Waker>,
        context: Option<ScanContext>,
    ) {
        self.cancel();
        let id = self.next_scan.wrapping_add(1);
        self.next_scan = id;
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let has_waker = waker.is_some();
        let (send, rx) = mpsc::channel();
        self.first = 0;
        self.message = None;
        let spawned = thread::Builder::new()
            .name("paida-files".into())
            .spawn(move || {
                let result = media_files(&path, &worker_cancel);
                if worker_cancel.load(Ordering::Acquire) {
                    return;
                }
                if let Some(files) = result
                    && send
                        .send(ScanOutcome {
                            id,
                            result: files.map(|list| (path, list)),
                        })
                        .is_ok()
                    && let Some(wake) = waker
                {
                    wake();
                }
            });
        match spawned {
            Ok(_) => {
                self.pending = Some(PendingScan {
                    id,
                    cancel,
                    has_waker,
                    context,
                    rx,
                });
            }
            Err(_) => {
                cancel.store(true, Ordering::Release);
                self.message = Some("无法开始读取文件夹，请重试".into());
            }
        }
    }
    fn poll_with(&mut self, context_ok: bool, on_empty_without_waker: impl FnOnce()) -> bool {
        if !context_ok {
            if self.pending.is_some() {
                self.cancel();
                return true;
            }
            return false;
        }
        let outcome = {
            let Some(pending) = &self.pending else {
                return false;
            };
            match pending.rx.try_recv() {
                Ok(outcome) => {
                    if outcome.id != pending.id || pending.cancel.load(Ordering::Acquire) {
                        None
                    } else {
                        Some(Ok(outcome.result))
                    }
                }
                Err(TryRecvError::Disconnected) => Some(Err(())),
                Err(TryRecvError::Empty) => {
                    if !pending.has_waker {
                        on_empty_without_waker();
                    }
                    return false;
                }
            }
        };
        match outcome {
            None => {
                self.cancel();
                true
            }
            Some(Err(())) => {
                self.message = Some("读取中断，请重新选择文件夹".into());
                self.pending = None;
                true
            }
            Some(Ok(Ok((path, list)))) => {
                self.set_scan_result(path, list);
                self.pending = None;
                true
            }
            Some(Ok(Err(e))) => {
                self.message = Some(e);
                self.pending = None;
                true
            }
        }
    }
    pub(in crate::studio::shell) fn folder_page(
        &self,
        kind: Option<Kind>,
        only_pano: bool,
        query: &str,
        requested_page: usize,
        page_size: usize,
        probe_thumbs: bool,
    ) -> FolderPage {
        let page_size = page_size.max(1);
        let mut cache_guard = self.cache.borrow_mut();
        let cache = &mut *cache_guard;
        if !cache.header_matches(self.revision, &self.root, &self.paths) {
            cache.rebuild(self.revision, &self.root, &self.paths);
        }
        cache.apply_filter(kind, only_pano, query);

        let page_bounds = |total: usize| {
            let total_pages = total.div_ceil(page_size).max(1);
            let page = requested_page.min(total_pages - 1);
            let start = page_size * page;
            let end = (start + page_size).min(total);
            (page, total_pages, start, end)
        };
        let (mut page, mut total_pages, mut start, mut end) = page_bounds(cache.matched.len());
        let stale_visible = cache.matched[start..end].iter().any(|&idx| {
            self.paths[idx]
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                != cache.entries[idx].name.as_str()
        });
        if stale_visible {
            cache.rebuild(self.revision, &self.root, &self.paths);
            cache.apply_filter(kind, only_pano, query);
            (page, total_pages, start, end) = page_bounds(cache.matched.len());
        }

        let total = cache.matched.len();
        let now = probe_thumbs.then(Instant::now);
        let mut items = Vec::with_capacity(end - start);
        for pos in start..end {
            let idx = cache.matched[pos];
            let path = &self.paths[idx];
            let entry = &mut cache.entries[idx];
            let safe_image = match (entry.is_image, now) {
                (true, Some(now)) => match entry.safe_file {
                    Some((ok, at)) if now.duration_since(at) < FILE_PROBE_TTL => ok,
                    _ => {
                        #[cfg(test)]
                        {
                            cache.probe_count += 1;
                        }
                        let ok = path
                            .symlink_metadata()
                            .ok()
                            .is_some_and(|m| m.is_file() && !m.is_symlink());
                        entry.safe_file = Some((ok, now));
                        ok
                    }
                },
                _ => false,
            };
            items.push(FolderPageItem {
                path: path.clone(),
                name: entry.name.clone(),
                ext_upper: entry.ext_upper.clone(),
                is_image: entry.is_image,
                is_video: entry.is_video,
                is_audio: entry.is_audio,
                safe_image,
            });
        }
        FolderPage {
            total,
            page,
            total_pages,
            items,
        }
    }
    #[cfg(test)]
    pub(in crate::studio::shell) fn cache_stats(&self) -> (usize, usize, usize) {
        let cache = self.cache.borrow();
        (cache.rebuild_count, cache.filter_count, cache.probe_count)
    }
}
fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}
fn is_image_ext(ext: &str) -> bool {
    ext.eq_ignore_ascii_case("jpg")
        || ext.eq_ignore_ascii_case("jpeg")
        || ext.eq_ignore_ascii_case("png")
        || ext.eq_ignore_ascii_case("webp")
}
fn is_video_ext(ext: &str) -> bool {
    ext.eq_ignore_ascii_case("mp4")
        || ext.eq_ignore_ascii_case("mov")
        || ext.eq_ignore_ascii_case("mkv")
        || ext.eq_ignore_ascii_case("webm")
        || ext.eq_ignore_ascii_case("m4v")
}
fn image(path: &Path) -> bool {
    path.extension()
        .and_then(|x| x.to_str())
        .is_some_and(is_image_ext)
}
fn video(path: &Path) -> bool {
    path.extension()
        .and_then(|x| x.to_str())
        .is_some_and(is_video_ext)
}
fn audio(path: &Path) -> bool {
    path.extension()
        .and_then(|x| x.to_str())
        .is_some_and(paida_core::audio::is_audio_extension)
}
fn media_files(dir: &Path, cancel: &AtomicBool) -> Option<Result<Vec<PathBuf>, String>> {
    if cancel.load(Ordering::Acquire) {
        return None;
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return Some(Err("无法读取这个文件夹，请检查访问权限".to_owned())),
    };
    let mut files = vec![];
    for item in entries.flatten() {
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        let name = item.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let name_path = Path::new(&name);
        if !image(name_path) && !video(name_path) && !audio(name_path) {
            continue;
        }
        if !item.file_type().is_ok_and(|v| v.is_file()) {
            continue;
        }
        files.push(item.path());
        if files.len() > MAX_FILES {
            break;
        }
    }
    if cancel.load(Ordering::Acquire) {
        return None;
    }
    files.sort_unstable();
    Some(Ok(files))
}
fn read_script(path: &Path) -> Result<String, String> {
    if !matches!(extension(path).as_str(), "txt" | "md" | "fountain")
        || !path.metadata().is_ok_and(|m| m.is_file())
    {
        return Err("请选择 TXT、Markdown 或 Fountain 剧本".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take((MAX_SCRIPT + 4) as u64).read_to_end(&mut bytes))
        .map_err(|_| "无法读取剧本".to_owned())?;
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    if bytes.len() > MAX_SCRIPT {
        return Err("单份剧本上限 32 KiB，请分段导入".into());
    }
    let script = std::str::from_utf8(bytes).map_err(|_| "请将剧本保存为 UTF-8 文本".to_owned())?;
    if script.trim().is_empty() || script.contains('\0') {
        return Err("请使用有内容的纯文本剧本".into());
    }
    Ok(script.to_owned())
}
impl Studio {
    pub(in crate::studio) const SCRIPT_BYTES: usize = MAX_SCRIPT;

    pub(in crate::studio) fn read_card_script(path: &Path) -> Result<String, String> {
        read_script(path)
    }

    pub(in crate::studio::shell) fn poll_links(&mut self, tx: &mut Tx) -> bool {
        let context_ok = self
            .shell
            .hub
            .files
            .pending
            .as_ref()
            .and_then(|p| p.context.as_ref())
            .is_none_or(|ctx| ctx.matches(self, false));
        self.shell
            .hub
            .files
            .poll_with(context_ok, || tx.wake_after(duration::FRAME))
    }
    pub(in crate::studio::shell) fn link_folder(&mut self, source: Source, tx: &mut Tx) {
        if self.shell.hub.files.root.is_some() {
            self.show_dialog(Dialog::Files(source));
        } else {
            self.choose_media_folder(source, tx);
        }
    }
    pub(in crate::studio::shell) fn choose_media_folder(&mut self, source: Source, tx: &mut Tx) {
        let context = ScanContext::capture(self, source);
        tx.open_folder(
            FileDialogOptions {
                title: "选择素材文件夹".into(),
                ..Default::default()
            },
            move |s: &mut Studio, r, tx| {
                if !context.matches(s, true) {
                    return;
                }
                match r {
                    Ok(Some(path)) => {
                        let waker = s.waker.clone();
                        s.shell
                            .hub
                            .files
                            .scan_with_context(path, waker, Some(context.clone()));
                        s.show_dialog(Dialog::Files(source));
                        tx.instant();
                    }
                    Ok(None) => {}
                    Err(e) => s.session.jobs.note(format!("选择文件夹失败，{e}")),
                }
            },
        );
    }
    pub(in crate::studio::shell) fn use_file(
        &mut self,
        path: PathBuf,
        source: Source,
        tool: Option<Tool>,
    ) {
        if !image(&path) && (tool.is_some() || (!video(&path) && !audio(&path))) || !path.is_file()
        {
            self.session.jobs.note(if tool.is_some() {
                "请选择可读取的图片"
            } else {
                "请选择可读取的图片、视频或音频"
            });
            return;
        }
        self.dismiss_hub();
        if self.shell.home_visible && (tool.is_some() || source == Source::Canvas) {
            self.launch(None, Intent::Media(path, tool));
        } else if source == Source::Canvas || tool.is_some() {
            self.enter_stage(self.shell.work.canvas());
            self.attach_intake(path, tool.map(Arrival::Retouch));
        } else if source == Source::Director {
            self.attach_intake(path, Some(Arrival::Mention));
        } else if source == Source::Drama {
            self.shell.hub.script_asset = Some(Attachment { path });
        } else {
            self.shell.hub.asset = Some(Attachment { path });
        }
    }
    pub(in crate::studio::shell) fn request_file(
        &mut self,
        source: Source,
        tool: Option<Tool>,
        tx: &mut Tx,
    ) {
        let project = self.session.root.clone();
        let mut extensions = vec!["png", "jpg", "jpeg", "webp"];
        if tool.is_none() {
            extensions.extend(["mp4", "mov", "m4v", "mkv", "webm"]);
            extensions.extend(paida_core::audio::AUDIO_EXTENSIONS);
        }
        let options = FileDialogOptions {
            title: "选择一份参考素材".into(),
            filters: vec![(
                "素材".into(),
                extensions.into_iter().map(str::to_owned).collect(),
            )],
            ..Default::default()
        };
        tx.open_files(options, move |s: &mut Studio, r, tx| {
            if s.project_transition_pending() || s.session.root != project {
                return;
            }
            match r {
                Ok(Some(mut paths)) if paths.len() == 1 => {
                    s.use_file(paths.remove(0), source, tool)
                }
                Ok(Some(_)) => s.session.jobs.note("每次请选择一份参考素材".to_owned()),
                Ok(None) => {}
                Err(e) => s.session.jobs.note(format!("选择素材失败，{e}")),
            }
            tx.instant();
        });
    }
    pub(in crate::studio::shell) fn append_script(&mut self, path: &Path) -> Result<(), String> {
        let source = read_script(path)?;
        let hub = &mut self.shell.hub;
        let mut merged = hub.script.text.clone();
        if !merged.is_empty() {
            merged.push_str("\n\n");
        }
        merged.push_str(&source);
        if merged.len() > MAX_SCRIPT {
            return Err("合并后剧本超过 32 KiB，原稿已保留".to_owned());
        }
        hub.script = multiline(&merged);
        hub.script.set_caret(merged.len());
        Ok(())
    }
    pub(in crate::studio::shell) fn choose_script(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "选择一份 UTF-8 剧本".into(),
            filters: vec![(
                "剧本".into(),
                vec!["txt".into(), "md".into(), "fountain".into()],
            )],
            ..Default::default()
        };
        tx.open_files(options, |s: &mut Studio, r, tx| {
            match r {
                Ok(Some(paths)) if paths.len() == 1 => match s.append_script(&paths[0]) {
                    Ok(()) => tx.focus("drama-idea", false),
                    Err(e) => s.session.jobs.note(e),
                },
                Ok(Some(_)) => s.session.jobs.note("每次请选择一份剧本".to_owned()),
                Ok(None) => {}
                Err(e) => s.session.jobs.note(format!("选择剧本失败，{e}")),
            }
            tx.instant();
        });
    }
}

#[cfg(test)]
mod tests;
