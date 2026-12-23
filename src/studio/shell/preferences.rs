//! Unified 3-column Settings modal (`Dialog::settings`).
//! No team/space switcher, account login, wallet, or billing promotions.
//! Switching sections never sends a network request.
use super::super::services::{self, SettingsSection};
use super::*;
use paida_ui::dialog::Dialog;
use rune::{TextStyle, text_input};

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
                    .child(icon("image", 19., BRAND)),
            )
            .child(
                rect(w * 0.65, h * 0.24, w * 0.27, h * 0.59, 5., PAPER)
                    .center()
                    .child(icon("play", 16., SECONDARY)),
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
            if self.gen_ui.preset_menu {
                self.gen_ui.preset_menu = false;
            } else {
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

fn grouped_card(x: f32, y: f32, w: f32, h: f32) -> El {
    rect(x, y, w, h, radius::MENU, PANEL).child(
        box_at(0., 0., w, h)
            .border(space::HAIR, c(EDGE_SOFT))
            .radius(radius::MENU),
    )
}

fn appearance_pane(s: &Studio, x: f32, span: f32, dh: f32) -> El {
    let mut pane = el().child(title("外观", font::TITLE, x, space::XL));
    let cw = (span - space::MD * 2. - 32.) / 3.;
    let mut card = grouped_card(x, 76., span, 204.)
        .child(title("主题模式", font::CONTROL, 16., 16.));
    for (i, (mode, name)) in [
        (Appearance::System, "跟随系统"),
        (Appearance::Day, "白天"),
        (Appearance::Night, "暗夜"),
    ]
    .into_iter()
    .enumerate()
    {
        let selected = s.shell.appearance == mode;
        let thumb = if mode == Appearance::System {
            el().size(cw - 12., 90.)
                .child(miniature(false, cw - 12., 90.))
                .child(
                    box_at((cw - 12.) * 0.5, 0., (cw - 12.) * 0.5, 90.)
                        .clip_rounded(0.)
                        .child(miniature(true, cw - 12., 90.).absolute(-(cw - 12.) * 0.5, 0.)),
                )
        } else {
            miniature(mode == Appearance::Night, cw - 12., 90.)
        };
        let option = controls::action(
            format!("appearance-{}", mode.key()),
            name,
            cw,
            136.,
            move |s: &mut Studio, tx| {
                s.shell.appearance = mode;
                tx.set_color_scheme(appearance::native(mode));
                s.shell.save_device();
            },
        )
        .a11y_selected(selected)
        .radius(radius::MENU)
        .border(
            if selected { 2. } else { 1. },
            c(if selected { BLUE } else { EDGE }),
        )
        .fill(c(if selected { TILE.active } else { TILE.normal }))
        .hover(c(TILE.hover).alpha(0.4))
        .press(c(TILE.pressed))
        .child(thumb.absolute(6., 6.))
        .child(
            center(name, font::BODY, if selected { BLUE } else { INK }, cw, 34.).absolute(0., 96.),
        );
        card = card.child(option.absolute(16. + (cw + space::MD) * i as f32, 48.));
    }
    pane = pane.child(card);
    pane = pane.child(
        grouped_card(x, 298., span, 72.)
            .child(title("媒体像素隔离", font::CONTROL, 16., 16.))
            .child(txt(
                "切换白天或暗夜主题仅改变工作台外壳，不改动素材与回片画面像素。",
                font::CAPTION,
                LESS,
                16.,
                42.,
            )),
    );
    if s.shell.save_error {
        pane = pane.child(txt(
            "偏好未能写入本机，本次窗口仍然生效",
            font::CAPTION,
            WARNING,
            x,
            dh - 44.,
        ));
    }
    pane
}

fn preferences_pane(s: &Studio, x: f32, span: f32) -> El {
    let reduce = s.shell.reduce;
    let card_run = grouped_card(x, 76., span, 92.)
        .child(title("启动与运行", font::CONTROL, 16., 14.))
        .child(border(16., 42., span - 32., space::HAIR))
        .child(caption("启动时恢复项目标签", font::BODY, font::MEDIUM, INK).absolute(16., 52.))
        .child(txt(
            "恢复标签顺序和上次位置，其他项目点开时再加载",
            font::CAPTION,
            LESS,
            16.,
            70.,
        ))
        .child(
            controls::switch(
                "restore-tabs",
                "启动时恢复项目标签",
                [42., 24.],
                !s.shell.skip_restore,
                true,
                |s: &mut Studio, _| {
                    s.shell.skip_restore = !s.shell.skip_restore;
                    s.shell.save_device();
                },
            )
            .absolute(span - 58., 56.),
        );
    let card_motion = grouped_card(x, 184., span, 92.)
        .child(title("动效与交互", font::CONTROL, 16., 14.))
        .child(border(16., 42., span - 32., space::HAIR))
        .child(caption("减少动态效果", font::BODY, font::MEDIUM, INK).absolute(16., 52.))
        .child(txt(
            "面板、菜单和悬停卡片直接切换状态",
            font::CAPTION,
            LESS,
            16.,
            70.,
        ))
        .child(
            controls::switch(
                "reduce-motion",
                "减少动态效果",
                [42., 24.],
                reduce,
                true,
                |s: &mut Studio, _| {
                    s.shell.reduce = !s.shell.reduce;
                    s.shell.save_device();
                },
            )
            .absolute(span - 58., 56.),
        );
    let card_sec = grouped_card(x, 292., span, 86.)
        .child(title("生成与隐私边界", font::CONTROL, 16., 14.))
        .child(txt(
            "所有模型地址、凭据与任务凭据均只保存在当前设备，绝不写入项目 JSON。",
            font::CAPTION,
            LESS,
            16.,
            44.,
        ))
        .child(txt(
            "独立生成页结果先暂存于受控临时目录，仅在点击「添加到画布」时写入项目。",
            font::CAPTION,
            LESS,
            16.,
            62.,
        ));
    el().child(title("创作偏好", font::TITLE, x, space::XL))
        .child(card_run)
        .child(card_motion)
        .child(card_sec)
}

fn mcp_pane(s: &Studio, x: f32, span: f32) -> El {
    let live = s.bridge.inbox.is_some();
    let status = if live { "运行中（仅当前项目）" } else { "未开启" };
    let card = grouped_card(x, 76., span, 142.)
        .child(title("本机 MCP 连接", font::CONTROL, 16., 16.))
        .child(txt(format!("当前状态：{status}"), font::BODY, if live { SUCCESS } else { LESS }, 16., 46.))
        .child(txt(
            "默认只读访问当前打开项目。模型配置、连接测试与凭据管理永不暴露为 MCP 或 HTTP 工具。",
            font::CAPTION,
            LESS,
            16.,
            74.,
        ))
        .child(
            controls::button(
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
            )
            .absolute(16., 98.),
        );
    el().child(title("MCP 本机连接", font::TITLE, x, space::XL)).child(card)
}

fn about_pane(x: f32, span: f32) -> El {
    let card = grouped_card(x, 76., span, 148.)
        .child(mark(30.).absolute(18., 18.))
        .child(title("拍嗒 Paida 桌面工作台", font::SECTION, 58., 20.))
        .child(txt(
            concat!("版本 ", env!("CARGO_PKG_VERSION"), "  ·  单人本地优先 AI 导演工作台"),
            font::CAPTION,
            LESS,
            58.,
            44.,
        ))
        .child(border(16., 74., span - 32., space::HAIR))
        .child(txt(
            "仅接入外部生成服务。拍嗒不包含推理运行时、模型权重或权重下载脚本。",
            font::CAPTION,
            LESS,
            16.,
            90.,
        ))
        .child(txt(
            "个人项目离线可编辑；生成费用与任务执行以所选服务商为准。",
            font::CAPTION,
            LESS,
            16.,
            114.,
        ));
    el().child(title("关于拍嗒", font::TITLE, x, space::XL)).child(card)
}

pub(super) fn view(s: &Studio, w: f32, h: f32, _insets: rune::ChromeInsets) -> El {
    overlay(s, el().size(w, h).fill(c(BG)), w, h)
}

fn overlay(s: &Studio, page: El, w: f32, h: f32) -> El {
    let open = s.shell.preferences;
    let t = s.shell.settings.read(open);
    let frame = Dialog::settings([w, h], t);
    let (dw, dh) = (frame.width, frame.height);
    let rail = if dw < 885. { 164. } else { 196. };
    let search_q = s.gen_ui.settings_search.text.trim().to_ascii_lowercase();

    let mut body = frame
        .surface("settings-dialog", "设置")
        .child(rect(0., 0., rail, dh, 0., PANEL_QUIET))
        .child(title("设置", font::TITLE, space::LG, space::LG))
        .child(
            el().size(rail - 24., 32.)
                .absolute(12., 58.)
                .radius(radius::ELEMENT)
                .fill(c(INPUT))
                .border(space::HAIR, c(EDGE))
                .child(
                    text_input(
                        &s.gen_ui.settings_search,
                        TextStyle::new(font::CAPTION, font::NORMAL),
                    )
                    .key("settings-search")
                    .label("搜索设置")
                    .on_edit(|s: &mut Studio| &mut s.gen_ui.settings_search)
                    .color(c(INK))
                    .placeholder("搜索设置…", c(PLACEHOLDER))
                    .caret(c(BLUE), c(SELECTION))
                    .size(rail - 40., 24.)
                    .absolute(8., 4.),
                ),
        );

    let sections: &[(&str, &[(SettingsSection, &str, &str, &str)])] = &[
        (
            "个人",
            &[
                (SettingsSection::Appearance, "appearance", "外观", "palette"),
                (
                    SettingsSection::Preferences,
                    "preferences",
                    "创作偏好",
                    "sliders",
                ),
            ],
        ),
        (
            "模型与连接",
            &[
                (
                    SettingsSection::Providers,
                    "providers",
                    "模型供应商",
                    "model",
                ),
                (SettingsSection::Mcp, "mcp", "MCP 本机连接", "link"),
            ],
        ),
        (
            "其他",
            &[(SettingsSection::About, "about", "关于拍嗒", "question")],
        ),
    ];

    let mut ny = 104.;
    for (group_name, items) in sections {
        let matched: Vec<_> = items
            .iter()
            .filter(|(_, key, name, _)| {
                search_q.is_empty()
                    || name.to_ascii_lowercase().contains(&search_q)
                    || key.contains(&search_q)
            })
            .collect();
        if matched.is_empty() {
            continue;
        }
        body = body.child(txt(*group_name, font::DETAIL, MUTED, 18., ny));
        ny += 20.;
        for (sec, key_suffix, name, ic) in matched {
            let sec = *sec;
            let active = s.shell.settings_section == sec;
            let btn_key = if sec == SettingsSection::Providers {
                "settings-providers".to_owned()
            } else {
                format!("settings-sec-{key_suffix}")
            };
            body = body.child(
                controls::action(btn_key, *name, rail - 24., 36., move |s: &mut Studio, _| {
                    s.open_settings(sec);
                })
                .a11y_selected(active)
                .radius(radius::ELEMENT)
                .fill(c(if active { ROW.active } else { PANEL_QUIET }))
                .hover_fill(c(ROW.hover))
                .child(icon(ic, 16., if active { BLUE } else { LESS }).absolute(10., 10.))
                .child(
                    caption(
                        *name,
                        font::BODY,
                        if active { font::MEDIUM } else { font::NORMAL },
                        if active { INK } else { LESS },
                    )
                    .absolute(34., 9.),
                )
                .absolute(12., ny),
            );
            ny += 40.;
        }
        ny += 10.;
    }

    // Close button
    body = body.child(
        controls::tool(
            "dismiss-modal",
            "close",
            "关闭设置",
            metrics::HIT,
            metrics::HIT,
            Style::Plain,
            |s: &mut Studio, _| {
                s.shell.preferences = false;
                s.gen_ui.preset_menu = false;
            },
        )
        .absolute(dw - 46., 16.),
    );

    let content_x = rail + space::XL;
    let span = (dw - content_x - space::XL).max(200.);
    let right_pane = match s.shell.settings_section {
        SettingsSection::Appearance => appearance_pane(s, content_x, span, dh),
        SettingsSection::Preferences => preferences_pane(s, content_x, span),
        SettingsSection::Providers => {
            services::providers_pane(s, dw - rail, dh).absolute(rail, 0.)
        }
        SettingsSection::Mcp => mcp_pane(s, content_x, span),
        SettingsSection::About => about_pane(content_x, span),
    };
    body = body.child(right_pane);

    frame.show(page, body, open, |s: &mut Studio| {
        s.shell.preferences = false;
        s.gen_ui.preset_menu = false;
        s.shell.reset_hover()
    })
}
