//! Project-wide multi-character Voice Cast drawer tab («声线», ADR 0016).
//! Aggregates live Character cards & mother/variant lineage across all active
//! canvases with 1-click auditioning via `AudioEngine` and zero hardcoded colors.
use super::*;
use paida_core::dialogue::{DialogueDelivery, VoiceCastEntry};
use paida_feature_audio::format_time_ms;
use rune::{col, row};

fn delivery_badge(d: Option<DialogueDelivery>) -> &'static str {
    match d {
        Some(DialogueDelivery::SpeakingOnCamera) => "默认出镜开口",
        Some(DialogueDelivery::OffScreen) => "默认画外音",
        Some(DialogueDelivery::PhoneLine) => "默认电话声",
        None => "形态未定",
    }
}

fn health_meta(entry: &VoiceCastEntry) -> (&'static str, Swatch) {
    if entry.voice_node_id.is_none() {
        ("未绑定声线", MUTED)
    } else if entry.voice_health == "live" && entry.voice_available {
        ("声线就绪", BLUE)
    } else if entry.voice_health == "archived_canvas" {
        ("声线所在画布已删", WARNING)
    } else {
        ("声线音频缺失", WARNING)
    }
}

fn entry_card(
    s: &Studio,
    entry: &VoiceCastEntry,
    is_variant: bool,
    w: f32,
    win: [f32; 2],
) -> El {
    let indent = if is_variant { 12. } else { 0. };
    let card_w = (w - indent).max(160.);
    let pad = space::XS;
    let inner = card_w - 2. * pad;
    let (health_text, health_tone) = health_meta(entry);
    let phone_preview = entry.voice_default_delivery == Some(DialogueDelivery::PhoneLine);
    let can_play = entry.voice_node_id.is_some() && entry.voice_available;
    let playing = entry
        .voice_node_id
        .is_some_and(|vid| s.is_auditioning_audio(vid, None, None, phone_preview));

    let title_str = if let Some(vl) = entry.variant_label.as_deref() {
        format!("{} · {vl}", entry.title)
    } else {
        entry.title.clone()
    };
    let page_name = s
        .board
        .source_name(entry.node_id)
        .unwrap_or("当前画布");

    let mut top = row()
        .w(inner)
        .gap(space::XXS)
        .items_center()
        .shrink_by(0.)
        .child(icon(if is_variant { "copy" } else { "person" }, 13., INK).shrink_by(0.))
        .child(
            caption(title_str, font::CAPTION, font::MEDIUM, INK)
                .max_w((inner - 74.).max(64.))
                .single_line()
                .truncate_fade()
                .grow(1.),
        );
    if !entry.has_image {
        top = top.child(
            el().h(18.)
                .px(5.)
                .radius(radius::SMALL)
                .fill(c(SLOT))
                .center()
                .shrink_by(0.)
                .child(label("仅声线", font::MICRO, LESS)),
        );
    }
    top = top.child(
        label(page_name, font::MICRO, MUTED)
            .max_w(54.)
            .single_line()
            .truncate_fade()
            .shrink_by(0.),
    );

    let mut meta_parts = vec![delivery_badge(entry.voice_default_delivery).to_owned()];
    if let Some(vl) = entry.voice_label.as_deref().filter(|t| !t.trim().is_empty()) {
        meta_parts.push(vl.to_owned());
    }
    if let Some(preset) = entry
        .voice_tts_preset
        .as_deref()
        .filter(|t| !t.trim().is_empty())
    {
        meta_parts.push(format!("音色:{preset}"));
    }

    let voice_line = match (entry.voice_title.as_deref(), entry.voice_duration_ms) {
        (Some(vt), Some(ms)) => format!("{health_text} · {vt} ({})", format_time_ms(ms)),
        (Some(vt), None) => format!("{health_text} · {vt}"),
        _ => health_text.to_owned(),
    };

    let nid = entry.node_id;
    let vid = entry.voice_node_id;
    let play_tip = if !can_play {
        "尚未绑定可用音频，点「编辑」关联角色声线"
    } else if playing {
        "停止试听角色声线"
    } else if phone_preview {
        "试听角色声线（电话带通预览）"
    } else {
        "一键试听角色声线"
    };
    let play_btn = controls::action(
        format!("voice-cast-play-{nid}"),
        play_tip,
        66.,
        26.,
        move |s: &mut Studio, tx| {
            if let Some(aid) = vid {
                s.toggle_audio_audition(aid, None, None, phone_preview);
                tx.instant();
            }
        },
    )
    .disabled(!can_play)
    .a11y_selected(playing)
    .shrink_by(0.)
    .radius(radius::SMALL)
    .fill(c(if playing {
        ACCENT_SOFT
    } else if can_play {
        SLOT
    } else {
        INPUT
    }))
    .hover_fill(c(if playing { ACCENT_ACTIVE } else { ROW.hover }))
    .press_fill(c(ROW.pressed))
    .center()
    .child(
        row()
            .gap(4.)
            .items_center()
            .child(icon(
                if playing { "stop" } else { "play" },
                11.,
                if !can_play {
                    DISABLED
                } else if playing {
                    BLUE
                } else {
                    INK
                },
            ))
            .child(label(
                if playing { "停止" } else { "试听" },
                font::MICRO,
                if !can_play {
                    DISABLED
                } else if playing {
                    BLUE
                } else {
                    INK
                },
            )),
    );

    let edit_btn = controls::action(
        format!("voice-cast-edit-{nid}"),
        "编辑角色声线档案与跨集参考音频",
        68.,
        26.,
        move |s: &mut Studio, tx| {
            s.open_asset_card(nid, tx);
        },
    )
    .shrink_by(0.)
    .radius(radius::SMALL)
    .fill(c(SLOT))
    .hover_fill(c(ROW.hover))
    .press_fill(c(ROW.pressed))
    .center()
    .child(label("编辑声线", font::MICRO, INK));

    let locate_btn = controls::action(
        format!("voice-cast-locate-{nid}"),
        "在画布中定位该角色卡",
        46.,
        26.,
        move |s: &mut Studio, tx| {
            s.locate_asset(nid, win[0], win[1]);
            tx.instant();
        },
    )
    .shrink_by(0.)
    .radius(radius::SMALL)
    .hover_fill(c(ROW.hover))
    .press_fill(c(ROW.pressed))
    .center()
    .child(label("定位", font::MICRO, LESS));

    let actions = row()
        .w(inner)
        .gap(space::XXS)
        .items_center()
        .shrink_by(0.)
        .child(paida_ui::hint::<Studio>(
            play_btn,
            &format!("voice-cast-play-{nid}"),
            play_tip,
        ))
        .child(edit_btn)
        .child(el().grow(1.))
        .child(locate_btn);

    let card = col()
        .key(format!("voice-cast-row-{nid}"))
        .w(card_w)
        .padding(pad)
        .gap(4.)
        .shrink_by(0.)
        .radius(radius::CONTROL)
        .fill(c(CARD))
        .border(space::HAIR, c(EDGE_SOFT))
        .child(top)
        .child(
            label(meta_parts.join(" · "), font::MICRO, LESS)
                .w(inner)
                .wrap()
                .shrink_by(0.),
        )
        .child(
            label(voice_line, font::MICRO, health_tone)
                .w(inner)
                .single_line()
                .truncate_fade()
                .shrink_by(0.),
        )
        .child(actions);

    if indent > 0. {
        row()
            .w(w)
            .shrink_by(0.)
            .child(el().size(indent, 1.).shrink_by(0.))
            .child(card)
    } else {
        card
    }
}

pub(super) fn body(s: &Studio, w: f32, h: f32, win: [f32; 2]) -> El {
    let list = s.session.voice_cast_list();
    let playing_any = s.audio.engine.is_any_playing();

    let mut head = row()
        .w(w)
        .h(28.)
        .items_center()
        .gap(space::XS)
        .shrink_by(0.)
        .child(
            label(
                format!("角色声线 {} · 音频 {}", list.total_cast, list.total_audios),
                font::CAPTION,
                LESS,
            )
            .grow(1.)
            .truncate(),
        );
    if playing_any {
        head = head.child(
            controls::action(
                "voice-cast-stop-all",
                "停止当前试听",
                64.,
                24.,
                |s: &mut Studio, tx| {
                    s.stop_audio_playback();
                    tx.instant();
                },
            )
            .radius(radius::SMALL)
            .fill(c(ACCENT_SOFT))
            .hover_fill(c(ACCENT_ACTIVE))
            .center()
            .child(label("停止试听", font::MICRO, BLUE)),
        );
    }

    let mut scroll = col()
        .key("production-voices-list")
        .size(w, (h - 36.).max(80.))
        .gap(space::XS)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT);

    if list.cast.is_empty() {
        scroll = scroll.child(
            col()
                .w(w)
                .padding(space::MD)
                .gap(space::XS)
                .radius(radius::CONTROL)
                .fill(c(CARD))
                .shrink_by(0.)
                .child(caption("暂无角色声线档案", font::BODY, font::MEDIUM, INK))
                .child(
                    label(
                        "在画布创建角色卡（可无图作为纯画外/电话角色）并关联参考音频后，即可跨集统一试听与继承声线。",
                        font::CAPTION,
                        LESS,
                    )
                    .w((w - 2. * space::MD).max(120.))
                    .wrap(),
                ),
        );
    } else {
        let live_ids: std::collections::BTreeSet<Id> = list.cast.iter().map(|e| e.node_id).collect();
        let mut rendered = std::collections::BTreeSet::new();
        for root in list
            .cast
            .iter()
            .filter(|e| e.base_node_id.is_none_or(|b| !live_ids.contains(&b)))
        {
            if !rendered.insert(root.node_id) {
                continue;
            }
            scroll = scroll.child(entry_card(s, root, false, w, win));
            for child in list
                .cast
                .iter()
                .filter(|c| c.base_node_id == Some(root.node_id))
            {
                if rendered.insert(child.node_id) {
                    scroll = scroll.child(entry_card(s, child, true, w, win));
                }
            }
        }
        for rest in &list.cast {
            if rendered.insert(rest.node_id) {
                scroll = scroll.child(entry_card(s, rest, false, w, win));
            }
        }
    }

    col()
        .key("production-voices-panel")
        .size(w, h)
        .gap(space::XS)
        .child(head)
        .child(scroll)
}
