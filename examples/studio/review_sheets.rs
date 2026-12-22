//! Reproducible documentation plates. Excluded from the desktop preview binary.
//! These use the live type, surfaces, state variants and original icon paths.
use super::*;
#[derive(Clone, Copy)]
pub enum Sheet {
    Host,
    Tokens,
}
pub fn view(sheet: Sheet, w: f32, h: f32) -> El {
    let (title, sub) = match sheet {
        Sheet::Host => (
            "拍嗒项目架构",
            "单人本地项目  /  可替换的桌面界面  /  可独立部署的项目服务",
        ),
        Sheet::Tokens => (
            "组件与主题",
            "同一套设计 token，分别解析成白天和暗夜的颜色与交互状态",
        ),
    };
    let mode = if appearance::dark() {
        "暗夜"
    } else {
        "白天"
    };
    let bg = el()
        .size(1370., 932.)
        .fill(c(BG))
        .child(mark(40.).absolute(39., 36.))
        .child(caption(title, 29., 650., INK).absolute(95., 33.))
        .child(txt(sub, font::CONTROL, LESS, 96., 82.))
        .child(
            caption("PAIDA     /     STUDIO      05", font::BODY, 600., MUTED).absolute(1081., 45.),
        )
        .child(badge(mode, BLUE, 65.).absolute(1265., 39.));
    let work = match sheet {
        Sheet::Host => architecture(bg),
        Sheet::Tokens => tokens(bg),
    };
    el().size(w, h).fill(c(BG)).child(
        work.scale((w / 1370.).min(h / 932.))
            .absolute((w - 1370.) / 2., (h - 932.) / 2.),
    )
}
fn badge(name: &str, tone: Swatch, w: f32) -> El {
    el().size(w, 31.)
        .radius(15.5)
        .fill(c(tone).alpha(0.1))
        .center()
        .child(caption(name, font::BODY, font::MEDIUM, tone))
}
fn group(x: f32, w: f32, n: &str, t: &str) -> El {
    rect(x, 139., w, 536., radius::PANEL, PANEL)
        .border(space::HAIR, c(EDGE))
        .child(caption(n, font::CONTROL, font::BOLD, MUTED).absolute(22., 24.))
        .child(title(t, 19., 56., 19.))
        .child(border(20., 64., w - 40., 1.))
}
fn connector(x: f32, ink: Swatch) -> El {
    canvas(
        Shape::new()
            .stroke_svg(
                "M4 14H43M35 7L43 14L35 21M43 35H4M12 28L4 35L12 42",
                1.9,
                LineCap::Round,
                c(ink),
            )
            .view_box(48., 48.),
    )
    .size(48., 48.)
    .absolute(x, 389.)
}
fn architecture(mut page: El) -> El {
    let mut inputs = group(40., 264., "01", "创作入口");
    for (i, (ic, title, copy, detail)) in [
        (
            "laptop",
            "桌面工作台",
            "Rune · macOS / Windows / Linux",
            "窗口、手势和原生播放器",
        ),
        (
            "toolkit",
            "MCP 与命令行",
            "stdio / Streamable HTTP",
            "按授权范围读写同一项目",
        ),
        (
            "cloud",
            "独立服务和远端界面",
            "HTTP · 单项目进程",
            "运行时无需启动 Rune",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let top = 94. + i as f32 * 132.;
        inputs = inputs
            .child(icon(ic, 21., BLUE).absolute(22., top))
            .child(caption(title, font::SECTION, font::BOLD, INK).absolute(53., top - 1.))
            .child(txt(copy, font::BODY, SECONDARY, 23., top + 36.))
            .child(txt(detail, font::BODY, MUTED, 23., top + 63.));
    }
    inputs = inputs.child(badge("配置入口只供本人使用", BLUE, 218.).absolute(22., 478.));
    page = page.child(inputs).child(connector(304., BLUE));
    let mut host = group(353., 658., "02", "项目宿主   Project Host")
        .child(badge("单一项目写入者", SUCCESS, 139.).absolute(497., 16.));
    for (i, (name, tone, items)) in [
        (
            "创作能力",
            SUCCESS,
            [
                "素材导入与整理",
                "画布编排与连线",
                "候选比较与选用",
                "图像与视频试拍",
                "剧本、分镜与剪辑 *",
                "粗剪及工程交接 *",
            ],
        ),
        (
            "工程状态",
            WARNING,
            [
                "画布与媒体引用",
                "生成参数快照",
                "素材来源与版本",
                "任务和候选回填",
                "本机对话与任务",
                "文档视野与草稿",
            ],
        ),
        (
            "命令与执行",
            BLUE,
            [
                "项目操作与校验",
                "权限与确认",
                "媒体处理与存储",
                "撤销与重做",
                "后台任务队列",
                "操作结果与错误",
            ],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut band = rect(
            19.,
            79. + i as f32 * 146.,
            620.,
            135.,
            radius::MENU,
            PANEL_QUIET,
        )
        .fill(c(tone).alpha(0.073))
        .child(caption(name, 15., 600., tone).absolute(15., 11.));
        for (j, item) in items.into_iter().enumerate() {
            band = band.child(
                box_at(
                    14. + 199. * (j % 3) as f32,
                    43. + 41. * (j / 3) as f32,
                    194.,
                    36.,
                )
                .radius(radius::ELEMENT)
                .fill(c(PANEL))
                .center()
                .child(label(item, font::CONTROL, INK)),
            );
        }
        host = host.child(band);
    }
    page = page.child(host).child(connector(1011., SUCCESS));
    let mut routing = group(1060., 270., "03", "外部生成服务").child(txt(
        "paida-generation",
        font::CONTROL,
        LESS,
        22.,
        84.,
    ));
    for (i, (ic, title, sub)) in [
        ("settings", "模型 API", "OpenAI 兼容、自定义 HTTP"),
        ("canvas", "工作流服务", "ComfyUI · API 工作流"),
        ("wave", "自有算力与网关", "Tela · 外部 GPU 服务"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 136. + 104. * i as f32;
        routing = routing
            .child(icon(ic, 21., SUCCESS).absolute(22., y + 2.))
            .child(caption(title, font::SECTION, font::BOLD, INK).absolute(54., y))
            .child(txt(sub, font::BODY, LESS, 22., y + 37.));
    }
    routing = routing.child(badge("拍嗒不内置推理或权重", SUCCESS, 221.).absolute(24., 478.));
    page = page.child(routing);
    for (i, (ic, title, first, second, tone)) in [
        (
            "lock",
            "设备与项目边界",
            "项目目录保存 JSON 和素材。任务和对话留在当前设备。",
            "服务配置与凭据由操作者管理，不进入项目或 MCP 返回。",
            SUCCESS,
        ),
        (
            "send",
            "外发与回填边界",
            "确认后只发送指定的提示词、参考素材及必要参数，提交时固定输入。",
            "结果按原目标归档，不自动替换分镜选片。状态不明时先核对原任务。",
            WARNING,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        page = page.child(
            rect(40. + 657. * i as f32, 703., 633., 132., radius::TILE, PANEL)
                .border(1., c(EDGE))
                .child(icon(ic, 20., tone).absolute(22., 21.))
                .child(caption(title, font::SECTION, 600., tone).absolute(55., 20.))
                .child(txt(first, font::CONTROL, SECONDARY, 23., 57.))
                .child(txt(second, font::CONTROL, SECONDARY, 23., 87.)),
        );
    }
    page.child(txt(
        "* 带星号的流程仍在设计评审。预览 05 使用会话内的演示数据，未调用外部模型。",
        font::BODY,
        MUTED,
        43.,
        867.,
    ))
}
fn tokens(mut bg: El) -> El {
    let colors = [
        ("CANVAS", CANVAS),
        ("PANEL", PANEL),
        ("SURF", SURF),
        ("PAPER", PAPER),
        ("EDGE", EDGE),
        ("MUTED", MUTED),
        ("INK", INK),
        ("BLUE", BLUE),
        ("SUCCESS", SUCCESS),
        ("WARNING", WARNING),
    ];
    for (i, (name, t)) in colors.into_iter().enumerate() {
        let x = 40. + 130. * i as f32;
        bg = bg
            .child(rect(x, 137., 119., 70., radius::MENU, t).border(1., c(EDGE)))
            .child(caption(name, font::CAPTION, 600., INK).absolute(x, 218.))
            .child(txt(
                format!("#{:06X}", t.resolve(appearance::dark())),
                font::CAPTION,
                MUTED,
                x,
                240.,
            ));
    }
    let mut panel = rect(40., 287., 1290., 394., radius::PANEL, PANEL).border(1., c(EDGE));
    for (i, name) in ["常规", "悬停", "选中", "按下", "禁用", "焦点"]
        .into_iter()
        .enumerate()
    {
        panel = panel
            .child(center(name, font::BODY, LESS, 155., 32.).absolute(215. + i as f32 * 176., 20.));
    }
    for (j, (name, row)) in [
        ("标签", TAB),
        ("菜单", SUBMENU),
        ("工具", TOOL),
        ("输入框", FIELD),
        ("主按钮", ACTION),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 66. + 63. * j as f32;
        panel =
            panel.child(caption(name, font::CONTROL, font::BOLD, SECONDARY).absolute(30., y + 9.));
        for (i, t) in [
            row.normal,
            row.hover,
            row.active,
            row.pressed,
            row.disabled,
            row.focus,
        ]
        .into_iter()
        .enumerate()
        {
            let tone = if j == 4 && i < 4 {
                ON_PRIMARY
            } else if i == 4 {
                DIM
            } else {
                INK
            };
            let text = ["未命名项目", "新建节点", "素材库", "搜索节点…", "确认"][j];
            let mut item = box_at(215. + i as f32 * 176., y, 155., 39.)
                .radius(radius::ELEMENT)
                .border(
                    if i == 5 { 2. } else { 1. },
                    c(if j == 3 || i == 5 { t } else { EDGE_SOFT }),
                )
                .fill(c(if j == 3 {
                    INPUT
                } else if i == 5 || i == 4 {
                    row.normal
                } else {
                    t
                }));
            if j == 2 {
                item = item
                    .center()
                    .child(icon("folder", metrics::TOOL_ICON, tone));
            } else {
                let fill = if (i == 4 || i == 5) && j == 4 {
                    ON_PRIMARY
                } else {
                    tone
                };
                item = item.center().child(label(text, font::BODY, fill));
            }
            if i == 4 {
                item = item.layer_opacity(0.45);
            }
            panel = panel.child(item);
        }
    }
    bg = bg.child(panel);
    let icons = [
        "text",
        "image",
        "video",
        "sound",
        "filmstrip",
        "table",
        "person",
        "cube",
        "palette",
        "layers",
        "note",
        "canvas",
        "folder",
        "export",
        "filter",
        "rows",
        "grid",
        "hand",
        "sliders",
        "at",
        "settings",
    ];
    let mut strip = rect(40., 716., 1290., 108., radius::TILE, SURF).border(1., c(EDGE));
    for (i, name) in icons.into_iter().enumerate() {
        strip = strip.child(icon(name, 24., INK).absolute(32. + i as f32 * 60., 41.));
    }
    bg.child(strip).child(txt(
        "组件按语义和状态取值。媒体上的文字和播放图标使用固定前景，素材像素不随主题变化。",
        font::BODY,
        LESS,
        43.,
        861.,
    ))
}
