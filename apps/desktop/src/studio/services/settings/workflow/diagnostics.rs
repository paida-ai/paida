//! Local validation is separate from an explicit, non-generating catalogue
//! read. The receiver is scoped to the open model and the exact binding set.
use super::{Draft, Studio, controls::*, form_mut};
use paida_generation::{Profile, Result, flow::check_dependencies};
use rune::{El, Tx};
use std::{
    collections::BTreeSet,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

#[derive(Default)]
pub(super) struct Check {
    fingerprint: String,
    local: Option<Vec<String>>,
    last_run: Option<String>,
    remote: Option<Result<Vec<String>>>,
    pending: Option<Receiver<Result<Vec<String>>>>,
}

impl Check {
    #[cfg(test)]
    pub(super) fn local_valid(&self) -> bool {
        self.local.as_ref().is_some_and(Vec::is_empty)
    }

    pub fn poll(&mut self, tx: &mut Tx) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                tx.wake_after(Duration::from_millis(150));
                return false;
            }
            Err(TryRecvError::Disconnected) => Err("依赖检查中断，请重新检查".into()),
        };
        self.pending = None;
        self.remote = Some(result);
        true
    }
}

pub(super) fn refresh(d: &mut Draft, id: &str, service_id: &str) {
    let (fingerprint, issues) = match d.build(id) {
        Ok(p) => (p.fingerprint(), p.issues()),
        Err(e) => (String::new(), vec![e]),
    };
    if fingerprint != d.check.fingerprint || fingerprint.is_empty() {
        d.check = Check::default();
    }
    // Read the bounded, local ledger on tab entry only. Never transmit or
    // paint source names, prompts, provider responses or other project data.
    d.check.last_run = if fingerprint.is_empty() {
        None
    } else {
        paida_core::jobs::task_journal_path().ok().and_then(|file| {
            let journal = paida_core::jobs::TaskJournal::load(&file);
            recent_result(&journal, service_id, id, &fingerprint)
        })
    };
    d.check.fingerprint = fingerprint;
    d.check.local = Some(issues);
}

fn recent_result(
    journal: &paida_core::jobs::TaskJournal,
    service: &str,
    model: &str,
    fingerprint: &str,
) -> Option<String> {
    let (ts, plan) = journal
        .entries
        .iter()
        .filter_map(|entry| {
            if entry.service_id != service
                || entry.model_id.as_deref() != Some(model)
                || entry.status != "completed"
                || entry.external_id.as_deref().is_none_or(str::is_empty)
            {
                return None;
            }
            let wf = &entry.workflow.as_ref()?.plan;
            (wf.fingerprint == fingerprint
                && wf.model_id == model
                && Some(wf.capability) == entry.capability)
                .then_some((entry.updated_epoch_s, wf))
        })
        .max_by_key(|(ts, _)| *ts)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let age = match now.checked_sub(ts)? {
        0..60 => "刚刚".to_string(),
        secs @ 60..3600 => format!("{} 分钟前", secs / 60),
        secs @ 3600..86400 => format!("{} 小时前", secs / 3600),
        secs => format!("{} 天前", secs / 86400),
    };
    let mut details = vec![
        format!("{age}收到结果"),
        format!("v{}", plan.selection.version),
    ];
    if let Some(size) = plan.dimensions {
        details.push(format!("{} × {}", size.width, size.height));
    }
    if let (Some(n), Some(fps)) = (plan.frames, plan.fps.filter(|v| *v > 0)) {
        details.push(format!("{n} 帧 · {:.2} 秒", n as f64 / fps as f64));
    }
    Some(details.join(" · "))
}

fn endpoint(s: &mut Studio) -> Result<Profile> {
    let f = form_mut(s).ok_or("当前服务只读")?;
    let draft = f.draft_profile();
    draft.url()?;
    if !f.password.is_empty()
        || f.api_key_cleared
        || draft.credential != f.profile.credential
        || (draft.credential.is_some()
            && (!f.existing
                || draft.base_url != f.profile.base_url
                || draft.auth_header != f.profile.auth_header))
    {
        return Err("请先保存服务地址和凭据，再重新打开模型检查依赖".into());
    }
    Ok(draft)
}

fn run(s: &mut Studio, tx: &mut Tx) {
    let wake = s.waker.clone();
    let profile = endpoint(s);
    let Some(modal) = super::modal_mut(s) else {
        return;
    };
    let Some(flow) = modal.flow.as_mut() else {
        return;
    };
    let service = flow.service_id.clone();
    let Some(d) = flow.active_mut() else {
        return;
    };
    if d.check.pending.is_some() {
        return;
    }
    refresh(d, &modal.id_edit.text, &service);
    let profile = match profile {
        Ok(p) => p,
        Err(e) => {
            d.check.remote = Some(Err(e));
            return;
        }
    };
    let Ok(preset) = d.build(&modal.id_edit.text) else {
        return;
    };
    let (send, rx) = mpsc::channel();
    let started = std::thread::Builder::new()
        .name("paida-workflow-check".into())
        .spawn(move || {
            let result = check_dependencies(&profile, &preset);
            if send.send(result).is_ok()
                && let Some(wake) = wake
            {
                wake();
            }
        });
    if started.is_err() {
        d.check.remote = Some(Err("无法启动检查，请稍后重试".into()));
        return;
    }
    d.check.remote = None;
    d.check.pending = Some(rx);
    tx.wake_after(Duration::from_millis(100));
}

pub(super) fn render(d: &Draft, w: f32, managed: bool) -> El {
    let mut body = column(w).child(title("工作流校验", w));
    match &d.check.local {
        None => body = body.child(note("尚未校验", w)),
        Some(issues) if issues.is_empty() => {
            body = body.child(note("本地校验通过。节点、输入角色与参数约束一致。", w))
        }
        Some(issues) => {
            for msg in issues {
                body = body.child(warning(msg, w));
            }
        }
    }
    if let Some(id) = d.check.fingerprint.get(..16) {
        body = body.child(note(format!("方案指纹 · {id}"), w));
    }
    body = body.child(divider(w)).child(title("服务依赖", w));
    let running = d.check.pending.is_some();
    if !managed {
        body = body.child(button(
            "cfg-flow-check",
            if running {
                "正在读取目录…"
            } else {
                "检查服务依赖"
            },
            142.,
            None,
            running || d.check.fingerprint.is_empty(),
            run,
        ));
    }
    let guidance = concat!(
        "只读取当前 ComfyUI 服务的节点与模型目录。",
        "不提交工作流、素材或生成任务。检查结果仅供本次编辑使用。"
    );
    body = body.child(note(guidance, w));
    if let Some(result) = &d.check.remote {
        match result {
            Ok(issues) if issues.is_empty() => {
                body = body.child(note("目录检查通过。实际生成效果仍需试拍确认。", w))
            }
            Ok(issues) => {
                for msg in issues {
                    body = body.child(warning(msg, w));
                }
            }
            Err(err) => body = body.child(warning(err, w)),
        }
    } else if !running {
        body = body.child(note("当前方案尚未检查服务依赖。", w));
    }
    body = body.child(divider(w)).child(title("最近成功记录", w));
    if let Some(result) = &d.check.last_run {
        body = body.child(note(result, w)).child(note(
            "按本机连接编号和方案指纹匹配。更换服务环境后请重新检查依赖。",
            w,
        ));
    } else {
        body = body.child(note("本机没有此连接和方案版本的成功生成记录。", w));
    }
    if let Some(a) = &d.preset.analysis {
        if let Some(source) = a.source_fingerprint.get(..16) {
            body = body.child(note(format!("导入文件指纹 · {source}"), w));
        }
        body = body
            .child(divider(w))
            .child(title("导入分析", w))
            .child(note(
                format!(
                    "{} 个节点 · {} 条连线 · {} 个分组",
                    a.nodes, a.links, a.groups
                ),
                w,
            ));
        for warning_text in a.display_warnings() {
            body = body.child(warning(warning_text, w));
        }
        for hint in &a.hints {
            body = body.child(note(hint, w));
        }
        if !a.sources.is_empty() {
            let inputs = a
                .sources
                .iter()
                .map(|s| format!("{} {}", s.kind.label(), s.target))
                .collect::<Vec<_>>();
            body = body.child(note(format!("原图输入 · {}", inputs.join("、")), w));
        }
        if !a.required_classes.is_empty() {
            body = body.child(note(
                format!("原图节点 · {}", a.required_classes.join("、")),
                w,
            ));
        }
    }
    if let Some(graph) = d.preset.workflow.as_ref().and_then(|p| p.graph.as_object()) {
        let classes = graph
            .values()
            .filter_map(|n| n["class_type"].as_str())
            .collect::<BTreeSet<_>>();
        body = body.child(note(
            format!(
                "执行图节点 · {}",
                classes.into_iter().collect::<Vec<_>>().join("、")
            ),
            w,
        ));
    }
    body
}

#[test]
fn only_same_connection_model_and_version_with_a_completed_receipt_show_a_result() {
    use paida_core::jobs::TaskJournal;
    use serde_json::json;
    let fingerprint = "a".repeat(64);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mut journal:TaskJournal=serde_json::from_value(json!({
        "entries":[{"task_id":713,"scope":"standalone_creation",
            "model_id":"camera","service_id":"test","status":"completed",
            "capability":"reference_to_video","external_id":"receipt-private",
            "prompt":"prompt-private","message":"error-private",
            "workflow":{"plan":{
                "selection":{"variant_id":"multi","version":2},"label":"动态参考","model_id":"camera",
                "capability":"reference_to_video","dimensions":{"width":768,"height":448},
                "frames":124,"fps":24,"fingerprint":fingerprint,"seed_fixed":false,"values":{}
            }},
            "created_epoch_s":now-10,"updated_epoch_s":now
        }]
    })).unwrap();
    let inspect = |j: &TaskJournal| recent_result(j, "test", "camera", &fingerprint);
    let shown = inspect(&journal).unwrap();
    assert!(shown.contains("768 × 448") && shown.contains("5.17 秒") && shown.contains("v2"));
    assert!(!shown.contains("private"));
    assert!(recent_result(&journal, "other", "camera", &fingerprint).is_none());
    assert!(recent_result(&journal, "test", "other", &fingerprint).is_none());
    assert!(recent_result(&journal, "test", "camera", "different").is_none());
    journal.entries[0].status = "running".into();
    assert!(inspect(&journal).is_none());
    journal.entries[0].status = "completed".into();
    journal.entries[0].external_id = None;
    assert!(inspect(&journal).is_none());
}
