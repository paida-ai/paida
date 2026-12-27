//! Local interaction state for the two picture tools. Pixels, pointer gestures
//! and preview workers stay here. All committed operations go through Session.
use super::{
    controls::{glyph, icon, shell},
    *,
};
use crate::canvas::{Id, Point};
use paida_core::imagery::{self, Aspect, Edit, Lens, Method, Operation, RgbaImage, Work, panorama};
use rune::{Drag, Pixels, PointerButton, TextEdit, row, text_input};
use std::sync::mpsc::{self, Receiver, TryRecvError};
mod covers;
mod paint;
mod stage;
mod ui;
use paint::{Paint, Tool};
use stage::Projector;
pub(super) use ui::{card, status, view};

fn rgba(src: RgbaImage) -> Pixels {
    Pixels::from_rgba(src.width(), src.height(), src.into_raw())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Entry {
    Edit,
    Inpaint,
    Scene,
    Viewer,
}

struct Sheet {
    id: Id,
    source: PathBuf,
    title: String,
    dims: [u32; 2],
    prompt: TextEdit,
    view: Stage,
    has_service: bool,
}
enum Stage {
    Edit(Box<Paint>),
    Sphere(Projector),
}
impl Sheet {
    fn paint(&mut self) -> Option<&mut Paint> {
        match &mut self.view {
            Stage::Edit(p) => Some(p),
            _ => None,
        }
    }
    fn sphere(&mut self) -> Option<&mut Projector> {
        match &mut self.view {
            Stage::Sphere(p) => Some(p),
            _ => None,
        }
    }
    fn viewer(&self) -> bool {
        matches!(&self.view,Stage::Sphere(p)if p.method.is_none())
    }
    fn work(&self, export: bool) -> Work {
        match &self.view {
            Stage::Edit(p) => Work::Retouch {
                mode: if export { Edit::Mask } else { p.edit },
                color: p.colour,
                amount: p.amount,
                strokes: p.active().to_vec(),
                base: None,
            },
            Stage::Sphere(p) => match p.method {
                None => Work::Photo {
                    camera: p.lens,
                    aspect: p.aspect,
                },
                Some(method) => Work::Scene {
                    placement: p.lens,
                    method,
                },
            },
        }
    }
}

type Loaded = Result<([u32; 2], RgbaImage), String>;
struct Load {
    id: Id,
    source: PathBuf,
    entry: Entry,
    rx: Receiver<Loaded>,
}
#[derive(Default)]
pub(super) struct Lab {
    covers: covers::Covers,
    sheet: Option<Sheet>,
    loading: Option<Load>,
    failed: Option<Id>,
    pub expanded: bool,
    pub space: bool,
    task: Option<(Id, Sheet)>,
    result: Option<(Id, Instant)>,
    retry: Option<Sheet>,
}
impl Lab {
    pub fn has_status(&self) -> bool {
        self.result.is_some() || self.task.is_some()
    }
    pub fn navigating(&self) -> bool {
        self.sheet
            .as_ref()
            .is_some_and(|s| matches!(&s.view,Stage::Sphere(p)if p.dragging))
    }
    pub fn owns_keys(&self) -> bool {
        self.expanded
    }
    fn paint(&mut self) -> Option<&mut Paint> {
        self.sheet.as_mut()?.paint()
    }
    fn sphere(&mut self) -> Option<&mut Projector> {
        self.sheet.as_mut()?.sphere()
    }
    pub(super) fn in_card(&self, id: Id) -> bool {
        !self.expanded
            && self
                .sheet
                .as_ref()
                .is_some_and(|s| s.id == id && s.viewer())
    }
    fn clear(&mut self) {
        self.sheet = None;
        self.loading = None;
        self.expanded = false;
        self.space = false;
    }
    fn valid(sheet: &Sheet, session: &Session) -> bool {
        session.board.get(sheet.id).and_then(|n| n.image.as_ref()) == Some(&sheet.source)
    }
}

impl Studio {
    pub(super) fn still_card(&self, id: Id, path: &std::path::Path, max: f32) -> Pixels {
        if let Some(lens) = self.session.board.get(id).and_then(|n| n.camera())
            && let Some(px) = self
                .lab
                .covers
                .get(self.root.join(path), lens, self.waker.clone())
        {
            return px;
        }
        // When all the projection slots are busy show a small fallback.
        self.source_picture(path, max).pixels().clone()
    }
    pub(super) fn open_sheet(&mut self, id: Id, entry: Entry, expand: bool) {
        if self.lab.in_card(id) && entry == Entry::Viewer {
            self.lab.expanded = expand;
            if let Some(p) = self.lab.sphere() {
                p.send(false);
            }
            return;
        }
        if self
            .lab
            .loading
            .as_ref()
            .is_some_and(|r| r.id == id && r.entry == entry)
        {
            self.lab.expanded = expand;
            return;
        }
        let Some(node) = self.board.get(id) else {
            return;
        };
        let Some(source) = node.image.clone() else {
            return;
        };
        let path = self.root.join(&source);
        self.deck.stop();
        self.reconcile();
        self.bridge.menu = false;
        self.lab.clear();
        self.lab.failed = None;
        self.lab.expanded = expand;
        let wake = self.waker.clone();
        let (tx, rx) = mpsc::channel();
        self.lab.loading = Some(Load {
            id,
            source,
            entry,
            rx,
        });
        std::thread::spawn(move || {
            let result = imagery::load(&path).map(|img| {
                let size = [img.width(), img.height()];
                let max = if entry == Entry::Viewer { 2304 } else { 1280 };
                (
                    size,
                    if size[0].max(size[1]) <= max {
                        img
                    } else {
                        imagery::small(&img, max)
                    },
                )
            });
            if tx.send(result).is_ok()
                && let Some(w) = wake
            {
                w();
            }
        });
    }
    fn complete_sheet(&mut self, load: Load, result: Loaded) {
        let id = load.id;
        let Some(node) = self
            .session
            .board
            .get(id)
            .filter(|n| n.image.as_ref() == Some(&load.source))
        else {
            self.lab.clear();
            return;
        };
        let (dims, image) = match result {
            Ok(d) => d,
            Err(e) => {
                self.session.jobs.note(e);
                self.lab.clear();
                self.lab.failed = Some(id);
                return;
            }
        };
        let has_service = self
            .session
            .services
            .resolve(
                if matches!(load.entry, Entry::Edit | Entry::Inpaint) {
                    paida_generation::Capability::Inpaint
                } else {
                    paida_generation::Capability::Panorama
                },
                None,
            )
            .is_ok();
        let view = match load.entry {
            Entry::Edit | Entry::Inpaint => {
                let mut paint = Paint::new(image, dims);
                if load.entry == Entry::Inpaint {
                    paint.adjust(Edit::Inpaint);
                }
                Stage::Edit(Box::new(paint))
            }
            Entry::Scene => {
                let method = if dims[0] == dims[1] * 2 {
                    Method::Existing
                } else if has_service {
                    Method::Extend
                } else {
                    Method::Frame
                };
                let lens = Lens {
                    fov: 106.,
                    ..Lens::default()
                };
                Stage::Sphere(Projector::open(
                    image,
                    lens,
                    Some(method),
                    self.waker.clone(),
                ))
            }
            Entry::Viewer => {
                let Some(camera) = node.camera() else {
                    self.lab.clear();
                    return;
                };
                if dims[0] != dims[1] * 2 {
                    self.session.jobs.note("全景文件的比例异常");
                    self.lab.clear();
                    self.lab.failed = Some(id);
                    return;
                }
                let mut p = Projector::open(image, camera, None, self.waker.clone());
                if let Some(Operation::Scene {
                    placement, method, ..
                }) = node.recipe.as_ref().map(|r| &r.operation)
                {
                    p.original = if *method == Method::Existing {
                        Lens::default()
                    } else {
                        *placement
                    };
                }
                Stage::Sphere(p)
            }
        };
        self.lab.sheet = Some(Sheet {
            id,
            source: load.source,
            title: node.title.clone(),
            dims,
            prompt: TextEdit::new(""),
            view,
            has_service,
        });
    }
    fn commit_camera(&mut self) {
        if let Some(sheet) = &self.lab.sheet
            && sheet.viewer()
            && let Stage::Sphere(p) = &sheet.view
        {
            let _ = self.session.set_camera(sheet.id, p.lens);
        }
    }
    fn leave_sheet(&mut self) {
        self.commit_camera();
        if self.lab.sheet.as_ref().is_some_and(Sheet::viewer) {
            self.lab.expanded = false;
            self.lab.space = false;
            if let Some(p) = self.lab.sphere() {
                p.aspect = Aspect::Wide;
                p.send(false);
            }
        } else {
            self.lab.clear();
        }
    }
    pub(super) fn refresh_capabilities(&mut self) {
        for s in [&mut self.lab.sheet, &mut self.lab.retry]
            .into_iter()
            .flatten()
        {
            let cap = if matches!(&s.view, Stage::Edit(_)) {
                paida_generation::Capability::Inpaint
            } else {
                paida_generation::Capability::Panorama
            };
            s.has_service = self.session.services.resolve(cap, None).is_ok();
        }
    }
    pub(super) fn submit_picture(&mut self, export: bool) {
        if !export
            && let Some(sheet) = self.lab.sheet.as_ref()
            && let Some(cap) = sheet.work(false).service_capability()
        {
            self.review_picture(sheet.id, cap, sheet.prompt.text.clone());
            return;
        }
        if let Err(message) = self.submit_picture_via(export, None) {
            self.session.jobs.note(message)
        }
    }
    pub(super) fn submit_picture_via(
        &mut self,
        export: bool,
        approval: Option<(&str, u64, Option<u32>)>,
    ) -> Result<(), String> {
        self.commit_camera();
        let sheet = self.lab.sheet.as_ref().ok_or("请重新打开原图")?;
        if !Lab::valid(sheet, &self.session) {
            return Err("图片已经更换，请重新选择".into());
        }
        if let Stage::Edit(p) = &sheet.view
            && p.mask.as_raw().iter().all(|v| *v == 0)
        {
            return Err("请先在图片上涂抹需要修改的区域".into());
        }
        use paida_service::{
            Operation as Command,
            operations::{Capture, Retouch, Scene},
        };
        let node_id = sheet.id;
        let service_id = approval.map(|(id, _, _)| id.to_owned());
        let prompt = Some(sheet.prompt.text.clone());
        let confirm = approval.is_some();
        let seed = approval.and_then(|(_, _, s)| s);
        let command = match sheet.work(export) {
            Work::Retouch {
                mode,
                strokes,
                color,
                amount,
                base: None,
            } => Command::Retouch(Retouch {
                node_id,
                mode,
                strokes,
                color: Some(color),
                amount: Some(amount),
                mask_node_id: None,
                service_id,
                prompt,
                confirm,
                seed,
            }),
            Work::Retouch { base: Some(_), .. } => return Err("请通过项目节点引用蒙版".into()),
            Work::Scene { placement, method } => Command::Scene(Scene {
                node_id,
                method,
                placement: Some(placement),
                service_id,
                prompt,
                confirm,
                seed,
            }),
            Work::Photo { camera, aspect } => Command::Capture(Capture {
                node_id,
                camera: Some(camera),
                aspect: Some(aspect),
            }),
        };
        let task = self.enqueue(command, approval.map(|(_, rev, _)| rev))?;
        let mut sheet = self.lab.sheet.take().unwrap();
        sheet.prompt.focused = false;
        self.lab.task = Some((task, sheet));
        self.lab.retry = None;
        self.lab.result = None;
        self.lab.clear();
        self.session.jobs.note("正在准备新节点");
        Ok(())
    }
    fn center_result(&mut self, id: Id) {
        let [w, h] = self.editor.viewport.get();
        if let Some(n) = self.session.board.get(id) {
            let z = self
                .session
                .board
                .view
                .zoom
                .min((w - 190.) / n.size[0])
                .min((h - 210.) / n.size[1])
                .clamp(0.35, 1.5);
            self.session.board.view = crate::canvas::Viewport {
                zoom: z,
                offset: [
                    w / 2. - (n.pos[0] + n.size[0] / 2.) * z,
                    h / 2. - (n.pos[1] + n.size[1] / 2.) * z,
                ],
            };
            self.session.selected = vec![id];
            self.session.changed();
            self.sync_text();
        }
        self.lab.result = None;
    }
    /// Also used by deterministic input tests which drive the view without
    /// the native application's poll hook.
    pub fn refresh_pictures(&mut self) -> bool {
        let mut changed = self.lab.covers.poll();
        if let Some(id) = self.gen_ui.last_result
            && let Some(r) = self.session.jobs.receipt(id)
            && matches!(r.status, "completed" | "failed" | "cancelled")
        {
            if r.status == "completed"
                && let Some(n) = r.node_id
            {
                self.lab.result = Some((n, Instant::now()));
            }
            self.gen_ui.last_result = None;
            changed = true;
        }
        if let Some((task, _)) = &self.lab.task
            && let Some(r) = self.session.jobs.receipt(*task)
            && matches!(r.status, "completed" | "failed" | "cancelled")
        {
            let (_, sheet) = self.lab.task.take().unwrap();
            if r.status == "completed" {
                if let Some(id) = r.node_id {
                    self.lab.result = Some((id, Instant::now()));
                }
            } else if Lab::valid(&sheet, &self.session) {
                self.lab.retry = Some(sheet);
            }
            changed = true;
        }
        if self.lab.result.is_some_and(|(id, when)| {
            when.elapsed() > Duration::from_secs(12) || self.session.board.get(id).is_none()
        }) {
            self.lab.result = None;
            changed = true;
        }
        let selected = match self.session.selected.as_slice() {
            [id] => Some(*id),
            _ => None,
        };
        if let Some(sheet) = &self.lab.sheet
            && (!Lab::valid(sheet, &self.session)
                || (!self.lab.expanded && selected != Some(sheet.id)))
        {
            self.lab.clear();
            changed = true;
        }
        // Don't swap a node drag handler for the camera while the pointer
        // is still captured by the ordinary image card.
        if !self.moving_nodes()
            && let Some(load) = self.lab.loading.take()
        {
            match load.rx.try_recv() {
                Ok(decoded) => {
                    self.complete_sheet(load, decoded);
                    changed = true;
                }
                Err(TryRecvError::Disconnected) => {
                    self.lab.failed = Some(load.id);
                    self.lab.clear();
                    self.session.jobs.note("无法打开此图");
                    changed = true;
                }
                Err(TryRecvError::Empty) => self.lab.loading = Some(load),
            }
        }
        if !self.lab.expanded
            && self.lab.sheet.is_none()
            && self.lab.loading.is_none()
            && let Some(id) = selected
            && self
                .session
                .board
                .get(id)
                .and_then(|n| n.camera())
                .is_some()
            && self.lab.failed != Some(id)
            && !self.moving_nodes()
            && self.lab.task.is_none()
        {
            self.open_sheet(id, Entry::Viewer, false);
            changed = true;
        }
        if let Some(sheet) = self.lab.sheet.as_mut() {
            let id = sheet.id;
            if let Some(p) = sheet.sphere() {
                if p.finish_at.is_some_and(|v| Instant::now() >= v) {
                    p.finish_at = None;
                    p.send(false);
                    if p.method.is_none() {
                        let _ = self.session.set_camera(id, p.lens);
                    }
                } else if !p.dragging
                    && p.finish_at.is_none()
                    && p.method.is_none()
                    && let Some(lens) = self.session.board.get(id).and_then(|n| n.camera())
                    && lens != p.lens
                {
                    p.lens = lens;
                    p.send(false);
                }
                changed |= p.poll();
            }
        }
        changed
    }
    pub(super) fn picture_tick(&mut self, tx: &mut Tx) -> bool {
        if let Some((_, at)) = self.lab.result {
            tx.wake_after(Duration::from_secs(12).saturating_sub(at.elapsed()));
        }
        if let Some(p) = self.lab.sphere()
            && let Some(t) = p.finish_at
        {
            tx.wake_after(t.saturating_duration_since(Instant::now()));
        }
        self.refresh_pictures()
    }
    pub(super) fn picture_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        if e.key == Key::Escape {
            self.leave_sheet();
            tx.instant();
            return true;
        }
        if tx.focused() == Some("image-instruction")
            || self.lab.sheet.as_ref().is_some_and(|s| s.prompt.focused)
        {
            return false;
        }
        if let Some(p) = self.lab.paint() {
            if e.is_command('z') {
                p.back(e.mods.shift);
            } else if let Key::Text(k) = &e.key {
                match k.as_str() {
                    "b" => p.tool = Tool::Brush,
                    "e" => p.tool = Tool::Erase,
                    "h" => p.tool = Tool::Hand,
                    "[" => p.change_size(p.diameter * 0.85),
                    "]" => p.change_size(p.diameter * 1.18),
                    "0" => p.reset(),
                    _ => return false,
                }
            } else {
                return false;
            }
        } else if let Some(p) = self.lab.sphere() {
            match e.key {
                Key::Left => p.lens = p.lens.turn([50., 0.], 900.),
                Key::Right => p.lens = p.lens.turn([-50., 0.], 900.),
                Key::Up => p.lens = p.lens.turn([0., 50.], 900.),
                Key::Down => p.lens = p.lens.turn([0., -50.], 900.),
                _ => return false,
            }
            p.send(false);
            self.commit_camera();
        }
        tx.instant();
        true
    }
}
