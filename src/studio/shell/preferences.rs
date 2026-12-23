use super::*;
use paida_ui::dialog::Dialog;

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
            self.shell.preferences = false;
            self.shell.reset_hover();
            tx.instant();
        }
        !matches!(key.key, Key::Tab | Key::Enter)
    }
}

pub(super) fn overlay(s: &Studio, page: El, w: f32, h: f32) -> El {
    let open = s.shell.preferences;
    let t = s.shell.settings.read(open);
    let frame = Dialog::new([w, h], [912., 535.], t);
    let (dw, dh) = (frame.width, frame.height);
    let rail = if dw < 885. { 164. } else { 192. };
    let x = rail + space::XXL;
    let span = dw - x - space::XXL;
    let mut body = frame
        .surface("settings-dialog", "设置")
        .child(rect(0., 0., rail, dh, 0., PANEL_QUIET))
        .child(title("设置", font::TITLE, space::XL, space::XL))
        .child(
            rect(12., 78., rail - 24., 38., radius::ELEMENT, ROW.active)
                .child(icon("palette", 18., INK).absolute(12., 10.))
                .child(txt("外观", font::CONTROL, INK, 40., 9.)),
        )
        .child(
            controls::action(
                "settings-providers",
                "生成服务",
                rail - 24.,
                38.,
                |s: &mut Studio, _| {
                    s.shell.preferences = false;
                    s.shell.settings.snap(0.);
                    s.configure();
                },
            )
            .radius(radius::ELEMENT)
            .hover_fill(c(ROW.hover))
            .child(icon("sliders", 18., LESS).absolute(12., 10.))
            .child(txt("生成服务", font::CONTROL, LESS, 40., 9.))
            .absolute(12., 122.),
        )
        .child(title("外观", font::TITLE, x, space::XL))
        .child(
            controls::tool(
                "dismiss-modal",
                "close",
                "关闭设置",
                metrics::HIT,
                metrics::HIT,
                Style::Plain,
                |s: &mut Studio, _| s.shell.preferences = false,
            )
            .absolute(dw - 50., 18.),
        )
        .child(title("主题", font::CONTROL, x, 83.));
    let cw = (span - space::MD * 2.) / 3.;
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
            el().size(cw - 12., 98.)
                .child(miniature(false, cw - 12., 98.))
                .child(
                    box_at((cw - 12.) * 0.5, 0., (cw - 12.) * 0.5, 98.)
                        .clip_rounded(0.)
                        .child(miniature(true, cw - 12., 98.).absolute(-(cw - 12.) * 0.5, 0.)),
                )
        } else {
            miniature(mode == Appearance::Night, cw - 12., 98.)
        };
        let option = controls::action(
            format!("appearance-{}", mode.key()),
            name,
            cw,
            146.,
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
            center(name, font::BODY, if selected { BLUE } else { INK }, cw, 38.).absolute(0., 104.),
        );
        body = body.child(option.absolute(x + (cw + space::MD) * i as f32, 116.));
    }
    let reduce = s.shell.reduce;
    body = body
        .child(border(x, 300., span, 1.))
        .child(title("减少动态效果", font::CONTROL, x, 328.))
        .child(txt(
            "面板、菜单和悬停卡片直接切换状态",
            font::CAPTION,
            LESS,
            x,
            355.,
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
            .absolute(x + span - 42., 336.),
        );
    let y = (dh - 119.).min(412.);
    body = body
        .child(border(x, y - 18., span, space::HAIR))
        .child(title("启动时恢复项目标签", font::CONTROL, x, y))
        .child(txt(
            "恢复标签顺序和上次位置，其他项目点开时再加载",
            font::CAPTION,
            LESS,
            x,
            y + 26.,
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
            .absolute(x + span - 42., y + 8.),
        );
    if s.shell.save_error {
        body = body.child(txt(
            "偏好未能写入本机，本次窗口仍然生效",
            font::CAPTION,
            WARNING,
            x,
            dh - 47.,
        ));
    }
    frame.show(page, body, open, |s: &mut Studio| {
        s.shell.preferences = false;
        s.shell.reset_hover()
    })
}
