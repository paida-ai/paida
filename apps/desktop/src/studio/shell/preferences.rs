//! Full-window Settings view switch (replaces the former modal overlay).
//! Follows Reference Screenshot 1 proportions: left `NAV` sidebar with back button,
//! search bar, and clean grouped single-user navigation; right `BG` area with centered
//! header + subtitle + hairline divider + rounded `PANEL` cards.
//! Switching sections never sends a network request.
use super::super::services::{self, SettingsSection};
use super::*;
use paida_generation::ProviderKind;
use rune::{TextStyle, col, row, text_input};

fn miniature(dark: bool, w: f32, h: f32) -> El {
    appearance::render(dark, || {
        let rail = w * 0.23;
        let mut page = el()
            .size(w, h)
            .clip_rounded(radius::ELEMENT)
            .radius(radius::ELEMENT)
            .fill(c(CANVAS))
            .child(rect(0., 0., w, 16., 0., STRIP))
            .child(rect(0., 16., rail, h - 16., 0., PANEL_QUIET))
            .child(rect(rail, h * 0.5, w - rail, 1., 0., WIRE))
            .child(rect(rail + 8., 4., w * 0.47, 12., 3., CANVAS))
            .child(
                rect(w * 0.31, h * 0.31, w * 0.22, h * 0.47, 5., ACCENT_SOFT)
                    .center()
                    .child(icon("image", 18., BRAND)),
            )
            .child(
                rect(w * 0.65, h * 0.24, w * 0.27, h * 0.59, 5., PAPER)
                    .center()
                    .child(icon("play", 15., SECONDARY)),
            );
        for i in 0..3 {
            page = page
                .child(rect(8. + i as f32 * 6., 7., 3., 3., 1.5, MUTED))
                .child(rect(
                    6.,
                    26. + i as f32 * 10.,
                    rail - 12.,
                    4.,
                    2.,
                    if i == 0 { BLUE } else { EDGE_STRONG },
                ));
        }
        page
    })
}

impl Studio {
    pub(super) fn preferences_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if key.key == Key::Escape {
            if !self.close_settings_transient() {
                self.shell.preferences = false;
                self.shell.reset_hover();
            }
            tx.instant();
            return true;
        }
        if tx
            .focused()
            .is_some_and(|k| k.starts_with("cfg-") || k.ends_with("-search"))
        {
            return false;
        }
        !matches!(key.key, Key::Tab | Key::Enter)
    }
}

fn section_card(w: f32) -> El {
    col()
        .w(w)
        .shrink_by(0.)
        .radius(radius::PANEL)
        .fill(c(PANEL))
        .border(space::HAIR, c(EDGE_SOFT))
        .padding(20.)
        .gap(14.)
}

fn card_divider(w: f32) -> El {
    el().size(w, space::HAIR).shrink_by(0.).fill(c(HAIRLINE))
}

fn page_shell(w: f32, h: f32, heading: &str, subtitle: &str, body: El) -> El {
    let top_y = if cfg!(target_os = "macos") { 50. } else { 22. };
    let cw = (w - 72.).clamp(480., 920.).min((w - 24.).max(320.));
    let cx = (w - cw) * 0.5;
    let divider_y = top_y + 78.;
    let body_y = divider_y + 20.;
    let body_h = (h - body_y - 20.).max(180.);

    el().key(format!("settings-page-{heading}"))
        .size(w, h)
        .child(caption(heading, 26., font::BOLD, INK).absolute(cx, top_y))
        .child(
            label(subtitle, font::BODY, LESS)
                .size(cw, 20.)
                .truncate()
                .absolute(cx, top_y + 40.),
        )
        .child(el().size(cw, space::HAIR).fill(c(EDGE_SOFT)).absolute(cx, divider_y))
        .child(
            col()
                .key(format!("settings-scroll-{heading}"))
                .size(cw, body_h)
                .absolute(cx, body_y)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .clip_rounded(0.)
                .gap(16.)
                .child(body),
        )
}

fn appearance_pane(s: &Studio, w: f32, h: f32) -> El {
    let cw = (w - 72.).clamp(480., 920.).min((w - 24.).max(320.));
    let inner = (cw - 40.).max(200.);
    let tile_w = ((inner - 24.) / 3.).max(100.);
    let thumb_h = (tile_w * 0.58).clamp(72., 116.);
    let card_h = thumb_h + 44.;

    let mut tiles = row().w(inner).shrink_by(0.).gap(12.);
    for (mode, name) in [
        (Appearance::System, "跟随系统"),
        (Appearance::Day, "白天"),
        (Appearance::Night, "暗夜"),
    ] {
        let selected = s.shell.appearance == mode;
        let thumb_w = tile_w - 12.;
        let thumb = if mode == Appearance::System {
            el().size(thumb_w, thumb_h)
                .child(miniature(false, thumb_w, thumb_h))
                .child(
                    box_at(thumb_w * 0.5, 0., thumb_w * 0.5, thumb_h)
                        .clip_rounded(0.)
                        .child(miniature(true, thumb_w, thumb_h).absolute(-thumb_w * 0.5, 0.)),
                )
        } else {
            miniature(mode == Appearance::Night, thumb_w, thumb_h)
        };
        let option = controls::action(
            format!("appearance-{}", mode.key()),
            name,
            tile_w,
            card_h,
            move |s: &mut Studio, tx| {
                s.shell.appearance = mode;
                tx.set_color_scheme(appearance::native(mode));
                s.shell.save_device();
            },
        )
        .a11y_selected(selected)
        .radius(radius::MENU)
        .border(
            if selected { 1.5 } else { space::HAIR },
            c(if selected { BLUE } else { EDGE_SOFT }),
        )
        .fill(c(if selected { CARD } else { PANEL }))
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(thumb.absolute(6., 6.))
        .child(
            center(
                name,
                font::BODY,
                if selected { BLUE } else { INK },
                tile_w,
                32.,
            )
            .absolute(0., thumb_h + 9.),
        );
        tiles = tiles.child(option);
    }

    let mut content = col().w(cw).shrink_by(0.).gap(16.).child(
        section_card(cw)
            .child(caption("主题模式", font::CONTROL, font::BOLD, INK))
            .child(tiles),
    );
    content = content.child(
        section_card(cw)
            .child(caption("媒体像素隔离", font::CONTROL, font::BOLD, INK))
            .child(label(
                "切换白天或暗夜主题仅改变工作台外壳，不改动素材与回片画面像素。",
                font::CAPTION,
                LESS,
            )),
    );
    if s.shell.save_error {
        content = content.child(label(
            "偏好未能写入本机，本次窗口仍然生效",
            font::CAPTION,
            WARNING,
        ));
    }
    page_shell(
        w,
        h,
        "外观",
        "调整工作台日夜外观与视觉对比，素材像素始终保持原色。",
        content,
    )
}

fn switch_row(
    key: &'static str,
    title_text: &'static str,
    desc_text: &'static str,
    w: f32,
    on: bool,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    row()
        .w(w)
        .shrink_by(0.)
        .items_center()
        .gap(16.)
        .child(
            col()
                .w((w - 58.).max(120.))
                .shrink_by(0.)
                .gap(4.)
                .child(caption(title_text, font::BODY, font::MEDIUM, INK))
                .child(label(desc_text, font::CAPTION, LESS)),
        )
        .child(el().grow(1.))
        .child(controls::switch(key, title_text, [42., 24.], on, true, act))
}

fn preferences_pane(s: &Studio, w: f32, h: f32) -> El {
    let cw = (w - 72.).clamp(480., 920.).min((w - 24.).max(320.));
    let inner = (cw - 40.).max(200.);
    let content = col()
        .w(cw)
        .shrink_by(0.)
        .gap(16.)
        .child(
            section_card(cw)
                .child(caption("工作区与动效", font::CONTROL, font::BOLD, INK))
                .child(card_divider(inner))
                .child(switch_row(
                    "restore-tabs",
                    "启动时恢复项目标签",
                    "恢复标签顺序和上次位置，其他项目点开时再加载",
                    inner,
                    !s.shell.skip_restore,
                    |s: &mut Studio, _| {
                        s.shell.skip_restore = !s.shell.skip_restore;
                        s.shell.save_device();
                    },
                ))
                .child(card_divider(inner))
                .child(switch_row(
                    "reduce-motion",
                    "减少动态效果",
                    "面板、菜单和悬停卡片直接切换状态",
                    inner,
                    s.shell.reduce,
                    |s: &mut Studio, _| {
                        s.shell.reduce = !s.shell.reduce;
                        s.shell.save_device();
                    },
                )),
        )
        .child(
            section_card(cw)
                .child(caption("生成与隐私边界", font::CONTROL, font::BOLD, INK))
                .child(card_divider(inner))
                .child(label(
                    "所有模型地址、凭据与任务凭据仅保存在当前设备，绝不写入项目 JSON。",
                    font::CAPTION,
                    LESS,
                ))
                .child(label(
                    "独立生成页结果先暂存于受控临时目录，仅在点击「添加到画布」时写入项目。",
                    font::CAPTION,
                    LESS,
                )),
        );
    page_shell(
        w,
        h,
        "创作偏好",
        "管理启动恢复、动效强度与本机隐私边界。",
        content,
    )
}

fn mcp_pane(s: &Studio, w: f32, h: f32) -> El {
    let cw = (w - 72.).clamp(480., 920.).min((w - 24.).max(320.));
    let inner = (cw - 40.).max(200.);
    let live = s.bridge.inbox.is_some();
    let status = if live { "运行中（仅当前项目）" } else { "未开启" };
    let content = section_card(cw)
        .child(
            row()
                .w(inner)
                .shrink_by(0.)
                .gap(8.)
                .items_center()
                .child(el().size(8., 8.).radius(4.).fill(c(if live { SUCCESS } else { WARNING })))
                .child(caption(
                    format!("当前状态：{status}"),
                    font::BODY,
                    font::MEDIUM,
                    INK,
                )),
        )
        .child(card_divider(inner))
        .child(label(
            "默认只读访问当前打开项目。模型配置、连接测试与凭据管理永不暴露为 MCP 或 HTTP 工具。",
            font::CAPTION,
            LESS,
        ))
        .child(controls::button(
            "settings-mcp-toggle",
            if live { "关闭本机连接" } else { "前往画布开启 MCP" },
            156.,
            34.,
            false,
            true,
            move |s: &mut Studio, _| {
                if live {
                    s.toggle_bridge();
                } else {
                    s.shell.preferences = false;
                    s.bridge.menu = true;
                }
            },
        ));
    page_shell(
        w,
        h,
        "MCP 本机连接",
        "管理外部工具对当前打开项目的受控本机访问。",
        content,
    )
}

fn about_pane(w: f32, h: f32) -> El {
    let cw = (w - 72.).clamp(480., 920.).min((w - 24.).max(320.));
    let inner = (cw - 40.).max(200.);
    let content = section_card(cw)
        .child(
            row()
                .w(inner)
                .shrink_by(0.)
                .gap(12.)
                .items_center()
                .child(mark(32.))
                .child(
                    col()
                        .shrink_by(0.)
                        .gap(3.)
                        .child(caption("拍嗒 Paida 桌面工作台", font::SECTION, font::BOLD, INK))
                        .child(label(
                            concat!("版本 ", env!("CARGO_PKG_VERSION"), "  ·  单人本地优先 AI 导演工作台"),
                            font::CAPTION,
                            LESS,
                        )),
                ),
        )
        .child(card_divider(inner))
        .child(label(
            "仅接入外部生成服务。拍嗒不包含推理运行时、模型权重或权重下载脚本。",
            font::CAPTION,
            LESS,
        ))
        .child(label(
            "个人项目离线可编辑；生成费用与任务执行以所选服务商为准。",
            font::CAPTION,
            LESS,
        ));
    page_shell(
        w,
        h,
        "关于拍嗒",
        "软件版本信息与外部服务架构说明。",
        content,
    )
}

pub(super) fn view(s: &Studio, w: f32, h: f32, _insets: rune::ChromeInsets) -> El {
    let rail = if w < 960. { 196. } else { 236. };
    let top_y = if cfg!(target_os = "macos") { 52. } else { 18. };
    let item_w = rail - 28.;
    let search_q = s.gen_ui.settings_search.text.trim().to_ascii_lowercase();

    let mut sidebar = el()
        .key("settings-sidebar")
        .size(rail, h)
        .fill(c(NAV))
        .child(
            controls::action(
                "settings-back",
                "返回工作区",
                item_w,
                34.,
                |s: &mut Studio, tx| {
                    s.leave_settings(tx);
                },
            )
            .radius(radius::ELEMENT)
            .fill(c(CARD))
            .hover_fill(c(ROW.hover))
            .press_fill(c(ROW.pressed))
            .child(
                row()
                    .size(item_w, 34.)
                    .px(10.)
                    .gap(8.)
                    .items_center()
                    .child(icon("back", 15., LESS))
                    .child(caption("返回工作区", font::BODY, font::MEDIUM, INK)),
            )
            .absolute(14., top_y),
        )
        .child(
            row()
                .size(item_w, 34.)
                .absolute(14., top_y + 44.)
                .px(10.)
                .gap(6.)
                .items_center()
                .radius(radius::ELEMENT)
                .fill(c(INPUT))
                .border(
                    space::HAIR,
                    c(if s.gen_ui.settings_search.focused {
                        FIELD.focus
                    } else {
                        EDGE
                    }),
                )
                .child(icon("search", 15., MUTED))
                .child(
                    text_input(
                        &s.gen_ui.settings_search,
                        TextStyle::new(font::BODY, font::NORMAL),
                    )
                    .key("settings-search")
                    .label("搜索设置")
                    .on_edit(|s: &mut Studio| &mut s.gen_ui.settings_search)
                    .single_line()
                    .color(c(INK))
                    .placeholder("搜索设置", c(PLACEHOLDER))
                    .caret(c(BLUE), c(SELECTION))
                    .size((item_w - 42.).max(40.), 16.),
                ),
        );

    let sections: &[(&str, &[(SettingsSection, &str, &str, &str, &str)])] = &[
        (
            "基础设置",
            &[
                (
                    SettingsSection::Preferences,
                    "preferences",
                    "创作偏好",
                    "sliders",
                    "preferences 偏好 启动 动效 隐私",
                ),
                (
                    SettingsSection::Appearance,
                    "appearance",
                    "外观",
                    "palette",
                    "appearance 外观 主题 白天 暗夜",
                ),
            ],
        ),
        (
            "模型与连接",
            &[
                (
                    SettingsSection::TextModels,
                    "text-models",
                    "文本模型",
                    "bubble",
                    "text llm chat 模型 对话 语言 导演",
                ),
                (
                    SettingsSection::MediaModels,
                    "media-models",
                    "媒体模型",
                    "model",
                    "media image video audio comfyui tela plugin 模型 媒体 图片 视频 音频 生成 插件",
                ),
                (
                    SettingsSection::Mcp,
                    "mcp",
                    "MCP 本机连接",
                    "link",
                    "mcp 连接 工具",
                ),
            ],
        ),
        (
            "其他",
            &[(
                SettingsSection::About,
                "about",
                "关于拍嗒",
                "question",
                "about 关于 版本",
            )],
        ),
    ];

    let mut ny = top_y + 94.;
    for (group_name, items) in sections {
        let matched: Vec<_> = items
            .iter()
            .filter(|(_, key, name, _, aliases)| {
                search_q.is_empty()
                    || name.to_ascii_lowercase().contains(&search_q)
                    || key.contains(&search_q)
                    || aliases.contains(&search_q)
            })
            .collect();
        if matched.is_empty() {
            continue;
        }
        sidebar = sidebar.child(txt(*group_name, font::DETAIL, MUTED, 22., ny));
        ny += 20.;
        for (sec, key_suffix, name, ic, _) in matched {
            let sec = *sec;
            let active = s.shell.settings_section == sec;
            let btn_key = match sec {
                SettingsSection::TextModels => "settings-text-models".to_owned(),
                SettingsSection::MediaModels => "settings-media-models".to_owned(),
                _ => format!("settings-sec-{key_suffix}"),
            };
            sidebar = sidebar.child(
                controls::action(btn_key, *name, item_w, 36., move |s: &mut Studio, tx| {
                    s.switch_settings_section(sec, tx);
                })
                .a11y_selected(active)
                .radius(radius::ELEMENT)
                .fill(c(if active { RAIL_ACTIVE } else { NAV }))
                .hover_fill(c(if active { RAIL_ACTIVE } else { HOVER_SOFT }))
                .child(
                    row()
                        .size(item_w, 36.)
                        .px(10.)
                        .gap(8.)
                        .items_center()
                        .child(icon(ic, 16., if active { INK } else { LESS }))
                        .child(caption(
                            *name,
                            font::BODY,
                            if active { font::MEDIUM } else { font::NORMAL },
                            if active { INK } else { SECONDARY },
                        )),
                )
                .absolute(14., ny),
            );
            ny += 40.;
        }
        ny += 10.;
    }

    let rw = (w - rail).max(320.);
    let main = match s.shell.settings_section {
        SettingsSection::Appearance => appearance_pane(s, rw, h),
        SettingsSection::Preferences => preferences_pane(s, rw, h),
        SettingsSection::TextModels => services::providers_pane(s, ProviderKind::Text, rw, h),
        SettingsSection::MediaModels => services::providers_pane(s, ProviderKind::Media, rw, h),
        SettingsSection::Mcp => mcp_pane(s, rw, h),
        SettingsSection::About => about_pane(rw, h),
    };

    let mut page = el()
        .key("settings-view")
        .key_layer(Studio::preferences_key)
        .size(w, h)
        .fill(c(BG))
        .child(sidebar)
        .child(border(rail, 0., 1., h))
        .child(main.absolute(rail, 0.));
    for ov in services::settings_popover_overlays(s, w, h) {
        page = page.child(ov);
    }
    if let Some(modal) = services::settings_modal_overlay(s, w, h) {
        page = page.child(modal);
    }
    page
}
