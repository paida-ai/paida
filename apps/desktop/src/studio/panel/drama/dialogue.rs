//! Structured per-shot DialogueTrack modal («台词调整», ADR 0016 / A5).
//! Reuses 05 drama centered modal tokens & self-drawn glyphs with zero hardcoded colors.
use super::*;
use crate::studio::panel::drama::dialogue_mix;
use draw::{action, item_text, symbol};
use paida_core::dialogue::{
    DEFAULT_AMBIENCE_GAIN_DECI_DB, DialogueDelivery, DialogueLineInput, DialogueTrackUpdate,
    MAX_AMBIENCE_GAIN_DECI_DB, MAX_DIALOGUE_LINES, MAX_LINE_GAIN_DECI_DB, MAX_ON_CAMERA_CAST,
    MIN_AMBIENCE_GAIN_DECI_DB, MIN_LINE_GAIN_DECI_DB,
};
use paida_service::{Access, Operation, dispatch::Request, operations::DialoguePrepareAudio};
use rune::{col, row};

pub(super) struct DialogueLineDraft {
    pub line_id: Option<Id>,
    pub speaker_node_id: Option<Id>,
    pub speaker_label: String,
    pub delivery: DialogueDelivery,
    pub text: TextEdit,
    pub start_ms: TextEdit,
    pub end_ms: TextEdit,
    pub source_start_ms: TextEdit,
    pub source_end_ms: TextEdit,
    pub audio_node_id: Option<Id>,
    pub gain_deci_db: i16,
    pub muted: bool,
}

pub(in crate::studio::panel) struct DialogueEditor {
    pub(super) node_id: Id,
    pub(super) on_camera_node_ids: Vec<Id>,
    pub(super) lines: Vec<DialogueLineDraft>,
    pub(super) ambience_node_id: Option<Id>,
    pub(super) ambience_gain_deci_db: i16,
    pub(super) include_original_audio: bool,
    pub(super) phone_filter_enabled: bool,
    pub(super) error: Option<String>,
}

impl Default for DialogueEditor {
    fn default() -> Self {
        Self {
            node_id: 0,
            on_camera_node_ids: Vec::new(),
            lines: Vec::new(),
            ambience_node_id: None,
            ambience_gain_deci_db: DEFAULT_AMBIENCE_GAIN_DECI_DB,
            include_original_audio: false,
            phone_filter_enabled: true,
            error: None,
        }
    }
}

impl DialogueEditor {
    fn open(node: &Node) -> Self {
        let mut ed = Self {
            node_id: node.id,
            ..Default::default()
        };
        if let Some(track) = node.dialogue.as_deref() {
            ed.on_camera_node_ids = track.on_camera_node_ids.clone();
            ed.ambience_node_id = track.ambience_node_id;
            ed.ambience_gain_deci_db = track
                .ambience_gain_deci_db
                .unwrap_or(DEFAULT_AMBIENCE_GAIN_DECI_DB);
            ed.lines = track
                .lines
                .iter()
                .map(|l| DialogueLineDraft {
                    line_id: Some(l.line_id),
                    speaker_node_id: l.speaker_node_id,
                    speaker_label: l.speaker_label.clone().unwrap_or_default(),
                    delivery: l.delivery,
                    text: TextEdit::new(&l.text),
                    start_ms: TextEdit::new(l.start_ms.to_string()),
                    end_ms: TextEdit::new(l.end_ms.to_string()),
                    source_start_ms: TextEdit::new(
                        l.source_start_ms
                            .map(|v| v.to_string())
                            .unwrap_or_default(),
                    ),
                    source_end_ms: TextEdit::new(
                        l.source_end_ms.map(|v| v.to_string()).unwrap_or_default(),
                    ),
                    audio_node_id: l.audio_node_id,
                    gain_deci_db: l.gain_deci_db,
                    muted: l.muted,
                })
                .collect();
        }
        ed
    }

    pub(super) fn is_composing(&self) -> bool {
        self.lines.iter().any(|l| {
            l.text.is_composing()
                || l.start_ms.is_composing()
                || l.end_ms.is_composing()
                || l.source_start_ms.is_composing()
                || l.source_end_ms.is_composing()
        })
    }

    pub(super) fn build_update(&self) -> Result<DialogueTrackUpdate, String> {
        if self.on_camera_node_ids.is_empty()
            && self.lines.is_empty()
            && self.ambience_node_id.is_none()
        {
            return Ok(DialogueTrackUpdate {
                node_id: self.node_id,
                clear_track: true,
                ..Default::default()
            });
        }
        let mut built = Vec::with_capacity(self.lines.len());
        for (idx, line) in self.lines.iter().enumerate() {
            let n = idx + 1;
            let start_ms = line
                .start_ms
                .text
                .trim()
                .parse::<u32>()
                .map_err(|_| format!("第 {n} 句起始时间请输入有效毫秒整数"))?;
            let end_ms = line
                .end_ms
                .text
                .trim()
                .parse::<u32>()
                .map_err(|_| format!("第 {n} 句结束时间请输入有效毫秒整数"))?;
            let source_start_ms = parse_opt_u32(&line.source_start_ms.text, n, "源起点")?;
            let source_end_ms = parse_opt_u32(&line.source_end_ms.text, n, "源终点")?;
            let label_opt = {
                let t = line.speaker_label.trim();
                (!t.is_empty()).then(|| t.to_owned())
            };
            built.push(DialogueLineInput {
                line_id: line.line_id,
                speaker_node_id: line.speaker_node_id,
                speaker_label: label_opt,
                delivery: line.delivery,
                text: line.text.text.trim().to_owned(),
                start_ms,
                end_ms,
                audio_node_id: line.audio_node_id,
                source_start_ms,
                source_end_ms,
                gain_deci_db: line
                    .gain_deci_db
                    .clamp(MIN_LINE_GAIN_DECI_DB, MAX_LINE_GAIN_DECI_DB),
                muted: line.muted,
            });
        }
        Ok(DialogueTrackUpdate {
            node_id: self.node_id,
            on_camera_node_ids: Some(self.on_camera_node_ids.clone()),
            lines: Some(built),
            ambience_node_id: self.ambience_node_id,
            clear_ambience: self.ambience_node_id.is_none(),
            ambience_gain_deci_db: self.ambience_node_id.map(|_| {
                self.ambience_gain_deci_db
                    .clamp(MIN_AMBIENCE_GAIN_DECI_DB, MAX_AMBIENCE_GAIN_DECI_DB)
            }),
            ..Default::default()
        })
    }

    pub(super) fn effective_audio_id(&self, s: &Studio, line: &DialogueLineDraft) -> Option<Id> {
        line.audio_node_id.or_else(|| {
            line.speaker_node_id
                .and_then(|sid| s.board.project_node(sid))
                .and_then(|n| n.asset_card.as_deref())
                .and_then(|c| c.voice_node_id)
        })
    }

    pub(super) fn line_warning(&self, s: &Studio, line: &DialogueLineDraft) -> Option<(String, bool)> {
        if line.muted {
            return None;
        }
        if line.delivery == DialogueDelivery::SpeakingOnCamera {
            if let Some(sid) = line.speaker_node_id
                && !self.on_camera_node_ids.is_empty()
                && !self.on_camera_node_ids.contains(&sid)
            {
                let name = character_name(s, sid);
                return Some((
                    format!("错配：{name} 未在出镜名单中却设为出镜开口"),
                    true,
                ));
            }
        } else if let Some(sid) = line.speaker_node_id
            && self.on_camera_node_ids.contains(&sid)
        {
            let name = character_name(s, sid);
            return Some((
                format!("提示：{name} 在出镜名单内但设为{}", line.delivery.label()),
                false,
            ));
        }
        match self.effective_audio_id(s, line) {
            None => Some(("未绑定对白音频且角色无默认声线".into(), false)),
            Some(aid) => match s.board.project_node(aid) {
                Some(n) if n.kind == Kind::Audio && n.audio.is_some() => None,
                _ => Some(("关联音频节点缺失或尚未导入".into(), false)),
            },
        }
    }
}

fn parse_opt_u32(raw: &str, line_no: usize, label: &str) -> Result<Option<u32>, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(None);
    }
    t.parse::<u32>()
        .map(Some)
        .map_err(|_| format!("第 {line_no} 句{label}请输入有效毫秒整数"))
}

pub(super) fn character_name(s: &Studio, id: Id) -> String {
    s.board
        .project_node(id)
        .map(|n| n.title.clone())
        .unwrap_or_else(|| format!("角色 #{id}"))
}

impl Studio {
    pub(in crate::studio) fn open_dialogue_editor(&mut self, id: Id, tx: &mut Tx) {
        if self.project_transition_pending() {
            return;
        }
        let Some(node) = self.board.get(id).filter(|n| n.kind == Kind::Video).cloned() else {
            self.session.jobs.note("台词调整仅适用于视频节点");
            return;
        };
        self.sync_text();
        self.draft.close_popover();
        self.draft.dialogue = DialogueEditor::open(&node);
        self.draft.popover = Some(NodePopover::Dialogue);
        tx.blur();
        tx.instant();
    }

    pub(super) fn dialogue_toggle_on_camera(&mut self, char_id: Id) {
        let ed = &mut self.draft.dialogue;
        ed.error = None;
        if let Some(pos) = ed.on_camera_node_ids.iter().position(|&id| id == char_id) {
            ed.on_camera_node_ids.remove(pos);
        } else if ed.on_camera_node_ids.len() < MAX_ON_CAMERA_CAST {
            ed.on_camera_node_ids.push(char_id);
        } else {
            ed.error = Some(format!("出镜角色最多选择 {MAX_ON_CAMERA_CAST} 位"));
        }
    }

    pub(super) fn dialogue_reassign_speaker(&mut self, idx: usize, speaker_id: Option<Id>) {
        let inherited = speaker_id
            .and_then(|sid| self.board.project_node(sid))
            .map(|n| {
                let card = n.asset_card.as_deref();
                (
                    n.title.clone(),
                    card.and_then(|c| c.voice_node_id),
                    card.and_then(|c| c.voice_default_delivery),
                )
            });
        let Some(line) = self.draft.dialogue.lines.get_mut(idx) else {
            return;
        };
        self.draft.dialogue.error = None;
        line.speaker_node_id = speaker_id;
        if let Some((title, voice_id, _)) = inherited {
            line.speaker_label = title;
            if line.audio_node_id != voice_id {
                line.audio_node_id = voice_id;
                line.source_start_ms = TextEdit::new("");
                line.source_end_ms = TextEdit::new("");
            }
        } else {
            line.speaker_label.clear();
            line.audio_node_id = None;
            line.source_start_ms = TextEdit::new("");
            line.source_end_ms = TextEdit::new("");
        }
    }

    pub(super) fn dialogue_add_line(&mut self) {
        if self.draft.dialogue.lines.len() >= MAX_DIALOGUE_LINES {
            self.draft.dialogue.error = Some(format!("最多配置 {MAX_DIALOGUE_LINES} 句对白"));
            return;
        }
        let next_start = self
            .draft
            .dialogue
            .lines
            .iter()
            .filter_map(|l| l.end_ms.text.trim().parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        let default_speaker = self
            .draft
            .dialogue
            .on_camera_node_ids
            .first()
            .copied()
            .or_else(|| self.session.voice_cast_list().cast.first().map(|c| c.node_id));
        let (speaker_label, audio_node_id, delivery) = default_speaker
            .and_then(|sid| self.board.project_node(sid))
            .map(|n| {
                let card = n.asset_card.as_deref();
                let deliv = card
                    .and_then(|c| c.voice_default_delivery)
                    .unwrap_or_else(|| {
                        if self.draft.dialogue.on_camera_node_ids.contains(&n.id)
                            || self.draft.dialogue.on_camera_node_ids.is_empty()
                        {
                            DialogueDelivery::SpeakingOnCamera
                        } else {
                            DialogueDelivery::PhoneLine
                        }
                    });
                (n.title.clone(), card.and_then(|c| c.voice_node_id), deliv)
            })
            .unwrap_or_else(|| (String::new(), None, DialogueDelivery::SpeakingOnCamera));
        self.draft.dialogue.error = None;
        self.draft.dialogue.lines.push(DialogueLineDraft {
            line_id: None,
            speaker_node_id: default_speaker,
            speaker_label,
            delivery,
            text: TextEdit::new(""),
            start_ms: TextEdit::new(next_start.to_string()),
            end_ms: TextEdit::new((next_start + 1500).to_string()),
            source_start_ms: TextEdit::new(""),
            source_end_ms: TextEdit::new(""),
            audio_node_id,
            gain_deci_db: 0,
            muted: false,
        });
    }

    pub(super) fn save_dialogue_track(&mut self, close: bool, tx: &mut Tx) -> Result<(), String> {
        if self.draft.dialogue.is_composing() {
            return Err("请先完成输入法拼写".into());
        }
        let update = match self.draft.dialogue.build_update() {
            Ok(u) => u,
            Err(err) => {
                self.draft.dialogue.error = Some(err.clone());
                tx.instant();
                return Err(err);
            }
        };
        let node_id = update.node_id;
        let access = Access {
            write: true,
            ..Access::default()
        };
        let res = Request::checked(access, Operation::DialogueTrackUpdate(update), None)
            .and_then(|req| self.commit_command(req));
        match res {
            Ok(_) => {
                self.after_edit();
                if close {
                    self.draft.close_popover();
                    self.session.jobs.note("已保存镜头对白轨");
                    tx.blur();
                } else if let Some(node) = self.board.get(node_id).cloned() {
                    let prev_orig = self.draft.dialogue.include_original_audio;
                    let prev_phone = self.draft.dialogue.phone_filter_enabled;
                    self.draft.dialogue = DialogueEditor::open(&node);
                    self.draft.dialogue.include_original_audio = prev_orig;
                    self.draft.dialogue.phone_filter_enabled = prev_phone;
                }
                tx.instant();
                Ok(())
            }
            Err(err) => {
                self.draft.dialogue.error = Some(err.clone());
                tx.instant();
                Err(err)
            }
        }
    }

    pub(super) fn dialogue_prepare_wav(&mut self, idx: Option<usize>, tx: &mut Tx) {
        if self.save_dialogue_track(false, tx).is_err() {
            return;
        }
        let node_id = self.draft.dialogue.node_id;
        let line_ids = if let Some(i) = idx {
            let Some(lid) = self.draft.dialogue.lines.get(i).and_then(|l| l.line_id) else {
                self.draft.dialogue.error = Some("请先保存有效对白句".into());
                return;
            };
            Some(vec![lid])
        } else {
            None
        };
        let target_duration_ms = self
            .board
            .get(node_id)
            .and_then(|n| n.roll.main())
            .map(|c| (c.duration * 1000.0).ceil() as u32)
            .or_else(|| {
                self.board
                    .get(node_id)
                    .and_then(|n| n.dialogue.as_deref())
                    .and_then(|t| t.lines.iter().filter(|l| !l.muted).map(|l| l.end_ms).max())
            })
            .unwrap_or(3000)
            .clamp(30, 600_000);
        let req = DialoguePrepareAudio {
            node_id,
            line_ids,
            target_duration_ms,
            apply_phone_filter: self.draft.dialogue.phone_filter_enabled,
            title: None,
        };
        match self.enqueue(Operation::DialoguePrepareAudio(req), None) {
            Ok(_) => {
                self.session.jobs.note("已开始本地对齐口型驱动 WAV");
                tx.instant();
            }
            Err(err) => {
                self.draft.dialogue.error = Some(err);
                tx.instant();
            }
        }
    }

    pub(super) fn dialogue_launch_line_retake(&mut self, idx: usize, tx: &mut Tx) {
        let node_id = self.draft.dialogue.node_id;
        let Some(take_id) = self.board.get(node_id).and_then(|n| n.roll.main()).map(|c| c.id) else {
            self.draft.dialogue.error = Some("请先导入或生成视频主片后再做局部修口型".into());
            tx.instant();
            return;
        };
        if self.save_dialogue_track(false, tx).is_err() {
            return;
        }
        let Some(line_id) = self.draft.dialogue.lines.get(idx).and_then(|l| l.line_id) else {
            return;
        };
        self.draft.close_popover();
        self.open_retake_for_dialogue_line(node_id, take_id, line_id, tx);
    }
}

pub(in crate::studio::panel) fn sheet(s: &Studio, bounds: [f32; 4]) -> El {
    let [left, top, right, bottom] = bounds;
    let w = 708_f32.min((right - left - space::XL).max(320.));
    let h = 564_f32.min((bottom - top - space::MD).max(352.));
    let ed = &s.draft.dialogue;
    let pad = space::LG;
    let inner = w - 2. * pad;
    let voice_list = s.session.voice_cast_list();
    let cast: Vec<(Id, String)> = voice_list
        .cast
        .iter()
        .map(|c| (c.node_id, c.title.clone()))
        .collect();
    let audios: Vec<(Id, String)> = voice_list
        .available_audios
        .iter()
        .filter(|a| a.has_audio)
        .map(|a| (a.node_id, a.title.clone()))
        .collect();
    let has_main_take = s
        .board
        .get(ed.node_id)
        .is_some_and(|n| n.roll.main().is_some());

    let footer_h = 114.;
    let mut scroll = col()
        .key("dialogue-editor-scroll")
        .size(inner, (h - 54. - footer_h).max(120.))
        .gap(space::SM)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT)
        .absolute(pad, 50.);

    // 1. On-camera characters multi-select pills
    let mut cast_sec = col()
        .w(inner)
        .gap(space::XXS)
        .shrink_by(0.)
        .child(item_text(
            format!("出镜角色（最多 {MAX_ON_CAMERA_CAST} 位 · 区分出镜开口与画外/电话声）"),
            font::CAPTION,
            ink::MUTED,
        ));
    if cast.is_empty() {
        cast_sec = cast_sec.child(
            label("项目暂无角色卡，可在资产库创建角色后勾选出镜名单", font::MICRO, ink::MUTED)
                .w(inner)
                .wrap()
                .shrink_by(0.),
        );
    } else {
        let cols = if inner >= 460. { 4 } else { 2 };
        let cw = (inner - space::XS * (cols - 1) as f32) / cols as f32;
        for chunk in cast.chunks(cols) {
            let mut r = row().w(inner).gap(space::XS).shrink_by(0.);
            for (cid, name) in chunk {
                let cid = *cid;
                let active = ed.on_camera_node_ids.contains(&cid);
                r = r.child(
                    action(
                        &format!("dialogue-oncam-{cid}"),
                        &format!("出镜角色：{name}"),
                        cw,
                        28.,
                        active,
                        None,
                        move |s, tx| {
                            s.dialogue_toggle_on_camera(cid);
                            tx.instant();
                        },
                    )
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
                            name.clone(),
                            font::CAPTION,
                            if active { tone::BLUE } else { ink::INK },
                        )
                        .max_w(cw - space::SM),
                    ),
                );
            }
            cast_sec = cast_sec.child(r);
        }
    }
    scroll = scroll.child(cast_sec);

    // 2. Structured dialogue lines list
    let list_head = row()
        .w(inner)
        .items_center()
        .shrink_by(0.)
        .child(item_text(
            format!("对白句列表（{} / {MAX_DIALOGUE_LINES}）", ed.lines.len()),
            font::CAPTION,
            ink::MUTED,
        ))
        .child(el().grow(1.))
        .child(
            action(
                "dialogue-add-line",
                "添加一句对白",
                96.,
                26.,
                false,
                (ed.lines.len() >= MAX_DIALOGUE_LINES).then_some("已达上限"),
                |s, tx| {
                    s.dialogue_add_line();
                    tx.instant();
                },
            )
            .fill(c(tone::ACCENT_SOFT))
            .center()
            .child(
                row()
                    .gap(4.)
                    .items_center()
                    .child(symbol("add", 12., tone::BLUE))
                    .child(item_text("添加对白句", font::CAPTION, tone::BLUE)),
            ),
        );
    scroll = scroll.child(list_head);

    if ed.lines.is_empty() {
        scroll = scroll.child(
            el().size(inner, 56.)
                .shrink_by(0.)
                .radius(radius::CONTROL)
                .fill(c(tone::CARD))
                .center()
                .child(item_text("暂无对白句 · 点右上角「添加对白句」开始编排", font::CAPTION, ink::MUTED)),
        );
    } else {
        for (idx, line) in ed.lines.iter().enumerate() {
            scroll = scroll.child(dialogue_mix::line_card(
                s,
                ed,
                idx,
                line,
                &cast,
                &audios,
                has_main_take,
                inner,
            ));
        }
    }

    if let Some(err) = &ed.error {
        scroll = scroll.child(
            label(err, font::CAPTION, tone::WARNING)
                .key("dialogue-editor-error")
                .w(inner)
                .wrap()
                .shrink_by(0.),
        );
    }

    let mut body = el()
        .key("dialogue-editor")
        .role("dialog")
        .label("台词调整与对白轨")
        .size(w, h)
        .radius(radius::TILE)
        .fill(c(ink::POPOVER))
        .elevation(tone::WINDOW_SHADOW)
        .absolute((left + right - w) / 2., (top + bottom - h) / 2.)
        .child(panel_backing(w, h).on_press(|_: &mut Studio| {}))
        .child(
            row()
                .gap(space::XS)
                .items_center()
                .absolute(pad, space::MD)
                .child(symbol("dialogue", 16., ink::INK))
                .child(item_text("台词调整 · 镜头对白轨", font::SECTION, ink::INK)),
        )
        .child(
            action(
                "dialogue-editor-close",
                "关闭",
                metrics::HIT,
                metrics::HIT,
                false,
                None,
                |s, tx| {
                    s.stop_audio_playback();
                    s.draft.close_popover();
                    tx.blur();
                },
            )
            .center()
            .child(symbol("close", font::SECTION, ink::MUTED))
            .absolute(w - 44., space::SM),
        )
        .child(scroll);

    body = body.child(
        dialogue_mix::footer(s, ed, &audios, has_main_take, inner)
            .absolute(pad, h - footer_h + 6.),
    );
    body
}
