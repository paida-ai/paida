//! Project-level ContinuityPack drawer tab: list, health, create/extract from
//! 3D stage, swap character/prop variants, and apply to the selected shot.
use super::*;
use paida_core::continuity::{
    ContinuityPack, ContinuityPackCreate, ContinuityPackUpdate, MAX_PACK_CHARACTERS,
    MAX_PACK_PROPS, PackHealth, StageAnchor,
};
use rune::{SurfaceFit, TextStyle, col, row, text_input};

#[derive(Default)]
pub(super) struct PackPanelState {
    pub(super) editing: Option<PackEditor>,
}

pub(super) struct PackEditor {
    pack_id: Option<Id>,
    name: TextEdit,
    character_node_ids: Vec<Id>,
    scene_node_id: Option<Id>,
    prop_node_ids: Vec<Id>,
    stage_node_id: Option<Id>,
    stage_anchor: Option<StageAnchor>,
    style_constraints: TextEdit,
    negative_prompt: TextEdit,
    no_onscreen_text: bool,
    error: Option<String>,
}

impl PackEditor {
    fn blank() -> Self {
        Self {
            pack_id: None,
            name: TextEdit::new(""),
            character_node_ids: Vec::new(),
            scene_node_id: None,
            prop_node_ids: Vec::new(),
            stage_node_id: None,
            stage_anchor: None,
            style_constraints: TextEdit::new(""),
            negative_prompt: TextEdit::new(""),
            no_onscreen_text: true,
            error: None,
        }
    }

    fn from_pack(pack: &ContinuityPack) -> Self {
        Self {
            pack_id: Some(pack.id),
            name: TextEdit::new(pack.name.clone()),
            character_node_ids: pack.character_node_ids.clone(),
            scene_node_id: pack.scene_node_id,
            prop_node_ids: pack.prop_node_ids.clone(),
            stage_node_id: pack.stage_anchor.as_ref().map(|a| a.stage_node_id),
            stage_anchor: pack.stage_anchor.clone(),
            style_constraints: TextEdit::new(pack.style_constraints.join("，")),
            negative_prompt: TextEdit::new(pack.negative_prompt.clone().unwrap_or_default()),
            no_onscreen_text: pack.no_onscreen_text,
            error: None,
        }
    }

    fn toggle_in(list: &mut Vec<Id>, id: Id, max: usize) {
        if let Some(pos) = list.iter().position(|x| *x == id) {
            list.remove(pos);
        } else if list.len() < max {
            list.push(id);
        }
    }
}

fn split_styles(raw: &str) -> Vec<String> {
    raw.split([',', '，', '、', ';', '；'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

impl Studio {
    pub(in crate::studio) fn open_continuity_drawer(&mut self, edit_pack: Option<Id>) {
        let editing = edit_pack.and_then(|pid| {
            self.board
                .continuity_packs
                .get(&pid)
                .map(PackEditor::from_pack)
        });
        let state = &mut self.shell.work.production;
        state.open = true;
        state.set_tab(DrawerTab::Continuity);
        state.continuity.editing = editing;
    }

    fn create_pack_from_stage(&mut self, tx: &mut Tx) {
        let stage_id = self
            .session
            .selected
            .first()
            .copied()
            .filter(|id| {
                self.board
                    .get(*id)
                    .is_some_and(|n| n.kind == Kind::Stage3D)
            })
            .or_else(|| {
                self.board
                    .project_nodes()
                    .find(|n| n.kind == Kind::Stage3D)
                    .map(|n| n.id)
            });
        let Some(stage_id) = stage_id else {
            self.session.jobs.note("当前项目暂无 3D 导演台可提取");
            return;
        };
        let stage_title = self
            .board
            .project_node(stage_id)
            .map(|n| n.title.clone())
            .unwrap_or_else(|| format!("3D 片场 {stage_id}"));
        let req = ContinuityPackCreate {
            name: format!("{stage_title} · 锁定包"),
            stage_node_id: Some(stage_id),
            no_onscreen_text: Some(true),
            ..Default::default()
        };
        match self.session.continuity_pack_create(req) {
            Ok(pack) => {
                self.after_edit();
                self.session
                    .jobs
                    .note(format!("已从 3D 片场创建锁定包「{}」", pack.name));
                tx.instant();
            }
            Err(err) => {
                self.session.jobs.note(err);
                tx.instant();
            }
        }
    }

    fn apply_pack_to_selected(&mut self, pack_id: Id, tx: &mut Tx) {
        let target = (self.session.selected.len() == 1)
            .then(|| self.session.selected[0])
            .filter(|id| {
                self.board
                    .get(*id)
                    .is_some_and(|n| matches!(n.kind, Kind::Image | Kind::Video))
            });
        let Some(target) = target else {
            self.session
                .jobs
                .note("请先在画布选中一个图片或视频镜头");
            return;
        };
        let name = self
            .board
            .continuity_packs
            .get(&pack_id)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        self.draft.prefs_mut(target).continuity_pack_id = Some(pack_id);
        self.sync_text();
        self.session
            .jobs
            .note(format!("已将锁定包「{name}」应用到当前镜头"));
        tx.instant();
    }

    fn save_pack_editor(&mut self, tx: &mut Tx) {
        let Some(ed) = self.shell.work.production.continuity.editing.as_ref() else {
            return;
        };
        let name = ed.name.text.trim().to_owned();
        let styles = split_styles(&ed.style_constraints.text);
        let neg = ed.negative_prompt.text.trim().to_owned();
        let stage_anchor = ed.stage_node_id.map(|sid| {
            ed.stage_anchor
                .clone()
                .filter(|a| a.stage_node_id == sid)
                .unwrap_or(StageAnchor {
                    stage_node_id: sid,
                    snapshot_id: None,
                    camera_id: None,
                    shot_scale: None,
                    framing_note: None,
                })
        });
        let res = if let Some(pack_id) = ed.pack_id {
            self.session
                .continuity_pack_update(ContinuityPackUpdate {
                    pack_id,
                    name: Some(name),
                    character_node_ids: Some(ed.character_node_ids.clone()),
                    scene_node_id: ed.scene_node_id,
                    clear_scene: ed.scene_node_id.is_none(),
                    prop_node_ids: Some(ed.prop_node_ids.clone()),
                    stage_anchor: stage_anchor.clone(),
                    clear_stage_anchor: stage_anchor.is_none(),
                    style_constraints: Some(styles),
                    negative_prompt: (!neg.is_empty()).then_some(neg.clone()),
                    clear_negative_prompt: neg.is_empty(),
                    no_onscreen_text: Some(ed.no_onscreen_text),
                })
                .map(|p| format!("已更新锁定包「{}」", p.name))
        } else {
            self.session
                .continuity_pack_create(ContinuityPackCreate {
                    name,
                    character_node_ids: ed.character_node_ids.clone(),
                    scene_node_id: ed.scene_node_id,
                    prop_node_ids: ed.prop_node_ids.clone(),
                    stage_node_id: None,
                    stage_anchor,
                    style_constraints: styles,
                    negative_prompt: (!neg.is_empty()).then_some(neg),
                    no_onscreen_text: Some(ed.no_onscreen_text),
                })
                .map(|p| format!("已创建锁定包「{}」", p.name))
        };
        match res {
            Ok(msg) => {
                self.shell.work.production.continuity.editing = None;
                self.after_edit();
                self.session.jobs.note(msg);
                tx.blur();
                tx.instant();
            }
            Err(err) => {
                if let Some(ed) = self.shell.work.production.continuity.editing.as_mut() {
                    ed.error = Some(err);
                }
                tx.instant();
            }
        }
    }
}

pub(super) fn body(s: &Studio, w: f32, h: f32) -> El {
    if let Some(ed) = s.shell.work.production.continuity.editing.as_ref() {
        return editor_view(s, ed, w, h);
    }
    list_view(s, w, h)
}

fn list_view(s: &Studio, w: f32, h: f32) -> El {
    let has_stage = s.board.project_nodes().any(|n| n.kind == Kind::Stage3D);
    let half = (w - space::XS) * 0.5;
    let new_btn = controls::action(
        "production-pack-new",
        "新建一致性锁定包",
        half,
        metrics::HIT,
        |s: &mut Studio, tx| {
            s.shell.work.production.continuity.editing = Some(PackEditor::blank());
            tx.focus("pack-edit-name", false);
            tx.instant();
        },
    )
    .radius(radius::ELEMENT)
    .fill(c(PAPER))
    .border(space::HAIR, c(EDGE))
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .center()
    .child(
        row()
            .gap(space::XXS)
            .items_center()
            .child(icon("plus", 14., INK))
            .child(label("新建锁定包", font::CAPTION, INK)),
    );
    let stage_tip = if has_stage {
        "从 3D 导演台提取角色、道具、背景与机位锚点"
    } else {
        "当前项目暂无 3D 导演台"
    };
    let stage_btn = controls::action(
        "production-pack-from-stage",
        stage_tip,
        half,
        metrics::HIT,
        |s: &mut Studio, tx| s.create_pack_from_stage(tx),
    )
    .disabled(!has_stage)
    .radius(radius::ELEMENT)
    .fill(c(if has_stage { PAPER } else { SLOT }))
    .border(space::HAIR, c(EDGE))
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .center()
    .child(
        row()
            .gap(space::XXS)
            .items_center()
            .child(icon("stage3d", 14., if has_stage { INK } else { DISABLED }))
            .child(label(
                "从 3D 提取",
                font::CAPTION,
                if has_stage { INK } else { DISABLED },
            )),
    );
    let header = row()
        .size(w, metrics::HIT)
        .gap(space::XS)
        .child(new_btn)
        .child(paida_ui::hint::<Studio>(
            stage_btn,
            "production-pack-from-stage",
            stage_tip,
        ));

    let packs = s.session.continuity_pack_list();
    let list_h = (h - metrics::HIT - space::SM).max(60.);
    let mut scroll = col()
        .key("production-pack-list")
        .size(w, list_h)
        .gap(space::XS)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT);

    if packs.is_empty() {
        scroll = scroll.child(
            col()
                .size(w, list_h.min(180.))
                .center()
                .gap(space::XS)
                .child(icon("lock", 24., MUTED))
                .child(label("暂无一致性锁定包", font::BODY, INK))
                .child(
                    label(
                        "创建后可跨剧集画布复用角色、场景与道具锁定，并一键应用于新镜头",
                        font::CAPTION,
                        MUTED,
                    )
                    .w(w - space::LG)
                    .wrap(),
                ),
        );
    } else {
        let selected_shot = (s.session.selected.len() == 1)
            .then(|| s.session.selected[0])
            .filter(|id| {
                s.board
                    .get(*id)
                    .is_some_and(|n| matches!(n.kind, Kind::Image | Kind::Video))
            });
        let applied_pack = selected_shot
            .and_then(|id| s.draft.prefs_for(id))
            .and_then(|p| p.continuity_pack_id);
        for health in packs {
            scroll = scroll.child(pack_card(s, &health, w, selected_shot.is_some(), applied_pack));
        }
    }

    col()
        .size(w, h)
        .gap(space::SM)
        .child(header)
        .child(scroll)
}

fn pack_card(
    s: &Studio,
    health: &PackHealth,
    w: f32,
    can_apply: bool,
    applied_pack: Option<Id>,
) -> El {
    let pack = &health.pack;
    let pid = pack.id;
    let is_applied = applied_pack == Some(pid);
    let inner = w - 2. * space::SM;
    let status_text = if health.healthy { "正常" } else { "需修复" };
    let status_tip = if health.healthy {
        "锁定包全部资产状态正常".into()
    } else {
        health.issues.join("；")
    };
    let status_key = format!("production-pack-health-{pid}");
    let status_badge = paida_ui::hint::<Studio>(
        el().key(&status_key)
            .h(20.)
            .px(6.)
            .radius(radius::SMALL)
            .fill(c(if health.healthy {
                SUCCESS_BG
            } else {
                WARNING_BG
            }))
            .center()
            .child(label(
                status_text,
                font::MICRO,
                if health.healthy { SUCCESS } else { WARNING },
            )),
        &status_key,
        &status_tip,
    );

    let title_row = row()
        .w(inner)
        .h(22.)
        .gap(space::XXS)
        .items_center()
        .child(icon("lock", 13., if is_applied { BLUE } else { LESS }).shrink_by(0.))
        .child(
            caption(&pack.name, font::BODY, font::MEDIUM, INK)
                .max_w((inner - 76.).max(40.))
                .single_line()
                .truncate_fade()
                .grow(1.),
        )
        .child(status_badge);

    let mut meta = format!(
        "角色 {} · 场景 {} · 道具 {}",
        pack.character_node_ids.len(),
        usize::from(pack.scene_node_id.is_some()),
        pack.prop_node_ids.len()
    );
    if pack.stage_anchor.is_some() {
        meta.push_str(" · 3D 锚点");
    }
    if pack.no_onscreen_text {
        meta.push_str(" · 防文字");
    }

    let mut card = col()
        .key(format!("production-pack-{pid}"))
        .w(w)
        .padding(space::SM)
        .gap(space::XS)
        .shrink_by(0.)
        .radius(radius::CONTROL)
        .fill(c(PAPER))
        .border(space::HAIR, c(if is_applied { BLUE } else { EDGE_SOFT }))
        .child(title_row)
        .child(
            label(meta, font::CAPTION, MUTED)
                .max_w(inner)
                .single_line()
                .truncate_fade(),
        );

    if !health.assets.is_empty() {
        let mut thumbs = row().w(inner).h(28.).gap(space::XXS).items_center();
        for asset in health.assets.iter().take(6) {
            let aid = asset.node_id;
            let node = s.board.project_node(aid);
            let tile = if let Some(n) = node
                && let Some(path) = n.image.as_ref()
            {
                el().size(28., 28.)
                    .radius(radius::SMALL)
                    .clip_rounded(radius::SMALL)
                    .fill(c(MEDIA_TILE))
                    .child(
                        el().size(28., 28.)
                            .pixels_fit(&s.still_card(aid, path, 160.), SurfaceFit::Fill),
                    )
            } else {
                el().size(28., 28.)
                    .radius(radius::SMALL)
                    .fill(c(SLOT))
                    .center()
                    .child(icon(
                        "image",
                        13.,
                        if asset.status == "live" { MUTED } else { WARNING },
                    ))
            };
            thumbs = thumbs.child(tile);
        }
        card = card.child(thumbs);
    }

    let apply_label = if is_applied {
        "已应用到镜头"
    } else {
        "应用到选中镜头"
    };
    let apply_tip = if !can_apply {
        "请先在画布选中一个图片或视频镜头"
    } else if is_applied {
        "当前选中镜头已使用该锁定包"
    } else {
        "将此锁定包绑定到当前选中镜头"
    };
    let edit_w = 50.;
    let del_w = 30.;
    let apply_w = (inner - edit_w - del_w - 2. * space::XXS).max(76.);
    let apply_btn = controls::action(
        format!("production-pack-apply-{pid}"),
        apply_tip,
        apply_w,
        26.,
        move |s: &mut Studio, tx| s.apply_pack_to_selected(pid, tx),
    )
    .disabled(!can_apply)
    .a11y_selected(is_applied)
    .radius(radius::SMALL)
    .fill(c(if is_applied {
        ACCENT_SOFT
    } else if can_apply {
        INPUT
    } else {
        SLOT
    }))
    .hover(c(if is_applied { ACCENT_ACTIVE } else { ROW.hover }))
    .press(c(ROW.pressed))
    .center()
    .child(
        label(
            apply_label,
            font::CAPTION,
            if !can_apply {
                DISABLED
            } else if is_applied {
                BLUE
            } else {
                INK
            },
        )
        .truncate(),
    );
    let edit_btn = controls::action(
        format!("production-pack-edit-{pid}"),
        "编辑锁定包或切换角色变体",
        edit_w,
        26.,
        move |s: &mut Studio, tx| {
            if let Some(pack) = s.board.continuity_packs.get(&pid).cloned() {
                s.shell.work.production.continuity.editing = Some(PackEditor::from_pack(&pack));
                tx.focus("pack-edit-name", false);
                tx.instant();
            }
        },
    )
    .radius(radius::SMALL)
    .fill(c(INPUT))
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .center()
    .child(label("编辑", font::CAPTION, INK));
    let del_btn = controls::tool(
        format!("production-pack-delete-{pid}"),
        "trash",
        "删除锁定包（保留原节点与素材）",
        del_w,
        26.,
        Style::Plain,
        move |s: &mut Studio, tx| match s.session.continuity_pack_delete(pid) {
            Ok(()) => {
                s.after_edit();
                s.session.jobs.note("已删除锁定包（原节点与素材已保留）");
                tx.instant();
            }
            Err(err) => s.session.jobs.note(err),
        },
    );

    let apply_key = format!("production-pack-apply-{pid}");
    card.child(
        row()
            .w(inner)
            .h(26.)
            .gap(space::XXS)
            .items_center()
            .child(paida_ui::hint::<Studio>(apply_btn, &apply_key, apply_tip))
            .child(edit_btn)
            .child(del_btn),
    )
}

fn editor_input(
    key: &'static str,
    title_text: &'static str,
    hint: &'static str,
    field: &TextEdit,
    w: f32,
    access: impl Fn(&mut PackEditor) -> &mut TextEdit + 'static,
) -> El {
    let edit = text_input(field, TextStyle::new(font::BODY, font::NORMAL))
        .single_line()
        .key(key)
        .label(title_text)
        .on_edit_opt(move |s: &mut Studio| {
            let ed = s.shell.work.production.continuity.editing.as_mut()?;
            ed.error = None;
            Some(access(ed))
        })
        .placeholder(hint, c(PLACEHOLDER))
        .color(c(INK))
        .caret(c(BLUE), c(SELECTION))
        .size(w - space::MD, 20.)
        .absolute(space::XS, 6.);
    col()
        .w(w)
        .gap(space::XXS)
        .shrink_by(0.)
        .child(label(title_text, font::CAPTION, LESS))
        .child(
            el().size(w, 32.)
                .radius(radius::ELEMENT)
                .fill(c(INPUT))
                .border(
                    space::HAIR,
                    c(if field.focused {
                        FIELD.focus
                    } else {
                        FIELD.normal
                    }),
                )
                .child(edit),
        )
}

fn asset_pick_group(
    s: &Studio,
    title_text: String,
    prefix: &'static str,
    nodes: &[&Node],
    selected: &[Id],
    w: f32,
    on_toggle: impl Fn(&mut PackEditor, Id) + Copy + 'static,
) -> El {
    let mut section = col()
        .w(w)
        .gap(space::XXS)
        .shrink_by(0.)
        .child(label(title_text, font::CAPTION, LESS));
    if nodes.is_empty() {
        return section.child(label("暂无可用图片资产", font::MICRO, MUTED));
    }
    for n in nodes.iter().take(12) {
        let nid = n.id;
        let on = selected.contains(&nid);
        let variant = n
            .asset_card
            .as_deref()
            .and_then(|c| c.variant_label.as_deref());
        let page = s.board.source_name(nid);
        let mut caption_text = n.title.clone();
        if let Some(v) = variant {
            caption_text.push_str(&format!(" · {v}"));
        }
        if let Some(p) = page
            && s.board.has_multiple_canvases()
        {
            caption_text.push_str(&format!("（{p}）"));
        }
        section = section.child(
            controls::action(
                format!("{prefix}-{nid}"),
                &caption_text,
                w,
                28.,
                move |s: &mut Studio, tx| {
                    if let Some(ed) = s.shell.work.production.continuity.editing.as_mut() {
                        on_toggle(ed, nid);
                        ed.error = None;
                    }
                    tx.instant();
                },
            )
            .a11y_selected(on)
            .radius(radius::SMALL)
            .fill(c(if on { ACCENT_SOFT } else { PAPER }))
            .border(space::HAIR, c(if on { BLUE } else { EDGE_SOFT }))
            .hover(c(ROW.hover))
            .child(
                row()
                    .size(w, 28.)
                    .px(space::XS)
                    .gap(space::XXS)
                    .items_center()
                    .child(if on {
                        icon("check", 12., BLUE).shrink_by(0.)
                    } else {
                        icon("image", 12., MUTED).shrink_by(0.)
                    })
                    .child(
                        label(caption_text, font::CAPTION, if on { BLUE } else { INK })
                            .max_w((w - 30.).max(40.))
                            .single_line()
                            .truncate_fade(),
                    ),
            ),
        );
    }
    section
}

fn editor_view(s: &Studio, ed: &PackEditor, w: f32, h: f32) -> El {
    let heading = if ed.pack_id.is_some() {
        "编辑锁定包"
    } else {
        "新建锁定包"
    };
    let head = row()
        .size(w, 28.)
        .items_center()
        .child(caption(heading, font::BODY, font::MEDIUM, INK).grow(1.))
        .child(
            controls::action(
                "pack-edit-cancel",
                "返回锁定包列表",
                56.,
                26.,
                |s: &mut Studio, tx| {
                    s.shell.work.production.continuity.editing = None;
                    tx.blur();
                    tx.instant();
                },
            )
            .radius(radius::SMALL)
            .hover(c(ROW.hover))
            .center()
            .child(label("返回", font::CAPTION, LESS)),
        );

    let all_images: Vec<&Node> = s
        .board
        .project_nodes()
        .filter(|n| n.kind == Kind::Image)
        .collect();
    let chars: Vec<&Node> = all_images
        .iter()
        .copied()
        .filter(|n| n.role() == AssetRole::Character)
        .collect();
    let scenes: Vec<&Node> = all_images
        .iter()
        .copied()
        .filter(|n| n.role() == AssetRole::Scene)
        .collect();
    let props: Vec<&Node> = all_images
        .iter()
        .copied()
        .filter(|n| n.role() == AssetRole::Prop)
        .collect();
    let all_empty = chars.is_empty() && scenes.is_empty() && props.is_empty();
    let char_list = if all_empty { &all_images } else { &chars };
    let scene_list = &scenes;
    let prop_list = &props;
    let stages: Vec<&Node> = s
        .board
        .project_nodes()
        .filter(|n| n.kind == Kind::Stage3D)
        .collect();
    let stage_sel: Vec<Id> = ed.stage_node_id.into_iter().collect();
    let scene_sel: Vec<Id> = ed.scene_node_id.into_iter().collect();

    let mut form = col()
        .key("pack-edit-scroll")
        .size(w, (h - 74.).max(80.))
        .gap(space::SM)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT)
        .child(editor_input(
            "pack-edit-name",
            "锁定包名称",
            "如：雨夜站台 · 第一集",
            &ed.name,
            w,
            |e| &mut e.name,
        ))
        .child(asset_pick_group(
            s,
            format!(
                "角色 / 变体（{}/{MAX_PACK_CHARACTERS}）",
                ed.character_node_ids.len()
            ),
            "pack-pick-char",
            char_list,
            &ed.character_node_ids,
            w,
            |e, id| PackEditor::toggle_in(&mut e.character_node_ids, id, MAX_PACK_CHARACTERS),
        ))
        .child(asset_pick_group(
            s,
            format!("场景锚点（{}/1）", usize::from(ed.scene_node_id.is_some())),
            "pack-pick-scene",
            scene_list,
            &scene_sel,
            w,
            |e, id| {
                e.scene_node_id = if e.scene_node_id == Some(id) {
                    None
                } else {
                    Some(id)
                };
            },
        ))
        .child(asset_pick_group(
            s,
            format!("道具锁定（{}/{MAX_PACK_PROPS}）", ed.prop_node_ids.len()),
            "pack-pick-prop",
            prop_list,
            &ed.prop_node_ids,
            w,
            |e, id| PackEditor::toggle_in(&mut e.prop_node_ids, id, MAX_PACK_PROPS),
        ));
    if !stages.is_empty() {
        form = form.child(asset_pick_group(
            s,
            format!("3D 片场锚点（{}/1）", usize::from(ed.stage_node_id.is_some())),
            "pack-pick-stage",
            &stages,
            &stage_sel,
            w,
            |e, id| {
                e.stage_node_id = if e.stage_node_id == Some(id) {
                    None
                } else {
                    Some(id)
                };
            },
        ));
    }
    form = form
        .child(editor_input(
            "pack-edit-styles",
            "跨镜光色与画风约束（逗号分隔）",
            "如：暖黄钨丝灯、墨绿半墙、窗外冷蓝雨夜",
            &ed.style_constraints,
            w,
            |e| &mut e.style_constraints,
        ))
        .child(editor_input(
            "pack-edit-neg",
            "锁定包默认负向约束",
            "如：subtitles, extra phone, watermark",
            &ed.negative_prompt,
            w,
            |e| &mut e.negative_prompt,
        ))
        .child(
            controls::action(
                "pack-edit-no-text",
                "默认开启防画面文字双保险",
                w,
                28.,
                |s: &mut Studio, tx| {
                    if let Some(ed) = s.shell.work.production.continuity.editing.as_mut() {
                        ed.no_onscreen_text = !ed.no_onscreen_text;
                    }
                    tx.instant();
                },
            )
            .role("checkbox")
            .checked(ed.no_onscreen_text)
            .radius(radius::SMALL)
            .fill(c(if ed.no_onscreen_text {
                ACCENT_SOFT
            } else {
                PAPER
            }))
            .border(
                space::HAIR,
                c(if ed.no_onscreen_text { BLUE } else { EDGE_SOFT }),
            )
            .child(
                row()
                    .size(w, 28.)
                    .px(space::XS)
                    .gap(space::XS)
                    .items_center()
                    .child(if ed.no_onscreen_text {
                        icon("check", 12., BLUE)
                    } else {
                        el().size(12., 12.)
                            .radius(3.)
                            .border(space::HAIR, c(EDGE_STRONG))
                    })
                    .child(label(
                        "默认开启防画面文字",
                        font::CAPTION,
                        if ed.no_onscreen_text { BLUE } else { INK },
                    )),
            ),
        );

    if let Some(err) = &ed.error {
        form = form.child(
            label(err, font::CAPTION, WARNING)
                .key("pack-edit-error")
                .w(w)
                .wrap()
                .shrink_by(0.),
        );
    }

    let save_btn = controls::button(
        "pack-edit-save",
        "保存锁定包",
        w,
        metrics::HIT,
        true,
        true,
        |s: &mut Studio, tx| s.save_pack_editor(tx),
    );

    col()
        .size(w, h)
        .gap(space::XS)
        .child(head)
        .child(form)
        .child(save_btn)
}
