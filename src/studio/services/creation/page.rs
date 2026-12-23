//! Main layout for the standalone Image/Video generation page.
//! Pure `paida_ui` semantic tokens and self-drawn glyphs; no review fixture assets.
use super::super::{CreateMode, widgets};
use super::{HistoryStatus, history, input, resolve_selection};
use crate::studio::Studio;
use paida_generation::ErrorKind;
use paida_ui::{appearance::Elevation, controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, Tx, el, row};

const GUIDES: &[(&str, &str, CreateMode, usize)] = &[
    (
        "电影感雨夜街景",
        "雨夜霓虹街道，湿地倒影，35mm 电影镜头浅景深，自然颗粒感",
        CreateMode::Image,
        0,
    ),
    (
        "产品静物棚拍",
        "极简磨砂玻璃香氛瓶，柔和侧逆光，浅灰水泥背景，商业质感",
        CreateMode::Image,
        1,
    ),
    (
        "慢推镜头海边黄昏",
        "海面晚霞缓缓推进，微风吹动白色纱帘，电影级平滑运镜",
        CreateMode::Video,
        2,
    ),
    (
        "角色三视图设定",
        "干净纯色背景下的角色正面、侧面、背面一致性造型设定图",
        CreateMode::Image,
        3,
    ),
];

pub(super) fn render(s: &Studio, w: f32, h: f32) -> El {
    let cs = &s.gen_ui.creation;
    let top_bar = metrics::TITLE_BAR;
    let rail_w = if cs.sidebar_open { 236. } else { 60. };
    let area_x = rail_w;
    let area_w = (w - rail_w).max(400.);
    let dock_h = if cs.expanded_input { 268. } else { 158. };
    let content_h = (h - top_bar - dock_h - 32.).max(140.);

    let mut page = el()
        .key("creation-page")
        .size(w, h)
        .fill(c(BG))
        .child(history::render(s, rail_w, h, top_bar));

    // Viewport-clipped middle region so expanded cards never bleed under strip/header buttons!
    let mut viewport = el()
        .key("creation-viewport")
        .size(area_w, content_h)
        .absolute(area_x, top_bar)
        .clip_rounded(0.);

    // Top sub-bar inside viewport: mode toggle + provider shortcut
    let header = row()
        .size(area_w - 40., 36.)
        .absolute(20., 12.)
        .gap(8.)
        .items_center()
        .child(widgets::small_chip(
            "create-tab-image",
            "图片生成",
            88.,
            30.,
            cs.mode == CreateMode::Image,
            |s| s.gen_ui.creation.set_mode(CreateMode::Image),
        ))
        .child(widgets::small_chip(
            "create-tab-video",
            "视频生成",
            88.,
            30.,
            cs.mode == CreateMode::Video,
            |s| s.gen_ui.creation.set_mode(CreateMode::Video),
        ))
        .child(widgets::small_chip(
            "create-settings-btn",
            "模型设置",
            88.,
            30.,
            false,
            |s| s.open_settings(super::super::SettingsSection::Providers),
        ));
    viewport = viewport.child(header);

    // Status / error banners
    let mut cy = 60.;
    if let Some(note) = &cs.handoff_note {
        viewport = viewport.child(banner(note, SUCCESS, SUCCESS_BG, area_w - 48.).absolute(24., cy));
        cy += 34.;
    }
    if let Some(err) = &cs.error {
        let fg = if cs.error_kind == Some(ErrorKind::Rejected) {
            WARNING
        } else {
            DANGER
        };
        let bg = if cs.error_kind == Some(ErrorKind::Rejected) {
            WARNING_BG
        } else {
            DANGER_BG
        };
        viewport = viewport.child(banner(err, fg, bg, area_w - 48.).absolute(24., cy));
        cy += 34.;
    }

    // Active job progress card
    if let Some(job) = &cs.active_job {
        let cw = (area_w - 64.).min(720.);
        let cx = (area_w - cw) * 0.5;
        let prog = job
            .percent
            .map(|p| format!(" {p}%"))
            .unwrap_or_default();
        viewport = viewport.child(
            el().key("create-active-job")
                .size(cw, 74.)
                .absolute(cx, cy + 8.)
                .radius(radius::TILE)
                .fill(c(PANEL))
                .border(space::HAIR, c(BLUE))
                .child(widgets::status_dot(9., BLUE).absolute(18., 22.))
                .child(
                    caption(
                        format!("{}{}", job.stage, prog),
                        font::CONTROL,
                        font::MEDIUM,
                        INK,
                    )
                    .absolute(36., 14.),
                )
                .child(
                    label(&job.prompt, font::CAPTION, LESS)
                        .size(cw - 148., 20.)
                        .absolute(36., 42.)
                        .truncate(),
                )
                .child(
                    widgets::secondary("create-stop-job", "停止接收", 92., 32., |s, _| {
                        s.stop_creation_job();
                    })
                    .absolute(cw - 108., 21.),
                ),
        );
        cy += 92.;
    }

    // Show results if any, else show empty-state guide cards with external paging arrows
    if !cs.history.is_empty() {
        let cw = (area_w - 64.).min(720.);
        let cx = (area_w - cw) * 0.5;
        for entry in cs.history.iter().take(4) {
            if cy + 86. > content_h - 6. {
                break;
            }
            let eid = entry.id;
            let badge_fg = match entry.status {
                HistoryStatus::Succeeded => SUCCESS,
                HistoryStatus::Failed => DANGER,
                HistoryStatus::Cancelled => WARNING,
            };
            let badge_bg = match entry.status {
                HistoryStatus::Succeeded => SUCCESS_BG,
                HistoryStatus::Failed => DANGER_BG,
                HistoryStatus::Cancelled => WARNING_BG,
            };
            let status_txt = match entry.status {
                HistoryStatus::Succeeded => "已生成 · 暂存临时目录",
                HistoryStatus::Failed if entry.error_kind == Some(ErrorKind::Rejected) => {
                    "请求被拒绝 · 可重试"
                }
                HistoryStatus::Failed => "状态不明 · 请核对勿重发",
                HistoryStatus::Cancelled => "已停止等待",
            };
            let mut row_card = el()
                .key(format!("create-result-{eid}"))
                .size(cw, 78.)
                .absolute(cx, cy + 4.)
                .radius(radius::TILE)
                .fill(c(PANEL))
                .border(space::HAIR, c(EDGE))
                .child(
                    el().size(48., 48.)
                        .absolute(14., 15.)
                        .radius(radius::CONTROL)
                        .fill(c(CARD))
                        .center()
                        .child(icon(
                            if entry.mode == CreateMode::Video {
                                "video"
                            } else {
                                "image"
                            },
                            20.,
                            BLUE,
                        )),
                )
                .child(
                    caption(&entry.prompt, font::BODY, font::MEDIUM, INK)
                        .size(cw - 210., 20.)
                        .absolute(74., 15.)
                        .truncate(),
                )
                .child(
                    row()
                        .size(cw - 224., 22.)
                        .absolute(74., 41.)
                        .gap(8.)
                        .items_center()
                        .child(widgets::badge_chip(status_txt, badge_fg, badge_bg))
                        .child(match &entry.status {
                            HistoryStatus::Succeeded if entry.byte_len > 0 => {
                                let kb = (entry.byte_len as f32 / 1024.).max(0.1);
                                label(
                                    format!("{kb:.1} KiB · {}", entry.extension.to_ascii_uppercase()),
                                    font::DETAIL,
                                    LESS,
                                )
                                .max_w((cw - 360.).max(80.))
                                .single_line()
                                .truncate()
                            }
                            _ => label(entry.error.clone().unwrap_or_default(), font::DETAIL, LESS)
                                .max_w((cw - 360.).max(80.))
                                .single_line()
                                .truncate(),
                        }),
                );
            if entry.status == HistoryStatus::Succeeded {
                let already = entry.handed_off_node.is_some();
                row_card = row_card.child(
                    widgets::primary(
                        &format!("create-to-canvas-{eid}"),
                        if already { "再次添加" } else { "添加到画布" },
                        "plus",
                        126.,
                        move |s, _| s.send_creation_to_canvas(eid),
                    )
                    .absolute(cw - 140., 20.),
                );
            }
            viewport = viewport.child(row_card);
            cy += 88.;
        }
    } else if cs.active_job.is_none() {
        let title_y = (content_h * 0.24).clamp(64., 150.);
        viewport = viewport.child(
            center(
                "你好，想创作什么？",
                font::PAGE,
                INK,
                area_w,
                38.,
            )
            .absolute(0., title_y),
        );
        let cards_w = (area_w - 132.).clamp(420., 760.);
        let cards_x = (area_w - cards_w) * 0.5;
        let card_gap = 14.;
        let cw = (cards_w - card_gap * 2.) / 3.;
        let ch = (content_h - title_y - 68.).clamp(82., 136.);
        let cards_y = title_y + 54.;
        for i in 0..3 {
            let idx = (cs.guide_offset + i) % GUIDES.len();
            let (headline, sample_prompt, mode, color_idx) = GUIDES[idx];
            let tint = TAGS[color_idx % TAGS.len()];
            viewport = viewport.child(
                el().key(format!("create-guide-{i}"))
                    .label(headline)
                    .button_role()
                    .size(cw, ch)
                    .absolute(cards_x + i as f32 * (cw + card_gap), cards_y)
                    .radius(radius::TILE)
                    .clip_rounded(radius::TILE)
                    .fill(c(HOME_CARD))
                    .border(space::HAIR, c(EDGE_SOFT))
                    .hover(c(HOVER))
                    .cursor(Cursor::Pointer)
                    .child(
                        el().size(cw, ch * 0.42)
                            .absolute(0., ch * 0.58)
                            .radius(radius::TILE)
                            .fill(c(tint).alpha(0.18)),
                    )
                    .child(
                        caption(headline, font::CONTROL, font::BOLD, INK)
                            .size(cw - 24., 22.)
                            .absolute(14., 14.)
                            .truncate(),
                    )
                    .child(
                        label(sample_prompt, font::CAPTION, LESS)
                            .size(cw - 28., (ch - 74.).max(20.))
                            .max_w(cw - 28.)
                            .wrap()
                            .absolute(14., 40.),
                    )
                    .child(
                        widgets::badge_chip("试一试", INK, PAPER).absolute(14., ch - 30.),
                    )
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.gen_ui.creation.set_mode(mode);
                        s.gen_ui.creation.prompt = rune::TextEdit::new(sample_prompt);
                        tx.instant();
                    }),
            );
        }
        // Tweak 8: prev/next arrows positioned outside the card group
        viewport = viewport
            .child(
                widgets::icon_btn("guide-prev", "left", "上一组灵感", false, |s, _| {
                    let len = GUIDES.len();
                    s.gen_ui.creation.guide_offset =
                        (s.gen_ui.creation.guide_offset + len - 1) % len;
                })
                .absolute((cards_x - 42.).max(6.), cards_y + ch * 0.5 - 16.),
            )
            .child(
                widgets::icon_btn("guide-next", "right", "下一组灵感", false, |s, _| {
                    let len = GUIDES.len();
                    s.gen_ui.creation.guide_offset =
                        (s.gen_ui.creation.guide_offset + 1) % len;
                })
                .absolute((cards_x + cards_w + 10.).min(area_w - 38.), cards_y + ch * 0.5 - 16.),
            );
    }

    page = page
        .child(viewport)
        .child(input::dock(s, area_x, area_w, h));

    if cs.confirm_open {
        page = page.child(confirm_modal(s, w, h));
    }
    page
}

fn banner(text: &str, fg: Swatch, bg: Swatch, w: f32) -> El {
    row()
        .size(w, 28.)
        .radius(radius::ELEMENT)
        .fill(c(bg))
        .px(10.)
        .gap(6.)
        .items_center()
        .child(icon("warning", 14., fg))
        .child(label(text, font::CAPTION, fg).truncate().size(w - 38., 18.))
}

fn confirm_modal(s: &Studio, w: f32, h: f32) -> El {
    let cs = &s.gen_ui.creation;
    let (svc_name, model_id) = resolve_selection(s)
        .map(|(p, m)| (p.name.clone(), m.id))
        .unwrap_or_else(|| ("未配置".into(), "未知".into()));
    let mw = 520_f32.min(w - 40.);
    let mh = 320_f32.min(h - 40.);
    let details = format!(
        "服务：{svc_name}  ·  模型：{model_id}\n能力：{}  ·  参考图：{} 张  ·  画幅：{}\n{}\n\n费用由外部服务商决定；超时、断网或服务异常不会自动重发。",
        cs.params.capability.label(),
        cs.refs.len(),
        cs.params.aspect_ratio.as_deref().unwrap_or("默认"),
        if cs.mode == CreateMode::Video {
            format!("时长：{} 秒", cs.params.seconds.unwrap_or(5))
        } else {
            format!("数量：{} 张", cs.params.count)
        }
    );
    let dialog = el()
        .key("create-confirm-dialog")
        .role("dialog")
        .label("确认发送生成请求")
        .size(mw, mh)
        .radius(radius::WINDOW)
        .fill(c(SURF))
        .border(space::HAIR, c(OUTLINE))
        .elevation(WINDOW_SHADOW)
        .child(title("确认发送生成请求", font::TITLE, 24., 22.))
        .child(
            widgets::icon_btn("create-confirm-close", "close", "取消", false, |s, _| {
                s.gen_ui.creation.confirm_open = false;
            })
            .absolute(mw - 48., 16.),
        )
        .child(
            label(&cs.prompt.text, font::BODY, INK)
                .size(mw - 48., 44.)
                .absolute(24., 62.)
                .truncate(),
        )
        .child(
            label(details, font::CAPTION, LESS)
                .size(mw - 48., 112.)
                .absolute(24., 118.),
        )
        .child(
            widgets::secondary("create-confirm-cancel", "返回修改", 104., 36., |s, _| {
                s.gen_ui.creation.confirm_open = false;
            })
            .absolute(24., mh - 56.),
        )
        .child(
            widgets::primary("create-confirm-send", "确认发送", "send", 132., |s, tx| {
                s.confirm_creation_submit(tx);
            })
            .absolute(mw - 156., mh - 56.),
        );
    el().size(w, h)
        .absolute(0., 0.)
        .fill(c(SCRIM).alpha(0.55))
        .center()
        .child(dialog)
}
