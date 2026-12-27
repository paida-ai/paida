//! The operator sees an individual variant, never the union of settings for
//! old revisions. Only the approved, standard control set reaches the canvas.
use super::{Draft, Editor, Form, Tab, controls::*};
use paida_generation::{
    AudioControl, Capability, Driver, ModelEntry, ModelModality, Profile, Result,
    flow::{CreationSpec, Placement, SlotKind, WorkflowPreset},
};
use paida_ui::{
    glyph::icon,
    paint::{caption, label},
    tokens::*,
};
use rune::{El, col, row};
use serde_json::Value;

struct Fact {
    main: String,
    detail: String,
}

pub(super) struct Preview {
    inputs: Fact,
    formats: Fact,
    timing: Option<Fact>,
    fixed: Fact,
    problem: Option<String>,
}

fn compact(values: impl IntoIterator<Item = String>, limit: usize, separator: &str) -> String {
    let mut all = Vec::new();
    for value in values {
        if !all.contains(&value) {
            all.push(value);
        }
    }
    if all.len() > limit {
        format!("{} 等 {} 项", all[..limit].join(separator), all.len())
    } else {
        all.join(separator)
    }
}

fn inputs(spec: &CreationSpec) -> Fact {
    use SlotKind::*;
    let mut items = vec!["提示词".to_string()];
    for role in [First, Last, Image, Mask, Video, Audio] {
        let total = spec.slot_limit(role);
        if total == 0 {
            continue;
        }
        let label = role.label();
        let unit = if matches!(role, Audio | Video) {
            "段"
        } else {
            "张"
        };
        items.push(match spec.slot_min(role) {
            n if n == total => format!("{label}必填 {n} {unit}"),
            n => format!("{label} {n}–{total} {unit}"),
        });
    }
    let detail = match spec.capability {
        Capability::FirstLastFrame => "分别指定开始和结束画面，两张普通参考图不能替代首尾帧。",
        Capability::ImageToVideo => "只指定开始画面，不指定结束画面。",
        Capability::ReferenceToVideo => {
            let mut help = if !spec.slots.is_empty() && !spec.slots.iter().any(|s| s.required) {
                "至少选一份素材。".to_owned()
            } else {
                String::new()
            };
            help.push_str("不固定首尾帧。");
            if spec.slot_limit(Video) > 0 {
                help.push_str("参考视频只取画面。");
            }
            help.push_str("素材组合以预检为准。");
            return Fact {
                main: items.join(" · "),
                detail: help,
            };
        }
        Capability::Image | Capability::Video => "只需填写提示词，不接收参考素材。",
        Capability::Edit if spec.slot_min(Image) == 0 => "至少选择一张参考图。",
        _ => "",
    };
    Fact {
        main: items.join("  ·  "),
        detail: detail.into(),
    }
}

fn locked(spec: &CreationSpec, key: &str) -> bool {
    spec.parameter(key)
        .is_some_and(|p| p.placement == Placement::Fixed)
}

// Separate lists are accurate only when every aspect ratio is available at
// every listed resolution. Otherwise preserve the authored pairings.
fn format_options(spec: &CreationSpec) -> String {
    let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut resolutions = Vec::new();
    for f in &spec.formats {
        if !resolutions.contains(&f.resolution.as_str()) {
            resolutions.push(f.resolution.as_str());
        }
        if let Some((_, values)) = groups.iter_mut().find(|(ratio, _)| *ratio == f.ratio) {
            values.push(f.resolution.as_str());
        } else {
            groups.push((&f.ratio, vec![f.resolution.as_str()]));
        }
    }
    if groups.len() * resolutions.len() != spec.formats.len() {
        let pairs = compact(
            groups.into_iter().map(|(ratio, values)| {
                let choices = compact(values.into_iter().map(str::to_owned), 6, " / ");
                format!("{ratio}（{choices}）")
            }),
            4,
            " · ",
        );
        return format!("画幅与分辨率  {pairs}");
    }
    let ratios = compact(groups.into_iter().map(|(r, _)| r.to_owned()), 8, " / ");
    let resolutions = compact(resolutions.into_iter().map(str::to_owned), 6, " / ");
    let ratio = if locked(spec, "aspect_ratio") {
        "锁定画幅"
    } else {
        "画幅"
    };
    let resolution = if locked(spec, "resolution") {
        "锁定分辨率"
    } else {
        "分辨率"
    };
    format!("{ratio} {ratios}    {resolution} {resolutions}")
}

fn formats(spec: &CreationSpec) -> Fact {
    if let Some(d) = spec.dimensions {
        return Fact {
            main: format!("固定尺寸  {} × {}", d.width, d.height),
            detail: String::new(),
        };
    }
    let Some(default) = spec.choose_format(None, None) else {
        return Fact {
            main: if spec.capability.mask() {
                "跟随输入图片尺寸"
            } else {
                "沿用工作流尺寸"
            }
            .into(),
            detail: String::new(),
        };
    };
    let detail = format!(
        "默认 {} · {} · {} × {}    共 {} 种组合",
        default.ratio,
        default.resolution,
        default.width,
        default.height,
        spec.formats.len()
    );
    Fact {
        main: format_options(spec),
        detail,
    }
}

fn audio(spec: &CreationSpec) -> &'static str {
    let flag = spec.parameter("generate_audio");
    match spec.audio {
        AudioControl::Unknown => "音轨未确认",
        AudioControl::Unsupported => "无音轨",
        AudioControl::AlwaysOn => "始终有声",
        AudioControl::Toggle => {
            let Some(p) = flag else {
                return "音轨可开关";
            };
            match (
                p.placement == Placement::Fixed || p.choices.len() == 1,
                p.default.as_bool(),
            ) {
                (true, Some(true)) => "锁定有声",
                (true, Some(false)) => "锁定无声",
                (false, Some(true)) => "音轨可开关，默认开启",
                (false, Some(false)) => "音轨可开关，默认关闭",
                (_, None) => "音轨未确认",
            }
        }
    }
}

fn timing(spec: &CreationSpec) -> Fact {
    let choices = compact(spec.durations.iter().map(u32::to_string), 8, " / ");
    let length = match spec.durations.len() {
        0 => "沿用工作流时长".to_owned(),
        _ if locked(spec, "seconds") => format!("锁定 {choices} 秒"),
        1 => format!("固定 {choices} 秒"),
        _ => format!("可选 {choices} 秒"),
    };
    let mut details = Vec::new();
    if let Some(s) = spec
        .seconds_default()
        .filter(|_| !spec.durations.is_empty())
    {
        details.push(format!("默认 {s} 秒"));
    }
    let frames = spec.frames_default();
    if let Some(n) = frames {
        details.push(format!("{n} 帧"));
    }
    if let Some(fps) = spec.fps.filter(|&fps| fps > 0) {
        details.push(format!("{fps} fps"));
        if let Some(n) = frames {
            details.push(format!("实际 {:.2} 秒", f64::from(n) / f64::from(fps)));
        }
    }
    Fact {
        main: format!("{length}  ·  {}", audio(spec)),
        detail: details.join(" · "),
    }
}

fn fixed(d: &Draft, preset: &WorkflowPreset, spec: &CreationSpec) -> Fact {
    let mut values = Vec::new();
    let mut count = 0;
    for p in preset.parameters.iter().filter(|p| !p.standard()) {
        count += 1;
        if values.len() >= 6 {
            continue;
        }
        let name = match p.key.as_str() {
            "cfg" => "CFG",
            "crf" => "CRF",
            _ => p.label.as_str(),
        };
        let value = match &p.default {
            Value::Bool(true) => "开".into(),
            Value::Bool(false) => "关".into(),
            Value::String(v) => v.clone(),
            _ => p.default.to_string(),
        };
        values.push(format!("{name} {value}"));
    }
    let originals = d
        .literals
        .iter()
        .filter(|item| !item.changed())
        .collect::<Vec<_>>();
    if values.is_empty() {
        values.extend(originals.iter().filter_map(|item| item.summary()).take(4));
    }
    let mut details = Vec::new();
    if count > 0 {
        details.push(format!("{count} 项随模型保存"));
    }
    if !originals.is_empty() {
        details.push(format!("{} 项沿用图中值", originals.len()));
    }
    if spec.seed_bound {
        let seed = spec.parameter("seed").and_then(|p| p.default.as_u64());
        let value = seed.map_or_else(|| "每次随机".to_owned(), |s| s.to_string());
        details.push(format!("复拍种子 {value}"));
    }
    let main = if values.is_empty() {
        "沿用工作流原值".to_owned()
    } else {
        values.join("  ·  ")
    };
    Fact {
        main,
        detail: details.join(" · "),
    }
}

impl Preview {
    fn read(f: &Form, d: &Draft) -> Result<Self> {
        let p = d.build(&d.preset.model_id)?;
        let spec = if d.persisted && d.preset == p {
            f.profile.preview_workflow(&p)?
        } else {
            // Publishing a change recomputes the model's input limits. An
            // older version's lower limits must not mask new draft slots.
            let mut proposed = Profile::new(Driver::Comfyui, f.profile.id.clone());
            proposed.max_references = f.profile.max_references;
            let mut model = ModelEntry::new(p.model_id.clone(), ModelModality::Image);
            f.retain_model_limits(&mut model)?;
            proposed.models.push(model);
            proposed.preview_workflow(&p)?
        };
        let mut problem = p.issues().into_iter().next();
        if p.capability == Capability::FirstLastFrame
            && (p.slot_limit(SlotKind::First) != 1 || p.slot_limit(SlotKind::Last) != 1)
        {
            problem = Some("请在「节点绑定」中分别指定一个首帧和一个尾帧。".into());
        }
        if spec.slots.iter().filter(|s| s.required).count()
            < p.slots.iter().filter(|s| s.required).count()
            || spec.slots.is_empty() && p.capability.reference() && !p.slots.is_empty()
        {
            problem = Some("连接或模型的素材上限不足，无法满足当前方案。".into());
        }
        Ok(Self {
            inputs: inputs(&spec),
            formats: formats(&spec),
            timing: p.capability.video().then(|| timing(&spec)),
            fixed: if problem.is_none() {
                fixed(d, &p, &spec)
            } else {
                Fact {
                    main: "检查通过后可预览固定参数".into(),
                    detail: String::new(),
                }
            },
            problem,
        })
    }
}

pub(super) fn params(key: &str, w: f32, shot: bool) -> El {
    let title = match (shot, w < 80.) {
        (true, true) => "镜头",
        (true, false) => "镜头参数",
        (false, true) => "固定",
        (false, false) => "模型参数",
    };
    button(key, title, w, None, false, move |s, _| {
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
        go(s, Tab::Parameters);
    })
}

fn fact(key: &str, glyph: &str, name: &str, data: &Fact, w: f32, basic: bool) -> El {
    let narrow = w < 460.;
    let title_w = 92.;
    let action_w = 88.;
    let action = match key {
        "materials" if basic => Some(button(
            "cfg-flow-open-bindings",
            "节点绑定",
            action_w,
            None,
            false,
            |s, _| go(s, Tab::Bindings),
        )),
        "formats" if basic => Some(params("cfg-flow-shot-parameters", action_w, true)),
        "inputs" if basic => Some(params("cfg-flow-parameters", action_w, false)),
        _ => None,
    };
    let reserved = if action.is_some() {
        action_w + space::XS
    } else {
        0.
    };
    let value_w = if narrow {
        w
    } else {
        w - title_w - space::XS - reserved
    };
    let heading = row()
        .size(title_w, space::LG)
        .items_center()
        .gap(space::XS)
        .child(icon(glyph, metrics::LABEL_ICON, LESS))
        .child(caption(name, font::BODY, font::MEDIUM, LESS));
    let mut details = col().w(value_w).shrink_by(0.).gap(space::XXS).child(
        label(&data.main, font::BODY, INK)
            .key(format!("cfg-flow-overview-{key}"))
            .w(value_w)
            .wrap(),
    );
    if !data.detail.is_empty() {
        details = details
            .child(note(&data.detail, value_w).key(format!("cfg-flow-overview-{key}-detail")));
    }
    if narrow {
        let mut bar = line(w).child(heading);
        if let Some(button) = action {
            bar = bar.child(rune::el().grow(1.)).child(button);
        }
        return col()
            .w(w)
            .shrink_by(0.)
            .gap(space::XXS)
            .child(bar)
            .child(details);
    }
    let mut layout = line(w).child(heading).child(details);
    if let Some(button) = action {
        layout = layout.child(button);
    }
    layout
}

pub(super) fn render(f: &Form, d: &Draft, w: f32, basic: bool) -> El {
    let preview = match d.preview.get_or_init(|| Preview::read(f, d)) {
        Ok(value) => value,
        Err(err) => {
            return warning(format!("请先检查输入。{err}"), w).key("cfg-flow-overview-warning");
        }
    };
    let mut body = column(w).key("cfg-flow-overview");
    if let Some(problem) = &preview.problem {
        body = body.child(warning(problem, w).key("cfg-flow-overview-warning"));
    }
    body = body
        .child(fact(
            "materials",
            "layers",
            "画布输入",
            &preview.inputs,
            w,
            basic,
        ))
        .child(fact(
            "formats",
            "image",
            "画面规格",
            &preview.formats,
            w,
            basic,
        ));
    if let Some(t) = &preview.timing {
        body = body.child(fact("timing", "clock", "时长与声音", t, w, basic));
    }
    body.child(fact(
        "inputs",
        "sliders",
        "固定参数",
        &preview.fixed,
        w,
        basic,
    ))
}
