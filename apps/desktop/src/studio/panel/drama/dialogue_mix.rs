//! Default ambience picker and local lossless 48 kHz dialogue mix footer
//! (`video_dialogue_mix` + whole-track WAV prep) for the «台词调整» modal.
use super::*;
use crate::studio::panel::drama::dialogue::{DialogueEditor, DialogueLineDraft, character_name};
use draw::{action, item_text, symbol};
use paida_core::dialogue::{
    DialogueDelivery, MAX_AMBIENCE_GAIN_DECI_DB, MAX_LINE_GAIN_DECI_DB, MIN_AMBIENCE_GAIN_DECI_DB,
    MIN_LINE_GAIN_DECI_DB,
};
use paida_service::{Operation, operations::DialogueMix};
use rune::{TextStyle, col, row, text_input};

impl Studio {
    pub(super) fn dialogue_run_local_mix(&mut self, tx: &mut Tx) {
        let node_id = self.draft.dialogue.node_id;
        let Some(take_id) = self
            .board
            .get(node_id)
            .and_then(|n| n.roll.main())
            .map(|c| c.id)
        else {
            self.draft.dialogue.error = Some("请先导入或生成视频主片后再进行本地合轨".into());
            tx.instant();
            return;
        };
        if self.save_dialogue_track(false, tx).is_err() {
            return;
        }
        let ed = &self.draft.dialogue;
        let mix = DialogueMix {
            node_id,
            take_id,
            line_ids: None,
            include_original_audio: ed.include_original_audio,
            original_gain_deci_db: 0,
            ambience_node_id: ed.ambience_node_id,
            ambience_gain_deci_db: ed.ambience_node_id.map(|_| ed.ambience_gain_deci_db),
            phone_filter_enabled: ed.phone_filter_enabled,
        };
        match self.enqueue(Operation::VideoDialogueMix(mix), None) {
            Ok(_) => {
                self.stop_audio_playback();
                self.draft.close_popover();
                self.session
                    .jobs
                    .note("已开始 48 kHz 本地无损对白合轨（原主片不变）");
                tx.blur();
                tx.instant();
            }
            Err(err) => {
                self.draft.dialogue.error = Some(err);
                tx.instant();
            }
        }
    }
}

fn format_db(deci_db: i16) -> String {
    let val = f32::from(deci_db) / 10.0;
    if deci_db > 0 {
        format!("+{val:.1} dB")
    } else {
        format!("{val:.1} dB")
    }
}

fn mini_input(
    key: String,
    label_text: &str,
    placeholder: &'static str,
    field: &TextEdit,
    w: f32,
    access: impl Fn(&mut DialogueEditor) -> Option<&mut TextEdit> + 'static,
) -> El {
    let input = text_input(field, TextStyle::new(font::CAPTION, font::NORMAL))
        .single_line()
        .key(key)
        .label(label_text.to_owned())
        .on_edit_opt(move |s: &mut Studio| {
            s.draft.dialogue.error = None;
            access(&mut s.draft.dialogue)
        })
        .placeholder(placeholder, c(ink::PLACEHOLDER))
        .color(c(ink::INK))
        .caret(c(ink::INK), c(tone::SELECTION))
        .size((w - space::SM).max(20.), 18.)
        .absolute(space::XXS, 5.);
    el().size(w, 28.)
        .shrink_by(0.)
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
        .child(input)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn line_card(
    s: &Studio,
    ed: &DialogueEditor,
    idx: usize,
    line: &DialogueLineDraft,
    cast: &[(Id, String)],
    audios: &[(Id, String)],
    has_main_take: bool,
    w: f32,
) -> El {
    let pad = space::SM;
    let inner = w - 2. * pad;
    let speaker_name = line
        .speaker_node_id
        .map(|sid| character_name(s, sid))
        .filter(|t| !t.is_empty())
        .or_else(|| (!line.speaker_label.trim().is_empty()).then(|| line.speaker_label.clone()))
        .unwrap_or_else(|| "未指派发声人".into());
    let next_speaker = if cast.is_empty() {
        None
    } else {
        match line.speaker_node_id {
            None => Some(cast[0].0),
            Some(cur) => cast
                .iter()
                .position(|(cid, _)| *cid == cur)
                .and_then(|pos| cast.get(pos + 1).map(|(cid, _)| *cid)),
        }
    };
    let speaker_w = (inner * 0.34).clamp(96., 158.);
    let deliv_w = 54.;
    let mut head = row()
        .w(inner)
        .gap(space::XXS)
        .items_center()
        .shrink_by(0.)
        .child(item_text(format!("#{}", idx + 1), font::CAPTION, ink::MUTED).w(22.))
        .child(
            action(
                &format!("dialogue-line-speaker-{idx}"),
                "点击切换/改派发声角色（自动继承声线）",
                speaker_w,
                26.,
                line.speaker_node_id.is_some(),
                cast.is_empty().then_some("项目暂无角色卡"),
                move |s, tx| {
                    s.dialogue_reassign_speaker(idx, next_speaker);
                    tx.instant();
                },
            )
            .fill(c(if line.speaker_node_id.is_some() {
                tone::ACCENT_SOFT
            } else {
                ink::SEGMENTS
            }))
            .center()
            .child(
                item_text(
                    speaker_name,
                    font::CAPTION,
                    if line.speaker_node_id.is_some() {
                        tone::BLUE
                    } else {
                        ink::INK
                    },
                )
                .max_w(speaker_w - space::XS),
            ),
        );
    for (deliv, suffix, short) in [
        (DialogueDelivery::SpeakingOnCamera, "on", "出镜"),
        (DialogueDelivery::OffScreen, "off", "画外"),
        (DialogueDelivery::PhoneLine, "phone", "电话"),
    ] {
        let active = line.delivery == deliv;
        head = head.child(
            action(
                &format!("dialogue-line-deliv-{idx}-{suffix}"),
                deliv.label(),
                deliv_w,
                26.,
                active,
                None,
                move |s, tx| {
                    if let Some(l) = s.draft.dialogue.lines.get_mut(idx) {
                        l.delivery = deliv;
                    }
                    tx.instant();
                },
            )
            .fill(c(if active {
                tone::ACCENT_SOFT
            } else {
                ink::SEGMENTS
            }))
            .center()
            .child(item_text(
                short,
                font::CAPTION,
                if active { tone::BLUE } else { ink::MUTED },
            )),
        );
    }
    head = head
        .child(el().grow(1.))
        .child(
            action(
                &format!("dialogue-line-mute-{idx}"),
                if line.muted { "取消静音" } else { "静音该句" },
                26.,
                26.,
                line.muted,
                None,
                move |s, tx| {
                    if let Some(l) = s.draft.dialogue.lines.get_mut(idx) {
                        l.muted = !l.muted;
                    }
                    tx.instant();
                },
            )
            .center()
            .child(symbol(
                if line.muted { "mute" } else { "volume" },
                14.,
                if line.muted { tone::WARNING } else { ink::MUTED },
            )),
        )
        .child(
            action(
                &format!("dialogue-line-remove-{idx}"),
                "删除该句",
                26.,
                26.,
                false,
                None,
                move |s, tx| {
                    if idx < s.draft.dialogue.lines.len() {
                        s.draft.dialogue.lines.remove(idx);
                    }
                    tx.instant();
                },
            )
            .center()
            .child(symbol("trash", 14., ink::MUTED)),
        );

    let text_row = mini_input(
        format!("dialogue-line-text-{idx}"),
        "台词内容",
        "输入该句对白台词（闭嘴聆听时绝不拼入画面正向词）…",
        &line.text,
        inner,
        move |e| e.lines.get_mut(idx).map(|l| &mut l.text),
    );

    let num_w = ((inner - 134.) * 0.25).clamp(48., 74.);
    let timing_row = row()
        .w(inner)
        .gap(space::XXS)
        .items_center()
        .shrink_by(0.)
        .child(mini_input(
            format!("dialogue-line-start-{idx}"),
            "镜头起点(ms)",
            "起ms",
            &line.start_ms,
            num_w,
            move |e| e.lines.get_mut(idx).map(|l| &mut l.start_ms),
        ))
        .child(mini_input(
            format!("dialogue-line-end-{idx}"),
            "镜头终点(ms)",
            "止ms",
            &line.end_ms,
            num_w,
            move |e| e.lines.get_mut(idx).map(|l| &mut l.end_ms),
        ))
        .child(mini_input(
            format!("dialogue-line-src-start-{idx}"),
            "源音频裁剪起点(ms)",
            "源起",
            &line.source_start_ms,
            num_w,
            move |e| e.lines.get_mut(idx).map(|l| &mut l.source_start_ms),
        ))
        .child(mini_input(
            format!("dialogue-line-src-end-{idx}"),
            "源音频裁剪终点(ms)",
            "源止",
            &line.source_end_ms,
            num_w,
            move |e| e.lines.get_mut(idx).map(|l| &mut l.source_end_ms),
        ))
        .child(
            action(
                &format!("dialogue-line-gain-sub-{idx}"),
                "降低音量 1 dB",
                22.,
                26.,
                false,
                None,
                move |s, tx| {
                    if let Some(l) = s.draft.dialogue.lines.get_mut(idx) {
                        l.gain_deci_db = (l.gain_deci_db - 10).max(MIN_LINE_GAIN_DECI_DB);
                    }
                    tx.instant();
                },
            )
            .center()
            .child(symbol("minus", 11., ink::INK)),
        )
        .child(
            item_text(format_db(line.gain_deci_db), font::MICRO, ink::MUTED)
                .w(50.)
                .center(),
        )
        .child(
            action(
                &format!("dialogue-line-gain-add-{idx}"),
                "提高音量 1 dB",
                22.,
                26.,
                false,
                None,
                move |s, tx| {
                    if let Some(l) = s.draft.dialogue.lines.get_mut(idx) {
                        l.gain_deci_db = (l.gain_deci_db + 10).min(MAX_LINE_GAIN_DECI_DB);
                    }
                    tx.instant();
                },
            )
            .center()
            .child(symbol("add", 11., ink::INK)),
        );

    let eff_audio = ed.effective_audio_id(s, line);
    let audio_title = eff_audio
        .and_then(|aid| s.board.project_node(aid).map(|n| n.title.clone()))
        .unwrap_or_else(|| "选择音频".into());
    let next_audio = if audios.is_empty() {
        None
    } else {
        match line.audio_node_id {
            None => Some(audios[0].0),
            Some(cur) => audios
                .iter()
                .position(|(aid, _)| *aid == cur)
                .and_then(|pos| audios.get(pos + 1).map(|(aid, _)| *aid)),
        }
    };
    let src_s = line.source_start_ms.text.trim().parse::<u32>().ok();
    let src_e = line.source_end_ms.text.trim().parse::<u32>().ok();
    let phone = line.delivery == DialogueDelivery::PhoneLine && ed.phone_filter_enabled;
    let playing = eff_audio.is_some_and(|aid| s.is_auditioning_audio(aid, src_s, src_e, phone));
    let audio_btn_w = (inner - 236.).clamp(86., 180.);
    let actions_row = row()
        .w(inner)
        .gap(space::XXS)
        .items_center()
        .shrink_by(0.)
        .child(
            action(
                &format!("dialogue-line-audio-{idx}"),
                "切换本句绑定音频（留空则继承角色声线）",
                audio_btn_w,
                26.,
                eff_audio.is_some(),
                audios.is_empty().then_some("项目暂无音频节点"),
                move |s, tx| {
                    if let Some(l) = s.draft.dialogue.lines.get_mut(idx) {
                        l.audio_node_id = next_audio;
                    }
                    tx.instant();
                },
            )
            .fill(c(ink::SEGMENTS))
            .px(space::XS)
            .items_center()
            .child(item_text(audio_title, font::MICRO, ink::INK).max_w(audio_btn_w - space::SM)),
        )
        .child(
            action(
                &format!("dialogue-line-play-{idx}"),
                if playing {
                    "停止试听"
                } else if phone {
                    "试听该句（电话带通预览）"
                } else {
                    "试听该句"
                },
                62.,
                26.,
                playing,
                eff_audio.is_none().then_some("未绑定可用音频"),
                move |s, tx| {
                    if let Some(aid) = eff_audio {
                        s.toggle_audio_audition(aid, src_s, src_e, phone);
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
                    .gap(3.)
                    .items_center()
                    .child(symbol(
                        if playing { "stop" } else { "play" },
                        11.,
                        if playing { tone::BLUE } else { ink::INK },
                    ))
                    .child(item_text(
                        if playing { "停止" } else { "试听" },
                        font::MICRO,
                        if playing { tone::BLUE } else { ink::INK },
                    )),
            ),
        )
        .child(
            action(
                &format!("dialogue-line-prepare-wav-{idx}"),
                "按起止时间本地生成对齐口型驱动 WAV 节点",
                76.,
                26.,
                false,
                eff_audio.is_none().then_some("请先绑定音频"),
                move |s, tx| s.dialogue_prepare_wav(Some(idx), tx),
            )
            .fill(c(ink::SEGMENTS))
            .center()
            .child(item_text("口型 WAV", font::MICRO, ink::INK)),
        )
        .child(
            action(
                &format!("dialogue-line-retake-{idx}"),
                "按该句区间进入局部重拍修口型",
                76.,
                26.,
                false,
                (!has_main_take).then_some("需先导入或生成视频主片"),
                move |s, tx| s.dialogue_launch_line_retake(idx, tx),
            )
            .fill(c(ink::SEGMENTS))
            .center()
            .child(item_text("局部修口型", font::MICRO, ink::INK)),
        );

    let mut card = col()
        .key(format!("dialogue-line-{idx}"))
        .w(w)
        .padding(pad)
        .gap(space::XXS)
        .shrink_by(0.)
        .radius(radius::CONTROL)
        .fill(c(tone::CARD))
        .border(space::HAIR, c(ink::TRACK))
        .child(head)
        .child(text_row)
        .child(timing_row)
        .child(actions_row);

    if let Some((warn, is_mismatch)) = ed.line_warning(s, line) {
        let mut wrow = row()
            .w(inner)
            .gap(space::XXS)
            .items_center()
            .shrink_by(0.)
            .child(symbol("warning", 13., tone::WARNING).shrink_by(0.))
            .child(
                label(warn, font::MICRO, tone::WARNING)
                    .key(format!("dialogue-line-warn-{idx}"))
                    .grow(1.)
                    .wrap(),
            );
        if is_mismatch {
            if let Some(&on_cam_id) = ed.on_camera_node_ids.first() {
                let target_name = character_name(s, on_cam_id);
                wrow = wrow.child(
                    action(
                        &format!("dialogue-line-fix-speaker-{idx}"),
                        &format!("一键改派为出镜角色「{target_name}」并继承声线"),
                        84.,
                        24.,
                        false,
                        None,
                        move |s, tx| {
                            s.dialogue_reassign_speaker(idx, Some(on_cam_id));
                            tx.instant();
                        },
                    )
                    .fill(c(tone::ACCENT_SOFT))
                    .center()
                    .child(item_text("改派出镜人", font::MICRO, tone::BLUE)),
                );
            }
            wrow = wrow.child(
                action(
                    &format!("dialogue-line-fix-delivery-{idx}"),
                    "一键改为电话声",
                    64.,
                    24.,
                    false,
                    None,
                    move |s, tx| {
                        if let Some(l) = s.draft.dialogue.lines.get_mut(idx) {
                            l.delivery = DialogueDelivery::PhoneLine;
                        }
                        tx.instant();
                    },
                )
                .fill(c(ink::SEGMENTS))
                .center()
                .child(item_text("改为电话声", font::MICRO, ink::INK)),
            );
        }
        card = card.child(wrow);
    }
    card
}

pub(super) fn footer(
    s: &Studio,
    ed: &DialogueEditor,
    audios: &[(Id, String)],
    has_main_take: bool,
    w: f32,
) -> El {
    let amb_label = ed
        .ambience_node_id
        .and_then(|aid| s.board.project_node(aid).map(|n| n.title.clone()))
        .unwrap_or_else(|| "无默认环境声".into());
    let next_amb = if audios.is_empty() {
        None
    } else {
        match ed.ambience_node_id {
            None => Some(audios[0].0),
            Some(cur) => audios
                .iter()
                .position(|(aid, _)| *aid == cur)
                .and_then(|pos| audios.get(pos + 1).map(|(aid, _)| *aid)),
        }
    };
    let amb_btn_w = (w - 280.).clamp(96., 188.);
    let amb_row = row()
        .w(w)
        .gap(space::XXS)
        .items_center()
        .shrink_by(0.)
        .child(item_text("环境底声", font::MICRO, ink::MUTED).w(48.))
        .child(
            action(
                "dialogue-ambience-pick",
                "切换默认环境声节点（用于本地合轨）",
                amb_btn_w,
                26.,
                ed.ambience_node_id.is_some(),
                audios.is_empty().then_some("项目暂无音频节点"),
                move |s, tx| {
                    s.draft.dialogue.ambience_node_id = next_amb;
                    tx.instant();
                },
            )
            .fill(c(ink::SEGMENTS))
            .px(space::XS)
            .items_center()
            .child(item_text(amb_label, font::MICRO, ink::INK).max_w(amb_btn_w - space::SM)),
        )
        .child(
            action(
                "dialogue-ambience-gain-sub",
                "降低环境声 2 dB",
                22.,
                26.,
                false,
                ed.ambience_node_id.is_none().then_some("未选择环境声"),
                |s, tx| {
                    s.draft.dialogue.ambience_gain_deci_db = (s
                        .draft
                        .dialogue
                        .ambience_gain_deci_db
                        - 20)
                        .max(MIN_AMBIENCE_GAIN_DECI_DB);
                    tx.instant();
                },
            )
            .center()
            .child(symbol("minus", 11., ink::INK)),
        )
        .child(
            item_text(format_db(ed.ambience_gain_deci_db), font::MICRO, ink::MUTED)
                .w(48.)
                .center(),
        )
        .child(
            action(
                "dialogue-ambience-gain-add",
                "提高环境声 2 dB",
                22.,
                26.,
                false,
                ed.ambience_node_id.is_none().then_some("未选择环境声"),
                |s, tx| {
                    s.draft.dialogue.ambience_gain_deci_db = (s
                        .draft
                        .dialogue
                        .ambience_gain_deci_db
                        + 20)
                        .min(MAX_AMBIENCE_GAIN_DECI_DB);
                    tx.instant();
                },
            )
            .center()
            .child(symbol("add", 11., ink::INK)),
        )
        .child(
            action(
                "dialogue-mix-orig-toggle",
                "合轨时保留并叠加原片音频",
                56.,
                26.,
                ed.include_original_audio,
                None,
                |s, tx| {
                    s.draft.dialogue.include_original_audio =
                        !s.draft.dialogue.include_original_audio;
                    tx.instant();
                },
            )
            .fill(c(if ed.include_original_audio {
                tone::ACCENT_SOFT
            } else {
                ink::SEGMENTS
            }))
            .center()
            .child(item_text(
                "叠原声",
                font::MICRO,
                if ed.include_original_audio {
                    tone::BLUE
                } else {
                    ink::MUTED
                },
            )),
        )
        .child(
            action(
                "dialogue-mix-phone-toggle",
                "对「电话声」施加 300–3400 Hz 带通听感滤波",
                58.,
                26.,
                ed.phone_filter_enabled,
                None,
                |s, tx| {
                    s.draft.dialogue.phone_filter_enabled = !s.draft.dialogue.phone_filter_enabled;
                    tx.instant();
                },
            )
            .fill(c(if ed.phone_filter_enabled {
                tone::ACCENT_SOFT
            } else {
                ink::SEGMENTS
            }))
            .center()
            .child(item_text(
                "电话滤波",
                font::MICRO,
                if ed.phone_filter_enabled {
                    tone::BLUE
                } else {
                    ink::MUTED
                },
            )),
        );

    let has_active_audio = ed
        .lines
        .iter()
        .any(|l| !l.muted && ed.effective_audio_id(s, l).is_some());
    let mix_blocked = if !has_main_take {
        Some("需先导入或生成视频主片")
    } else if !has_active_audio {
        Some("请至少配置 1 句已绑定音频的非静音对白")
    } else {
        None
    };

    let prep_w = if w < 380. { 84. } else { 104. };
    let mix_w = if w < 380. { 94. } else { 116. };
    let save_w = if w < 380. { 86. } else { 104. };
    let btn_row = row()
        .w(w)
        .gap(space::XS)
        .items_center()
        .shrink_by(0.)
        .child(
            action(
                "dialogue-prepare-all-wav",
                "按起止时间将非静音对白对齐为单条 WAV 节点（可连入口型同步）",
                prep_w,
                34.,
                false,
                (!has_active_audio).then_some("请先绑定至少 1 句对白音频"),
                |s, tx| s.dialogue_prepare_wav(None, tx),
            )
            .fill(c(ink::SEGMENTS))
            .radius(radius::CONTROL)
            .center()
            .child(item_text("准备整轨 WAV", font::CAPTION, ink::INK)),
        )
        .child(el().grow(1.))
        .child(
            action(
                "dialogue-mix-run",
                "本机 FFmpeg 48 kHz 无损合轨，追加为新候选且不改原主片",
                mix_w,
                34.,
                false,
                mix_blocked,
                |s, tx| s.dialogue_run_local_mix(tx),
            )
            .fill(c(tone::ACCENT_SOFT))
            .radius(radius::CONTROL)
            .center()
            .child(item_text(
                "本地无损合轨",
                font::CAPTION,
                if mix_blocked.is_some() {
                    ink::PLACEHOLDER
                } else {
                    tone::BLUE
                },
            )),
        )
        .child(
            action(
                "dialogue-save",
                "保存对白轨到当前视频节点（单步可撤销）",
                save_w,
                34.,
                false,
                None,
                |s, tx| {
                    let _ = s.save_dialogue_track(true, tx);
                },
            )
            .fill(c(ink::INK))
            .radius(radius::CONTROL)
            .center()
            .child(item_text("保存对白轨", font::BODY, ink::BAR)),
        );

    col()
        .w(w)
        .gap(space::XS)
        .shrink_by(0.)
        .child(el().size(w, space::HAIR).fill(c(ink::TRACK)).shrink_by(0.))
        .child(amb_row)
        .child(btn_row)
}
