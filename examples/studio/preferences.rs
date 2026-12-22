//! One settings shell. The provider editor gets its own scrollable third column.
use super::*;

const SECTIONS: [(usize, &str, &str); 5] = [
    (2, "sliders", "创作偏好"),
    (4, "palette", "外观"),
    (0, "cube", "模型供应商"),
    (1, "lock", "MCP 权限"),
    (3, "question", "关于拍嗒"),
];
pub fn show(s: &Desk, mut page: El, w: f32, h: f32) -> El {
    let choice = if let Dialog::Settings(k) = s.dialog {
        Some(k)
    } else {
        None
    };
    let open = choice.is_some();
    let k = choice.unwrap_or(s.motion.last_settings);
    let t = s.motion.settings.read(open);
    let ww = (w - if w < 1000. { 32. } else { 84. }).min(1192.);
    let hh = (h - if h < 695. { 38. } else { 102. }).min(788.);
    let x = (w - ww) / 2.;
    let y = (h - hh) / 2. + (1. - t) * 13.;
    let side = if ww < 968. { 165. } else { 202. };
    let content = match k {
        0 => provider_form::view(s, ww - side, hh),
        4 => appearance_pane(s, ww - side, hh),
        3 => about(ww - side),
        _ => controls(s, ww - side, hh, k),
    };
    let mut window = rect(x, y, ww, hh, radius::WINDOW, SURF)
        .key("app-popup")
        .role("dialog")
        .label("偏好设置")
        .elevation(WINDOW_SHADOW)
        .clip_rounded(radius::WINDOW)
        .child(sections(s, k, side, hh))
        .child(content.absolute(side, 0.))
        .child(
            tool(
                "dismiss-modal",
                "close",
                "关闭设置",
                metrics::HIT,
                metrics::HIT,
                |s| s.dismiss(),
            )
            .absolute(ww - space::MD - metrics::HIT, space::MD),
        )
        .child(
            box_at(0., 0., ww, hh)
                .border(space::HAIR, c(OUTLINE))
                .radius(radius::WINDOW),
        )
        .layer_opacity(t)
        .scale(0.983 + 0.017 * t);
    window = if open {
        window.modal(true, |s: &mut Desk| s.dismiss())
    } else {
        window.inert()
    };
    page = page.child(box_at(0., 0., w, h).fill(c(SCRIM).alpha(appearance::dim(0.62, 0.29) * t)));
    page.child(window)
}
fn sections(s: &Desk, k: usize, w: f32, h: f32) -> El {
    let mut panel = rect(0., 0., w, h, 0., PANEL_QUIET)
        .child(title("设置", font::SECTION, space::LG, space::LG))
        .child(
            search(
                "pref-search",
                "搜索设置",
                &s.providers.settings_search,
                |s| &mut s.providers.settings_search,
                w - space::XL,
            )
            .absolute(space::SM, 63.),
        )
        .child(border(w - 1., 0., 1., h));
    let q = s.providers.settings_search.text.trim().to_lowercase();
    let mut y = 121.;
    let mut seen = false;
    for (start, end, section) in [(0, 2, "个人"), (2, 4, "模型与连接"), (4, 5, "其他")] {
        let mut head = false;
        for &(num, ic, title) in &SECTIONS[start..end] {
            if !q.is_empty()
                && !title.to_lowercase().contains(&q)
                && !section.contains(&q)
                && !(num == 4
                    && ["主题", "暗夜", "白天", "颜色", "动画", "跟随系统"]
                        .iter()
                        .any(|word| word.contains(&q)))
            {
                continue;
            }
            if !head {
                panel = panel.child(txt(section, font::CAPTION, MUTED, space::LG, y));
                y += 29.;
                head = true;
            }
            seen = true;
            let active = k == num;
            let row = hit(
                format!("pref-section-{num}"),
                title,
                w - 24.,
                metrics::ROW,
                move |s| {
                    s.providers.sheet = None;
                    s.dialog = Dialog::Settings(num);
                },
            )
            .role("tab")
            .a11y_selected(active)
            .fill(if active {
                c(ROW.active)
            } else {
                Color::TRANSPARENT
            })
            .hover(c(ROW.hover))
            .radius(radius::ELEMENT)
            .child(
                icon(ic, metrics::TOOL_ICON, if active { INK } else { LESS })
                    .absolute(space::XS, 9.),
            )
            .child(
                caption(
                    title,
                    font::BODY,
                    if active { font::BOLD } else { font::NORMAL },
                    if active { INK } else { SECONDARY },
                )
                .absolute(35., 9.),
            )
            .absolute(space::SM, y);
            panel = panel.child(row);
            y += 41.;
        }
        if head {
            y += 17.;
        }
    }
    if !seen {
        panel = panel.child(center("没有符合的设置", font::CAPTION, MUTED, w, 30.).absolute(0., y));
    }
    panel
}
pub fn search(
    key: &'static str,
    placeholder: &'static str,
    value: &TextEdit,
    get: fn(&mut Desk) -> &mut TextEdit,
    w: f32,
) -> El {
    let mut field = rect(0., 0., w, 34., radius::ELEMENT, INPUT)
        .border(
            space::HAIR,
            c(if value.focused {
                FIELD.focus
            } else {
                FIELD.normal
            }),
        )
        .child(icon("search", 16., MUTED).absolute(10., 9.))
        .child(
            edit(key, value, get, placeholder, w - 60., 24., font::CAPTION)
                .single_line()
                .absolute(space::XXL, 8.),
        );
    if !value.text.is_empty() {
        field = field.child(
            tool(
                format!("{key}-clear"),
                "close",
                "清空搜索",
                24.,
                24.,
                move |s| *get(s) = TextEdit::default(),
            )
            .absolute(w - 28., 5.),
        );
    }
    field
}
fn controls(s: &Desk, w: f32, h: f32, k: usize) -> El {
    let permissions = k == 1;
    let items = if permissions {
        [
            (
                2,
                "允许访问当前项目",
                "允许工具读取选中的项目、节点与素材引用。",
            ),
            (
                3,
                "允许修改创作内容",
                "需要项目读取权限。切换文档后收回这次授权。",
            ),
            (
                4,
                "允许提交生成",
                "需要项目修改权限。配置和凭据不对 MCP 开放。",
            ),
        ]
    } else {
        [
            (0, "显示对白字幕", "在整集预览时显示当前片段的对白。"),
            (
                1,
                "悬停静音预览",
                "移到视频节点上短暂停留后预览，离开即停止。",
            ),
            (
                5,
                "按额度提醒",
                "用于预览费用确认方式。样板不会提交真实生成。",
            ),
        ]
    };
    let pad = space::XXL;
    let mut body = el()
        .size(w, h)
        .child(title(
            if permissions {
                "MCP 权限"
            } else {
                "创作偏好"
            },
            font::TITLE,
            pad,
            21.,
        ))
        .child(txt(
            if permissions {
                "权限仅对当前文档有效，以下为本机交互预览。"
            } else {
                "调整画布预览、播放和试拍提醒。"
            },
            font::BODY,
            MUTED,
            pad,
            67.,
        ));
    for (i, (num, name, info)) in items.into_iter().enumerate() {
        let on = s.settings[num];
        let disabled = permissions && num > 2 && !s.settings[num - 1];
        let row = toggle(
            format!("setting-{num}"),
            name,
            info,
            w - 2. * pad,
            on,
            disabled,
            move |s| {
                s.settings[num] = !s.settings[num];
                if num == 2 && !s.settings[2] {
                    s.settings[3] = false;
                }
                if !s.settings[3] {
                    s.settings[4] = false;
                }
            },
        );
        body = body.child(row.absolute(pad, 113. + i as f32 * 91.));
    }
    body
}
fn toggle(
    key: String,
    name: &'static str,
    info: &'static str,
    w: f32,
    on: bool,
    disabled: bool,
    run: impl Fn(&mut Desk) + 'static,
) -> El {
    let row = hit(key, name, w, 82., run)
        .role("switch")
        .checked(on)
        .child(caption(name, font::CONTROL, font::MEDIUM, INK).absolute(0., 11.))
        .child(
            label(info, font::CAPTION, LESS)
                .w(w - 56.)
                .wrap()
                .absolute(0., 39.),
        )
        .child(
            rect(
                w - 38.,
                24.,
                38.,
                22.,
                11.,
                if on { ACTION.normal } else { PRESSED },
            )
            .child(rect(
                if on { 18. } else { 2. },
                2.,
                18.,
                18.,
                9.,
                if on { ON_PRIMARY } else { PANEL },
            )),
        )
        .child(border(0., 81., w, 1.));
    if disabled {
        row.layer_opacity(0.49).inert()
    } else {
        row
    }
}
fn appearance_pane(s: &Desk, w: f32, h: f32) -> El {
    let pad = space::XXL;
    let mut body = el()
        .size(w, h)
        .child(title("外观", font::TITLE, pad, 21.))
        .child(txt("主题", font::CONTROL, INK, pad, 73.))
        .child(txt(
            "切换后立即应用到所有页面，保留画布内容与当前视野。",
            font::BODY,
            MUTED,
            pad,
            100.,
        ));
    let tw = ((w - 2. * pad - 2. * space::MD) / 3.).min(253.);
    let th = (tw * 0.59).clamp(101., 145.);
    for (i, (name, mode)) in [
        ("跟随系统", Appearance::System),
        ("白天", Appearance::Day),
        ("暗夜", Appearance::Night),
    ]
    .into_iter()
    .enumerate()
    {
        let on = s.appearance == mode;
        let mut swatch = action(
            format!("appearance-{}", mode.key()),
            name,
            tw,
            th + 44.,
            move |s, tx| s.theme(mode, tx),
        )
        .role("radio")
        .checked(on);
        let mut sample = rect(0., 0., tw, th, radius::MENU, PAPER).clip_rounded(radius::MENU);
        for dark in [false, true] {
            if mode != Appearance::System && dark != mode.is_dark(false) {
                continue;
            }
            let split = mode == Appearance::System;
            let x = if dark && split { tw * 0.5 } else { 0. };
            let sub = if split { tw * 0.5 } else { tw };
            let preview = appearance::render(dark, || miniature(tw, th));
            sample = sample.child(
                box_at(x, 0., sub, th)
                    .clip_rounded(0.)
                    .child(preview.absolute(-x, 0.)),
            );
        }
        swatch = swatch
            .child(sample)
            .child(box_at(0., 0., tw, th).radius(radius::MENU).border(
                if on { 2. } else { 1. },
                c(if on { BLUE } else { EDGE_STRONG }),
            ))
            .child(
                caption(name, font::BODY, font::MEDIUM, if on { INK } else { LESS })
                    .absolute(3., th + 11.),
            );
        if on {
            swatch = swatch.child(icon("done", 18., BLUE).absolute(tw - 23., th + 11.));
        }
        body = body.child(swatch.absolute(pad + (tw + space::MD) * i as f32, 141.));
    }
    body.child(
        toggle(
            "reduce-motion".to_string(),
            "减少动态效果",
            "缩短面板、卡片和菜单的过渡，保持播放速度不变。",
            w - 2. * pad,
            s.motion.slow,
            false,
            |s| s.motion.slow = !s.motion.slow,
        )
        .absolute(pad, th + 218.),
    )
}
fn miniature(w: f32, h: f32) -> El {
    let mut face = rect(0., 0., w, h, 0., CANVAS)
        .child(rect(0., 0., w, h * 0.17, 0., STRIP))
        .child(rect(w * 0.21, 4., w * 0.34, h * 0.17, 3., CANVAS))
        .child(rect(10., h * 0.3, w * 0.095, h * 0.6, 4., PANEL))
        .child(rect(w * 0.76, h * 0.23, w * 0.2, h * 0.71, 4., SURF))
        .child(rect(w * 0.35, h * 0.39, w * 0.19, 3., 1.5, LESS));
    for i in 0..3 {
        face = face.child(
            rect(
                w * (0.18 + 0.187 * i as f32),
                h * 0.52,
                w * 0.17,
                h * 0.22,
                3.,
                PANEL,
            )
            .border(1., c(EDGE))
            .child(rect(4., 5., 8., 5., 2., [BLUE, SUCCESS, VIOLET][i])),
        );
        face = face.child(rect(12. + i as f32 * 6., 8., 3., 3., 1.5, MUTED));
    }
    face
}
fn about(w: f32) -> El {
    box_at(0.,0.,w,421.).child(mark(46.).absolute(33.,44.))
        .child(title("拍嗒 Paida",font::PAGE,space::XXL,108.))
        .child(txt("原生桌面设计预览 05",font::CONTROL,LESS,space::XXL,151.))
        .child(label("项目、会话与供应商表单仅在本次预览中保留。外观选择随设备保存。试拍使用随包样片，不上传素材或读取真实密钥。",font::BODY,LESS)
            .w((w-84.).min(495.)).wrap().absolute(space::XXL,209.))
        .child(btn("open-help","帮助与快捷键",134.,metrics::ROW,false,|s|s.dialog=Dialog::Help).absolute(space::XXL,322.))
}
