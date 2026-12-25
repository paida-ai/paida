use super::super::storage::PendingRename;
use super::*;
use crate::project::{TITLE_LIMIT, validate_title};
use paida_ui::appearance::Elevation;
use rune::TextEdit;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    #[default]
    Inline,
    Recent,
    Library,
    Canvas(Option<crate::canvas::Id>),
}
#[derive(Default)]
pub(super) struct Rename {
    open: bool,
    source: Source,
    original: String,
    path: PathBuf,
    revision: Option<u64>,
    input: TextEdit,
    saving: Option<PendingRename>,
    slide: Slide,
    failure: Option<String>,
}

impl Rename {
    pub fn open(&self) -> bool {
        self.open
    }
    fn visible(&self) -> bool {
        self.open && self.source != Source::Inline
    }
    fn field_key(&self) -> &'static str {
        match self.source {
            Source::Canvas(_) => "canvas-name",
            _ => "project-name",
        }
    }
    fn field(&self, width: f32) -> El {
        controls::edit(
            self.field_key(),
            &self.input,
            |s: &mut Studio| &mut s.shell.name.input,
            if matches!(self.source, Source::Canvas(_)) {
                "请输入画布名称"
            } else {
                "请输入项目名称"
            },
            width,
            space::LG,
            font::CONTROL,
        )
        .single_line()
        .on_submit(|s: &mut Studio, tx| s.finish_title(false, tx))
        .key_layer(Studio::name_key)
        .on_focus_change(|s: &mut Studio, focused, tx| {
            if !focused && s.shell.name.open && s.shell.name.source == Source::Inline {
                s.finish_title(true, tx);
            }
        })
    }
    fn warning(&self, s: &Studio) -> Option<String> {
        match self.source {
            Source::Canvas(id) => s.board.check_canvas_name(&self.input.text, id).err(),
            _ => validate_title(&self.input.text).err(),
        }
    }
    fn enabled(&self) -> bool {
        self.saving.is_none()
            && validate_title(&self.input.text)
                .is_ok_and(|v| self.source == Source::Library || v != self.original)
    }
}

impl Studio {
    pub(super) fn start_title(&mut self, path: PathBuf, source: Source, tx: &mut Tx) {
        self.sync_text();
        self.shell.reset_hover();
        let original = self.title_for(&path);
        let mut input = TextEdit::new(&original);
        input.set_selection(0, original.len());
        self.shell.name = Rename {
            open: true,
            source,
            original,
            input,
            revision: self.opened(&path).map(|s| s.revision),
            path,
            ..Default::default()
        };
        self.shell.name.slide.snap(0.);
        tx.focus("project-name", false);
        tx.instant();
    }
    pub(super) fn request_project_canvas(&mut self, id: Option<crate::canvas::Id>, tx: &mut Tx) {
        if !self.shell.work.production.active
            || self.project_transition_pending()
            || id.is_some_and(|target| self.board.canvas_name(target).is_none())
        {
            return;
        }
        self.sync_text();
        self.shell.reset_hover();
        let original = id
            .and_then(|id| self.board.canvas_name(id).map(str::to_owned))
            .unwrap_or_default();
        let suggested = if id.is_some() {
            original.clone()
        } else {
            self.board.suggested_canvas_name()
        };
        let mut input = TextEdit::new(&suggested);
        input.set_selection(0, suggested.len());
        self.shell.name = Rename {
            open: true,
            original,
            source: Source::Canvas(id),
            path: self.session.root.clone(),
            input,
            ..Default::default()
        };
        tx.focus("canvas-name", false);
        tx.instant();
    }
    fn end_title(&mut self, tx: &mut Tx) {
        if self.shell.name.saving.is_none() {
            self.shell.name.open = false;
            self.shell.reset_hover();
            tx.instant();
        }
    }
    fn finish_title(&mut self, blur: bool, tx: &mut Tx) {
        let edit = &self.shell.name;
        if !edit.open || edit.saving.is_some() {
            return;
        }
        if !edit.enabled() || edit.input.text.trim() == edit.original {
            if blur || edit.input.text.trim() == edit.original {
                self.end_title(tx);
            }
            return;
        }
        if let Source::Canvas(target) = edit.source {
            use paida_service::{
                Operation,
                operations::{CanvasCreate, CanvasRename},
            };
            if edit.path != self.session.root
                || !self.shell.work.production.active
                || self.project_transition_pending()
            {
                self.end_title(tx);
                return;
            }
            if edit.warning(self).is_some() {
                return;
            }
            let name = edit.input.text.trim().to_owned();
            let op = match target {
                Some(canvas_id) => Operation::CanvasRename(CanvasRename {
                    canvas_id,
                    name,
                    expected_name: Some(edit.original.clone()),
                }),
                None => Operation::CanvasCreate(CanvasCreate { name }),
            };
            if self.edit(op) {
                self.end_title(tx);
                if target.is_none() {
                    self.enter_stage(Stage::Assets);
                }
                self.session.save_soon();
                tx.focus("production-switch", false);
            } else {
                self.shell.name.failure = Some(self.session.jobs.message.clone());
            }
            tx.instant();
            return;
        }
        let result = self.rename_document(
            edit.path.clone().as_path(),
            edit.original.clone(),
            edit.input.text.clone(),
            edit.revision,
        );
        match result {
            Ok(None) => self.end_title(tx),
            Ok(Some(receiver)) => self.shell.name.saving = Some(receiver),
            Err(e) => {
                self.session.jobs.note(e);
                self.end_title(tx);
            }
        }
        tx.instant();
    }
    pub(super) fn name_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if self.shell.name.saving.is_some() {
            return true;
        }
        if self.shell.name.input.preedit().is_some() {
            return false;
        }
        match event.key {
            Key::Escape => self.end_title(tx),
            Key::Enter
                if tx
                    .focused()
                    .is_none_or(|v| v == self.shell.name.field_key()) =>
            {
                self.finish_title(false, tx)
            }
            _ => return false,
        }
        true
    }
    pub(in crate::studio) fn title_tick(&mut self, tx: &mut Tx) -> bool {
        let Some(rx) = &self.shell.name.saving else {
            return false;
        };
        let result = match rx.try_recv() {
            Ok(v) => v,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                tx.wake_after(std::time::Duration::from_millis(60));
                return false;
            }
            Err(_) => Err("项目名称未能写入".into()),
        };
        self.shell.name.saving = None;
        let path = self.shell.name.path.clone();
        self.shell.index.request(path.clone());
        match result {
            Ok(()) => {
                self.shell
                    .index
                    .renamed(&path, self.shell.name.input.text.trim().to_owned());
                self.end_title(tx)
            }
            Err(e) => self.shell.name.failure = Some(e),
        }
        true
    }

    pub(in crate::studio) fn canvas_title_width(&self, label: &str, max_width: f32) -> f32 {
        let edit = &self.shell.name;
        if edit.open && edit.source == Source::Inline {
            max_width
        } else {
            (paida_ui::tabs::measure(label) + space::MD + space::XXS)
                .ceil()
                .clamp(44., max_width)
        }
    }

    pub(in crate::studio) fn canvas_heading(&self, max_width: f32) -> El {
        let label = self.project_title();
        let edit = &self.shell.name;
        let editable = edit.open && edit.source == Source::Inline;
        let width = self.canvas_title_width(&label, max_width);
        let mut group = el().size(width + 26., metrics::ROW);
        if editable {
            group = group.child(
                rect(0., 0., width, metrics::ROW, radius::ELEMENT, NAME_ENTRY)
                    .border(
                        space::HAIR,
                        c(if validate_title(&edit.input.text).is_ok() {
                            FIELD.focus
                        } else {
                            DANGER
                        }),
                    )
                    .child(
                        edit.field(width - space::MD)
                            .absolute(space::XS, space::XS + 1.),
                    ),
            );
            if let Err(msg) = validate_title(&edit.input.text) {
                group = group.child(
                    center(msg, font::CAPTION, HINT_LABEL, 184., metrics::HIT)
                        .fill(c(HINT_BG))
                        .radius(radius::ELEMENT)
                        .absolute(0., metrics::COMMAND),
                );
            }
        } else {
            let name = controls::action(
                "rename-project",
                format!("修改项目名称，{label}"),
                width,
                metrics::ROW,
                |s: &mut Studio, tx| s.start_title(s.session.root.clone(), Source::Inline, tx),
            )
            .radius(radius::ELEMENT)
            .hover_fill(c(ROW.hover))
            .press_fill(c(ROW.pressed))
            .child(
                box_at(space::XS, 0., width - space::MD, metrics::ROW)
                    .center_y()
                    .clip_rounded(0.)
                    .child(
                        caption(&label, font::BODY, font::MEDIUM, INK)
                            .max_w(width - space::MD)
                            .single_line()
                            .truncate_fade(),
                    ),
            );
            let hint = if paida_ui::tabs::measure(&label) > width - space::MD {
                format!("{label} · 单击修改名称")
            } else {
                "修改项目名称".to_string()
            };
            group = group.child(paida_ui::hint::<Studio>(name, "rename-project", &hint));
        }
        group.child(
            controls::tool(
                "project-actions",
                "drop",
                "项目菜单",
                26.,
                28.,
                Style::Plain,
                |s: &mut Studio, _| s.project_menu(),
            )
            .absolute(width, space::XXS),
        )
    }
}

impl Shell {
    pub(super) fn poll_name(&mut self, clock: f64) -> bool {
        self.name
            .slide
            .step(clock, self.name.visible(), duration::DIALOG, self.reduce)
    }
}

pub(super) fn overlay(s: &Studio, page: El, w: f32, h: f32) -> El {
    let edit = &s.shell.name;
    let t = edit.slide.at();
    if !edit.visible() && t == 0. {
        return page;
    }
    let big = edit.source == Source::Library;
    let (width, height) = (
        metrics::RENAME_WIDTH,
        if big {
            metrics::RENAME_FULL
        } else {
            metrics::RENAME_COMPACT
        },
    );
    let y = metrics::TITLE_BAR + (h - metrics::TITLE_BAR - height) / 2. + (1. - t) * 8.;
    let pad = space::XXL;
    let fy = if big { 89. } else { 80. };
    let by = height - pad - metrics::ROW;
    let count = edit.input.text.chars().count();
    let warning = edit.warning(s);
    let heading = match edit.source {
        Source::Canvas(None) => "新建画布",
        Source::Canvas(Some(_)) => "重命名画布",
        _ => "修改名称",
    };
    let color = if warning.is_some() { DANGER } else { MUTED };
    let saving = edit.saving.is_some();
    let field = edit
        .field(width - 2. * pad - 84.)
        .absolute(space::SM, space::XS + 1.);
    let mut panel = rect(
        (w - width) / 2.,
        y,
        width,
        height,
        radius::TILE,
        NAME_DIALOG,
    )
    .key("rename-dialog")
    .role("dialog")
    .label(heading)
    .elevation(POPOVER_SHADOW)
    .child(title(heading, font::SECTION, pad, pad))
    .child(
        controls::tool(
            "rename-dismiss",
            "close",
            &format!("关闭{heading}"),
            metrics::HIT,
            metrics::HIT,
            if saving {
                Style::Disabled
            } else {
                Style::Plain
            },
            |s: &mut Studio, tx| s.end_title(tx),
        )
        .absolute(width - pad - metrics::HIT + space::XXS, 28.),
    )
    .child(
        rect(
            pad,
            fy,
            width - 2. * pad,
            metrics::ROW,
            radius::ELEMENT,
            NAME_ENTRY,
        )
        .hover_fill(c(ROW.hover))
        .child(if saving { field.inert() } else { field })
        .child(
            center(
                format!("{count}/{TITLE_LIMIT}"),
                font::CAPTION,
                color,
                60.,
                metrics::ROW,
            )
            .key("rename-count")
            .absolute(width - 2. * pad - 58., 0.),
        ),
    )
    .child(
        controls::button(
            "rename-cancel",
            "取消",
            80.,
            metrics::ROW,
            false,
            !saving,
            |s: &mut Studio, tx| s.end_title(tx),
        )
        .absolute(width - pad - 172., by),
    )
    .child(
        controls::button(
            "rename-confirm",
            if saving {
                "保存中"
            } else if edit.source == Source::Canvas(None) {
                "创建"
            } else {
                "完成"
            },
            80.,
            metrics::ROW,
            true,
            edit.enabled() && warning.is_none(),
            |s: &mut Studio, tx| s.finish_title(false, tx),
        )
        .absolute(width - pad - 80., by),
    )
    .scale(0.98 + 0.02 * t)
    .layer_opacity(t);
    if let Some(error) = edit.failure.as_ref().or(warning.as_ref()) {
        panel = panel.child(
            txt(error, font::CAPTION, DANGER, pad, fy + 41.)
                .max_w(width - 2. * pad)
                .single_line()
                .truncate_fade(),
        );
    }
    let panel = if edit.visible() {
        panel
            .modal_tx(true, |s: &mut Studio, tx| s.end_title(tx))
            .key_layer(Studio::name_key)
    } else {
        panel.inert()
    };
    page.child(
        box_at(0., metrics::TITLE_BAR, w, h - metrics::TITLE_BAR).fill(c(SHADE).alpha(0.6 * t)),
    )
    .child(panel)
}
