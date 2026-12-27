//! Ordinary creators see only controls whose placement is explicitly enabled.
//! The model's graph remains authoritative for everything else.
use super::{
    Draft, Editor,
    controls::*,
    draft::{Fields, Parameter, Row},
};
use paida_generation::{
    AudioControl,
    flow::{Placement, Timing, WorkflowFormat, WorkflowParameter},
};
use paida_ui::tokens::space;
use rune::{El, col};
use serde_json::{Value, json};

fn toggle_detail(i: usize, p: &Parameter, w: f32) -> El {
    button(
        format!("cfg-flow-param-{i}-detail"),
        if p.expanded { "收起" } else { "设置" },
        w,
        Some(p.expanded),
        false,
        move |s, _| {
            if let Some(row) = s
                .gen_ui
                .editor
                .as_mut()
                .and_then(|e| e.model_modal.as_mut())
                .and_then(|m| m.flow.as_mut())
                .and_then(Editor::active_mut)
                .and_then(|d| d.parameters.get_mut(i))
            {
                row.expanded = !row.expanded;
            }
        },
    )
}

fn parameter(d: &Draft, i: usize, p: &Parameter, w: f32, managed: bool) -> El {
    let at = Row::Parameter(i);
    let key = p.fields.get("key");
    let label = p.fields.get("label");
    let standard = p.builtin;
    let inline = w >= 440.;
    let actions_w = if inline { w.min(296.) } else { w };
    let value_w = if inline { w - actions_w - space::XS } else { w };
    let label = if key == "seed" {
        "种子 · 复拍可用".to_owned()
    } else if label.is_empty() {
        "默认值".to_owned()
    } else {
        label.chars().take((value_w / 14.) as usize).collect()
    };
    let value = p.fields.get("value");
    let input = if !p.expanded && matches!(value, "true" | "false") {
        let on = value == "true";
        let mut switches = line(value_w);
        for (key, caption, active) in [("on", "开启", true), ("off", "关闭", false)] {
            switches = switches.child(edit(
                format!("cfg-flow-param-{i}-{key}"),
                caption,
                cell(value_w, 2),
                Some(on == active),
                managed,
                move |draft| {
                    if let Some(p) = draft.parameters.get_mut(i) {
                        p.fields.put("value", active.to_string());
                    }
                },
            ));
        }
        col()
            .w(value_w)
            .gap(space::XXS)
            .child(note(label, value_w))
            .child(switches)
    } else {
        field(d, at, "value", &label, "默认值", value_w, managed)
    };
    let mut actions = line(actions_w);
    let detail_width = 62.;
    if standard {
        let scope = if key == "seed" {
            "程序可调"
        } else {
            "镜头可调"
        };
        let changeable = p.placement != Placement::Fixed;
        for (name, caption, editable) in [("editable", scope, true), ("fixed", "锁定默认", false)]
        {
            actions = actions.child(edit(
                format!("cfg-flow-param-{i}-{name}"),
                caption,
                (actions_w - detail_width - 2. * space::XS) / 2.,
                Some(changeable == editable),
                managed,
                move |d| {
                    if let Some(p) = d.parameters.get_mut(i)
                        && p.builtin
                    {
                        p.placement = if editable {
                            Placement::Common
                        } else {
                            Placement::Fixed
                        };
                    }
                },
            ));
        }
    } else {
        let target = p.fields.get("target");
        let class = target
            .split_once('.')
            .and_then(|(node, _)| d.preset.workflow.as_ref()?.graph[node]["class_type"].as_str())
            .unwrap_or("工作流");
        let width = actions_w - detail_width - space::XS;
        actions = actions.child(
            note(format!("{class} · {target}"), width).key(format!("cfg-flow-param-{i}-source")),
        );
    }
    let actions = actions.child(toggle_detail(i, p, detail_width));
    let mut body = col().w(w).shrink_by(0.).gap(space::XS);
    body = if inline {
        body.child(line(w).child(input).child(actions))
    } else {
        body.child(input).child(actions)
    };
    if standard && key == "seed" {
        let seed_hint = concat!(
            "种子供程序复拍使用，创作栏不显示。",
            "填 random 每次随机，填 0 至 4294967295 的整数可固定种子。"
        );
        body = body.child(note(seed_hint, w));
    }
    if !p.expanded {
        return body;
    }
    if standard {
        body = body
            .child(field(d, at, "label", "显示名称", "如 时长", w, managed))
            .child(note(
                format!("内置参数 {key} · 规格和目标输入在下方或「节点绑定」中设置。"),
                w,
            ));
    } else {
        body = body.child(fields(
            d,
            at,
            &[
                ("label", "显示名称", "如 基础步数"),
                ("target", "目标输入", "71.steps"),
            ],
            w,
            managed,
        ));
    }
    body = body
        .child(fields(
            d,
            at,
            &[
                ("min", "最小值", "可留空"),
                ("max", "最大值", "可留空"),
                ("step", "步长", "如 1"),
            ],
            w,
            managed,
        ))
        .child(field(
            d,
            at,
            "choices",
            "可选值（JSON 数组，可留空）",
            r#"如 [6,8,10] 或 ["fast","fine"]"#,
            w,
            managed,
        ));
    if !managed {
        body = body.child(edit(
            format!("cfg-flow-param-{i}-remove"),
            if standard {
                "使用图中值"
            } else {
                "恢复图中值"
            },
            100.,
            None,
            false,
            move |d| {
                if i < d.parameters.len() {
                    d.parameters.remove(i);
                }
            },
        ));
    }
    body.child(divider(w))
}

fn builtins(d: &Draft) -> Vec<(&'static str, &'static str, Value)> {
    let mut items = Vec::new();
    if let Some(row) = d.formats.first() {
        items.push(("aspect_ratio", "比例", json!(row.get("ratio"))));
        items.push(("resolution", "分辨率", json!(row.get("resolution"))));
    }
    if let Some(seconds) = d
        .fields
        .get("durations")
        .split([',', '，'])
        .next()
        .and_then(|s| s.trim().parse::<u32>().ok())
    {
        items.push(("seconds", "时长", json!(seconds)));
    }
    if !d.fields.get("bind-seed").is_empty() {
        items.push(("seed", "种子", json!("random")));
    }
    if d.preset.audio == AudioControl::Toggle {
        items.push(("generate_audio", "成片音频", json!(true)));
    }
    items.retain(|(key, _, _)| !d.parameters.iter().any(|p| p.fields.get("key") == *key));
    items
}

fn add_menu(d: &Draft, w: f32) -> El {
    let items = builtins(d);
    let mut menu = col().w(w).shrink_by(0.).gap(space::XS);
    let cols = (w / 100.).floor().max(1.) as usize;
    for chunk in items.chunks(cols) {
        let mut r = line(w);
        for (key, label, default) in chunk.iter().cloned() {
            r = r.child(edit(
                format!("cfg-flow-add-{key}"),
                format!("＋ {label}"),
                cell(w, chunk.len()).min(120.),
                None,
                false,
                move |d| {
                    if d.parameters.iter().any(|p| p.fields.get("key") == key) {
                        return;
                    }
                    let p = WorkflowParameter {
                        key: key.into(),
                        label: label.into(),
                        default: default.clone(),
                        placement: Placement::Common,
                        ..Default::default()
                    };
                    d.parameters.push(Parameter::from(&p, &[]));
                },
            ));
        }
        menu = menu.child(r);
    }
    menu
}

fn format_table(d: &Draft, w: f32, managed: bool) -> El {
    let mut group = column(w).child(title("画面规格", w));
    if d.formats.is_empty()
        || !d.fields.get("width").is_empty()
        || !d.fields.get("height").is_empty()
    {
        group = group.child(fields(
            d,
            Row::Base,
            &[
                ("width", "固定宽度", "如 768"),
                ("height", "固定高度", "如 448"),
            ],
            w,
            managed,
        ));
    }
    if !d.formats.is_empty() {
        let defaults = concat!(
            "没有指定默认比例和分辨率时，使用第一行。",
            "切换尺寸需要在「节点绑定」中连接宽高，或百万像素与比例选项。"
        );
        group = group.child(note(defaults, w));
    }
    for i in 0..d.formats.len() {
        let at = Row::Format(i);
        let mut r = line(w).child(title(format!("规格 {}", i + 1), w - 98.));
        if !managed {
            r = r.child(edit(
                format!("cfg-flow-format-{i}-remove"),
                "移除规格",
                90.,
                None,
                false,
                move |d| {
                    if i < d.formats.len() {
                        d.formats.remove(i);
                    }
                },
            ));
        }
        group = group
            .child(r)
            .child(fields(
                d,
                at,
                &[
                    ("ratio", "画面比例", "16:9"),
                    ("resolution", "分辨率", "720P"),
                    ("width", "实际宽度", "1280"),
                    ("height", "实际高度", "736"),
                ],
                w,
                managed,
            ))
            .child(fields(
                d,
                at,
                &[
                    ("mp", "百万像素（可选）", "0.9"),
                    ("ratio-label", "比例选项（可选）", "16:9 (Widescreen)"),
                ],
                w,
                managed,
            ));
    }
    if !managed {
        group = group.child(edit(
            "cfg-flow-format-add",
            "＋ 添加规格",
            110.,
            None,
            false,
            |d| {
                d.formats.push(Fields::format(&WorkflowFormat::default()));
            },
        ));
    }
    group
}

fn timing(d: &Draft, w: f32, managed: bool) -> El {
    let mut group = column(w).child(title("时长与帧数", w));
    let mut r = line(w);
    for (name, label, kind) in [
        ("fixed", "固定帧数", Timing::Fixed),
        ("h3", "H3 对齐", Timing::H3),
        ("seconds", "秒数换算", Timing::Seconds),
    ] {
        r = r.child(edit(
            format!("cfg-flow-timing-{name}"),
            label,
            cell(w, 3),
            Some(d.preset.timing == kind),
            managed,
            move |d| {
                d.preset.timing = kind;
                if kind == Timing::H3 && d.fields.get("fps").is_empty() {
                    d.fields.put("fps", "24");
                }
            },
        ));
    }
    group = group
        .child(r)
        .child(fields(
            d,
            Row::Base,
            &[
                ("durations", "可选秒数", "5, 8, 10"),
                ("fps", "每秒帧数", "24"),
                ("frames", "固定帧数", "124"),
            ],
            w,
            managed,
        ))
        .child(note(
            match d.preset.timing {
                Timing::Fixed => "只填一个标称时长。预检按真实帧数与帧率计算片长。",
                Timing::H3 => {
                    "H3 使用 24 fps，帧数按 5 + 17 × n 对齐。请留空固定帧数，并绑定秒数或帧数。"
                }
                Timing::Seconds => "按秒数和帧率换算。请留空固定帧数，并绑定秒数或帧数。",
            },
            w,
        ))
        .child(title("成片音频", w));
    let mut audio = line(w);
    for (name, label, kind) in [
        ("off", "无音频", AudioControl::Unsupported),
        ("on", "始终带声", AudioControl::AlwaysOn),
        ("toggle", "可开关", AudioControl::Toggle),
        ("unknown", "未确认", AudioControl::Unknown),
    ] {
        audio = audio.child(edit(
            format!("cfg-flow-audio-{name}"),
            label,
            cell(w, 4),
            Some(d.preset.audio == kind),
            managed,
            move |d| d.preset.audio = kind,
        ));
    }
    group.child(audio).child(note(
        "只有绑定「成片音频开关」后才可切换。音频参考需单独配置素材槽。",
        w,
    ))
}

pub(super) fn render(d: &Draft, w: f32, managed: bool) -> El {
    let mut options = line(w);
    for (shot, key, label) in [
        (false, "fixed", "模型输入 · 固定"),
        (true, "shot", "镜头参数"),
    ] {
        options = options.child(button(
            format!("cfg-flow-{key}-controls"),
            label,
            cell(w, 2),
            Some(d.shot_fields == shot),
            false,
            move |s, _| {
                if let Some(d) = s
                    .gen_ui
                    .editor
                    .as_mut()
                    .and_then(|f| f.model_modal.as_mut())
                    .and_then(|m| m.flow.as_mut())
                    .and_then(Editor::active_mut)
                {
                    d.shot_fields = shot;
                }
            },
        ));
    }
    let help = if d.shot_fields {
        "创作栏使用画幅、分辨率、时长和成片声音。锁定的项目使用模型默认值。"
    } else {
        "这些值随模型发送，创作页不显示。未修改的输入沿用执行图里的原值。"
    };
    let mut body = column(w).child(options).child(note(help, w));
    let mut group = column(w).key(if d.shot_fields {
        "cfg-flow-shot-list"
    } else {
        "cfg-flow-fixed-list"
    });
    for (i, p) in d
        .parameters
        .iter()
        .enumerate()
        .filter(|(_, p)| p.builtin == d.shot_fields)
    {
        group =
            group.child(parameter(d, i, p, w, managed).key(format!("cfg-flow-parameter-row-{i}")));
    }
    if !d.shot_fields {
        let constants = super::constants::render(d, w, managed);
        return body.child(group).child(divider(w)).child(constants);
    }
    if !managed && !builtins(d).is_empty() {
        group = group
            .child(note("可给已绑定的字段设置默认值和调整权限。", w))
            .child(add_menu(d, w));
    }
    body = body.child(group);
    if d.preset.capability.video() {
        body = body.child(divider(w)).child(timing(d, w, managed));
    }
    body.child(divider(w)).child(format_table(d, w, managed))
}
