//! Safe project-scoped dispatch helpers for Director operations.
//! Responses never include host paths, tokens, provider URLs, or credentials.
use crate::operations::{
    Access, DirectorDecide, DirectorGenerationPlan, DirectorGenerationSubmit, DirectorId,
    DirectorSend,
};
use paida_core::{
    Session,
    conversations::{Summary, Thread},
    director::{GenerationChoice, GenerationSubmission},
};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, String>;

fn safe_summary_json(s: &Summary) -> Value {
    json!({
        "id": s.id,
        "title": s.title,
        "service": s.service,
        "model": s.model,
        "updated_ms": s.updated_ms,
        "version": s.version,
    })
}

fn safe_thread_json(t: &Thread) -> Value {
    let messages: Vec<Value> = t
        .messages
        .iter()
        .map(|m| {
            let refs: Vec<Value> = m
                .refs
                .iter()
                .map(|r| {
                    json!({
                        "node_id": r.node_id,
                        "title": r.title,
                        "kind": r.kind,
                        "version": r.version,
                    })
                })
                .collect();
            let proposals: Vec<Value> = m
                .proposals
                .iter()
                .map(|p| {
                    json!({
                        "call_id": p.call_id,
                        "name": p.name,
                        "arguments": p.arguments,
                        "status": p.status,
                    })
                })
                .collect();
            json!({
                "id": m.id,
                "canvas_id": m.canvas_id,
                "role": m.role,
                "text": m.text,
                "refs": refs,
                "state": m.state,
                "proposals": proposals,
                "created_ms": m.created_ms,
            })
        })
        .collect();
    json!({
        "id": t.id,
        "title": t.title,
        "service": t.service,
        "model": t.model,
        "version": t.version,
        "updated_ms": t.updated_ms,
        "messages": messages,
    })
}

fn safe_director_error(err: Option<&str>) -> Option<&str> {
    err.map(|msg| {
        if msg.contains('/') || msg.contains('\\') {
            "导演对话失败，请检查模型配置与网络连接"
        } else {
            msg
        }
    })
}

pub(super) fn send(s: &mut Session, a: DirectorSend) -> Result<Value> {
    s.director_tick();
    let thread_id = s.director_send(a.into_turn())?;
    Ok(json!({
        "thread_id": thread_id,
        "status": "streaming",
        "busy": s.director_busy(),
    }))
}

pub(super) fn stop(s: &mut Session, a: DirectorId) -> Result<Value> {
    s.director_tick();
    let was_busy = s.director_busy();
    s.director_stop(a.thread_id)?;
    Ok(json!({
        "thread_id": a.thread_id,
        "stopping": was_busy,
        "busy": s.director_busy(),
    }))
}

pub(super) fn history(s: &Session) -> Result<Value> {
    let items: Vec<Value> = s
        .director_history()?
        .iter()
        .map(safe_summary_json)
        .collect();
    Ok(json!({ "threads": items }))
}

pub(super) fn thread(s: &Session, a: DirectorId) -> Result<Value> {
    let t = s.director_thread(a.thread_id)?;
    Ok(json!({ "thread": safe_thread_json(&t) }))
}

pub(super) fn decide(s: &mut Session, a: DirectorDecide) -> Result<Value> {
    s.director_tick();
    let affected = s.director_decide(a.thread_id, a.message_id, &a.call_id, a.approve)?;
    Ok(json!({
        "thread_id": a.thread_id,
        "message_id": a.message_id,
        "call_id": a.call_id,
        "approved": a.approve,
        "affected_nodes": affected,
    }))
}

// Resolve references from the project owner's stored proposal, not the caller's
// payload. An earlier plan may have come from a connection with different grants.
fn check_generation_media(
    s: &mut Session,
    access: Access,
    thread_id: u64,
    message_id: u64,
    call_id: &str,
) -> Result<()> {
    s.director_tick();
    if !access.read_media && s.director_generation_uses_media(thread_id, message_id, call_id)? {
        return Err("生成提案使用图片、封面、视频或音频，需要同时授权 --read-media".into());
    }
    Ok(())
}

pub(super) fn generation_plan(
    s: &mut Session,
    a: DirectorGenerationPlan,
    access: Access,
) -> Result<Value> {
    check_generation_media(s, access, a.thread_id, a.message_id, &a.call_id)?;
    let choice = GenerationChoice {
        service_id: a.service_id,
        model: a.model,
        prompt: a.prompt,
        parameters: a.parameters,
    };
    let review = s.director_generation_plan(a.thread_id, a.message_id, &a.call_id, choice)?;
    Ok(json!(review))
}

pub(super) fn generation_submit(
    s: &mut Session,
    a: DirectorGenerationSubmit,
    access: Access,
) -> Result<GenerationSubmission> {
    check_generation_media(s, access, a.thread_id, a.message_id, &a.call_id)?;
    s.director_generation_submit(
        a.thread_id,
        a.message_id,
        &a.call_id,
        &a.plan_id,
        a.confirm,
        a.accept_unknown_cost,
    )
}

pub(super) fn current(s: &mut Session) -> Value {
    s.director_tick();
    json!({
        "busy": s.director_busy(),
        "error": safe_director_error(s.director_error()),
        "thread": s.director_current().map(safe_thread_json),
    })
}
