//! Local-only pre-vis export. Opening a picker neither starts a task nor
//! changes the scene. Selections expire when their canvas or source changes.
use super::{Id, Kind, PathBuf, StageVideoOptions, Studio, Tx};
use crate::studio::controls::glyph;
use paida_core::{imagery::Operation, project::MEDIA, stage3d::StageHistoryKind};
use paida_feature_stage3d::StageMode;
use paida_ui::{
    controls::{self, ButtonExt, Style},
    paint::{c, caption, label},
    tokens::*,
};
use rune::{Cursor, El, ScrollSpec, SurfaceFit, col, el, row};
use std::{
    io::Read,
    path::{Component, Path},
    time::SystemTime,
};

const PAGE_SIZE: usize = 6;
const CHOICE_HEIGHT: f32 = 56.;
const PANEL_CHROME: f32 = 282.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Photo,
    Audio,
}

impl Source {
    fn tag(self) -> &'static str {
        match self {
            Self::Photo => "photo",
            Self::Audio => "audio",
        }
    }

    fn none(self) -> &'static str {
        match self {
            Self::Photo => "不校验起幅",
            Self::Audio => "无声",
        }
    }
}

type Stamp = (u64, Option<SystemTime>);

struct Item {
    id: Id,
    title: String,
    detail: String,
    path: PathBuf,
    stamp: Stamp,
    short: bool,
}

/// Check each component before asking Rune to decode a thumbnail. The core
/// independently checks the actual pixels and PCM samples at confirmation.
fn local_stamp(root: &Path, file: &Path) -> Option<Stamp> {
    if !file.starts_with(MEDIA) && !file.starts_with("samples") {
        return None;
    }
    let mut path = root.to_path_buf();
    for part in file.components() {
        let Component::Normal(name) = part else {
            return None;
        };
        path.push(name);
        if path.symlink_metadata().ok()?.is_symlink() {
            return None;
        }
    }
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file()
        || meta.len() == 0
        || !path
            .canonicalize()
            .ok()?
            .starts_with(root.canonicalize().ok()?)
    {
        return None;
    }
    Some((meta.len(), meta.modified().ok()))
}

/// Rune decodes a photo at its original resolution. Only present bounded
/// PNGs matching stage-capture dimensions, even in a hand-edited project.
fn color_photo(root: &Path, file: &Path) -> Option<(Stamp, u32, u32)> {
    let stamp = local_stamp(root, file)?;
    if file.extension()? != "png" || stamp.0 > 24 * 1024 * 1024 {
        return None;
    }
    let mut header = [0u8; 24];
    std::fs::File::open(root.join(file))
        .ok()?
        .read_exact(&mut header)
        .ok()?;
    if !header.starts_with(b"\x89PNG\r\n\x1a\n") || &header[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(header[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(header[20..24].try_into().ok()?);
    [width, height]
        .iter()
        .all(|v| (128..=2048).contains(v) && v % 2 == 0)
        .then_some((stamp, width, height))
}

pub(super) struct Options {
    owner: Id,
    canvas: Id,
    revision: u64,
    version: u64,
    camera: Option<String>,
    cuts: bool,
    summary: String,
    photos: Vec<Item>,
    sounds: Vec<Item>,
    opening: Option<Id>,
    ambience: Option<Id>,
    source: Source,
    page: usize,
    notice: Option<String>,
}

impl Options {
    fn collect(s: &Studio, owner: Id) -> Result<Self, String> {
        let scene = s.stage3d.scene.as_ref().ok_or("请重新打开导演台")?;
        let t = &scene.timeline;
        if t.end_frame <= t.start_frame {
            return Err("请先在时间轴上设置至少两帧的导出范围。".into());
        }
        let frames = u64::from(t.end_frame - t.start_frame) + 1;
        let fps = u64::from(t.fps.clamp(12, 60));
        let seconds = frames as f64 / fps as f64;
        let camera = s.stage3d.ui.active_camera_id.clone();
        let cuts = s.stage3d.ui.use_shot_cuts;
        let name = if cuts && !t.shot_cuts.is_empty() {
            "多机位切镜"
        } else {
            let active = camera.as_ref().or(scene.active_camera_id.as_ref());
            scene
                .cameras
                .iter()
                .find(|c| Some(&c.id) == active)
                .map_or("导演视角", |c| c.name.as_str())
        };
        let history = s.session.stage_list_history(owner)?;
        let root = &s.session.root;
        let mut photos = Vec::new();
        let mut sounds = Vec::new();
        for n in s.board.nodes.values().rev() {
            if n.kind == Kind::Image
                && let Some(r) = &n.recipe
                && n.image.as_ref() == Some(&r.source)
                && let Operation::StageShot {
                    stage_node_id,
                    stage_id,
                    snapshot_id,
                    camera_id,
                } = &r.operation
                && *stage_node_id == owner
                && *stage_id == scene.id
                && r.source.starts_with(MEDIA)
                && let Some(entry) = history.iter().find(|h| {
                    h.kind == StageHistoryKind::Photo
                        && h.file == r.source
                        && h.snapshot_id == *snapshot_id
                        && h.camera_id == *camera_id
                })
                && let Some((stamp, width, height)) = color_photo(root, &r.source)
            {
                photos.push(Item {
                    id: n.id,
                    title: n.title.clone(),
                    detail: format!("{} · {width} × {height}", entry.camera_name),
                    path: r.source.clone(),
                    stamp,
                    short: false,
                });
            } else if n.kind == Kind::Audio
                && let Some(asset) = n.audio.as_ref().filter(|a| a.valid())
                && let Some(stamp) = local_stamp(root, &asset.file)
            {
                // Duration on the node is rounded to the nearest millisecond.
                // The core checks the exact sample count before starting a job.
                let short = (asset.duration_ms * 2 + 1) * fps < frames * 2000;
                sounds.push(Item {
                    id: n.id,
                    title: n.title.clone(),
                    detail: format!(
                        "{:.3} 秒 · {}",
                        asset.duration_ms as f64 / 1000.,
                        if short {
                            "时长不足"
                        } else {
                            "项目音频"
                        }
                    ),
                    path: asset.file.clone(),
                    stamp,
                    short,
                });
            }
        }
        Ok(Self {
            owner,
            canvas: s.board.active_canvas_id(),
            revision: s.session.revision,
            version: s.stage3d.render_version,
            camera,
            cuts,
            summary: format!(
                "{name} · 第 {}–{} 帧 · {fps} 帧/秒 · {seconds:.3} 秒",
                t.start_frame, t.end_frame
            ),
            photos,
            sounds,
            opening: None,
            ambience: None,
            source: Source::Photo,
            page: 0,
            notice: None,
        })
    }

    fn list(&self, source: Source) -> &[Item] {
        match source {
            Source::Photo => &self.photos,
            Source::Audio => &self.sounds,
        }
    }

    fn selection(&self, source: Source) -> Option<Id> {
        match source {
            Source::Photo => self.opening,
            Source::Audio => self.ambience,
        }
    }

    fn change(&mut self, source: Source, choice: Option<Id>) {
        if self.source != source
            || choice.is_some_and(|id| !self.list(source).iter().any(|i| i.id == id && !i.short))
        {
            return;
        }
        let next = choice.filter(|_| self.selection(source) != choice);
        match source {
            Source::Photo => self.opening = next,
            Source::Audio => self.ambience = next,
        }
        self.notice = None;
    }

    fn problem(&self, s: &Studio) -> Option<&'static str> {
        if s.stage3d.ui.open_node_id != Some(self.owner)
            || s.session.revision != self.revision
            || s.board.active_canvas_id() != self.canvas
            || s.stage3d.ui.mode != StageMode::Dynamic
            || s.stage3d.render_version != self.version
            || s.stage3d.ui.active_camera_id != self.camera
            || s.stage3d.ui.use_shot_cuts != self.cuts
            || s.stage3d.dirty_gesture
        {
            return Some("画布或机位已变化，请返回导演台重新打开导出。");
        }
        if s.stage_export_busy() {
            return Some("当前片场已有任务执行中。");
        }
        None
    }

    fn request(&self, s: &Studio) -> Result<StageVideoOptions, String> {
        if let Some(problem) = self.problem(s) {
            return Err(problem.into());
        }
        let current = s.session.stage_load(self.owner)?;
        if s.stage3d.scene.as_ref() != Some(&current) {
            return Err("片场已变化，请返回画布重新打开导演台。".into());
        }
        for kind in [Source::Photo, Source::Audio] {
            if let Some(id) = self.selection(kind) {
                let item = self
                    .list(kind)
                    .iter()
                    .find(|i| i.id == id && !i.short)
                    .ok_or("所选素材不可用，请重新选择。")?;
                if local_stamp(&s.session.root, &item.path) != Some(item.stamp) {
                    return Err("所选素材文件已变化，请返回导演台重新选择。".into());
                }
            }
        }
        Ok(StageVideoOptions {
            camera_id: self.camera.clone(),
            use_shot_cuts: self.cuts,
            opening_node_id: self.opening,
            ambience_node_id: self.ambience,
            ..Default::default()
        })
    }
}

impl Studio {
    pub(super) fn stage_export_busy(&self) -> bool {
        self.stage3d.pending_video_task.is_some()
            || self
                .stage3d
                .ui
                .open_node_id
                .is_some_and(|id| self.session.jobs.waiting(id))
    }

    /// The canvas shortcut shares the director's local export review. Opening
    /// this dialog must never start a render, reuse another stage or submit AI.
    pub(in crate::studio) fn show_stage_export(&mut self, id: Id, tx: &mut Tx) {
        if self.session.selected.as_slice() != [id]
            || self.project_transition_pending()
            || self.prompt_composing()
            || self.board.get(id).is_none_or(|n| n.kind != Kind::Stage3D)
            || self.stage3d.is_open()
        {
            return;
        }
        self.sync_text();
        if self.session.jobs.waiting(id) {
            self.session.jobs.note("请等待片场当前任务结束后再导出");
            return;
        }
        if let Err(error) = self.try_open_stage(id) {
            self.session.jobs.note(error);
            return;
        }
        self.stage3d.ui.set_mode(StageMode::Dynamic);
        self.open_stage_export(tx);
    }

    fn open_stage_export(&mut self, tx: &mut Tx) {
        let Some(owner) = self.stage3d.ui.open_node_id else {
            return;
        };
        if self.stage3d.ui.mode != StageMode::Dynamic
            || self.stage3d.export_options.is_some()
            || self.stage3d.proposal_sources.is_some()
            || self.stage_export_busy()
            || self.stage_flush_pending().is_err()
        {
            return;
        }
        match Options::collect(self, owner) {
            Ok(options) => {
                self.stage3d.ui.playing = false;
                self.stage3d.ui.roam.clear();
                self.stage3d.blur_searches();
                self.stage3d.export_options = Some(options);
                tx.focus("stage3d-export-cancel", true);
            }
            Err(err) => self.stage3d.set_notice(err),
        }
        tx.instant();
    }

    pub(super) fn dismiss_stage_export(&mut self, tx: &mut Tx) {
        self.stage3d.export_options = None;
        tx.focus("stage3d-export-video", true);
        tx.instant();
    }

    fn confirm_stage_export(&mut self, tx: &mut Tx) {
        let Some(panel) = &self.stage3d.export_options else {
            return;
        };
        let owner = panel.owner;
        let result = panel
            .request(self)
            .and_then(|opts| self.session.stage_render_video(owner, opts));
        match result {
            Ok(task) => {
                self.stage3d.pending_video_task = Some(task);
                self.stage3d.export_options = None;
                tx.focus("stage3d-back", true);
                self.stage3d.set_notice("正在本机导出预演视频…");
            }
            Err(e) => {
                if let Some(panel) = &mut self.stage3d.export_options {
                    panel.notice = Some(e);
                }
            }
        }
    }
}

pub(super) fn entry(exporting: bool) -> El {
    let base = row()
        .key("stage3d-export-video")
        .label("导出视频")
        .h(26.)
        .px(10.)
        .gap(5.)
        .center()
        .radius(radius::ELEMENT);
    let base = if exporting {
        base.role("button").disabled(true).fill(c(ACCENT_ACTIVE))
    } else {
        base.button_role()
            .fill(c(CARD))
            .hover_fill(c(ROW.hover))
            .press_fill(c(ROW.pressed))
            .cursor(Cursor::Pointer)
            .on_press(|s: &mut Studio, tx: &mut Tx| s.open_stage_export(tx))
    };
    let tone = if exporting { LABEL.disabled } else { INK };
    base.child(glyph("download", 12.5, tone)).child(caption(
        if exporting {
            "导出中…"
        } else {
            "导出视频"
        },
        font::MICRO,
        font::MEDIUM,
        tone,
    ))
}

fn row_for(s: &Studio, panel: &Options, item: &Item, w: f32) -> El {
    let source = panel.source;
    let id = item.id;
    let selected = panel.selection(source) == Some(id);
    let key = format!("stage3d-export-{}-{id}", source.tag());
    let title = format!("{} · 节点 {id}", item.title);
    let name = format!("{title} · {}", item.detail);
    let height = CHOICE_HEIGHT;
    let base = if item.short {
        el().key(key)
            .size(w, height)
            .role("button")
            .label(name)
            .disabled(true)
            .fill(c(SURF))
    } else {
        controls::action(key, name, w, height, move |s: &mut Studio, _| {
            if let Some(p) = &mut s.stage3d.export_options {
                p.change(source, Some(id));
            }
        })
        .fill(c(if selected { ACCENT_SOFT } else { SURF }))
        .hover_fill(c(if selected { ACCENT_ACTIVE } else { ROW.hover }))
        .press_fill(c(ROW.pressed))
    };
    let thumb = if source == Source::Photo {
        let image = s.source_picture(&item.path, 184.);
        el().size(70., 40.)
            .clip_rounded(radius::SMALL)
            .fill(c(MEDIA_TILE))
            .pixels_fit(image.pixels(), SurfaceFit::Fit)
    } else {
        el().size(70., 40.).center().child(glyph(
            "audio",
            font::TITLE,
            if item.short { LABEL.disabled } else { BLUE },
        ))
    };
    let text_x = 70. + space::XS + space::SM;
    let detail = if item.short {
        WARNING
    } else if selected {
        BLUE
    } else {
        LESS
    };
    base.a11y_selected(selected)
        .radius(radius::CONTROL)
        .shrink_by(0.)
        .child(thumb.absolute(space::XS, space::XS))
        .child(
            caption(
                title,
                font::BODY,
                font::MEDIUM,
                if item.short { LABEL.disabled } else { INK },
            )
            .max_w(w - 184.)
            .single_line()
            .truncate_fade()
            .absolute(text_x, space::XS),
        )
        .child(
            label(
                &item.detail,
                font::CAPTION,
                if item.short { WARNING } else { SECONDARY },
            )
            .max_w(w - 184.)
            .single_line()
            .truncate_fade()
            .absolute(text_x, 32.),
        )
        .child(
            caption(
                if item.short {
                    "过短"
                } else if selected {
                    "已选"
                } else {
                    "选择"
                },
                font::CAPTION,
                font::MEDIUM,
                detail,
            )
            .absolute(w - 64., 20.),
        )
}

pub(super) fn draw(s: &Studio, panel: &Options, w: f32, h: f32) -> El {
    let width = metrics::MODEL_DIALOG_WIDTH.min(w - 2. * space::MD);
    // Fit whole rows at both ends of a scrolled page. Keep the tab strip
    // and confirmation in place when switching from photos to sound.
    let available = h - 2. * space::SM;
    let pitch = CHOICE_HEIGHT + space::XXS;
    let slots = panel
        .photos
        .len()
        .max(panel.sounds.len())
        .clamp(2, PAGE_SIZE) as f32;
    let visible = ((available - PANEL_CHROME + space::XXS) / pitch)
        .floor()
        .clamp(1., slots);
    let height = (PANEL_CHROME + visible * pitch - space::XXS).min(available);
    let inner = width - 2. * space::XL;
    let source = panel.source;
    let mut sheet = el()
        .key("stage3d-export-picker")
        .role("dialog")
        .label("导出预演视频")
        .size(width, height)
        .fill(c(PANEL))
        .radius(radius::PANEL)
        .child(caption("导出预演视频", font::TITLE, font::BOLD, INK).absolute(space::XL, space::LG))
        .child(
            controls::tool(
                "stage3d-export-close",
                "close",
                "返回导演台",
                metrics::HIT,
                metrics::HIT,
                Style::Plain,
                |s: &mut Studio, tx| s.dismiss_stage_export(tx),
            )
            .absolute(width - space::MD - metrics::HIT, space::MD),
        )
        .child(
            label(&panel.summary, font::BODY, SECONDARY)
                .max_w(inner)
                .single_line()
                .truncate_fade()
                .absolute(space::XL, 50.),
        );
    let mut modes = row()
        .absolute(space::XL, 80.)
        .size(inner, metrics::ROW)
        .gap(space::XXS)
        .items_center();
    for (kind, title) in [(Source::Photo, "起幅照片"), (Source::Audio, "环境声")] {
        modes = modes.child(
            controls::button(
                format!("stage3d-export-tab-{}", kind.tag()),
                title,
                92.,
                metrics::HIT,
                source == kind,
                true,
                move |s: &mut Studio, _| {
                    if let Some(p) = &mut s.stage3d.export_options {
                        p.source = kind;
                        p.page = 0;
                        p.notice = None;
                    }
                },
            )
            .a11y_selected(source == kind),
        );
    }
    let items = panel.list(source);
    let pages = items.len().div_ceil(PAGE_SIZE);
    let clear = match source {
        Source::Photo => "取消起幅校验",
        Source::Audio => "改为无声",
    };
    modes = modes.child(controls::button(
        format!("stage3d-export-{}-none", source.tag()),
        clear,
        104.,
        metrics::HIT,
        false,
        panel.selection(source).is_some(),
        move |s: &mut Studio, _| {
            if let Some(p) = &mut s.stage3d.export_options {
                p.change(source, None);
            }
        },
    ));
    if pages > 1 {
        modes = modes.child(el().grow(1.));
        for (key, title, enabled, forward) in [
            ("prev", "上一页", panel.page > 0, false),
            ("next", "下一页", panel.page + 1 < pages, true),
        ] {
            if forward {
                modes = modes.child(label(
                    format!("{}/{}", panel.page + 1, pages),
                    font::CAPTION,
                    LESS,
                ));
            }
            modes = modes.child(controls::button(
                format!("stage3d-export-{key}"),
                title,
                60.,
                metrics::HIT,
                false,
                enabled,
                move |s: &mut Studio, _| {
                    if let Some(p) = &mut s.stage3d.export_options {
                        p.page = if forward {
                            (p.page + 1).min(pages - 1)
                        } else {
                            p.page.saturating_sub(1)
                        };
                    }
                },
            ));
        }
    }
    let help = if source == Source::Photo {
        "可选本片场彩照。按照片尺寸核对首帧，构图不一致时暂停导出。"
    } else {
        "从音频开头取用。时长不足、静音或声音不连续时暂停导出。"
    };
    sheet = sheet
        .child(modes)
        .child(label(help, font::CAPTION, SECONDARY).absolute(space::XL, 125.));
    let mut list = col()
        .key(format!(
            "stage3d-export-list-{}-{}",
            source.tag(),
            panel.page
        ))
        .absolute(space::XL, 151.)
        .size(inner, (height - PANEL_CHROME).max(0.))
        .gap(space::XXS)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::CONTROL);
    if items.is_empty() {
        let msg = if source == Source::Photo {
            "先在导演台拍一张彩色机位图，或直接导出。"
        } else {
            "先将环境声导入当前画布，或导出无声视频。"
        };
        list = list.child(label(msg, font::BODY, LESS));
    }
    for item in items.iter().skip(panel.page * PAGE_SIZE).take(PAGE_SIZE) {
        list = list.child(row_for(s, panel, item, inner - space::XS));
    }
    let status = |kind: Source| {
        panel
            .selection(kind)
            .and_then(|id| panel.list(kind).iter().find(|i| i.id == id))
            .map(|item| format!("{} · 节点 {}", item.title, item.id))
            .unwrap_or_else(|| kind.none().to_owned())
    };
    let summary = row()
        .size(inner, space::LG)
        .gap(space::SM)
        .child(
            caption(
                format!("起幅照片　{}", status(Source::Photo)),
                font::BODY,
                font::MEDIUM,
                INK,
            )
            .max_w((inner - space::SM) / 2.)
            .single_line()
            .truncate_fade(),
        )
        .child(
            caption(
                format!("环境声　{}", status(Source::Audio)),
                font::BODY,
                font::MEDIUM,
                INK,
            )
            .max_w((inner - space::SM) / 2.)
            .single_line()
            .truncate_fade(),
        );
    let problem = panel.problem(s);
    let msg = problem.or(panel.notice.as_deref());
    sheet = sheet
        .child(list)
        .child(summary.absolute(space::XL, height - 120.))
        .child(
            label(
                msg.unwrap_or("仅在本机生成视频并加入画布，不调用外部服务。"),
                font::CAPTION,
                if msg.is_some() { WARNING } else { SECONDARY },
            )
            .key("stage3d-export-notice")
            .max_w(inner)
            .wrap()
            .absolute(space::XL, height - 96.),
        )
        .child(
            controls::button(
                "stage3d-export-cancel",
                "返回导演台",
                112.,
                metrics::ROW,
                false,
                true,
                |s: &mut Studio, tx| s.dismiss_stage_export(tx),
            )
            .absolute(space::XL, height - 56.),
        )
        .child(
            controls::button(
                "stage3d-export-confirm",
                "确认本机导出",
                148.,
                metrics::ROW,
                true,
                problem.is_none(),
                |s: &mut Studio, tx| s.confirm_stage_export(tx),
            )
            .absolute(width - space::XL - 148., height - 56.),
        );
    el().size(w, h).fill(c(BG)).center().child(sheet)
}
