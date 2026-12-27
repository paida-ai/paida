//! Select specific local stage artifacts for a Director draft. No chat or
//! generation request is made by this sheet.
use super::{Id, Kind, PathBuf, Studio, Tx};
use paida_core::{imagery::Operation, stage3d::StageHistoryKind};
use paida_ui::{
    controls::{self, Style},
    glyph::icon,
    paint::{c, caption, label},
    tokens::*,
};
use rune::{El, ScrollSpec, SurfaceFit, col, el, row};

const MAX_VISUALS: usize = 8;
const PAGE_SIZE: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Output {
    Image,
    Video,
    FirstLast,
    Guide,
}

struct Item {
    id: Id,
    title: String,
    detail: String,
    picture: PathBuf,
    color_shot: bool,
    frame: Option<u32>,
}

pub(super) struct Sources {
    owner: Id,
    revision: u64,
    page: usize,
    items: Vec<Item>,
    selected: Vec<Id>,
    // Switching to a restricted source list must never hide active inputs,
    // or discard selections from the ordinary proposal modes.
    guide_selected: Option<Vec<Id>>,
    output: Output,
    notice: Option<String>,
}

impl Sources {
    fn selection(&self) -> &[Id] {
        if self.output == Output::Guide {
            self.guide_selected.as_deref().unwrap_or_default()
        } else {
            &self.selected
        }
    }

    fn set_output(&mut self, output: Output) {
        if (output == Output::Guide) != (self.output == Output::Guide) {
            self.page = 0;
        }
        if output == Output::Guide && self.guide_selected.is_none() {
            self.guide_selected = Some(
                self.selected
                    .iter()
                    .copied()
                    .filter(|id| self.items.iter().any(|i| i.id == *id && i.color_shot))
                    .collect(),
            );
        }
        self.output = output;
        self.notice = None;
    }

    fn visible(&self) -> Vec<&Item> {
        if self.output == Output::Guide {
            // The ordinary picker leads with the newest captures. Here lead
            // with the first shot, without ever sorting the user's choices.
            self.items
                .iter()
                .rev()
                .filter(|item| item.color_shot)
                .collect()
        } else {
            self.items.iter().collect()
        }
    }

    fn toggle(&mut self, id: Id) {
        if !self
            .items
            .iter()
            .any(|item| item.id == id && (self.output != Output::Guide || item.color_shot))
        {
            return;
        }
        self.notice = None;
        let selected = if self.output == Output::Guide {
            self.guide_selected.get_or_insert_with(Vec::new)
        } else {
            &mut self.selected
        };
        if selected.contains(&id) {
            selected.retain(|node| *node != id);
        } else if selected.len() >= MAX_VISUALS {
            self.notice = Some(format!("一次提案最多使用 {MAX_VISUALS} 张参考。"));
        } else if self.output == Output::FirstLast && selected.len() >= 2 {
            self.notice = Some("首尾帧最多两张，取消勾选可重新排序。".into());
        } else {
            selected.push(id);
        }
    }

    fn position(&self, index: usize) -> String {
        if self.output == Output::Guide {
            format!("第 {} 张", index + 1)
        } else if self.output == Output::FirstLast {
            match index {
                0 => "首帧".into(),
                1 => "尾帧".into(),
                _ => "超出数量".into(),
            }
        } else {
            format!("参考 {}", index + 1)
        }
    }

    fn problem(&self, studio: &Studio) -> Option<&'static str> {
        let chosen = self.selection();
        if self.revision != studio.session.revision
            || studio.stage3d.ui.open_node_id != Some(self.owner)
        {
            return Some("画布已变化，请返回导演台重新选择。");
        }
        if chosen.len() > MAX_VISUALS {
            return Some("一次提案最多使用 8 张参考，请减少勾选。");
        }
        if self.output == Output::FirstLast && chosen.len() > 2 {
            return Some("首尾帧视频只使用一到两张图片，请重新选择。");
        }
        if self.output == Output::Guide {
            if chosen.len() < 2 {
                return Some(
                    "按帧引导需要 2 至 8 张同一时间轴、同尺寸的彩照。只加入本地草稿，不会发送。",
                );
            }
            if !chosen.starts_with(studio.director_refs()) {
                return Some("草稿里已有其他引用或顺序不同。请先调整草稿引用，保留原文字。");
            }
        }
        None
    }

    fn instruction(&self, s: &Studio) -> Result<String, String> {
        let kind = match self.output {
            Output::Image => "图片",
            Output::Video => "视频",
            Output::FirstLast => "首尾帧视频",
            Output::Guide => {
                // This validates the actual stage captures. Only perform
                // expensive snapshot I/O on the explicit draft action.
                let plan = s.session.stage_guide_plan(self.owner, self.selection())?;
                return Ok(plan.instruction);
            }
        };
        let order = self
            .selected
            .iter()
            .enumerate()
            .map(|(i, id)| format!("{}用节点 {id}", self.position(i)))
            .collect::<Vec<_>>()
            .join("，");
        Ok(format!(
            "请准备一份{kind}生成提案。{order}。保留原素材和已选版本。"
        ))
    }
}

impl Studio {
    fn stage_generation_items(&self, owner: Id) -> Result<Vec<Item>, String> {
        let source = self.session.node(owner)?;
        let stage = source.stage.as_ref().ok_or("请重新打开导演台")?;
        let mut items = Vec::new();
        if let Some(picture) = &stage.poster {
            items.push(Item {
                id: owner,
                picture: picture.clone(),
                color_shot: false,
                frame: None,
                title: source.title.clone(),
                detail: "3D 片场封面 · 不含场景文件".into(),
            });
        }
        let history = self.session.stage_list_history(owner)?;
        for node in self.board.nodes.values().rev() {
            let captured = node
                .recipe
                .as_ref()
                .filter(|r| node.image.as_ref() == Some(&r.source));
            if let Some(recipe) = captured
                && let Operation::StageShot {
                    stage_node_id,
                    stage_id,
                    snapshot_id,
                    camera_id,
                } = &recipe.operation
                && *stage_node_id == owner
                && *stage_id == stage.stage_id
            {
                let depth = recipe
                    .source
                    .file_name()
                    .is_some_and(|f| f.to_string_lossy().starts_with("stage-depth-"));
                let kind = if depth { "深度图" } else { "机位照片" };
                let camera = history
                    .iter()
                    .find(|e| e.snapshot_id == *snapshot_id && e.camera_id == *camera_id)
                    .map_or(camera_id.as_str(), |e| e.camera_name.as_str());
                let color = history.iter().find(|entry| {
                    entry.kind == StageHistoryKind::Photo
                        && entry.snapshot_id == *snapshot_id
                        && entry.camera_id == *camera_id
                        && entry.file == recipe.source
                });
                items.push(Item {
                    id: node.id,
                    color_shot: node.kind == Kind::Image && !depth && color.is_some(),
                    frame: color
                        .and_then(|entry| entry.frame_range)
                        .and_then(|[start, end]| (start == end).then_some(start)),
                    picture: recipe.source.clone(),
                    title: node.title.clone(),
                    detail: format!("{kind} · {camera}"),
                });
            } else if node.kind == Kind::Video
                && let Some(take) = node.roll.main()
                && let Some(entry) = history.iter().find(|e| {
                    e.kind == StageHistoryKind::Video
                        && e.file == take.file
                        && (e.node_id == Some(node.id) || self.board.has_link(owner, node.id))
                })
            {
                let position = node
                    .roll
                    .iter()
                    .position(|clip| clip.id == take.id)
                    .unwrap_or_default()
                    + 1;
                items.push(Item {
                    id: node.id,
                    picture: take.poster(),
                    color_shot: false,
                    frame: None,
                    title: node.title.clone(),
                    detail: format!("预演主候选封面 · 第 {position} 版 · {}", entry.camera_name),
                });
            }
        }
        Ok(items)
    }

    pub(super) fn stage_proposal_sources(&mut self, from_tray: bool, tx: &mut Tx) {
        let Some(owner) = self.stage3d.ui.open_node_id else {
            return;
        };
        if self.save_open_stage().is_err() {
            return;
        }
        let items = match self.stage_generation_items(owner) {
            Ok(items) => items,
            Err(error) => {
                self.stage3d.set_notice(error);
                return;
            }
        };
        let mut selected = Vec::new();
        if from_tray {
            // Capture inserts into the front of the tray. Restore camera order.
            for shot in self
                .stage3d
                .ui
                .shot_tray
                .iter()
                .rev()
                .filter(|s| s.selected)
            {
                if items.iter().any(|item| item.id == shot.node_id) {
                    selected.push(shot.node_id);
                }
            }
        }
        self.stage3d.ui.playing = false;
        self.stage3d.ui.roam.clear();
        self.stage3d.blur_searches();
        self.stage3d.proposal_sources = Some(Sources {
            owner,
            revision: self.session.revision,
            page: 0,
            items,
            selected,
            guide_selected: None,
            output: Output::Video,
            notice: None,
        });
        tx.focus("stage3d-generation-cancel", true);
        tx.instant();
    }

    fn draft_stage_generation(&mut self, tx: &mut Tx) {
        let Some(picker) = &self.stage3d.proposal_sources else {
            return;
        };
        if picker.selection().is_empty() || picker.problem(self).is_some() {
            return;
        }
        let selected = picker.selection().to_vec();
        let instruction = match picker.instruction(self) {
            Ok(instruction) => instruction,
            Err(error) => {
                self.stage3d.proposal_sources.as_mut().unwrap().notice = Some(error);
                return;
            }
        };
        let existing = self.director_refs();
        let additions = selected.iter().filter(|id| !existing.contains(id)).count();
        if additions + existing.len() > paida_feature_mentions::MAX_REFERENCES {
            self.stage3d.proposal_sources.as_mut().unwrap().notice =
                Some("对话引用已满，请先移除部分引用。".into());
            return;
        }
        if self.leave_stage_editor() {
            self.add_stage_generation_to_draft(&selected, &instruction, tx);
        } else if let Some(picker) = self.stage3d.proposal_sources.as_mut() {
            picker.notice = self.stage3d.ui.notice.clone();
        }
    }
}

pub(super) fn entry() -> El {
    controls::action(
        "stage3d-generation",
        "选择片场素材，准备生成提案",
        86.,
        26.,
        |s: &mut Studio, tx| s.stage_proposal_sources(false, tx),
    )
    .center()
    .radius(radius::ELEMENT)
    .fill(c(ACCENT_SOFT))
    .hover_fill(c(ACCENT_ACTIVE))
    .press_fill(c(SELECTED))
    .child(
        row()
            .gap(space::XXS)
            .items_center()
            .child(icon("sparkle", font::BODY, BLUE))
            .child(caption("生成提案", font::CAPTION, font::MEDIUM, BLUE)),
    )
}

fn source_row(s: &Studio, picker: &Sources, item: &Item, w: f32, compact: bool) -> El {
    let id = item.id;
    let order = picker
        .selection()
        .iter()
        .position(|v| *v == id)
        .map(|i| picker.position(i));
    let selected = order.is_some();
    let key = format!("stage3d-generation-source-{id}");
    let tag = order.as_deref().unwrap_or("选择");
    let title = format!("{} · 节点 {id}", item.title);
    let detail = match (picker.output, item.frame) {
        (Output::Guide, Some(frame)) => format!("第 {frame} 帧 · {}", item.detail),
        _ => item.detail.clone(),
    };
    let image = s.source_picture(&item.picture, 184.);
    let height = if compact { 56. } else { 64. };
    let thumb = if compact { 70. } else { 78. };
    let text_x = space::XS + thumb + space::SM;
    let inset = if compact { space::XS } else { space::SM };
    controls::action(
        key,
        format!("{tag} · {title} · {detail}"),
        w,
        height,
        move |s: &mut Studio, _| {
            if let Some(picker) = s.stage3d.proposal_sources.as_mut() {
                picker.toggle(id);
            }
        },
    )
    .a11y_selected(selected)
    .radius(radius::CONTROL)
    .shrink_by(0.)
    .fill(c(if selected { ACCENT_SOFT } else { SURF }))
    .hover_fill(c(if selected { ACCENT_ACTIVE } else { ROW.hover }))
    .press_fill(c(ROW.pressed))
    .child(
        el().size(thumb, height - 2. * space::XS)
            .clip_rounded(radius::SMALL)
            .fill(c(MEDIA_TILE))
            .pixels_fit(image.pixels(), SurfaceFit::Fit)
            .absolute(space::XS, space::XS),
    )
    .child(
        caption(title, font::BODY, font::MEDIUM, INK)
            .max_w(w - 184.)
            .single_line()
            .truncate_fade()
            .absolute(text_x, inset),
    )
    .child(
        label(&detail, font::CAPTION, SECONDARY)
            .max_w(w - 184.)
            .single_line()
            .truncate_fade()
            .absolute(text_x, height - inset - space::MD),
    )
    .child(
        caption(
            tag,
            font::CAPTION,
            font::MEDIUM,
            if selected { BLUE } else { LESS },
        )
        .absolute(w - 64., (height - space::MD) * 0.5),
    )
}

pub(super) fn draw(s: &Studio, picker: &Sources, w: f32, h: f32) -> El {
    let width = metrics::MODEL_DIALOG_WIDTH.min(w - 2. * space::MD);
    let height = 616_f32.min(h - 2. * space::SM);
    let inner = width - space::XL * 2.;
    let mut sheet = el()
        .key("stage3d-generation-picker")
        .role("dialog")
        .label("选择生成参考")
        .size(width, height)
        .fill(c(PANEL))
        .radius(radius::PANEL)
        .child(
            caption("用预演准备生成提案", font::TITLE, font::BOLD, INK)
                .absolute(space::XL, space::LG),
        )
        .child(
            controls::tool(
                "stage3d-generation-close",
                "close",
                "返回导演台",
                metrics::HIT,
                metrics::HIT,
                Style::Plain,
                |s: &mut Studio, _| s.stage3d.proposal_sources = None,
            )
            .absolute(width - space::MD - metrics::HIT, space::MD),
        )
        .child(
            label(
                if picker.output == Output::Guide {
                    "按时间顺序选择同一机位的彩色照片，请使用支持分帧引导的模型。"
                } else {
                    "按点击顺序引用。视频仅使用主候选封面，原片和 3D 场景文件留在本机。"
                },
                font::BODY,
                SECONDARY,
            )
            .absolute(space::XL, 50.),
        );
    let mut modes = row()
        .absolute(space::XL, 80.)
        .size(inner, metrics::ROW)
        .gap(space::XXS)
        .items_center();
    for (key, title, mode, width) in [
        ("image", "图片", Output::Image, 80.),
        ("video", "视频", Output::Video, 80.),
        ("first-last", "首尾帧视频", Output::FirstLast, 108.),
        ("guide", "按帧引导", Output::Guide, 96.),
    ] {
        modes = modes.child(
            controls::button(
                format!("stage3d-generation-{key}"),
                title,
                width,
                metrics::HIT,
                picker.output == mode,
                true,
                move |s: &mut Studio, _| {
                    if let Some(p) = s.stage3d.proposal_sources.as_mut() {
                        p.set_output(mode);
                    }
                },
            )
            .a11y_selected(picker.output == mode),
        );
    }
    let visible = picker.visible();
    let pages = visible.len().div_ceil(PAGE_SIZE);
    if pages > 1 {
        modes = modes.child(el().grow(1.0));
        for (label, action, enabled, forward) in [
            ("上一页", "prev", picker.page > 0, false),
            ("下一页", "next", picker.page + 1 < pages, true),
        ] {
            if forward {
                modes = modes.child(
                    caption(
                        format!("{}/{}", picker.page + 1, pages),
                        font::CAPTION,
                        font::MEDIUM,
                        LESS,
                    )
                    .max_w(66.)
                    .single_line(),
                );
            }
            modes = modes.child(controls::button(
                format!("stage3d-generation-{action}"),
                label,
                64.,
                metrics::HIT,
                false,
                enabled,
                move |s: &mut Studio, _| {
                    if let Some(p) = &mut s.stage3d.proposal_sources {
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
    sheet = sheet.child(modes);
    let available = (height - 246.).max(0.);
    let guide = picker.output == Output::Guide;
    let compact = guide || available < 4. * 64. + 3. * space::XS;
    let list_height = if guide {
        let pitch = 56. + space::XXS;
        let count = ((available + space::XXS) / pitch)
            .floor()
            .clamp(1., PAGE_SIZE as f32);
        available.min(count * pitch - space::XXS)
    } else {
        available
    };
    let mut list = col()
        .key(if picker.output == Output::Guide {
            format!("stage3d-generation-guide-sources-{}", picker.page)
        } else if picker.page == 0 {
            "stage3d-generation-sources".into()
        } else {
            format!("stage3d-generation-sources-{}", picker.page)
        })
        .absolute(space::XL, 128.)
        .size(inner, list_height)
        .gap(if compact { space::XXS } else { space::XS })
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::CONTROL);
    // Rune decodes raster sources at their original size. Bound the number of
    // photos requested per page, even in a stage with a long shooting history.
    if visible.is_empty() && picker.output == Output::Guide {
        list = list.child(label(
            "请先在同一机位的不同帧拍摄彩色照片。",
            font::BODY,
            LESS,
        ));
    }
    for item in visible
        .into_iter()
        .skip(picker.page * PAGE_SIZE)
        .take(PAGE_SIZE)
    {
        list = list.child(source_row(s, picker, item, inner - space::XS, compact));
    }
    let count = picker.selection().len();
    let problem = picker.problem(s);
    let message = problem
        .or(picker.notice.as_deref())
        .unwrap_or_else(|| s.stage_draft_guidance());
    let warning = picker.notice.is_some()
        || (problem.is_some()
            && !(picker.output == Output::Guide
                && count < 2
                && picker.revision == s.session.revision));
    sheet = sheet
        .child(list)
        .child(
            label(
                message,
                font::BODY,
                if warning { WARNING } else { SECONDARY },
            )
            .key("stage3d-generation-notice")
            .max_w(inner)
            .wrap()
            .absolute(space::XL, height - 104.),
        )
        .child(
            controls::button(
                "stage3d-generation-cancel",
                "返回导演台",
                112.,
                metrics::ROW,
                false,
                true,
                |s: &mut Studio, tx| {
                    s.stage3d.proposal_sources = None;
                    tx.focus("stage3d-generation", true);
                },
            )
            .absolute(space::XL, height - 56.),
        )
        .child(
            controls::button(
                "stage3d-generation-draft",
                &format!("加入草稿（{count}）"),
                152.,
                metrics::ROW,
                true,
                count > 0 && problem.is_none(),
                |s: &mut Studio, tx| s.draft_stage_generation(tx),
            )
            .absolute(width - space::XL - 152., height - 56.),
        );
    el().size(w, h).fill(c(BG)).center().child(sheet)
}
