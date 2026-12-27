//! Validate the actual upstream size and time controls of H3 graphs. The
//! server may round dimensions and duration; a UI estimate must reproduce
//! that result. Only the known declarative conversion is recognized.
use super::{
    graph::{Targets, linked},
    *,
};

pub fn resolution_selector_dimensions(
    ratio: &str,
    megapixels: f64,
    multiple: u32,
) -> Result<Dimensions> {
    let (a, b) = ratio
        .split_whitespace()
        .next()
        .and_then(|s| s.split_once(':'))
        .ok_or("比例需用 宽:高 表示")?;
    let parse = |n: &str| {
        n.parse::<u32>()
            .ok()
            .filter(|n| (1..=16_384).contains(n))
            .map(f64::from)
            .ok_or("比例值无效")
    };
    let (w, h) = (parse(a)?, parse(b)?);
    if !(0.1..=16.).contains(&megapixels)
        || !(8..=128).contains(&multiple)
        || !multiple.is_multiple_of(4)
    {
        return Err(
            "ResolutionSelector 像素数需在 0.1 到 16 MP，对齐倍数应为 8 到 128 内的 4 的倍数"
                .into(),
        );
    }
    let scale = (megapixels * 1024. * 1024. / (w * h)).sqrt();
    let round = |x: f64| (x * scale / f64::from(multiple)).round_ties_even() as u32 * multiple;
    Dimensions {
        width: round(w),
        height: round(h),
    }
    .checked()
}

fn key_at<'a>(map: &'a Targets, id: &str, field: &str) -> Option<&'a str> {
    let path = format!("{id}.{field}");
    map.iter()
        .find_map(|(key, refs)| refs.contains(&path).then_some(key.as_str()))
}

fn check_resolution(wf: &WorkflowPreset, map: &Targets, id: &str, args: &Value) -> Result<()> {
    let multiple = args["multiple"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or("请在规格选择节点固定对齐倍数")?;
    if key_at(map, id, "multiple").is_some() {
        return Err("对齐倍数由工作流固定，不能作为请求参数".into());
    }
    match (
        key_at(map, id, "megapixels"),
        key_at(map, id, "aspect_ratio"),
    ) {
        (Some("megapixels"), Some(key @ ("ratio_label" | "aspect_ratio"))) => {
            for row in &wf.formats {
                let label = if key == "ratio_label" {
                    row.ratio_label.as_deref().ok_or("缺少实际画幅选项")?
                } else {
                    &row.ratio
                };
                if label.split_whitespace().next() != Some(&row.ratio) {
                    return Err("显示比例与 ResolutionSelector 的实际选项不一致".into());
                }
                let actual = resolution_selector_dimensions(
                    label,
                    row.megapixels.ok_or("缺少像素数")?,
                    multiple,
                )?;
                if row.dimensions() != actual {
                    return Err(format!(
                        "{} {} 与节点计算不符。按 {multiple} 对齐后应为 {} × {}",
                        row.ratio, row.resolution, actual.width, actual.height
                    ));
                }
            }
        }
        (None, None) => {
            if let Some(claim) = wf.dimensions {
                let actual = resolution_selector_dimensions(
                    args["aspect_ratio"].as_str().ok_or("请核实固定比例")?,
                    args["megapixels"].as_f64().ok_or("请核实固定像素数")?,
                    multiple,
                )?;
                if actual != claim {
                    return Err("工作流声明的固定尺寸与 ResolutionSelector 输出不一致".into());
                }
            }
        }
        _ => return Err("规格选择节点需同时绑定实际比例与像素数".into()),
    }
    Ok(())
}

/// Known 5+17k expression. Never eval expressions, including those in a
/// user's original canvas. Checking the literal is for this adapter only.
const ALIGN_24: &str = "max(5,round(a*24))+(5-(max(5,round(a*24))%17))%17";

fn duration_source<'a>(graph: &'a Value, args: &'a Value) -> Option<&'a str> {
    let length = &args["length"];
    let expr = linked(length)?;
    if length[1] != 1 || graph[expr]["class_type"] != "ComfyMathExpression" {
        return None;
    }
    let calc = &graph[expr]["inputs"];
    let formula = calc["expression"].as_str()?;
    if formula.len() > 256 || formula.split_whitespace().collect::<String>() != ALIGN_24 {
        return None;
    }
    let seconds = linked(&calc["values.a"])?;
    if calc["values.a"][1] != 0
        || !matches!(
            graph[seconds]["class_type"].as_str(),
            Some("PrimitiveFloat" | "PrimitiveInt")
        )
    {
        return None;
    }
    Some(seconds)
}

fn check_length(
    wf: &WorkflowPreset,
    graph: &Value,
    map: &Targets,
    id: &str,
    args: &Value,
) -> Result<()> {
    let Some(length) = args.get("length") else {
        return Ok(());
    };
    let binding = key_at(map, id, "length");
    if binding.is_some() && binding != Some("frames") {
        return Err("H3 的 length 输入必须是换算后的总帧数，不能直接写入秒数".into());
    }
    if wf.timing == Timing::Seconds {
        return Err("H3 需要按 17k + 5 对齐总帧数".into());
    }
    let source = duration_source(graph, args);
    let controls_seconds = source.is_some_and(|node| key_at(map, node, "value") == Some("seconds"));
    if wf.timing == Timing::H3 {
        if binding != Some("frames") && !controls_seconds {
            return Err(
                "请将 frames 直接绑定到 H3 长度，或使用已核实的 24 fps 秒数换算节点".into(),
            );
        }
        return Ok(());
    }
    let actual = if binding == Some("frames") {
        wf.frames
    } else if let Some(src) = source {
        graph[src]["inputs"]["value"]
            .as_f64()
            .filter(|s| s.fract() == 0. && (1.0..=600.0).contains(s))
            .map(|s| plan::h3_frames(s as u32, 24))
    } else {
        length.as_u64().and_then(|n| u32::try_from(n).ok())
    };
    if let Some(n) = actual {
        if !(5..=3600).contains(&n)
            || (n - 5) % 17 != 0
            || wf.frames.is_some_and(|f| f != n)
            || wf.durations.iter().any(|s| plan::h3_frames(*s, 24) != n)
        {
            return Err("H3 固定长度、声明的帧数或目标秒数不一致".into());
        }
    } else if wf.frames.is_some() || !wf.durations.is_empty() {
        return Err("无法核实 H3 的实际固定帧数，请指定可验证的长度绑定".into());
    }
    Ok(())
}

fn check_dimensions(
    wf: &WorkflowPreset,
    graph: &Value,
    map: &Targets,
    id: &str,
    args: &Value,
) -> Result<()> {
    if let Some(source) = linked(&args["width"])
        && graph[source]["class_type"] == "ResolutionSelector"
    {
        if linked(&args["height"]) != Some(source)
            || args["width"][1] != 0
            || args["height"][1] != 1
        {
            return Err("H3 的宽高应分别连接同一规格节点的第 0、1 号输出".into());
        }
        if !wf.formats.is_empty() && key_at(map, source, "megapixels") != Some("megapixels") {
            return Err("规格表未连接到实际控制 H3 输出尺寸的节点".into());
        }
    } else if linked(&args["height"])
        .is_some_and(|source| graph[source]["class_type"] == "ResolutionSelector")
    {
        return Err("H3 宽高来自不同节点，请核实实际规格".into());
    }
    for key in ["width", "height"] {
        if key_at(map, id, key).is_some_and(|k| k != key) {
            return Err("宽度与高度绑定必须与 H3 节点的输入一致".into());
        }
        if key_at(map, id, key).is_none()
            && args[key]
                .as_u64()
                .is_some_and(|n| !(32..=16384).contains(&n) || n % 32 != 0)
        {
            return Err("H3 固定宽高需要按 32 像素对齐".into());
        }
    }
    Ok(())
}

pub(super) fn check(
    wf: &WorkflowPreset,
    graph: &Value,
    map: &Targets,
    uses_h3: bool,
) -> Result<()> {
    if uses_h3 {
        if wf.fps.is_some_and(|fps| fps != 24)
            || wf.durations.iter().any(|s| plan::h3_frames(*s, 24) > 3600)
            || wf
                .frames
                .is_some_and(|f| !(5..=3600).contains(&f) || (f - 5) % 17 != 0)
        {
            return Err("H3 需 24 fps，帧数须为 5 + 17k 且不超过 3600".into());
        }
        if wf
            .formats
            .iter()
            .map(WorkflowFormat::dimensions)
            .chain(wf.dimensions)
            .any(|d| d.width % 32 != 0 || d.height % 32 != 0)
        {
            return Err("H3 输出尺寸需要按 32 像素对齐".into());
        }
    }
    for (id, n) in graph.as_object().ok_or("无效 API 图")? {
        let args = &n["inputs"];
        match n["class_type"].as_str().unwrap_or_default() {
            "ResolutionSelector" => check_resolution(wf, map, id, args)?,
            "MiniMaxH3ImageToVideo" | "MiniMaxH3ReferenceToVideo" | "EmptyMiniMaxH3LatentAV" => {
                check_length(wf, graph, map, id, args)?;
                check_dimensions(wf, graph, map, id, args)?;
            }
            "MiniMaxH3AddGuide" => {
                if key_at(map, id, "frame_idx").is_some_and(|k| k != "last_index") {
                    return Err("首尾帧锚点不可被其他请求参数覆盖".into());
                }
            }
            "CreateVideo" | "VHS_VideoCombine" if uses_h3 => {
                let field = if n["class_type"] == "CreateVideo" {
                    "fps"
                } else {
                    "frame_rate"
                };
                if key_at(map, id, field).is_some_and(|k| k != "fps")
                    || key_at(map, id, field).is_none()
                        && args[field].as_f64().is_some_and(|n| n != 24.)
                {
                    return Err("视频合成帧率与 H3 的 24 fps 不一致".into());
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Recover only the original, verifiable row and nominal duration. Additional
/// choices belong to the operator and are not inferred from inactive widgets.
pub(super) fn infer_controls(p: &mut WorkflowPreset, graph: &Value, map: &mut Targets) {
    let mut sources = graph.as_object().into_iter().flatten().filter(|(_, n)| {
        matches!(
            n["class_type"].as_str(),
            Some("MiniMaxH3ImageToVideo" | "MiniMaxH3ReferenceToVideo")
        )
    });
    let Some((_, n)) = sources.next() else { return };
    if sources.next().is_some() {
        return;
    }
    let args = &n["inputs"];
    let common = |key: &str, label: &str, default: Value| WorkflowParameter {
        key: key.into(),
        label: label.into(),
        default,
        placement: Placement::Common,
        ..Default::default()
    };
    if p.frames.is_none()
        && p.fps == Some(24)
        && p.durations.is_empty()
        && let Some(src) = duration_source(graph, args)
        && let Some(value) = graph[src]["inputs"]["value"].as_f64()
        && value.fract() == 0.
        && (1.0..=149.0).contains(&value)
    {
        let seconds = value as u32;
        p.durations.push(seconds);
        p.timing = Timing::H3;
        p.parameters
            .push(common("seconds", "时长", Value::from(seconds)));
        map.entry("seconds".into())
            .or_insert_with(|| vec![format!("{src}.value")]);
    }
    if p.dimensions.is_some() || !p.formats.is_empty() {
        return;
    }
    let Some(src) = linked(&args["width"]) else {
        return;
    };
    if linked(&args["height"]) != Some(src) || graph[src]["class_type"] != "ResolutionSelector" {
        return;
    }
    let input = &graph[src]["inputs"];
    let (Some(label), Some(mp), Some(multiple)) = (
        input["aspect_ratio"]
            .as_str()
            .filter(|s| params::safe_text(s, 128)),
        input["megapixels"].as_f64(),
        input["multiple"]
            .as_u64()
            .and_then(|m| u32::try_from(m).ok()),
    ) else {
        return;
    };
    let Ok(size) = resolution_selector_dimensions(label, mp, multiple) else {
        return;
    };
    let ratio = label.split_whitespace().next().unwrap_or_default();
    let resolution = format!("{}×{}", size.width, size.height);
    p.parameters
        .push(common("aspect_ratio", "比例", Value::from(ratio)));
    p.parameters.push(common(
        "resolution",
        "分辨率",
        Value::from(resolution.as_str()),
    ));
    p.formats.push(WorkflowFormat {
        ratio: ratio.into(),
        resolution,
        width: size.width,
        height: size.height,
        ratio_label: Some(label.into()),
        megapixels: Some(mp),
    });
    map.entry("ratio_label".into())
        .or_insert_with(|| vec![format!("{src}.aspect_ratio")]);
    map.entry("megapixels".into())
        .or_insert_with(|| vec![format!("{src}.megapixels")]);
}
