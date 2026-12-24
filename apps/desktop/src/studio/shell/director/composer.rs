//! Pure Jimeng-style AI chat composer for the Director floating panel.
use super::chat;
use super::*;
use crate::canvas::Kind;
use crate::studio::services::SettingsSection;
use hub::Source;
use paida_feature_composer_input::{ComposerEvent, SendAction};
use paida_feature_mentions::MentionsEvent;
use paida_ui::provider_logo::{ProviderBrand, logo as provider_logo};

pub(super) fn provider_mark_for_service(
    s: &Studio,
    service_id: &str,
    model_id: &str,
    size: f32,
) -> El {
    let brand = s
        .session
        .services
        .profiles()
        .iter()
        .find(|p| p.id == service_id)
        .and_then(|p| ProviderBrand::resolve(p.preset_id.as_deref(), &p.base_url, &p.name))
        .or_else(|| ProviderBrand::from_model_id(model_id));
    if let Some(brand) = brand {
        return provider_logo(brand, size);
    }
    icon("sparkle", size, BLUE)
}

pub(super) fn composer(s: &Studio, w: f32, h: f32) -> El {
    let work = &s.shell.work;
    let configured = chat::has_chat_models(s);
    let mut field = el().size(w, h).radius(radius::TILE).fill(c(INPUT)).border(
        space::HAIR,
        c(if work.message.focused {
            FIELD.focus
        } else {
            EDGE
        }),
    );
    let mut top = 12.;
    if !work.refs.is_empty() {
        let images_on = work
            .slots
            .get(&chat::DIRECTOR_COMPOSER)
            .is_some_and(|c| c.include_images());
        let (strip, strip_y) = reference_strip(s, w, true, images_on);
        field = field.child(strip.absolute(14., strip_y));
        top = 39.;
    }
    let bottom_reserve = 44.;
    let input_h = (h - top - bottom_reserve).max(32.);
    let input = controls::edit(
        "director-input",
        &work.message,
        |s: &mut Studio| &mut s.shell.work.message,
        if configured {
            "输入想法、剧本或参考，输入 / 用技能，@ 引用节点"
        } else {
            "请先在「设置 → 文本模型」配置模型后开始对话"
        },
        w - 28.,
        input_h,
        font::BODY,
    )
    .wrap()
    .on_key_preview(|s: &mut Studio, k, tx| {
        if s.shell.work.message.is_composing()
            || s.director_mentions_open()
            || s.shell.work.floating.history
            || s.shell
                .work
                .slots
                .get(&chat::DIRECTOR_RT)
                .is_some_and(|rt| rt.skills_open || rt.prefs_open)
            || s.shell
                .work
                .slots
                .get(&chat::DIRECTOR_COMPOSER)
                .is_some_and(|c| c.confirm_open() || c.picker_open())
        {
            return false;
        }
        if (k.mods.ctrl || k.mods.cmd) && k.key == Key::Enter {
            s.submit_director_chat(tx);
            tx.instant();
            return true;
        }
        false
    });
    field = field.child(text_viewport("director-text", input, w - 28., input_h).absolute(14., top));

    let rt = work.slots.get(&chat::DIRECTOR_RT);
    let skills_open = rt.is_some_and(|r| r.skills_open);
    let prefs_open = rt.is_some_and(|r| r.prefs_open);
    let mentions_open = s.director_mentions_open();
    let comp = work.slots.get(&chat::DIRECTOR_COMPOSER);
    let prefs_active = comp.is_some_and(|c| c.include_images() || c.tools_enabled());
    let bar_y = h - 38.;

    for (i, (key, glyph_name, title, style)) in [
        ("agent-attach", "add", "导入并引用本地素材", Style::Plain),
        (
            "agent-prefs",
            "sliders",
            "对话偏好（附带图片 / 修改建议 / 引用选区）",
            if prefs_open {
                Style::Selected
            } else {
                Style::Plain
            },
        ),
        (
            "agent-skill",
            "prompt",
            "插入创作技能模板",
            if skills_open {
                Style::Selected
            } else {
                Style::Plain
            },
        ),
        (
            "agent-mention",
            "at",
            "选择并引用画布节点",
            if mentions_open {
                Style::Selected
            } else {
                Style::Plain
            },
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut tool = controls::tool(
            key,
            glyph_name,
            title,
            28.,
            28.,
            style,
            move |s: &mut Studio, tx| match i {
                0 => s.request_file(Source::Director, None, tx),
                1 => {
                    let next = !s
                        .shell
                        .work
                        .slots
                        .get(&chat::DIRECTOR_RT)
                        .is_some_and(|rt| rt.prefs_open);
                    s.shell.work.floating.history = false;
                    if let Some(m) = s.shell.work.slots.get_mut(&chat::DIRECTOR_MENTIONS) {
                        m.close();
                    }
                    if let Some(c) = s.shell.work.slots.get_mut(&chat::DIRECTOR_COMPOSER) {
                        c.suspend_overlays();
                    }
                    let rt = s.shell.work.slots.get_or_default(&chat::DIRECTOR_RT);
                    rt.skills_open = false;
                    rt.prefs_open = next;
                    tx.instant();
                }
                2 => {
                    let next = !s
                        .shell
                        .work
                        .slots
                        .get(&chat::DIRECTOR_RT)
                        .is_some_and(|rt| rt.skills_open);
                    s.shell.work.floating.history = false;
                    if let Some(m) = s.shell.work.slots.get_mut(&chat::DIRECTOR_MENTIONS) {
                        m.close();
                    }
                    if let Some(c) = s.shell.work.slots.get_mut(&chat::DIRECTOR_COMPOSER) {
                        c.suspend_overlays();
                    }
                    let rt = s.shell.work.slots.get_or_default(&chat::DIRECTOR_RT);
                    rt.prefs_open = false;
                    rt.skills_open = next;
                    tx.instant();
                }
                _ => {
                    let was_open = s.director_mentions_open();
                    s.shell.work.floating.history = false;
                    if let Some(rt) = s.shell.work.slots.get_mut(&chat::DIRECTOR_RT) {
                        rt.skills_open = false;
                        rt.prefs_open = false;
                    }
                    if let Some(c) = s.shell.work.slots.get_mut(&chat::DIRECTOR_COMPOSER) {
                        c.suspend_overlays();
                    }
                    if was_open {
                        s.director_dispatch_mention(MentionsEvent::Close, tx);
                    } else {
                        s.director_dispatch_mention(MentionsEvent::Open(String::new()), tx);
                    }
                }
            },
        );
        if i == 1 && prefs_active && !prefs_open {
            tool = tool.child(
                el().size(5., 5.)
                    .radius(2.5)
                    .fill(c(BLUE))
                    .absolute(21., 4.),
            );
        }
        field = field.child(tool.absolute(8. + i as f32 * 30., bar_y + 1.));
    }

    let shortcut = if cfg!(target_os = "macos") {
        "⌘ + Enter"
    } else {
        "Ctrl + Enter"
    };
    let picker_w = (w - 178.).clamp(96., 212.);
    if configured {
        let model = comp.and_then(|c| c.active_model());
        let model_name = model.map_or("选择模型", |m| m.display_model());
        let picker_open = comp.is_some_and(|c| c.picker_open());
        let mut picker_btn = controls::action(
            "director-model-picker",
            format!("切换模型（当前：{model_name}）"),
            picker_w,
            28.,
            |s: &mut Studio, tx| {
                s.shell.work.floating.history = false;
                if let Some(rt) = s.shell.work.slots.get_mut(&chat::DIRECTOR_RT) {
                    rt.skills_open = false;
                    rt.prefs_open = false;
                }
                if let Some(m) = s.shell.work.slots.get_mut(&chat::DIRECTOR_MENTIONS) {
                    m.close();
                }
                s.director_dispatch_composer(ComposerEvent::TogglePicker, tx);
            },
        )
        .radius(radius::ELEMENT)
        .fill(c(if picker_open { TOOL.active } else { CARD }))
        .border(
            space::HAIR,
            c(if picker_open { EDGE_STRONG } else { EDGE_SOFT }),
        )
        .hover(c(ROW.hover))
        .press(c(ROW.pressed));
        let mark_x = 7.;
        if let Some(m) = model {
            picker_btn = picker_btn
                .child(
                    provider_mark_for_service(s, &m.service_id, &m.model_id, 14.)
                        .absolute(mark_x, 7.),
                )
                .child(
                    caption(model_name, font::CAPTION, font::MEDIUM, INK)
                        .max_w((picker_w - 44.).max(44.))
                        .single_line()
                        .truncate_fade()
                        .absolute(25., 6.),
                );
        } else {
            picker_btn = picker_btn.child(
                caption(model_name, font::CAPTION, font::MEDIUM, INK)
                    .max_w((picker_w - 26.).max(44.))
                    .single_line()
                    .truncate_fade()
                    .absolute(space::XS, 6.),
            );
        }
        picker_btn = picker_btn.child(
            icon(if picker_open { "up" } else { "drop" }, 11., LESS).absolute(picker_w - 16., 8.5),
        );
        field = field.child(
            paida_ui::hint::<Studio>(
                picker_btn,
                "director-model-picker",
                &format!("切换模型（当前：{model_name}）"),
            )
            .absolute(w - 46. - picker_w, bar_y + 1.),
        );
    } else {
        let setup_btn = controls::action(
            "director-model-setup",
            "配置文本模型",
            picker_w.min(118.),
            28.,
            |s: &mut Studio, _| s.open_settings(SettingsSection::TextModels),
        )
        .radius(radius::ELEMENT)
        .fill(c(CARD))
        .border(space::HAIR, c(EDGE_SOFT))
        .hover(c(ROW.hover))
        .center()
        .child(caption("配置模型…", font::CAPTION, font::MEDIUM, BLUE));
        field = field.child(setup_btn.absolute(w - 46. - picker_w.min(118.), bar_y + 1.));
    }

    let ready = chat::send_availability(s);
    let tip = if !configured {
        "请先在设置中配置文本模型".into()
    } else {
        match ready.action {
            SendAction::Stop => "停止当前回复".into(),
            SendAction::OpenConfirm => ready
                .reason
                .unwrap_or_else(|| format!("检查发送范围并确认 · {shortcut}")),
            _ => ready
                .reason
                .unwrap_or_else(|| format!("发送给当前模型 · {shortcut}")),
        }
    };
    let btn = if configured && ready.action == SendAction::Stop {
        controls::action(
            "director-stop",
            tip.clone(),
            30.,
            30.,
            |s: &mut Studio, tx| s.submit_director_chat(tx),
        )
        .fill(c(DANGER_BG))
        .hover_fill(c(ROW.hover))
        .press_fill(c(ROW.pressed))
        .center()
        .radius(15.)
        .child(el().size(9., 9.).radius(2.).fill(c(DANGER)))
    } else {
        let can_send = configured && ready.enabled;
        let control = if can_send {
            controls::action(
                "director-send",
                tip.clone(),
                30.,
                30.,
                |s: &mut Studio, tx| s.submit_director_chat(tx),
            )
            .fill(c(INK))
            .hover_fill(c(EMPHASIS_HOVER))
            .press_fill(c(ROW.pressed))
        } else {
            el().key("director-send")
                .label(tip.clone())
                .role("button")
                .disabled(true)
                .size(30., 30.)
                .fill(c(CARD))
                .border(space::HAIR, c(EDGE_SOFT))
        };
        control.center().radius(15.).child(icon(
            "send",
            16.,
            if can_send { ON_PRIMARY } else { MUTED },
        ))
    };
    let key = if configured && ready.action == SendAction::Stop {
        "director-stop"
    } else {
        "director-send"
    };
    field.child(paida_ui::hint::<Studio>(btn, key, &tip).absolute(w - 38., bar_y))
}

fn is_contained_rel(path: &std::path::Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

fn ref_badge(s: &Studio, node: Option<&crate::canvas::Node>) -> El {
    const SIZE: f32 = 20.;
    let Some(node) = node else {
        return rect(3., 3., SIZE, SIZE, radius::SMALL, DANGER_BG)
            .center()
            .child(icon("warning", 12., WARNING));
    };
    match node.kind {
        Kind::Image => match node.image.as_deref() {
            Some(rel) if is_contained_rel(rel) => {
                super::super::assets::node_thumb(s, &s.session.root, true, node, SIZE, SIZE)
                    .absolute(3., 3.)
            }
            Some(_) => rect(3., 3., SIZE, SIZE, radius::SMALL, WARNING_BG)
                .center()
                .child(icon("warning", 12., WARNING)),
            None => rect(3., 3., SIZE, SIZE, radius::SMALL, CARD)
                .center()
                .child(icon("image", 13., LESS)),
        },
        Kind::Video => match node.roll.main() {
            Some(clip) if is_contained_rel(&clip.file) && !s.missing.contains(&clip.file) => {
                super::super::assets::node_thumb(s, &s.session.root, true, node, SIZE, SIZE)
                    .absolute(3., 3.)
            }
            _ => rect(3., 3., SIZE, SIZE, radius::SMALL, CARD)
                .center()
                .child(icon("video", 13., LESS)),
        },
        Kind::Audio => rect(3., 3., SIZE, SIZE, radius::SMALL, CARD)
            .center()
            .child(icon("wave", 13., TAGS[0])),
        Kind::Text => rect(3., 3., SIZE, SIZE, radius::SMALL, CARD)
            .center()
            .child(icon("text", 13., LESS)),
    }
}

fn reference_strip(s: &Studio, w: f32, chat_mode: bool, images_on: bool) -> (El, f32) {
    let strip_w = (w - 32.).max(120.);
    let gap_x = 6.;
    let mut rows: Vec<(f32, Vec<El>)> = Vec::new();
    let max_row_w = (strip_w - 6.).max(114.);

    for id in s.shell.work.refs.iter().copied() {
        let node = s.board.get(id);
        let title = node.map(|n| n.title.as_str()).unwrap_or("节点已删除");
        let name = trim(title, 6);
        let chip_tip = match node {
            None => "移除失效引用（节点已删除）".to_owned(),
            Some(n) => match n.kind {
                Kind::Audio => format!("移除音频引用 {title}（仅发送文字信息，不附带音频文件）"),
                Kind::Image => match n.image.as_deref() {
                    Some(rel) if !is_contained_rel(rel) => {
                        format!("移除图片引用 {title}（路径不可用）")
                    }
                    None => format!("移除图片引用 {title}（暂无图片）"),
                    Some(_) if chat_mode && images_on => {
                        format!("移除图片引用 {title}（将附带图片）")
                    }
                    Some(_) if chat_mode => format!("移除图片引用 {title}（当前仅发送文字信息）"),
                    Some(_) => format!("移除图片引用 {title}"),
                },
                Kind::Video => match n.roll.main() {
                    Some(clip)
                        if is_contained_rel(&clip.file) && !s.missing.contains(&clip.file) =>
                    {
                        if chat_mode && images_on {
                            format!("移除视频引用 {title}（将附带封面）")
                        } else if chat_mode {
                            format!("移除视频引用 {title}（当前仅发送文字信息）")
                        } else {
                            format!("移除视频引用 {title}")
                        }
                    }
                    Some(_) => format!("移除视频引用 {title}（封面暂不可用）"),
                    None => format!("移除视频引用 {title}（暂无主版本）"),
                },
                Kind::Text => format!("移除引用 {title}"),
            },
        };
        let name_w = name
            .chars()
            .fold(0_f32, |acc, ch| {
                acc + if ch.is_ascii() {
                    font::CAPTION * 0.62
                } else {
                    font::CAPTION * 1.05
                }
            })
            .ceil();
        let chip_w = (27. + name_w + 22.).clamp(68., (max_row_w - 2.).max(68.));
        let key = format!("drop-ref-{id}");
        let chip = controls::action(
            key.clone(),
            chip_tip.clone(),
            chip_w,
            26.,
            move |s: &mut Studio, tx| {
                s.director_dispatch_mention(MentionsEvent::Remove(id), tx);
            },
        )
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .fill(c(PAPER))
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(ref_badge(s, node))
        .child(
            txt(name, font::CAPTION, INK, 27., 5.)
                .max_w((chip_w - 47.).max(16.))
                .single_line()
                .truncate_fade(),
        )
        .child(icon("close", 12., LESS).absolute(chip_w - 17., 7.));
        let item = paida_ui::hint::<Studio>(chip, &key, &chip_tip);

        if let Some((cur_w, cur)) = rows.last_mut()
            && *cur_w + gap_x + chip_w <= max_row_w
        {
            *cur_w += gap_x + chip_w;
            cur.push(item);
        } else {
            rows.push((chip_w, vec![item]));
        }
    }

    if rows.len() == 1 {
        let mut row = rune::row()
            .key("reference-strip")
            .size(strip_w, 26.)
            .gap(gap_x);
        for item in rows.remove(0).1 {
            row = row.child(item);
        }
        return (row, 9.);
    }

    let mut list = rune::col()
        .key("reference-strip")
        .size(strip_w, 28.)
        .gap(space::XXS)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT);
    for (_, items) in rows {
        let mut row = rune::row().size(max_row_w, 26.).gap(gap_x).shrink_by(0.);
        for item in items {
            row = row.child(item);
        }
        list = list.child(row);
    }
    (list, 8.)
}
