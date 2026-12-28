use crate::operations::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use paida_core::{
    Session,
    canvas::{Id, Kind},
    imagery::{self, Work},
    media,
};
use serde_json::{Value, json};
use std::io::{Read as _, Seek, SeekFrom};

mod canvas;
mod continuity;
mod dialogue;
mod director;
mod stage;

type Result<T> = std::result::Result<T, String>;

/// Requests are parsed, limited and authorized before crossing to the owner
/// thread. The revision is checked again at commit time on that same thread.
pub struct Request {
    pub(super) operation: Operation,
    pub(super) expected: Option<u64>,
    access: Access,
}
impl Request {
    /// Hosts may use the checked permission to synchronize local edits.
    /// Do not expose mutable access to a queued operation.
    pub fn permission(&self) -> Permission {
        self.operation.permission()
    }

    /// The desktop can inspect an estimate without committing pending canvas edits.
    pub fn is_director_generation_plan(&self) -> bool {
        matches!(&self.operation, Operation::DirectorGenerationPlan(_))
    }

    pub fn parse(access: Access, name: &str, mut args: Value) -> Result<Self> {
        let expected = args
            .as_object_mut()
            .ok_or("参数必须是对象")?
            .remove("if_revision")
            .map(|v| v.as_u64().ok_or("无效的版本号"))
            .transpose()?;
        Self::checked(access, Operation::parse(name, args)?, expected)
    }

    /// Typed native commands must pass exactly the same authorization and
    /// explicit refusal checks as wire commands. Keep fields private so a
    /// validated request cannot be changed while waiting in the inbox.
    pub fn checked(access: Access, operation: Operation, expected: Option<u64>) -> Result<Self> {
        if !access.permits(operation.permission()) {
            return Err("当前连接未获此操作权限".into());
        }
        if !access.read_media
            && match &operation {
                Operation::Plan(a) => {
                    !a.video_reference_ids.is_empty()
                        || !a.audio_reference_ids.is_empty()
                        || a.first_frame_id.is_some()
                        || a.last_frame_id.is_some()
                        || matches!(
                            a.performance_mode,
                            Some(
                                paida_core::generation::PerformanceMode::LipSync
                                    | paida_core::generation::PerformanceMode::VoiceGuide
                            )
                        )
                }
                Operation::Generate(a) | Operation::ImageGenerate(a) => {
                    !a.video_reference_ids.is_empty()
                        || !a.audio_reference_ids.is_empty()
                        || a.first_frame_id.is_some()
                        || a.last_frame_id.is_some()
                        || matches!(
                            a.performance_mode,
                            Some(
                                paida_core::generation::PerformanceMode::LipSync
                                    | paida_core::generation::PerformanceMode::VoiceGuide
                            )
                        )
                }
                _ => false,
            }
        {
            return Err("使用视频画面、音频素材或起收幅锚点需要同时授权 --read-media".into());
        }
        if let Operation::AudioPlayer(a) = &operation {
            if a.start_ms
                .is_some_and(|s| s > paida_core::dialogue::MAX_DIALOGUE_MS)
                || a.end_ms
                    .is_some_and(|e| e == 0 || e > paida_core::dialogue::MAX_DIALOGUE_MS)
            {
                return Err("试听区间需在 0 至 600000 毫秒之间".into());
            }
            if let (Some(start), Some(end)) = (a.start_ms, a.end_ms)
                && start >= end
            {
                return Err("试听区间起点必须小于终点".into());
            }
            if a.action != AudioPlayerAction::Play
                && (a.start_ms.is_some() || a.end_ms.is_some() || a.phone_filter)
            {
                return Err("start_ms、end_ms 与 phone_filter 仅适用于 play 动作".into());
            }
        }
        if let Operation::DirectorSend(a) = &operation {
            if a.include_images && !access.read_media {
                return Err("附带参考图片发送给导演模型需要同时授权 --read-media".into());
            }
            if !a.confirm {
                return Err("未发送导演对话，调用方设置了 confirm=false".into());
            }
        }
        if let Operation::TextGenerate(a) = &operation {
            if a.include_images && !access.read_media {
                return Err("附带图片或视频封面进行文本生成需要同时授权 --read-media".into());
            }
            if !a.confirm {
                return Err("未调用文本模型，调用方设置了 confirm=false".into());
            }
        }
        let submission = match &operation {
            Operation::DirectorGenerationSubmit(a) => {
                if a.plan_id.trim().is_empty() {
                    return Err("请先预检生成提案并传入 plan_id".into());
                }
                Some(a.confirm)
            }
            Operation::Generate(a) | Operation::ImageGenerate(a) => Some(a.confirm),
            Operation::AudioGenerate(a) => Some(a.confirm),
            Operation::Retouch(a) if a.mode == imagery::Edit::Inpaint => Some(a.confirm),
            Operation::Scene(a) if a.method == imagery::Method::Extend => Some(a.confirm),
            _ => None,
        };
        if let Some(send) = submission {
            if !access.permits(Permission::Generation) {
                return Err("未授权外部生成，请由用户在拍嗒中开启".into());
            }
            if !send {
                return Err("未提交生成任务，调用方设置了 confirm=false".into());
            }
        }
        Ok(Self {
            operation,
            expected,
            access,
        })
    }
}

fn node(session: &Session, id: Id) -> Result<Value> {
    let n = session.node(id)?;
    let clips: Vec<_> = n
        .roll
        .iter()
        .map(|t| {
            // A retake recipe names local candidates; file names and content
            // binding hashes are intentionally never part of the public reply.
            let mut item = json!({
                "take_id":t.id,"duration":t.duration,"width":t.width,"height":t.height,
                "available":session.root.join(&t.file).is_file(),
                "prompt":t.prompt,"generation":t.generation
            });
            if t.is_local_retake()
                && let Some(r) = t.retake.as_deref()
            {
                item["retake"] = json!({
                    "source_take_id":r.source_take_id, "patch_node_id":r.patch_node_id,
                    "patch_take_id":r.patch_take_id, "start":r.start, "end":r.end,
                    "patch_start":r.patch_start, "patch_end":r.patch_end, "fps":r.fps,
                    "source_frames":r.source_frames, "patch_frames":r.patch_frames,
                    "patch_fps":r.patch_fps, "fit":r.fit, "kept_audio":r.kept_audio,
                    "copied_surroundings":r.copied_surroundings, "audio_mode":r.audio_mode
                });
            }
            if t.is_local_dialogue_mix()
                && let Some(m) = t.dialogue_mix.as_deref()
            {
                item["dialogue_mix"] = dialogue::safe_dialogue_mix_json(m);
            }
            item
        })
        .collect();
    let recipe = n.recipe.as_ref().map(|r| &r.operation);
    let mut detail = json!(recipe);
    // Never expose host filenames, even for a mask.
    if let Some(fields) = detail.as_object_mut() {
        fields.remove("mask");
    }
    let audio = n.audio.as_ref().map(|a| {
        let available = paida_core::audio::is_safe_audio_path(&a.file)
            && session
                .root
                .join(&a.file)
                .symlink_metadata()
                .is_ok_and(|m| m.is_file());
        json!({
            "asset_id": a.id,
            "duration_ms": a.duration_ms,
            "peaks": a.peaks,
            "sample_rate": a.sample_rate,
            "channels": a.channels,
            "capability": a.capability,
            "prompt": a.prompt,
            "generation": a.generation,
            "available": available,
        })
    });
    let audio_available = audio.as_ref().is_some_and(|a| a["available"] == true);
    let stage = n.stage.as_ref().map(|st| {
        let poster_available = st
            .poster
            .as_ref()
            .is_some_and(|p| session.root.join(p).is_file());
        json!({
            "stage_id": st.stage_id,
            "active_camera": st.active_camera,
            "camera_count": st.camera_count,
            "latest_snapshot": st.latest_snapshot,
            "poster_available": poster_available,
        })
    });
    let mut reply = json!({"node_id":id,"group_id":session.board.group_of(id),"kind":if n.camera().is_some(){"panorama"}else{match n.kind{Kind::Text=>"text",Kind::Video=>"video",Kind::Image=>"image",Kind::Audio=>"audio",Kind::Stage3D=>"stage3d",Kind::Timeline=>"timeline"}},
        "asset_role":n.role(),
        "paper": (n.kind == Kind::Text).then_some(n.paper),
        "tag": n.tag,
        "title":n.title,"position":n.pos,"size":n.size,"prompt":n.prompt,"inputs":session.board.inputs(id),
        "outputs":session.board.outputs(id),"main_take":n.roll.main().map(|t|t.id),"takes":clips,
        "has_image":n.image.is_some(),"image_available":n.image.as_ref().is_some_and(|f|session.root.join(f).is_file()),
        "has_audio":n.audio.is_some(),"audio_available":audio_available,"audio":audio,
        "has_stage":n.stage.is_some(),"stage":stage,
        "timeline":session.board.timeline(id),
        "recipe":detail,"generation":n.generation,"shot":n.shot,"busy":session.jobs.waiting(id),
        "retake_plan":n.retake_plan.as_ref().map(|p| {
            let mut plan = json!({
                "node_id":p.node_id, "take_id":p.take_id, "start":p.start, "end":p.end,
                "fps":p.fps, "first_frame":p.first_frame, "last_frame":p.last_frame,
            });
            if let Some(line_id) = p.dialogue_line_id {
                plan["dialogue_line_id"] = json!(line_id);
            }
            plan
        }),
        "pending_tasks":session.jobs.pending_count(id),"recoverable_tasks":session.jobs.recoverable_for(id).len()});
    if let Some(card) = n.asset_card.as_deref() {
        reply["asset_card"] = json!(card);
    }
    if let Some(track) = n.dialogue.as_deref() {
        reply["dialogue"] = json!(track);
    }
    Ok(reply)
}
fn state(s: &Session, page: Page, access: Access) -> Result<Value> {
    let offset = page.offset.unwrap_or(0);
    let nodes = s
        .board
        .nodes
        .keys()
        .skip(offset)
        .take(page.limit.unwrap_or(50).clamp(1, 200))
        .map(|&id| node(s, id))
        .collect::<Result<Vec<_>>>()?;
    let total = s.board.nodes.len();
    Ok(json!({"project_title":s.board.project_title,
        "project_kind":s.board.project_kind(), "canvases":s.board.canvas_pages(),"active_canvas":s.board.active_canvas_id(),
        "deleted_canvases":s.board.deleted_canvases(), "cut_node_ids":s.board.cut_ids(),
        "continuity_packs":continuity::pack_summaries(s),
        "voice_cast_count":dialogue::voice_cast_count(s),
        "selected":s.selected,"view":s.board.view,"total":total,
        "next_offset":(offset.saturating_add(nodes.len())<total).then(||offset+nodes.len()),
        "nodes":nodes,"groups":canvas::groups_json(s),"links":s.board.link_count(),"undo":s.can_undo(),"redo":s.can_redo(),
        "tasks":s.jobs.receipts().map(task).collect::<Vec<_>>(),
        "capabilities":{"write":access.write,"duplicate":access.permits(Permission::CopyProject) && s.copy_library.is_some(),"desktop":access.desktop,"read_media":access.read_media,
        "generation":access.permits(Permission::Generation),"generation_ready":access.permits(Permission::Generation)&&s.services.profiles().iter().any(|p|p.enabled),
        "director":access.permits(Permission::Director),"director_images":access.permits(Permission::Director)&&access.read_media}}))
}
fn task(r: &paida_core::jobs::Receipt) -> Value {
    let mut result = json!(r);
    if !matches!(r.status, "completed" | "running" | "stopping" | "pending") {
        // Keep command diagnostics and paths in the local UI only.
        let safe = if r.message.contains('/') || r.message.contains('\\') {
            "处理失败，请检查项目素材和服务运行环境"
        } else {
            &r.message
        };
        result["message"] = json!(safe);
    }
    result
}
fn edit(s: &mut Session, op: GraphEdit) -> Result<Value> {
    Ok(match op {
        GraphEdit::Create(a) => {
            if a.inputs.len() > 32 {
                return Err("单次最多连接 32 个输入".into());
            }
            let kind = match a.kind {
                Type::Text => Kind::Text,
                Type::Video => Kind::Video,
                Type::Image => Kind::Image,
                Type::Audio => Kind::Audio,
                Type::Stage3d => Kind::Stage3D,
                Type::Timeline => Kind::Timeline,
            };
            let title = a.title.as_deref().unwrap_or(match kind {
                Kind::Text => "灵感",
                Kind::Image => "参考图",
                Kind::Video => "视频",
                Kind::Audio => "音频",
                Kind::Stage3D => "3D 导演台",
                Kind::Timeline => "多轨剪辑器",
            });
            let prompt = a.prompt.as_deref().unwrap_or("");
            let id = if a.square_text {
                if kind != Kind::Text {
                    return Err("方形文本卡仅适用于文本节点".into());
                }
                s.create_writing_card(a.position, title, prompt, a.asset_role)?
            } else {
                s.create_with_role(kind, a.position, title, prompt, a.asset_role)?
            };
            let mut seen = std::collections::BTreeSet::new();
            for src in a.inputs {
                if kind == Kind::Timeline {
                    if !seen.insert(src) {
                        return Err("请勿重复添加同一素材".into());
                    }
                    if s.board.has_link(src, id) {
                        continue;
                    }
                }
                s.link(src, id, true)?;
            }
            json!({"node_id":id})
        }
        GraphEdit::Text(a) => {
            let a = *a;
            if a.asset_card.is_some() && a.clear_asset_card {
                return Err("不能同时设置与清除资产卡".into());
            }
            let asset_card = if a.clear_asset_card {
                Some(None)
            } else {
                a.asset_card.map(Some)
            };
            s.update_node_full(
                a.node_id,
                a.title,
                a.prompt,
                a.asset_role,
                a.paper,
                a.tag,
                a.shot,
                asset_card,
            )?;
            json!({"node_id":a.node_id})
        }
        GraphEdit::Move(a) => {
            s.move_nodes(&a.node_ids, a.delta)?;
            json!({"moved":a.node_ids})
        }
        GraphEdit::Resize(a) => {
            s.resize_node(a.node_id, a.position, a.size)?;
            let node = s.node(a.node_id)?;
            json!({"node_id":a.node_id,"position":node.pos,"size":node.size})
        }
        GraphEdit::Delete(a) => {
            s.delete(&a.node_ids)?;
            json!({"removed":a.node_ids})
        }
        GraphEdit::Duplicate(a) => json!({"node_id":s.duplicate(a.node_id)?}),
        GraphEdit::Connect(a) => {
            s.link(a.from, a.to, true)?;
            json!({"connected":true})
        }
        GraphEdit::ConnectCreated(_) | GraphEdit::ConnectCreatedTo(_) => {
            return Err("连接新建节点仅可用于同一批次".into());
        }
        GraphEdit::Disconnect(a) => {
            s.link(a.from, a.to, false)?;
            json!({"connected":false})
        }
        GraphEdit::Group(a) => canvas::group_nodes(s, a)?,
        GraphEdit::GroupUpdate(a) => canvas::update_group(s, a)?,
        GraphEdit::Ungroup(a) => canvas::ungroup(s, a)?,
        GraphEdit::Clone(a) => canvas::clone_nodes(s, a)?,
        GraphEdit::Arrange(a) => canvas::arrange_nodes(s, a)?,
        GraphEdit::Reconnect(a) => canvas::reconnect(s, a)?,
    })
}
fn read_asset(s: &Session, a: Read) -> Result<Value> {
    let n = s.node(a.node_id)?;
    let take = if let Some(id) = a.take_id {
        Some(n.roll.clip(id).ok_or("候选不存在")?)
    } else {
        n.roll.main()
    };
    let path = match a.asset {
        Asset::Mask => match n.recipe.as_ref().map(|r| &r.operation) {
            Some(imagery::Operation::Retouch { mask, .. }) => s.root.join(mask),
            _ => return Err("节点没有蒙版".into()),
        },
        Asset::Source => s.root.join(&n.recipe.as_ref().ok_or("没有源图片")?.source),
        Asset::Original => {
            let rel = take
                .map(|t| &t.file)
                .or(n.image.as_ref())
                .or_else(|| n.audio.as_ref().map(|x| &x.file))
                .ok_or("节点没有素材")?;
            let mut current = s.root.clone();
            for part in rel {
                current.push(part);
                if current
                    .symlink_metadata()
                    .map_err(|_| "素材缺失")?
                    .is_symlink()
                {
                    return Err("只能读取项目内已登记的媒体".into());
                }
            }
            current
        }
        Asset::Poster => {
            if let Some(poster) = n.stage.as_ref().and_then(|st| st.poster.as_ref()) {
                s.root.join(poster)
            } else {
                s.root.join(take.ok_or("没有视频候选")?.poster())
            }
        }
        Asset::Preview => media::playback_path(&s.root, take.ok_or("没有视频候选")?),
    };
    let real = path.canonicalize().map_err(|_| "素材缺失")?;
    let root = s.root.canonicalize().map_err(|_| "无效项目")?;
    if !(real.starts_with(root.join("samples"))
        || real.starts_with(root.join(paida_core::project::MEDIA))
        || real.starts_with(root.join(paida_core::stage::STAGES_DIR)))
        || !matches!(
            real.extension()
                .and_then(|x| x.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "png" | "jpg" | "jpeg" | "webp" | "mp4" | "mov" | "m4v" | "webm" | "mkv" | "wav"
        )
        || !real.is_file()
    {
        return Err("只能读取项目内已登记的媒体".into());
    }
    let mut f = std::fs::File::open(&real).map_err(|_| "素材不可读")?;
    let len = f.metadata().map_err(|_| "无法读取素材信息")?.len();
    let offset = a.offset.unwrap_or(0);
    if offset > len {
        return Err("偏移超出文件长度".into());
    }
    let mut bytes = vec![
        0u8;
        a.count
            .unwrap_or(262144)
            .clamp(1, 512 * 1024)
            .min((len - offset) as usize)
    ];
    f.seek(SeekFrom::Start(offset))
        .and_then(|_| f.read_exact(&mut bytes))
        .map_err(|_| "无法读取媒体内容")?;
    let next = offset + bytes.len() as u64;
    Ok(
        json!({"extension":real.extension().and_then(|v|v.to_str()),"size":len,"offset":offset,"next_offset":next,
        "eof":next==len,"data_base64":STANDARD.encode(bytes)}),
    )
}
pub fn execute(s: &mut Session, request: Request) -> Result<Value> {
    match crate::host::commit(s, request)? {
        crate::host::Reply::Applied { value, .. } => Ok(value),
        crate::host::Reply::Playback(_) | crate::host::Reply::AudioPlayback(_) => {
            Err("未连接桌面播放器".into())
        }
        crate::host::Reply::StageViewport(_) => Err("未连接桌面 3D 视口".into()),
    }
}

pub(super) fn apply(s: &mut Session, request: Request) -> Result<(Value, Option<Id>)> {
    let mut task_id = None;
    let mut queued = |id: Id| {
        task_id = Some(id);
        json!({"task_id":id,"status":"queued"})
    };
    use Operation as Op;
    let Request {
        operation, access, ..
    } = request;
    let mut output = match operation {
        Op::DuplicateProject(a) => queued(s.duplicate_project(a.title)?),
        Op::Rename(a) => {
            s.rename_project(&a.title)?;
            json!({"project_title":s.board.project_title})
        }
        Op::State(page) => state(s, page, access)?,
        Op::ContinuityPackList(_) => continuity::list(s),
        Op::VoiceCastList(_) => dialogue::voice_cast_list(s),
        Op::ContinuityPackCreate(a) => continuity::create(s, a)?,
        Op::ContinuityPackUpdate(a) => continuity::update(s, a)?,
        Op::ContinuityPackDelete(a) => continuity::delete(s, a)?,
        Op::AssetVariantCreate(a) => continuity::variant_create(s, a)?,
        Op::DialogueTrackUpdate(a) => dialogue::track_update(s, a)?,
        Op::DialoguePrepareAudio(a) => queued(dialogue::prepare_audio(s, a)?),
        Op::VideoDialogueMix(a) => queued(dialogue::mix(s, a)?),
        Op::CanvasCreate(a) => {
            let id = s.create_canvas(&a.name)?;
            json!({"canvas_id":id, "name":s.board.active_canvas_name()})
        }
        Op::CanvasRename(a) => {
            s.rename_listed_canvas(a.canvas_id, &a.name, a.expected_name.as_deref())?;
            json!({"canvas_id":a.canvas_id, "name":s.board.canvas_name(a.canvas_id)})
        }
        Op::CanvasPin(a) => {
            s.pin_canvas(a.canvas_id, a.pinned)?;
            json!({"canvas_id":a.canvas_id, "pinned":a.pinned})
        }
        Op::CanvasMove(a) => {
            s.move_canvas(a.canvas_id, a.target_id, a.after)?;
            json!({"canvas_id":a.canvas_id, "canvases":s.board.canvas_pages()})
        }
        Op::CanvasDelete(a) => {
            s.delete_canvas(a.canvas_id, &a.confirm_name)?;
            json!({"canvas_id":a.canvas_id, "active_canvas":s.board.active_canvas_id()})
        }
        Op::CanvasRestore(a) => {
            s.restore_canvas(a.canvas_id)?;
            json!({"canvas_id":a.canvas_id, "name":s.board.canvas_name(a.canvas_id)})
        }
        Op::ProjectCut(a) => {
            s.set_project_cut(a.node_ids)?;
            json!({"cut_node_ids":s.board.cut_ids()})
        }
        Op::CanvasSwitch(a) => {
            s.switch_canvas(a.canvas_id)?;
            json!({"canvas_id":a.canvas_id, "name":s.board.active_canvas_name()})
        }
        Op::Node(a) => node(s, a.node_id)?,
        Op::Create(a) => s.transaction(|s| edit(s, GraphEdit::Create(a)))?,
        Op::Duplicate(a) => edit(s, GraphEdit::Duplicate(a))?,
        Op::CloneNodes(a) => edit(s, GraphEdit::Clone(a))?,
        Op::CopyToCanvas(a) => canvas::copy_to_canvas(s, a)?,
        Op::Text(a) => edit(s, GraphEdit::Text(Box::new(a)))?,
        Op::Move(a) => edit(s, GraphEdit::Move(a))?,
        Op::Resize(a) => edit(s, GraphEdit::Resize(a))?,
        Op::Delete(a) => edit(s, GraphEdit::Delete(a))?,
        Op::GroupNodes(a) => edit(s, GraphEdit::Group(a))?,
        Op::GroupUpdate(a) => edit(s, GraphEdit::GroupUpdate(a))?,
        Op::Ungroup(a) => edit(s, GraphEdit::Ungroup(a))?,
        Op::ArrangeNodes(a) => edit(s, GraphEdit::Arrange(a))?,
        Op::ApplyTemplate(a) => canvas::apply_template(s, a)?,
        Op::Connect(a) => edit(s, GraphEdit::Connect(a))?,
        Op::Disconnect(a) => edit(s, GraphEdit::Disconnect(a))?,
        Op::Reconnect(a) => edit(s, GraphEdit::Reconnect(a))?,
        Op::Batch(a) => {
            if !(1..=32).contains(&a.edits.len()) {
                return Err("每批需要 1 至 32 条命令".into());
            }
            let results = s.transaction(|s| {
                let mut created = Vec::<Option<u64>>::with_capacity(a.edits.len());
                let mut results = Vec::with_capacity(a.edits.len());
                for action in a.edits {
                    let prior = |index| {
                        created
                            .get(index)
                            .copied()
                            .flatten()
                            .ok_or("只能引用本批次中此前 create 的操作下标")
                    };
                    let action = match action {
                        GraphEdit::ConnectCreated(link) => GraphEdit::Connect(Link {
                            from: prior(link.from_edit)?,
                            to: prior(link.to_edit)?,
                        }),
                        GraphEdit::ConnectCreatedTo(link) => GraphEdit::Connect(Link {
                            from: prior(link.from_edit)?,
                            to: link.to,
                        }),
                        action => action,
                    };
                    let is_create = matches!(action, GraphEdit::Create(_));
                    let result = edit(s, action)?;
                    created.push(if is_create {
                        result["node_id"].as_u64()
                    } else {
                        None
                    });
                    results.push(result);
                }
                Ok(results)
            })?;
            json!({"results":results})
        }
        Op::Select(a) => {
            for id in &a.node_ids {
                s.node(*id)?;
            }
            s.selected = a.node_ids;
            s.selected.sort_unstable();
            s.selected.dedup();
            json!({"selected":s.selected})
        }
        Op::View(a) => {
            if a.fit {
                s.board.fit_into(s.viewport);
            } else {
                let zoom = a.zoom.unwrap_or(s.board.view.zoom);
                let offset = a.offset.unwrap_or(s.board.view.offset);
                if !(0.00001..=4.).contains(&zoom)
                    || offset
                        .iter()
                        .any(|v| !v.is_finite() || v.abs() > 100_000_000.)
                {
                    return Err("无效的缩放或位置".into());
                }
                s.board.view.zoom = zoom;
                s.board.view.offset = offset;
            }
            s.changed();
            json!({"view":s.board.view})
        }
        Op::Undo(_) => json!({"changed":s.try_undo()?}),
        Op::Redo(_) => json!({"changed":s.try_redo()?}),
        Op::Save(_) => {
            s.flush().map_err(|_| "项目保存失败")?;
            json!({"saved":true})
        }
        Op::Read(a) => read_asset(s, a)?,
        Op::Upload(a) => match a.transfer {
            TransferStep::Begin {
                node_id,
                extension,
                total_bytes,
                position,
            } => {
                json!({"upload_id":s.start_upload_at(node_id,&extension,total_bytes,position)?,"max_part_bytes":paida_core::transfer::PART_BYTES})
            }
            TransferStep::Part {
                upload_id,
                offset,
                data_base64,
            } => {
                if data_base64.len() > 699052 {
                    return Err("分段超过 512 KiB".into());
                }
                let bytes = STANDARD
                    .decode(data_base64)
                    .map_err(|_| "无效的 Base64 内容")?;
                json!({"next_offset":s.upload_part(upload_id,offset,&bytes)?})
            }
            TransferStep::Status { upload_id } => {
                json!({"next_offset":s.upload_offset(upload_id)?})
            }
            TransferStep::Finish { upload_id } => queued(s.finish_upload(upload_id)?),
            TransferStep::Abort { upload_id } => json!({"aborted":s.discard_upload(upload_id)}),
        },
        Op::Import(a) => {
            if a.data_base64.len() > 22_369_624 {
                return Err("单个上传不能超过 16 MiB".into());
            }
            if a.reference_for.is_some() && (a.node_id.is_some() || a.position.is_some()) {
                return Err("reference_for 不能和 node_id 或 position 同时设置".into());
            }
            if a.frame_role.is_some() && a.reference_for.is_none() {
                return Err("frame_role 需要 reference_for 指定视频节点".into());
            }
            let bytes = STANDARD
                .decode(a.data_base64)
                .map_err(|_| "无效的 Base64 内容")?;
            let task = match a.reference_for {
                Some(owner) => s.upload_reference(owner, a.frame_role, &a.extension, bytes)?,
                None => s.upload_at(a.node_id, &a.extension, bytes, a.position)?,
            };
            queued(task)
        }
        Op::Retouch(a) => {
            let base = if let Some(id) = a.mask_node_id {
                Some(s.node(id)?.image.clone().ok_or("蒙版节点缺少图片")?)
            } else {
                None
            };
            queued(s.derive_picture(
                a.node_id,
                Work::Retouch {
                    mode: a.mode,
                    strokes: a.strokes,
                    base,
                    color: a.color.unwrap_or([197, 57, 55]),
                    amount: a.amount.unwrap_or(1.),
                },
                a.prompt.unwrap_or_default(),
                paida_core::render::PictureOptions {
                    service_id: a.service_id.as_deref(),
                    model: a.model.as_deref(),
                    seed: a.seed,
                    if_input_fingerprint: a.if_input_fingerprint.as_deref(),
                },
            )?)
        }
        Op::Scene(a) => queued(s.derive_picture(
            a.node_id,
            Work::Scene {
                method: a.method,
                placement: a.placement.unwrap_or_default(),
            },
            a.prompt.unwrap_or_default(),
            paida_core::render::PictureOptions {
                service_id: a.service_id.as_deref(),
                model: a.model.as_deref(),
                seed: a.seed,
                if_input_fingerprint: a.if_input_fingerprint.as_deref(),
            },
        )?),
        Op::SetCamera(a) => {
            s.set_camera(a.node_id, a.camera)?;
            node(s, a.node_id)?
        }
        Op::Capture(a) => {
            let camera = a
                .camera
                .or_else(|| s.board.get(a.node_id)?.camera())
                .ok_or("请选择全景场景")?;
            queued(s.derive_image(
                a.node_id,
                Work::Photo {
                    camera,
                    aspect: a.aspect.unwrap_or_default(),
                },
                String::new(),
                None,
            )?)
        }
        Op::RetakePrepare(a) => queued(s.video_retake_prepare(a)?),
        Op::Retake(a) => queued(s.video_retake(a)?),
        Op::Recut(a) => queued(s.video_recut(a)?),
        Op::TimelineExport(a) => queued(s.timeline_export(a)?),
        Op::Choose(a) => {
            if !s.choose(a.node_id, a.take_id) {
                return Err("节点或候选不存在".into());
            }
            node(s, a.node_id)?
        }
        Op::Services(_) => {
            json!({"services":s.services.summaries(),"defaults":s.services.default_ids(),
            "ready":s.services.issue.is_none()&&!s.services.default_ids().is_empty(),"confirmation_required":false})
        }
        Op::Plan(a) => {
            continuity::check_pack_media(s, access, a.continuity_pack_id)?;
            let plan = if let Some(cap) = a.capability
                && cap.mask()
            {
                if a.reference_ids.is_some()
                    || a.first_frame_id.is_some()
                    || a.last_frame_id.is_some()
                    || !a.text_reference_ids.is_empty()
                    || !a.video_reference_ids.is_empty()
                    || !a.audio_reference_ids.is_empty()
                    || a.video_mode.is_some()
                    || a.size.is_some()
                    || a.seconds.is_some()
                    || a.aspect_ratio.is_some()
                    || a.resolution.is_some()
                    || a.generate_audio.is_some()
                    || a.continuity_pack_id.is_some()
                    || a.anchor_strength.is_some()
                    || a.motion_guidance.is_some()
                    || a.negative_prompt.is_some()
                    || a.no_onscreen_text.is_some()
                    || a.shot_scale.is_some()
                    || a.performance_mode.is_some()
                    || a.lip_sync_window.is_some()
                {
                    return Err("蒙版操作只发送原图或投影图，尺寸由原图或全景配置决定".into());
                }
                s.picture_plan_with_seed(
                    a.node_id,
                    cap,
                    &a.prompt,
                    a.service_id.as_deref(),
                    a.model.as_deref(),
                    a.seed,
                )?
            } else {
                let video_mode = a.video_mode.or(match a.capability {
                    Some(paida_core::generation::Capability::FirstLastFrame) => {
                        Some(paida_core::render::VideoMode::FirstLastFrame)
                    }
                    Some(paida_core::generation::Capability::ReferenceToVideo) => {
                        Some(paida_core::render::VideoMode::Reference)
                    }
                    _ => None,
                });
                let opts = paida_core::render::Options {
                    service_id: a.service_id,
                    model: a.model,
                    references: a.reference_ids,
                    first_frame_id: a.first_frame_id,
                    last_frame_id: a.last_frame_id,
                    text_reference_ids: a.text_reference_ids,
                    video_reference_ids: a.video_reference_ids,
                    audio_reference_ids: a.audio_reference_ids,
                    video_mode,
                    size: a.size,
                    seconds: a.seconds,
                    seed: a.seed,
                    aspect_ratio: a.aspect_ratio,
                    resolution: a.resolution,
                    generate_audio: a.generate_audio,
                    continuity_pack_id: a.continuity_pack_id,
                    anchor_strength: a.anchor_strength,
                    motion_guidance: a.motion_guidance,
                    negative_prompt: a.negative_prompt,
                    no_onscreen_text: a.no_onscreen_text,
                    shot_scale: a.shot_scale,
                    performance_mode: a.performance_mode,
                    lip_sync_window: a.lip_sync_window,
                };
                let plan =
                    s.generation_plan(a.node_id, s.node(a.node_id)?.kind, &a.prompt, opts)?;
                if a.capability.is_some_and(|cap| plan.capability != cap) {
                    return Err("指定能力与节点类型或所选参考图不符".into());
                }
                plan
            };
            json!(plan)
        }
        Op::AudioPlan(a) => s.audio_plan(a.node_id, &a.prompt, &a.options())?,
        Op::AudioGenerate(a) => {
            queued(s.start_audio(a.node_id, &a.prompt, a.options(), a.confirm)?)
        }
        Op::ImageGenerate(a) => {
            continuity::check_pack_media(s, access, a.continuity_pack_id)?;
            queued(s.generate_reviewed(
                a.node_id,
                Kind::Image,
                &a.prompt,
                a.options(),
                a.if_input_fingerprint.as_deref(),
            )?)
        }
        Op::Generate(a) => {
            continuity::check_pack_media(s, access, a.continuity_pack_id)?;
            queued(s.generate_reviewed(
                a.node_id,
                Kind::Video,
                &a.prompt,
                a.options(),
                a.if_input_fingerprint.as_deref(),
            )?)
        }
        Op::Task(a) => task(s.jobs.receipt(a.task_id).ok_or("找不到本次会话的任务")?),
        Op::TaskList(a) => {
            let include_completed = a.include_completed.unwrap_or(true);
            let recoverable_only = a.recoverable_only.unwrap_or(false);
            let tasks = s.list_tasks(include_completed, recoverable_only);
            let recoverable_count = s.jobs.receipts().filter(|r| r.recoverable).count();
            json!({
                "tasks": tasks.iter().map(task).collect::<Vec<_>>(),
                "recoverable_count": recoverable_count,
            })
        }
        Op::TaskReconcile(a) => {
            let id = s.reconcile_task(a.task_id, a.attach_as_new)?;
            task_id = Some(id);
            json!({"task_id": id, "source_task_id": a.task_id, "status": "queued"})
        }
        Op::TaskDismiss(a) => {
            let dismissed = s.dismiss_task(a.task_id)?;
            json!({"dismissed": dismissed, "task_id": a.task_id})
        }
        Op::Cancel(a) => json!({"stopping":s.jobs.cancel(a.task_id)}),
        Op::DirectorSend(a) => director::send(s, a)?,
        Op::DirectorStop(a) => director::stop(s, a)?,
        Op::DirectorHistory(_) => director::history(s)?,
        Op::DirectorThread(a) => director::thread(s, a)?,
        Op::DirectorDecide(a) => director::decide(s, a)?,
        Op::DirectorGenerationPlan(a) => director::generation_plan(s, a, access)?,
        Op::DirectorGenerationSubmit(a) => {
            let submitted = director::generation_submit(s, a, access)?;
            task_id = Some(submitted.task_id);
            json!(submitted)
        }
        Op::DirectorCurrent(_) => director::current(s),
        Op::TextGenerate(a) => queued(s.generate_text(a)?),
        Op::TextGenerationStatus(a) => json!(s.text_generation_status(a.task_id)?),
        Op::StageCatalog(_) => stage::catalog(s)?,
        Op::StageCreate(a) => stage::create(s, a)?,
        Op::StageGet(a) => stage::get(s, a)?,
        Op::StageApply(a) => stage::apply(s, a)?,
        Op::StageImportModel(a) => stage::import_model(s, a)?,
        Op::StageSnapshotRestore(a) => stage::snapshot_restore(s, a)?,
        Op::StageCapture(a) => stage::capture(s, a)?,
        Op::StageRenderVideo(a) => queued(stage::render_video(s, a)?),
        Op::Player(_) | Op::AudioPlayer(_) | Op::StageViewport(_) => {
            return Err("未连接桌面视图".into());
        }
    };
    output["revision"] = json!(s.revision);
    Ok((output, task_id))
}
