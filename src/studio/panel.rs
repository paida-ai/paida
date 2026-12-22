//! UI is anchored to the selected object. Changing a view never changes a take.
use super::controls::{glyph, icon, shell};
use super::surface::MINT;
use super::*;
use crate::canvas::{Id, Node};
use rune::{FileDialogOptions, TextEdit, row, text_input};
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
            return true;
        }
        dirty
    }
    fn current(&self) -> Option<Id> {
        if self.session.selected.len() != 1 {
            return None;
        }
        self.session.selected.first().copied()
    }
    fn duplicate(&mut self, source: Id) {
        self.sync_text();
        if let Err(e) = self.session.duplicate(source) {
            self.session.jobs.note(e);
        }
        self.sync_text();
    }
    pub(super) fn pick(&mut self, node: Option<Id>, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "将素材放入拍嗒画布".into(),
            ..Default::default()
        };
        tx.open_files(options, move |s: &mut Studio, result, tx| match result {
            Ok(Some(files)) => {
                s.import_paths(node, &files);
                tx.wake_after(Duration::from_millis(50));
            }
            Ok(None) => {}
            Err(e) => s.session.jobs.note(format!("选择文件失败：{e}")),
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
        .role("button")
        .label(cap.to_string())
        .gap(6.)
        .items_center()
        .h(31.)
        .px(10.)
        .radius(7.)
        .cursor(Cursor::Pointer)
        .hover(c(0x3b4045))
        .child(glyph(ico, 16., 0xdce0e3))
        .child(label(cap, 13., 0xe7e8ec))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            tx.instant();
            f(s, tx);
        })
}
fn tools(n: &Node) -> El {
    let id = n.id;
    let mut bar = row()
        .items_center()
        .gap(3.)
        .padding(5.)
        .key("shot-tools")
        .radius(12.)
        .fill(c(0x222429))
        .border(1., c(0x373a40))
        .shadow(4., 17., Color::BLACK.alpha(0.28));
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
            .child(el().size(1., 16.).fill(c(0x42474a)))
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
    if n.kind != Kind::Text {
        bar = bar.child(act(
            "replace",
            if n.kind == Kind::Video {
                "导入候选"
            } else {
                "替换图片"
            },
            "import",
            move |s, tx| s.pick(Some(id), tx),
        ));
    }
    bar = bar.child(act("clone", "复制节点", "copy", move |s, _| {
        s.duplicate(id)
    }));
    if n.roll.main().is_some() || n.image.is_some() {
        bar = bar.child(act("download", "导出", "export", move |s, tx| {
            s.download(id, tx)
        }));
    }
    bar.child(el().size(1., 17.).fill(c(0x3f424a))).child(icon(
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
    let tools_width = if n.camera().is_some() {
        286.
    } else if n.image.is_some() {
        368.
    } else if n.kind == Kind::Text {
        150.
    } else if n.roll.is_empty() && n.image.is_none() {
        240.
    } else {
        314.
    };
    let bar_left = (cx - tools_width * 0.5).clamp(78., (w - tools_width - 12.).max(78.));
    let (bar_x, bar_y) = if y >= 153. || (bar_left >= 321. && y > 94.) {
        (bar_left, y - 87.)
    } else if n.kind == Kind::Image && n.image.is_some() && y + nh + 70. < h {
        (bar_left, y + nh + 16.)
    } else {
        (bar_left.max(321.).min(w - tools_width - 12.), 14.)
    };
    stage = stage.child(tools(n).absolute(bar_x, bar_y));
    if n.kind == Kind::Image && n.image.is_some() {
        return stage;
    }
    let pw = nw.clamp(372., 640.).min(w - 110.);
    let ph = if n.kind == Kind::Video { 164. } else { 81. };
    let py = y + nh + 18.;
    let px = (cx - pw * 0.5).clamp(79., w - pw - 18.);
    if py > h - 42. {
        return stage;
    }
    let mut panel = shell()
        .key("edit-panel")
        .size(pw, ph)
        .absolute(px, py)
        .hit();
    if n.kind == Kind::Video {
        let mut refs = row().gap(8.).items_center().absolute(15., 13.);
        for from in s.session.board.inputs(id).into_iter().take(5) {
            let Some(r) = s.session.board.get(from) else {
                continue;
            };
            let mut thumb = el()
                .key(format!("ref-{from}"))
                .role("button")
                .label(format!("定位 {}", r.title))
                .size(41., 36.)
                .radius(7.)
                .clip_rounded(7.)
                .fill(c(0x34373a))
                .center()
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    tx.instant();
                    s.session.selected = vec![from];
                    s.sync_text();
                });
            if let Some(path) = r.image.as_ref() {
                thumb = thumb.pixels_fit(&s.still_card(from, path, 360.), SurfaceFit::Fill);
            } else if let Some(clip) = r.roll.main() {
                if let Some(image) = s.video_poster(clip) {
                    thumb = thumb.pixels_fit(&image, SurfaceFit::Fill);
                }
            } else {
                thumb = thumb.child(glyph("text", 17., 0xe0e2e5));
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
                    move |_, tx| {
                        tx.open_files(
                            FileDialogOptions {
                                title: "添加参考素材并连接到视频".into(),
                                ..Default::default()
                            },
                            move |s: &mut Studio, result, tx| {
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
                .fill(c(0x313439)),
            ),
        );
        let pending = s
            .session
            .jobs
            .generation
            .as_ref()
            .is_some_and(|(n, _)| *n == id);
        panel = panel
            .child(
                row()
                    .items_center()
                    .gap(8.)
                    .absolute(16., ph - 42.)
                    .child(glyph("star", 16., MINT))
                    .child(label("AnimateDiff", 13., 0xe0e4e6))
                    .child(label("·  本机文生视频", 12., 0x9fa5ad)),
            )
            .child(
                row()
                    .key("generate")
                    .role("button")
                    .label(if pending {
                        "停止本机生成"
                    } else {
                        "本机生成候选"
                    })
                    .absolute(pw - 129., ph - 50.)
                    .size(115., 36.)
                    .gap(7.)
                    .radius(18.)
                    .center()
                    .fill(c(if pending { 0x39433f } else { MINT }))
                    .hover(c(0x78d8bc))
                    .cursor(Cursor::Pointer)
                    .child(label(
                        if pending {
                            "停止生成"
                        } else if n.roll.is_empty() {
                            "生成视频"
                        } else {
                            "再试一版"
                        },
                        14.,
                        if pending { MINT } else { 0x0c2921 },
                    ))
                    .child(glyph(
                        if pending { "close" } else { "send" },
                        16.,
                        if pending { MINT } else { 0x0c2921 },
                    ))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.sync_text();
                        if pending {
                            s.stop_generation();
                            return;
                        }
                        let prompt = s.session.board.nodes[&id].prompt.clone();
                        if let Err(e) = s.generate(id, &prompt) {
                            s.session.jobs.note(e);
                        }
                        tx.wake_after(Duration::from_millis(80));
                    }),
            );
    }
    let y = if n.kind == Kind::Video { 62. } else { 15. };
    panel = panel.child(
        text_input(&s.draft.input, TextStyle::new(15., 400.))
            .on_edit(|s: &mut Studio| &mut s.draft.input)
            .on_submit(|s: &mut Studio, _| {
                s.sync_text();
            })
            .label("节点描述")
            .key("node-prompt")
            .color(c(0xf1f2ef))
            .placeholder("描述画面、人物和镜头运动…", c(0x8f949e))
            .caret(c(MINT), c(0x335c53))
            .size(pw - 34., 32.)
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
    let max = (msg.chars().count() as f32 * 14. + 68.).clamp(228., (w - 420.).clamp(320., 620.));
    root.child(
        row()
            .key("toast")
            .absolute((w - max) * 0.5, h - 68.)
            .size(max, 40.)
            .center()
            .fill(c(0x26312f))
            .border(1., c(0x3c5551))
            .radius(14.)
            .padding(10.)
            .child(label(msg, 13., 0xc3ecdb).truncate()),
    )
}
