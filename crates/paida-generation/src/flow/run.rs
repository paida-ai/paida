//! Translate a reviewed version to an API graph just before sending it.
//! No operations in this module create or retry a ComfyUI job.
use super::*;
use crate::{
    Input, RequestExtras,
    client::{GenError, Wire, json_echoes_secret},
    settings::nonce,
};
use reqwest::multipart::{Form, Part};

async fn upload(wire: &Wire<'_>, kind: SlotKind, raw: &[u8]) -> Result<String> {
    let (ext, mime) = match kind {
        SlotKind::Audio => ("wav", "audio/wav"),
        SlotKind::Video => ("mp4", "video/mp4"),
        _ => media::image_media_type(raw)?,
    };
    let id = nonce()?;
    let part = Part::bytes(raw.to_vec())
        .file_name(format!("paida-{id}.{ext}"))
        .mime_str(mime)
        .map_err(|_| "参考文件类型无效")?;
    // ComfyUI uses the 'image' multipart field for all input files.
    let form = Form::new()
        .part("image", part)
        .text("type", "input")
        .text("overwrite", "false");
    let value = wire
        .metadata(wire.comfy_upload(&id)?.multipart(form))
        .await?;
    if json_echoes_secret(&value, wire.secret()) || value.get("type").is_some_and(|v| v != "input")
    {
        return Err("服务返回了异常的素材信息".into());
    }
    let name = value["name"].as_str().ok_or("上传后未返回素材文件名")?;
    let folder = value["subfolder"].as_str().unwrap_or("");
    crate::comfy::safe_path(name, folder)?;
    if !name
        .rsplit_once('.')
        .is_some_and(|(_, suffix)| suffix.eq_ignore_ascii_case(ext))
        || name.len() > 512
        || folder.len() > 1024
        || name.contains(['?', '#', ':'])
        || folder.contains(['?', '#', ':'])
        || name.chars().chain(folder.chars()).any(char::is_control)
    {
        return Err("服务返回的文件名与上传素材不符".into());
    }
    Ok(if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    })
}

pub(crate) async fn build_prompt(
    wire: &Wire<'_>,
    input: &Input,
    plan: &WorkflowPlan,
) -> std::result::Result<(Value, String), GenError> {
    let preflight = |s: String| GenError::rejected("workflow_error", s);
    let fallback = RequestExtras::default();
    let extras = wire.extras.unwrap_or(&fallback);
    let wf = select_workflow(
        wire.p,
        wire.active_model(),
        input.capability,
        Some(&plan.selection),
    )
    .map_err(preflight)?
    .ok_or_else(|| preflight("所选模型暂不支持此生成方式".into()))?;
    if wf.fingerprint() != plan.fingerprint {
        return Err(preflight("模型设置已变更，请重新预检".into()));
    }
    let layout = wf.validated_layout().map_err(preflight)?;
    let output = output_id(wf).map_err(preflight)?;
    media::validate_images(input, extras).map_err(preflight)?;
    media::validate_extra(extras, layout.h3, true).map_err(preflight)?;
    let seed = match plan.resolve_seed(input.seed).map_err(preflight)? {
        Some(s) => s,
        None if layout.has("seed") => {
            let mut bytes = [0; 4];
            getrandom::fill(&mut bytes).map_err(|_| preflight("无法生成随机种子".into()))?;
            u32::from_le_bytes(bytes)
        }
        None => 0,
    };
    if let Some(param) = wf.parameter("seed")
        && param.default != "random"
    {
        param
            .check_value(&Value::from(seed), true)
            .map_err(preflight)?;
    }
    let mut names = Vec::with_capacity(layout.slots.len());
    for (slot, file) in layout.slots.iter().zip(layout.files(input, extras)) {
        let Some(raw) = file else {
            names.push(None);
            continue;
        };
        wire.note(
            match slot.kind {
                SlotKind::Image => "上传参考图",
                SlotKind::First => "上传首帧",
                SlotKind::Last => "上传尾帧",
                SlotKind::Mask => "上传蒙版",
                SlotKind::Video => "上传参考视频",
                SlotKind::Audio => "上传参考音频",
            },
            None,
        );
        let name = upload(wire, slot.kind, raw)
            .await
            .map_err(|m| GenError::rejected("upload_failed", m))?;
        if names.iter().flatten().any(|prior| prior == &name) {
            return Err(GenError::rejected(
                "upload_failed",
                "服务返回了重复的素材名称，已停止提交",
            ));
        }
        names.push(Some(name));
    }
    let neg = validate_negative_prompt(extras.negative_prompt.as_deref()).map_err(preflight)?;
    if neg.is_some() && !layout.has("negative_prompt") {
        return Err(preflight("当前工作流未绑定负向提示词，不支持负向约束".into()));
    }
    let graph = layout
        .render(wf, plan, &input.prompt, neg, seed, &names)
        .map_err(preflight)?;
    Ok((graph, output))
}

pub(crate) fn output_id(preset: &WorkflowPreset) -> Result<String> {
    let wf = preset.workflow.as_ref().ok_or("未配对执行图")?;
    graph::output_id(wf, preset.capability)
}

pub(crate) fn recovery_output(profile: &crate::Profile, plan: &WorkflowPlan) -> Result<String> {
    let found = profile
        .workflows
        .iter()
        .find(|wf| {
            wf.model_id == plan.model_id
                && wf.capability == plan.capability
                && wf.variant_id == plan.selection.variant_id
                && wf.version == plan.selection.version
        })
        .ok_or("原工作流版本已移除，请恢复该版本后再核对任务")?;
    if found.fingerprint() != plan.fingerprint {
        return Err("原工作流的图或参数已变更，请恢复同一版本后再核对任务".into());
    }
    found.validated_layout()?;
    output_id(found)
}
