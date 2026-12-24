//! UI is anchored to the selected object. Changing a view never changes a take.
use super::controls::{glyph, icon, shell};
use super::*;
use crate::canvas::{Id, Node};
use rune::{FileDialogOptions, TextEdit, row, text_input};

mod multi;

pub(super) struct Draft {
    pub owner: Option<Id>,
    pub input: TextEdit,
    group: Option<u64>,
}
impl Draft {
    pub fn new(board: &Board, id: Option<Id>) -> Self {
        let text = id
            .and_then(|v| board.get(v))
            .map(|n| n.prompt.as_str())
            .unwrap_or("");
        Self {
            owner: id,
            input: TextEdit::new(text),
            group: None,
        }
    }
}

impl Studio {
    pub(super) fn sync_text(&mut self) -> bool {
        let mut dirty = false;
        if let Some(id) = self.draft.owner
            && self
                .session
                .board
                .get(id)
                .is_some_and(|n| n.prompt != self.draft.input.text)
        {
            match self
                .session
                .type_prompt(id, self.draft.input.text.clone(), self.draft.group)
            {
                Ok(revision) => {
                    self.draft.group = Some(revision);
                    dirty = true;
                }
                Err(e) => {
                    self.session.jobs.note(e);
                    self.draft = Draft::new(&self.session.board, Some(id));
                }
            }
        }
        if !self.draft.input.focused {
            self.draft.group = None;
        }
        let selection = self.current();
        if self.draft.owner != selection {
            self.draft = Draft::new(&self.session.board, selection);
            dirty = true;
        }
        self.draft
            .input
            .set_return_inserts_newline(self.shell.work.stage == shell::Stage::Script);
        dirty
    }
    fn current(&self) -> Option<Id> {
        if self.session.selected.len() != 1 {
            return None;
        }
        self.session.selected.first().copied()
    }
    fn duplicate(&mut self, source: Id) {
        self.edit(paida_service::Operation::Duplicate(
            paida_service::operations::One { node_id: source },
        ));
    }
    /// A native picker may finish after cmd-tab, a file-open event, or a
    /// project switch. Node IDs have no meaning outside the initiating tab.
    fn accepts_picker(&mut self, source: &std::path::Path) -> bool {
        if self.session.root == source && !self.project_transition_pending() {
            return true;
        }
        self.session.jobs.note("项目已切换，本次未导入素材");
        false
    }
    pub(super) fn pick(&mut self, node: Option<Id>, tx: &mut Tx) {
        let source = self.session.root.clone();
        let options = FileDialogOptions {
            title: "将素材放入拍嗒画布".into(),
            ..Default::default()
        };
        tx.open_files(options, move |s: &mut Studio, result, tx| {
            if !s.accepts_picker(&source) {
                return;
            }
            match result {
                Ok(Some(files)) => {
                    s.import_paths(node, &files);
                    tx.wake_after(Duration::from_millis(50));
                }
                Ok(None) => {}
                Err(e) => s.session.jobs.note(format!("选择文件失败：{e}")),
            }
        });
    }
    pub(super) fn import_paths(&mut self, node: Option<Id>, paths: &[PathBuf]) {
        for file in paths {
            if let Err(err) = self.import_media(node, file.to_owned()) {
                self.session.jobs.note(err);
                break;
            }
        }
    }
    fn download(&mut self, id: Id, tx: &mut Tx) {
        let Some(node) = self.session.board.get(id) else {
            return;
        };
        if node.kind == Kind::Audio {
            self.export_audio_file(id, tx);
            return;
        }
        let Some(source) = node.roll.main().map(|c| &c.file).or(node.image.as_ref()) else {
            return;
        };
        let source = self.session.root.join(source);
        let options = FileDialogOptions {
            title: "导出当前素材".into(),
            ..Default::default()
        };
        tx.save_file(options, move |s: &mut Studio, result, _| {
            if let Ok(Some(mut path)) = result {
                if path.extension().is_none()
                    && let Some(ext) = source.extension()
                {
                    path.set_extension(ext);
                }
                if source == path || path.exists() {
                    s.session.jobs.note("目标已存在，请选择新的文件名");
                    return;
                }
                match std::fs::copy(&source, &path) {
                    Ok(_) => s.session.jobs.note("已导出当前版本"),
                    Err(e) => s.session.jobs.note(format!("导出未完成：{e}")),
                }
            }
        })
    }
}

fn act(key: &str, cap: &str, ico: &str, f: impl Fn(&mut Studio, &mut Tx) + 'static) -> El {
    row()
        .key(key.to_string())
        .button_role()
        .label(cap.to_string())
        .gap(5.)
        .items_center()
        .h(29.)
        .px(9.)
        .radius(7.)
        .cursor(Cursor::Pointer)
        .hover(c(tone::ROW.hover))
        .child(glyph(ico, 15., tone::SECONDARY))
        .child(label(cap, 12.5, tone::INK))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            tx.instant();
            f(s, tx);
        })
}
fn tools(n: &Node, pending_count: usize, recoverable_count: usize) -> El {
    let id = n.id;
    let pending = pending_count > 0;
    let mut bar = row()
        .items_center()
        .gap(2.)
        .padding(4.)
        .key("shot-tools")
        .radius(11.)
        .fill(c(tone::SURF))
        .border(1., c(tone::EDGE))
        .shadow(4., 16., c(tone::SHADE).alpha(0.24));
    if n.kind == Kind::Image && n.image.is_some() {
        if n.camera().is_some() {
            bar = bar
                .child(act("orbit-open", "取景", "expand", move |s, _| {
                    s.open_sheet(id, lab::Entry::Viewer, true)
                }))
                .child(act("orbit-photo", "拍照", "camera", move |s, _| {
                    if s.lab.in_card(id) {
                        s.submit_picture(false)
                    } else {
                        s.open_sheet(id, lab::Entry::Viewer, true)
                    }
                }));
        } else {
            bar = bar
                .child(act("image-edit", "局部修改", "brush", move |s, _| {
                    s.open_sheet(id, lab::Entry::Edit, true)
                }))
                .child(act(
                    "image-generate",
                    if pending {
                        "停止生成"
                    } else {
                        "生成新图"
                    },
                    if pending { "close" } else { "star" },
                    move |s, _| s.open_generation(id),
                ))
                .child(act("image-scene", "3D 场景", "pano", move |s, _| {
                    s.open_sheet(id, lab::Entry::Scene, true)
                }))
                .child(icon(
                    "replace",
                    "import",
                    "替换图片",
                    false,
                    move |s, tx| s.pick(Some(id), tx),
                ));
        }
        return bar
            .child(el().size(1., 16.).fill(c(tone::OUTLINE)))
            .child(icon("clone", "copy", "复制节点", false, move |s, _| {
                s.duplicate(id)
            }))
            .child(icon(
                "download",
                "export",
                "导出素材",
                false,
                move |s, tx| s.download(id, tx),
            ))
            .child(icon(
                "delete-node",
                "trash",
                "移除节点",
                false,
                |s, _| s.delete_selection(),
            ));
    }
    if n.kind == Kind::Audio && pending {
        bar = bar.child(act("audio-generate", "停止生成", "close", move |s, _| {
            s.open_audio_generation(id)
        }));
    }
    if n.kind == Kind::Video && (!n.roll.is_empty() || pending_count > 0 || recoverable_count > 0) {
        bar = bar.child(act(
            &format!("video-takes-{id}"),
            &format!("候选 ({})", n.roll.len()),
            "compare",
            move |s, _| {
                s.compare = Some((id, 0));
                s.compare_grid = false;
                s.deck.stop();
                s.reconcile();
            },
        ));
    }
    if n.kind != Kind::Text {
        bar = bar.child(act(
            "replace",
            match n.kind {
                Kind::Video => "导入候选",
                Kind::Audio if n.audio.is_some() => "替换音频",
                Kind::Audio => "导入音频",
                _ if n.image.is_some() => "替换图片",
                _ => "导入图片",
            },
            "import",
            move |s, tx| s.pick(Some(id), tx),
        ));
    }
    if n.kind == Kind::Audio && n.audio.is_some() {
        bar = bar.child(icon(
            "reveal-audio",
            "folder",
            "在文件夹中显示 WAV",
            false,
            move |s, tx| s.reveal_audio_file(id, tx),
        ));
        bar = bar.child(icon(
            "copy-audio-path",
            "link",
            "复制 WAV 相对路径",
            false,
            move |s, tx| s.copy_audio_relative_path(id, tx),
        ));
    }
    bar = bar.child(act("clone", "复制节点", "copy", move |s, _| {
        s.duplicate(id)
    }));
    if n.roll.main().is_some() || n.image.is_some() || n.audio.is_some() {
        bar = bar.child(act("download", "导出", "export", move |s, tx| {
            s.download(id, tx)
        }));
    }
    bar.child(el().size(1., 17.).fill(c(tone::OUTLINE)))
        .child(icon(
            "delete-node",
            "trash",
            "移除节点",
            false,
            |s, _| s.delete_selection(),
        ))
}

pub(super) fn inspector(s: &Studio, w: f32, h: f32, mut stage: El) -> El {
    if s.moving_nodes() {
        return stage;
    }
    if s.session.selected.len() >= 2 {
        return multi::toolbar(s, w, h, stage);
    }
    let Some(id) = s.current() else {
        return stage;
    };
    let Some(n) = s.session.board.get(id) else {
        return stage;
    };
    let [x, y] = s.location(id);
    let zoom = s.session.board.view.zoom;
    let nw = n.size[0] * zoom;
    let nh = n.size[1] * zoom;
    if x + nw <= 0. || x > w || y + nh < 0. || y > h || nw < 136. {
        return stage;
    }
    let cx = x + nw / 2.;
    let pending_count = s.session.jobs.pending_count(id);
    let recoverable_count = s.session.jobs.recoverable_for(id).len();
    let show_video_takes =
        n.kind == Kind::Video && (!n.roll.is_empty() || pending_count > 0 || recoverable_count > 0);
    let tools_width = if n.camera().is_some() {
        266.
    } else if n.image.is_some() {
        444.
    } else if n.kind == Kind::Text {
        142.
    } else if n.kind == Kind::Audio {
        let base = if n.audio.is_some() { 362. } else { 228. };
        if pending_count > 0 { base + 96. } else { base }
    } else if n.roll.is_empty() && n.image.is_none() {
        if show_video_takes { 332. } else { 228. }
    } else if show_video_takes {
        410.
    } else {
        298.
    };
    let left = s.shell.left(w);
    let bar_left = (cx - tools_width * 0.5).clamp(
        (left + 76.).min(w - tools_width - 12.),
        w - tools_width - 12.,
    );
    let (bar_x, bar_y) = if s.shell.enabled && y < 164. {
        if n.image.is_some() && y + nh + 70. < h {
            (bar_left, y + nh + 14.)
        } else {
            (bar_left, 94.)
        }
    } else if y >= 140. || (bar_left >= 321. && y > 84.) {
        (bar_left, y - 72.)
    } else if n.kind == Kind::Image && n.image.is_some() && y + nh + 70. < h {
        (bar_left, y + nh + 14.)
    } else {
        (bar_left.max(321.).min(w - tools_width - 12.), 14.)
    };
    stage = stage.child(tools(n, pending_count, recoverable_count).absolute(bar_x, bar_y));
    if n.kind == Kind::Image && n.image.is_some() {
        return stage;
    }
    let production = s.shell.work.stage == shell::Stage::Assets;
    let floor = h - if production { 68. } else { 0. };
    let compact = n.kind != Kind::Text && y + nh + 186. > floor;
    let ph = if n.kind == Kind::Text {
        84.
    } else if n.kind == Kind::Audio {
        if compact { 116. } else { 132. }
    } else if compact {
        136.
    } else {
        162.
    };
    let py = (y + nh + if compact { 10. } else { 14. }).min(h - ph - 8.);
    let [vx, vy, vw, _] = super::controls::view_controls_rect(left, w, h);
    let py = py.min(floor - ph);
    let limit = if production {
        left + tone::space::MD
    } else if py + ph + tone::space::XS > vy {
        vx + vw + tone::space::XS
    } else {
        left + 76.
    };
    let pw = nw.clamp(372., 640.).min(w - limit - 14.);
    let px = (cx - pw * 0.5).clamp(limit, (w - pw - 14.).max(limit));
    // Reserve the floating conversation button in both the compact and full
    // layouts. In particular a 840 x 560 window can have the shelf open,
    // view controls on the left and the generation button on the right.
    let [dock_w, dock_h] = tone::metrics::DOCK;
    let (px, py) = if s.shell.enabled && px + pw + tone::space::XL > w - dock_w {
        let shifted = (w - dock_w - tone::space::XL - pw).max(limit);
        if n.kind == Kind::Audio && shifted + pw + tone::space::XL <= w - dock_w {
            (shifted, py)
        } else if n.kind == Kind::Audio && h - ph - dock_h - tone::space::XL < y + nh + 8. {
            (shifted, py)
        } else {
            (px, py.min(h - ph - dock_h - tone::space::XL))
        }
    } else {
        (px, py)
    };
    let mut panel = shell()
        .key("edit-panel")
        .size(pw, ph)
        .absolute(px, py)
        .hit();
    if n.kind == Kind::Audio {
        panel = services::generate_control(s, n, pw, ph, panel);
    } else if n.kind != Kind::Text {
        let mut refs = row()
            .gap(8.)
            .items_center()
            .absolute(15., if compact { 6. } else { 13. });
        for from in s.session.board.inputs(id).into_iter().take(5) {
            let Some(r) = s.session.board.get(from) else {
                continue;
            };
            let mut thumb = el()
                .key(format!("ref-{from}"))
                .button_role()
                .label(format!("定位 {}", r.title))
                .size(41., 36.)
                .radius(7.)
                .clip_rounded(7.)
                .fill(c(tone::PAPER))
                .center()
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    tx.instant();
                    s.session.selected = vec![from];
                    s.sync_text();
                });
            if let Some(path) = r.image.as_ref() {
                thumb = thumb.fill(c(tone::MEDIA_TILE)).child(
                    el().size(41., 36.)
                        .pixels_fit(&s.still_card(from, path, 360.), SurfaceFit::Fill),
                );
            } else if let Some(clip) = r.roll.main() {
                if let Some(image) = s.video_poster(clip) {
                    thumb = thumb.pixels_fit(&image, SurfaceFit::Fill);
                }
            } else if r.kind == Kind::Audio {
                thumb = thumb.child(glyph("wave", 17., tone::TAGS[0]));
            } else {
                thumb = thumb.child(glyph("text", 17., tone::SECONDARY));
            }
            refs = refs.child(thumb);
        }
        panel = panel.child(
            refs.child(
                icon(
                    "add-ref",
                    "plus",
                    "添加参考素材",
                    false,
                    move |studio, tx| {
                        let source = studio.session.root.clone();
                        tx.open_files(
                            FileDialogOptions {
                                title: "添加参考素材并连接到节点".into(),
                                ..Default::default()
                            },
                            move |s: &mut Studio, result, tx| {
                                if !s.accepts_picker(&source) {
                                    return;
                                }
                                match result {
                                    Ok(Some(files)) => {
                                        for file in files {
                                            if let Err(err) = s.import_reference(id, file) {
                                                s.session.jobs.note(err);
                                                break;
                                            }
                                        }
                                    }
                                    Err(e) => s.session.jobs.note(format!("选择文件失败 · {e}")),
                                    Ok(None) => (),
                                }
                                tx.wake_after(Duration::from_millis(50));
                            },
                        )
                    },
                )
                .fill(c(tone::EDGE)),
            ),
        );
        panel = services::generate_control(s, n, pw, ph, panel);
    }
    let y = if n.kind == Kind::Text || n.kind == Kind::Audio {
        13.
    } else if compact {
        44.
    } else {
        60.
    };
    let placeholder = match n.kind {
        Kind::Text => "写下灵感或一段对白…",
        Kind::Image => "描述想要的画面，或添加一张参考图…",
        Kind::Video => "描述画面、人物和镜头运动…",
        Kind::Audio => "描述想要的语音、音乐或音效…",
    };
    // Rune text inputs grow with composition and multi-line pastes. Clip
    // and scroll in the editor rather than spilling onto the next card.
    // Reserve whole rows above the provider and generate buttons. Longer
    // prompts remain scrollable instead of showing a slice of another row.
    let field_h = if n.kind == Kind::Text {
        tone::metrics::PROMPT_LINE * 3.
    } else {
        tone::metrics::PROMPT_LINE * 2.
    };
    let field_w = pw - 34.;
    let input = text_input(
        &s.draft.input,
        TextStyle::new(tone::font::LEAD, tone::font::NORMAL),
    )
    .on_edit(|s: &mut Studio| &mut s.draft.input)
    .on_submit(|s: &mut Studio, _| {
        s.sync_text();
    })
    .label("节点描述")
    .key("node-prompt")
    .color(c(tone::INK))
    .placeholder(placeholder, c(tone::PLACEHOLDER))
    .caret(c(tone::BLUE), c(tone::SELECTION));
    panel = panel.child(
        paida_ui::paint::text_viewport(format!("node-prompt-scroll-{id}"), input, field_w, field_h)
            .absolute(17., y),
    );
    stage.child(panel)
}

pub(super) fn notice(s: &Studio, w: f32, h: f32, root: El) -> El {
    let msg = if let Some(ref error) = s.session.storage.error {
        error.as_str()
    } else if s.busy() || s.session.jobs.changed.elapsed() < Duration::from_secs(6) {
        &s.session.jobs.message
    } else {
        ""
    };
    if msg.is_empty() {
        return root;
    }
    let in_assets = s.shell.enabled
        && s.shell.work.stage.in_assets()
        && !s.shell.home_visible
        && s.gen_ui.page().is_none();
    let left = if in_assets { s.shell.left(w) } else { 0. };
    let xroom = (w - left).max(240.);
    let max = (msg.chars().count() as f32 * tone::font::CONTROL + 68.).clamp(
        228.,
        (xroom - 48.)
            .clamp(232., 620.)
            .min((w - 420.).clamp(320., 620.)),
    );
    let y = if in_assets { h - 112. } else { h - 68. };
    root.child(
        row()
            .key("toast")
            .absolute((w + left - max) * 0.5, y)
            .size(max, 40.)
            .center()
            .fill(c(tone::MENU))
            .border(tone::space::HAIR, c(tone::EDGE_STRONG))
            .radius(tone::radius::MENU)
            .padding(10.)
            .child(label(msg, tone::font::BODY, tone::LABEL.active).truncate()),
    )
}
