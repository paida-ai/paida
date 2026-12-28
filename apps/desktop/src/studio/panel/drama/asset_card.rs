//! Structured AssetCard identity/traits editor and cross-episode Variant creator (A7).
//! Reuses the 498x404 centered drama modal geometry with zero hardcoded colors.
use super::*;
use crate::canvas::AssetRole;
use draw::{action, item_text, symbol};
use paida_core::{
    continuity::{AssetCard, StageAnchor, VariantCreate},
    dialogue::DialogueDelivery,
};
use rune::{TextStyle, col, row, text_input};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::studio::panel) enum AssetCardMode {
    #[default]
    Edit,
    Variant,
}

pub(in crate::studio::panel) struct AssetCardEditor {
    pub(super) id: Id,
    pub(super) mode: AssetCardMode,
    role: AssetRole,
    base_node_id: Option<Id>,
    base_title: String,
    subject_key: TextEdit,
    variant_label: TextEdit,
    title: TextEdit,
    locked_traits: TextEdit,
    variable_traits: TextEdit,
    voice_node_id: Option<Id>,
    voice_label: TextEdit,
    voice_default_delivery: Option<DialogueDelivery>,
    voice_tts_preset: TextEdit,
    stage_node_id: Option<Id>,
    shot_scale: TextEdit,
    target_canvas_id: Option<Id>,
    error: Option<String>,
}

impl Default for AssetCardEditor {
    fn default() -> Self {
        Self {
            id: 0,
            mode: AssetCardMode::Edit,
            role: AssetRole::Character,
            base_node_id: None,
            base_title: String::new(),
            subject_key: TextEdit::new(""),
            variant_label: TextEdit::new(""),
            title: TextEdit::new(""),
            locked_traits: TextEdit::new(""),
            variable_traits: TextEdit::new(""),
            voice_node_id: None,
            voice_label: TextEdit::new(""),
            voice_default_delivery: None,
            voice_tts_preset: TextEdit::new(""),
            stage_node_id: None,
            shot_scale: TextEdit::new(""),
            target_canvas_id: None,
            error: None,
        }
    }
}

fn parse_traits(raw: &str) -> Vec<String> {
    raw.split([',', '，', '、', ';', '；'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn join_traits(items: &[String]) -> String {
    items.join("，")
}

fn default_subject_key(role: AssetRole, id: Id) -> String {
    let prefix = match role {
        AssetRole::Character => "char",
        AssetRole::Scene => "scene",
        AssetRole::Prop => "prop",
        _ => "asset",
    };
    format!("{prefix}-{id}")
}

fn role_title(role: AssetRole) -> &'static str {
    match role {
        AssetRole::Character => "角色资产卡",
        AssetRole::Scene => "场景资产卡",
        AssetRole::Prop => "道具资产卡",
        _ => "资产卡",
    }
}

pub(in crate::studio) fn is_asset_card_node(n: &Node) -> bool {
    n.kind == Kind::Image
        && matches!(
            n.role(),
            AssetRole::Character | AssetRole::Scene | AssetRole::Prop
        )
        && n.camera().is_none()
}

impl AssetCardEditor {
    fn open_edit(node: &Node) -> Self {
        let role = node.role();
        let card = node.asset_card.as_deref();
        let subject = card
            .map(|c| c.subject_key.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| default_subject_key(role, node.id));
        Self {
            id: node.id,
            mode: AssetCardMode::Edit,
            role,
            base_node_id: card.and_then(|c| c.base_node_id),
            base_title: node.title.clone(),
            subject_key: TextEdit::new(subject),
            variant_label: TextEdit::new(
                card.and_then(|c| c.variant_label.clone())
                    .unwrap_or_default(),
            ),
            title: TextEdit::new(node.title.clone()),
            locked_traits: TextEdit::new(
                card.map(|c| join_traits(&c.locked_traits))
                    .unwrap_or_default(),
            ),
            variable_traits: TextEdit::new(
                card.map(|c| join_traits(&c.variable_traits))
                    .unwrap_or_default(),
            ),
            voice_node_id: card.and_then(|c| c.voice_node_id),
            voice_label: TextEdit::new(
                card.and_then(|c| c.voice_label.clone()).unwrap_or_default(),
            ),
            voice_default_delivery: card.and_then(|c| c.voice_default_delivery),
            voice_tts_preset: TextEdit::new(
                card.and_then(|c| c.voice_tts_preset.clone())
                    .unwrap_or_default(),
            ),
            stage_node_id: card.and_then(|c| c.stage_anchor.as_ref().map(|a| a.stage_node_id)),
            shot_scale: TextEdit::new(
                card.and_then(|c| c.stage_anchor.as_ref().and_then(|a| a.shot_scale.clone()))
                    .unwrap_or_default(),
            ),
            target_canvas_id: None,
            error: None,
        }
    }

    fn open_variant(node: &Node, active_canvas: Id) -> Self {
        let role = node.role();
        let card = node.asset_card.as_deref();
        let subject = card
            .map(|c| c.subject_key.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| default_subject_key(role, node.id));
        Self {
            id: node.id,
            mode: AssetCardMode::Variant,
            role,
            base_node_id: Some(node.id),
            base_title: node.title.clone(),
            subject_key: TextEdit::new(subject),
            variant_label: TextEdit::new(""),
            title: TextEdit::new(""),
            locked_traits: TextEdit::new(
                card.map(|c| join_traits(&c.locked_traits))
                    .unwrap_or_default(),
            ),
            variable_traits: TextEdit::new(""),
            voice_node_id: card.and_then(|c| c.voice_node_id),
            voice_label: TextEdit::new(
                card.and_then(|c| c.voice_label.clone()).unwrap_or_default(),
            ),
            voice_default_delivery: card.and_then(|c| c.voice_default_delivery),
            voice_tts_preset: TextEdit::new(
                card.and_then(|c| c.voice_tts_preset.clone())
                    .unwrap_or_default(),
            ),
            stage_node_id: card.and_then(|c| c.stage_anchor.as_ref().map(|a| a.stage_node_id)),
            shot_scale: TextEdit::new(""),
            target_canvas_id: Some(active_canvas),
            error: None,
        }
    }
}

impl Studio {
    pub(in crate::studio) fn open_asset_card(&mut self, id: Id, tx: &mut Tx) {
        if self.project_transition_pending() {
            return;
        }
        if self.board.get(id).is_none() && !self.activate_origin(id) {
            return;
        }
        let Some(node) = self.board.get(id).filter(|n| is_asset_card_node(n)).cloned() else {
            self.session.jobs.note("资产卡仅适用于角色、场景或道具图片");
            return;
        };
        self.sync_text();
        self.draft.close_popover();
        self.draft.asset_card = AssetCardEditor::open_edit(&node);
        self.draft.popover = Some(NodePopover::AssetCard);
        tx.focus("asset-card-subject-key", false);
        tx.instant();
    }

    pub(in crate::studio) fn open_variant_creator(&mut self, base_id: Id, tx: &mut Tx) {
        if self.project_transition_pending() {
            return;
        }
        let Some(node) = self
            .board
            .project_node(base_id)
            .filter(|n| is_asset_card_node(n))
            .cloned()
        else {
            self.session
                .jobs
                .note("只能为角色、场景或道具图片创建变体卡");
            return;
        };
        self.sync_text();
        self.draft.close_popover();
        let active_canvas = self.board.active_canvas_id();
        self.draft.asset_card = AssetCardEditor::open_variant(&node, active_canvas);
        self.draft.popover = Some(NodePopover::AssetCard);
        tx.focus("asset-variant-label", false);
        tx.instant();
    }

    fn save_asset_card(&mut self, tx: &mut Tx) {
        let ed = &self.draft.asset_card;
        if ed.subject_key.is_composing()
            || ed.variant_label.is_composing()
            || ed.locked_traits.is_composing()
            || ed.variable_traits.is_composing()
            || ed.voice_label.is_composing()
            || ed.voice_tts_preset.is_composing()
            || ed.shot_scale.is_composing()
        {
            return;
        }
        let id = ed.id;
        let existing_anchor = self
            .board
            .get(id)
            .and_then(|n| n.asset_card.as_deref())
            .and_then(|c| c.stage_anchor.clone());
        let scale = ed.shot_scale.text.trim();
        let stage_anchor = ed.stage_node_id.map(|stage_node_id| {
            let mut anchor = existing_anchor
                .filter(|a| a.stage_node_id == stage_node_id)
                .unwrap_or(StageAnchor {
                    stage_node_id,
                    snapshot_id: None,
                    camera_id: None,
                    shot_scale: None,
                    framing_note: None,
                });
            anchor.shot_scale = (!scale.is_empty()).then(|| scale.to_owned());
            anchor
        });
        let variant = ed.variant_label.text.trim();
        let is_char = ed.role == AssetRole::Character;
        let vlabel = ed.voice_label.text.trim();
        let vpreset = ed.voice_tts_preset.text.trim();
        let card = AssetCard {
            subject_key: ed.subject_key.text.trim().to_owned(),
            base_node_id: ed.base_node_id,
            variant_label: (!variant.is_empty()).then(|| variant.to_owned()),
            locked_traits: parse_traits(&ed.locked_traits.text),
            variable_traits: parse_traits(&ed.variable_traits.text),
            voice_node_id: is_char.then_some(ed.voice_node_id).flatten(),
            voice_label: (is_char && !vlabel.is_empty()).then(|| vlabel.to_owned()),
            voice_default_delivery: is_char.then_some(ed.voice_default_delivery).flatten(),
            voice_tts_preset: (is_char && !vpreset.is_empty()).then(|| vpreset.to_owned()),
            stage_anchor,
        };
        match self
            .session
            .update_node_full(id, None, None, None, None, None, None, Some(Some(card)))
        {
            Ok(()) => {
                self.after_edit();
                self.draft.close_popover();
                self.session.jobs.note("已保存资产身份与锁定卡");
                tx.blur();
                tx.instant();
            }
            Err(err) => {
                self.draft.asset_card.error = Some(err);
                tx.instant();
            }
        }
    }

    fn clear_asset_card(&mut self, tx: &mut Tx) {
        let id = self.draft.asset_card.id;
        match self
            .session
            .update_node_full(id, None, None, None, None, None, None, Some(None))
        {
            Ok(()) => {
                self.after_edit();
                self.draft.close_popover();
                self.session.jobs.note("已清除节点资产卡");
                tx.blur();
                tx.instant();
            }
            Err(err) => {
                self.draft.asset_card.error = Some(err);
                tx.instant();
            }
        }
    }

    fn submit_variant_create(&mut self, tx: &mut Tx) {
        let ed = &self.draft.asset_card;
        if ed.variant_label.is_composing()
            || ed.title.is_composing()
            || ed.variable_traits.is_composing()
        {
            return;
        }
        let variant_label = ed.variant_label.text.trim().to_owned();
        if variant_label.is_empty() {
            self.draft.asset_card.error = Some("请填写变体标签（如：红外套 · 第二集）".into());
            tx.instant();
            return;
        }
        let title_raw = ed.title.text.trim();
        let req = VariantCreate {
            base_node_id: ed.id,
            title: (!title_raw.is_empty()).then(|| title_raw.to_owned()),
            variant_label,
            variable_traits: Some(parse_traits(&ed.variable_traits.text)),
            locked_traits: {
                let items = parse_traits(&ed.locked_traits.text);
                (!items.is_empty()).then_some(items)
            },
            voice_node_id: (ed.role == AssetRole::Character)
                .then_some(ed.voice_node_id)
                .flatten(),
            prompt: None,
            target_canvas_id: ed.target_canvas_id,
            position: None,
        };
        let target_canvas = req
            .target_canvas_id
            .unwrap_or_else(|| self.board.active_canvas_id());
        match self.session.asset_variant_create(req) {
            Ok(new_id) => {
                self.draft.close_popover();
                if target_canvas == self.board.active_canvas_id() {
                    self.session.selected = vec![new_id];
                }
                self.after_edit();
                self.session
                    .jobs
                    .note("已创建变体卡，原集母卡保持不变");
                tx.blur();
                tx.instant();
            }
            Err(err) => {
                self.draft.asset_card.error = Some(err);
                tx.instant();
            }
        }
    }
}

fn input_field(
    key: &'static str,
    label_text: &'static str,
    placeholder: &'static str,
    field: &TextEdit,
    w: f32,
    access: impl Fn(&mut AssetCardEditor) -> &mut TextEdit + 'static,
) -> El {
    let input = text_input(field, TextStyle::new(font::BODY, font::NORMAL))
        .single_line()
        .key(key)
        .label(label_text)
        .on_edit(move |s: &mut Studio| {
            s.draft.asset_card.error = None;
            access(&mut s.draft.asset_card)
        })
        .placeholder(placeholder, c(ink::PLACEHOLDER))
        .color(c(ink::INK))
        .caret(c(ink::INK), c(tone::SELECTION))
        .size(w - space::XL, 20.)
        .absolute(space::SM, 7.);
    col()
        .w(w)
        .gap(space::XXS)
        .shrink_by(0.)
        .child(item_text(label_text, font::CAPTION, ink::MUTED))
        .child(
            el().size(w, 34.)
                .radius(radius::ELEMENT)
                .fill(c(ink::SEGMENTS))
                .border(
                    space::HAIR,
                    c(if field.focused {
                        ink::ACTION.focus
                    } else {
                        ink::TRACK
                    }),
                )
                .child(input),
        )
}

type ChipChoice = (String, String, bool, Box<dyn Fn(&mut Studio, &mut Tx)>);

fn chip_selector(title: &str, items: Vec<ChipChoice>, w: f32) -> El {
    let mut section = col()
        .w(w)
        .gap(space::XXS)
        .shrink_by(0.)
        .child(item_text(title, font::CAPTION, ink::MUTED));
    let cols = if w < 340. { 2 } else { 3 };
    let cw = (w - space::XS * (cols - 1) as f32) / cols as f32;
    let mut iter = items.into_iter().peekable();
    while iter.peek().is_some() {
        let mut line = row().w(w).gap(space::XS).shrink_by(0.);
        for _ in 0..cols {
            let Some((key, name, active, run)) = iter.next() else {
                break;
            };
            let btn = action(&key, &name, cw, 28., active, None, move |s, tx| run(s, tx))
                .fill(c(if active {
                    tone::ACCENT_SOFT
                } else {
                    ink::SEGMENTS
                }))
                .border(
                    space::HAIR,
                    c(if active { tone::BLUE } else { ink::TRACK }),
                )
                .center()
                .child(
                    item_text(
                        name,
                        font::CAPTION,
                        if active { tone::BLUE } else { ink::INK },
                    )
                    .max_w(cw - space::SM),
                );
            line = line.child(btn);
        }
        section = section.child(line);
    }
    section
}

pub(in crate::studio::panel) fn sheet(s: &Studio, bounds: [f32; 4]) -> El {
    let [left, top, right, bottom] = bounds;
    let w = 498_f32.min((right - left - space::XL).max(264.));
    let h = 404_f32.min((bottom - top - space::MD).max(320.));
    let ed = &s.draft.asset_card;
    let is_variant = ed.mode == AssetCardMode::Variant;
    let heading = if is_variant {
        "创建变体（换装/换态）"
    } else {
        role_title(ed.role)
    };
    let padding = space::LG;
    let inner = w - padding * 2.;

    let mut form = col()
        .key("asset-card-scroll")
        .size(inner, h - 118.)
        .gap(space::SM)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT)
        .absolute(padding, 54.);

    if is_variant {
        let subtitle = format!("母卡：{}（创建变体不改动原集母卡）", ed.base_title);
        form = form
            .child(
                label(subtitle, font::CAPTION, ink::MUTED)
                    .w(inner)
                    .wrap()
                    .shrink_by(0.),
            )
            .child(input_field(
                "asset-variant-label",
                "变体标签（必填）",
                "如：红外套 · 第二集",
                &ed.variant_label,
                inner,
                |e| &mut e.variant_label,
            ))
            .child(input_field(
                "asset-variant-title",
                "卡片标题（留空按母卡 + 变体标签生成）",
                "如：林岚 · 红外套",
                &ed.title,
                inner,
                |e| &mut e.title,
            ))
            .child(input_field(
                "asset-variant-traits",
                "本变体可变特征（逗号分隔）",
                "如：酒红长外套、微湿碎发、换持黑伞",
                &ed.variable_traits,
                inner,
                |e| &mut e.variable_traits,
            ));
        let pages = s.board.canvas_pages();
        if !pages.is_empty() {
            let active_target = ed
                .target_canvas_id
                .unwrap_or_else(|| s.board.active_canvas_id());
            let choices = pages
                .into_iter()
                .map(|p| {
                    let cid = p.id;
                    let on = cid == active_target;
                    (
                        format!("asset-variant-canvas-{cid}"),
                        p.name.clone(),
                        on,
                        Box::new(move |s: &mut Studio, tx: &mut Tx| {
                            s.draft.asset_card.target_canvas_id = Some(cid);
                            s.draft.asset_card.error = None;
                            tx.instant();
                        }) as Box<dyn Fn(&mut Studio, &mut Tx)>,
                    )
                })
                .collect();
            form = form.child(chip_selector("目标剧集画布", choices, inner));
        }
    } else {
        if let Some(base_id) = ed.base_node_id {
            let base_name = s
                .board
                .project_node(base_id)
                .map(|n| n.title.as_str())
                .unwrap_or("已移除");
            form = form.child(
                label(
                    format!("派生自母卡：#{base_id} {base_name}"),
                    font::CAPTION,
                    tone::BLUE,
                )
                .key("asset-card-lineage")
                .w(inner)
                .shrink_by(0.),
            );
        }
        form = form
            .child(input_field(
                "asset-card-subject-key",
                "主体标识（跨变体共享）",
                "如：char-linlan",
                &ed.subject_key,
                inner,
                |e| &mut e.subject_key,
            ))
            .child(input_field(
                "asset-card-variant-label",
                "变体标签（可选）",
                "如：灰外套 · 第一集",
                &ed.variant_label,
                inner,
                |e| &mut e.variant_label,
            ))
            .child(input_field(
                "asset-card-locked-traits",
                "锁定特征（不可变，逗号分隔）",
                "如：鹅蛋脸、细圆框眼镜、单掌大小青边白瓷碗",
                &ed.locked_traits,
                inner,
                |e| &mut e.locked_traits,
            ))
            .child(input_field(
                "asset-card-variable-traits",
                "可变特征（服装/状态，逗号分隔）",
                "如：深灰短外套、米色内搭",
                &ed.variable_traits,
                inner,
                |e| &mut e.variable_traits,
            ));
        if ed.role == AssetRole::Character {
            let mut voice_choices: Vec<ChipChoice> = vec![(
                    "asset-card-voice-none".into(),
                    "不绑定声线".into(),
                    ed.voice_node_id.is_none(),
                    Box::new(|s: &mut Studio, tx: &mut Tx| {
                        s.draft.asset_card.voice_node_id = None;
                        tx.instant();
                    }),
                )];
            for audio in s
                .board
                .project_nodes()
                .filter(|n| n.kind == Kind::Audio)
                .take(8)
            {
                let aid = audio.id;
                voice_choices.push((
                    format!("asset-card-voice-{aid}"),
                    audio.title.clone(),
                    ed.voice_node_id == Some(aid),
                    Box::new(move |s: &mut Studio, tx: &mut Tx| {
                        s.draft.asset_card.voice_node_id = Some(aid);
                        tx.instant();
                    }),
                ));
            }
            form = form.child(chip_selector("跨集参考声线", voice_choices, inner));
            let phone_preview = ed.voice_default_delivery == Some(DialogueDelivery::PhoneLine);
            let playable = ed.voice_node_id.filter(|&vid| {
                s.board
                    .project_node(vid)
                    .is_some_and(|n| n.kind == Kind::Audio && n.audio.is_some())
            });
            let playing = playable
                .is_some_and(|vid| s.is_auditioning_audio(vid, None, None, phone_preview));
            let play_label = if playing {
                "停止试听当前声线"
            } else if phone_preview {
                "试听当前声线（电话听感）"
            } else {
                "一键试听当前声线"
            };
            form = form
                .child(
                    action(
                        "asset-card-voice-play",
                        play_label,
                        inner,
                        28.,
                        playing,
                        playable.is_none().then_some("请先选择已导入的参考声线音频"),
                        move |s, tx| {
                            if let Some(vid) = playable {
                                s.toggle_audio_audition(vid, None, None, phone_preview);
                            }
                            tx.instant();
                        },
                    )
                    .fill(c(if playing {
                        tone::ACCENT_SOFT
                    } else {
                        ink::SEGMENTS
                    }))
                    .center()
                    .child(
                        row()
                            .gap(6.)
                            .items_center()
                            .child(symbol(
                                if playing { "stop" } else { "play" },
                                12.,
                                if playable.is_none() {
                                    ink::PLACEHOLDER
                                } else if playing {
                                    tone::BLUE
                                } else {
                                    ink::INK
                                },
                            ))
                            .child(item_text(
                                play_label,
                                font::CAPTION,
                                if playable.is_none() {
                                    ink::PLACEHOLDER
                                } else if playing {
                                    tone::BLUE
                                } else {
                                    ink::INK
                                },
                            )),
                    ),
                )
                .child(input_field(
                    "asset-card-voice-label",
                    "声线说明（可选）",
                    "如：温软略低生活嗓",
                    &ed.voice_label,
                    inner,
                    |e| &mut e.voice_label,
                ));
            let deliv_choices: Vec<ChipChoice> = [
                ("none", "不指定", None),
                ("on_camera", "出镜开口", Some(DialogueDelivery::SpeakingOnCamera)),
                ("off_screen", "画外音", Some(DialogueDelivery::OffScreen)),
                ("phone_line", "电话声", Some(DialogueDelivery::PhoneLine)),
            ]
            .into_iter()
            .map(|(suffix, name, val)| {
                (
                    format!("asset-card-delivery-{suffix}"),
                    name.to_owned(),
                    ed.voice_default_delivery == val,
                    Box::new(move |s: &mut Studio, tx: &mut Tx| {
                        s.draft.asset_card.voice_default_delivery = val;
                        tx.instant();
                    }) as Box<dyn Fn(&mut Studio, &mut Tx)>,
                )
            })
            .collect();
            form = form
                .child(chip_selector("默认发声形态", deliv_choices, inner))
                .child(input_field(
                    "asset-card-voice-preset",
                    "音色标签（可选，仅作提示预填，不存服务密钥）",
                    "如：暖声女中音 / 沉稳男声",
                    &ed.voice_tts_preset,
                    inner,
                    |e| &mut e.voice_tts_preset,
                ));
        }
        let stages: Vec<&Node> = s
            .board
            .project_nodes()
            .filter(|n| n.kind == Kind::Stage3D)
            .take(5)
            .collect();
        if !stages.is_empty() {
            let mut stage_choices: Vec<ChipChoice> = vec![(
                    "asset-card-stage-none".into(),
                    "不绑定 3D 片场".into(),
                    ed.stage_node_id.is_none(),
                    Box::new(|s: &mut Studio, tx: &mut Tx| {
                        s.draft.asset_card.stage_node_id = None;
                        tx.instant();
                    }),
                )];
            for st in stages {
                let sid = st.id;
                stage_choices.push((
                    format!("asset-card-stage-{sid}"),
                    st.title.clone(),
                    ed.stage_node_id == Some(sid),
                    Box::new(move |s: &mut Studio, tx: &mut Tx| {
                        s.draft.asset_card.stage_node_id = Some(sid);
                        tx.instant();
                    }),
                ));
            }
            form = form.child(chip_selector("3D 片场空间锚点", stage_choices, inner));
            if ed.stage_node_id.is_some() {
                form = form.child(input_field(
                    "asset-card-shot-scale",
                    "默认景别（可选）",
                    "如：中景、近景、特写",
                    &ed.shot_scale,
                    inner,
                    |e| &mut e.shot_scale,
                ));
            }
        }
    }

    if let Some(err) = &ed.error {
        form = form.child(
            label(err, font::CAPTION, tone::WARNING)
                .key("asset-card-error")
                .w(inner)
                .wrap()
                .shrink_by(0.),
        );
    }

    let has_existing_card = !is_variant
        && s.board
            .get(ed.id)
            .is_some_and(|n| n.asset_card.is_some());

    let mut body = el()
        .key("asset-card-editor")
        .role("dialog")
        .label(heading)
        .size(w, h)
        .radius(radius::TILE)
        .fill(c(ink::POPOVER))
        .elevation(tone::WINDOW_SHADOW)
        .absolute((left + right - w) / 2., (top + bottom - h) / 2.)
        .child(panel_backing(w, h).on_press(|_: &mut Studio| {}))
        .child(item_text(heading, font::SECTION, ink::INK).absolute(padding, padding))
        .child(
            action(
                "asset-card-close",
                "关闭",
                metrics::HIT,
                metrics::HIT,
                false,
                None,
                |s, tx| {
                    s.draft.close_popover();
                    tx.blur();
                },
            )
            .center()
            .child(symbol("close", font::SECTION, ink::MUTED))
            .absolute(w - 44., space::SM),
        )
        .child(form);

    if has_existing_card {
        body = body.child(
            action(
                "asset-card-clear",
                "清除资产卡",
                88.,
                34.,
                false,
                None,
                |s, tx| s.clear_asset_card(tx),
            )
            .radius(radius::CONTROL)
            .center()
            .child(item_text("清除资产卡", font::CAPTION, tone::WARNING))
            .absolute(padding, h - 50.),
        );
    } else {
        let foot_note = if is_variant {
            "单步可撤销，不修改母卡"
        } else {
            "仅保存结构化特征，不改原提示词"
        };
        body = body.child(
            item_text(foot_note, font::CAPTION, ink::MUTED).absolute(padding, h - 41.),
        );
    }

    let (btn_key, btn_label) = if is_variant {
        ("asset-variant-confirm", "创建变体")
    } else {
        ("asset-card-save", "保存资产卡")
    };
    body.child(
        action(btn_key, btn_label, 114., 34., false, None, move |s, tx| {
            if is_variant {
                s.submit_variant_create(tx);
            } else {
                s.save_asset_card(tx);
            }
        })
        .fill(c(ink::INK))
        .radius(radius::CONTROL)
        .center()
        .child(item_text(btn_label, font::BODY, ink::BAR))
        .absolute(w - padding - 114., h - 50.),
    )
}
