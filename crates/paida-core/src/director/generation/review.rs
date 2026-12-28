//! Build a review against a projection containing only the selected inputs.
//! Never reserve a canvas ID or open a provider connection for a quote.
use super::{GenerationChoice, GenerationReview, Intent, TOOL, context};
use crate::{
    Session,
    canvas::{Id, Point},
    conversations::{Store, Thread},
    director::{
        placement,
        proposals::{self, ParsedProposal, ProposalContext},
    },
    generation::{self, sha256_hex},
    render::{self, Plan},
    session::Result,
};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const LIFETIME: Duration = Duration::from_secs(300);
const MAX_ACTIVE: usize = 16;
const MAX_REFERENCE_BYTES: usize = 96 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct Reviews(VecDeque<Ticket>);

pub(super) struct Ticket {
    pub issued: Instant,
    pub choice: GenerationChoice,
    pub binding: Binding,
}

#[derive(PartialEq)]
pub(super) struct Binding {
    pub review: GenerationReview,
    thread_version: u64,
    profile_digest: String,
    inputs_digest: String,
}

pub(super) struct Prepared {
    pub thread: Thread,
    pub context: ProposalContext,
    pub intent: Intent,
    pub position: Option<Point>,
    pub binding: Binding,
    pub plan: Plan,
}

impl Reviews {
    fn issue(&mut self, ticket: Ticket) {
        while self.0.len() >= MAX_ACTIVE {
            self.0.pop_front();
        }
        self.0.push_back(ticket);
    }

    pub(super) fn get(&self, id: Id, message: Id, call: &str, plan: &str) -> Result<&Ticket> {
        self.0
            .iter()
            .find(|item| {
                let r = &item.binding.review;
                r.plan_id == plan
                    && r.thread_id == id
                    && r.message_id == message
                    && r.call_id == call
                    && item.issued.elapsed() < LIFETIME
            })
            .ok_or_else(|| "生成预检不存在、已过期或与提案不符，请重新预检".to_owned())
    }

    pub(super) fn forget(&mut self, plan_id: &str) {
        self.0.retain(|item| item.binding.review.plan_id != plan_id);
    }

    fn invalidate(&mut self, thread_id: Id, message_id: Id, call_id: &str) {
        self.0.retain(|existing| {
            let r = &existing.binding.review;
            existing.issued.elapsed() < LIFETIME
                && (r.thread_id != thread_id || r.message_id != message_id || r.call_id != call_id)
        });
    }

    pub(in crate::director) fn clear(&mut self) {
        self.0.clear();
    }
}

impl Session {
    /// Inspect only the proposal, without loading the referenced media or
    /// evaluating a quote. The transport uses this at both permission checks.
    pub fn director_generation_uses_media(
        &self,
        thread_id: Id,
        message_id: Id,
        call_id: &str,
    ) -> Result<bool> {
        let (_, _, intent) = self.generation_context(thread_id, message_id, call_id)?;
        let pack_has_media = intent.continuity_pack_id.is_some_and(|pid| {
            self.board
                .continuity_packs
                .get(&pid)
                .is_some_and(|pack| !pack.ordered_assets().is_empty())
        });
        Ok(!intent.reference_ids.is_empty()
            || intent.first_frame_id.is_some()
            || intent.last_frame_id.is_some()
            || !intent.video_reference_ids.is_empty()
            || !intent.audio_reference_ids.is_empty()
            || pack_has_media)
    }

    /// Generate a local, expiring quote. Only the opaque handle and bounded
    /// metadata leave the project host. Nothing in this step is an approval.
    pub fn director_generation_plan(
        &mut self,
        thread_id: Id,
        message_id: Id,
        call_id: &str,
        choice: GenerationChoice,
    ) -> Result<GenerationReview> {
        // A failed re-quote (e.g. selecting an unavailable model) also
        // invalidates the old price on this card.
        self.director
            .generation_reviews
            .invalidate(thread_id, message_id, call_id);
        let prepared = self.prepare_director_generation(
            thread_id,
            message_id,
            call_id,
            &choice,
            generation::new_review_id()?,
        )?;
        let review = prepared.binding.review.clone();
        self.director.generation_reviews.issue(Ticket {
            issued: Instant::now(),
            binding: prepared.binding,
            choice,
        });
        Ok(review)
    }

    /// A closed native review sheet cannot be accepted by an old click.
    pub fn director_generation_discard(&mut self, plan_id: &str) {
        self.director.generation_reviews.forget(plan_id);
    }

    fn generation_context(
        &self,
        id: Id,
        message_id: Id,
        call_id: &str,
    ) -> Result<(Thread, ProposalContext, Intent)> {
        self.ensure_project_open()?;
        if self.director_busy() {
            return Err("请先等待导演回复完成或停止本轮对话".into());
        }
        let thread = Store::for_project(&self.root)?
            .get(id)?
            .ok_or("找不到对应的导演对话")?;
        let ctx = proposals::find_proposal_context(&thread, message_id, call_id)?;
        if ctx.proposal.name != TOOL || ctx.proposal.status != "pending" {
            return Err("只能处理尚未提交或拒绝的生成提案".into());
        }
        let refs = ctx.user_refs.iter().map(|r| r.node_id).collect();
        let ParsedProposal::Generation(intent) = proposals::validate_call_against_refs(
            &ctx.proposal.call_id,
            &ctx.proposal.name,
            &ctx.proposal.arguments,
            &refs,
        )?
        else {
            return Err("当前提案不属于生成任务".into());
        };
        Ok((thread, ctx, *intent))
    }

    pub(super) fn prepare_director_generation(
        &self,
        thread_id: Id,
        message_id: Id,
        call_id: &str,
        choice: &GenerationChoice,
        plan_id: String,
    ) -> Result<Prepared> {
        let (thread, ctx, mut intent) = self.generation_context(thread_id, message_id, call_id)?;
        let canvas_id = thread.messages[ctx.assistant_idx]
            .canvas_id
            .unwrap_or_default();
        if self.board.active_canvas_id() != canvas_id {
            return Err("请切回提案所属画布再生成".into());
        }
        if !proposals::find_stale_refs(&self.board, &self.root, &ctx.user_refs).is_empty() {
            return Err("提案中的节点、选片或素材已改变，请重新提出生成方案".into());
        }
        if choice.prompt.is_some() || choice.parameters.is_some() {
            let mut updated = ctx.proposal.arguments.clone();
            if let Some(prompt) = &choice.prompt {
                updated["prompt"] = prompt.clone().into();
            }
            if let Some(parameters) = &choice.parameters {
                let object = updated.as_object_mut().ok_or("生成提案无效")?;
                for key in [
                    "aspect_ratio",
                    "resolution",
                    "seconds",
                    "generate_audio",
                    "anchor_strength",
                    "motion_guidance",
                    "negative_prompt",
                    "no_onscreen_text",
                    "shot_scale",
                    "performance_mode",
                    "lip_sync_window",
                ] {
                    object.remove(key);
                }
                let serde_json::Value::Object(mut replacement) =
                    serde_json::to_value(parameters).map_err(|_| "无法读取生成参数")?
                else {
                    return Err("生成参数无效".into());
                };
                // Only the operator can supply a seed. The language model never sees that field.
                replacement.remove("seed");
                object.extend(replacement);
            }
            intent = Intent::parse(&updated)?;
        }
        for value in [choice.service_id.as_deref(), choice.model.as_deref()]
            .into_iter()
            .flatten()
        {
            if value.trim() != value
                || value.is_empty()
                || value.len() > 512
                || value.chars().any(char::is_control)
            {
                return Err("请选择有效的服务和模型".into());
            }
        }
        intent.validate_destination(&self.board)?;
        let mut preview = intent.preview(&self.board, &self.root)?;
        let position = if intent.target_node_id.is_none() {
            let center = self.board.view.world(self.viewport.center());
            let anchor = intent.inputs().next();
            let layout = placement::plan_draft_positions(
                &self.board,
                center,
                &[(anchor, intent.media_kind().default_size())],
            )?;
            Some(layout[0])
        } else {
            None
        };
        let plan = self.project_generation_inputs(&intent, choice)?;
        self.jobs.admission(plan.node)?;
        let estimate = plan.estimate()?;
        preview.seed = plan.options.seed;
        let inputs_digest = plan.request_key(&self.root, plan.options.seed)?;
        let profile_digest =
            sha256_hex(&serde_json::to_vec(&plan.profile).map_err(|_| "无法核对生成模型信息")?);
        let review = GenerationReview {
            plan_id,
            thread_id,
            message_id,
            call_id: call_id.to_owned(),
            preview,
            service_name: plan.profile.name.clone(),
            estimate,
            canvas_id,
            revision: self.revision,
            expires_in_secs: LIFETIME.as_secs(),
            wire_prompt: plan.wire_prompt.clone(),
        };
        let binding = Binding {
            review,
            thread_version: thread.version,
            profile_digest,
            inputs_digest,
        };
        Ok(Prepared {
            thread,
            context: ctx,
            intent,
            position,
            binding,
            plan,
        })
    }

    fn project_generation_inputs(
        &self,
        intent: &Intent,
        choice: &GenerationChoice,
    ) -> Result<Plan> {
        // Never attach project storage to this projection. Its destructor cannot
        // flush a board or clean up files, even when validation returns early.
        let mut local = Session::default();
        local.root = self.root.clone();
        local.services = self.services.clone();
        local.reference_cache = self.reference_cache.clone();
        let kind = intent.media_kind();
        let target = match intent.target_node_id {
            Some(id) => {
                local.board.put(self.node(id)?.clone());
                id
            }
            None => {
                let cursor = self.board.cursor();
                if cursor >= context::MAX_NODE_ID {
                    return Err("画布无法再分配生成节点".into());
                }
                local.board.restore_cursor(cursor);
                local.create(kind, [0., 0.], &intent.title, &intent.prompt)?
            }
        };

        let mut validated_images = std::collections::BTreeMap::<Id, Vec<u8>>::new();
        let mut left = MAX_REFERENCE_BYTES;
        if let Some(pid) = intent.continuity_pack_id {
            let pack = self
                .board
                .continuity_packs
                .get(&pid)
                .ok_or_else(|| format!("找不到一致性锁定包 {pid}"))?
                .clone();
            for (aid, _) in pack.ordered_assets() {
                if let Some(node) = self.board.project_node(aid) {
                    if let Some(rel) = node.image.as_ref()
                        && !validated_images.contains_key(&aid)
                    {
                        let path = crate::stage::check_safe_existing_file(&self.root, rel)?
                            .ok_or_else(|| format!("锁定包资产节点 {aid} 的图片缺失"))?;
                        let bytes = context::read_bounded_file(
                            &path,
                            left.min(context::MAX_SOURCE_IMAGE_BYTES),
                            "锁定包参考图",
                        )?;
                        validate_image_header(&bytes, aid)?;
                        left -= bytes.len();
                        validated_images.insert(aid, bytes);
                    }
                    local.board.put(node.clone());
                }
            }
            if let Some(anchor) = &pack.stage_anchor
                && let Some(stage_node) = self.board.project_node(anchor.stage_node_id)
            {
                local.board.put(stage_node.clone());
            }
            local.board.continuity_packs.insert(pack.id, pack);
        }

        let mut seen_inputs = std::collections::BTreeSet::new();
        for id in intent.inputs() {
            if !seen_inputs.insert(id) {
                continue;
            }
            let mut item = self.node(id)?.clone();
            if intent.is_visual_ref(id) {
                let rel = render::reference_image(&item).ok_or("找不到参考图或封面")?;
                if let std::collections::btree_map::Entry::Vacant(slot) = validated_images.entry(id)
                {
                    let path = crate::stage::check_safe_existing_file(&self.root, &rel)?
                        .ok_or_else(|| format!("节点 {id} 的参考图片或封面缺失"))?;
                    let bytes = context::read_bounded_file(
                        &path,
                        left.min(context::MAX_SOURCE_IMAGE_BYTES),
                        "生成参考图",
                    )?;
                    validate_image_header(&bytes, id)?;
                    left -= bytes.len();
                    slot.insert(bytes);
                }
                item.image = Some(rel);
            }
            local.board.put(item);
            if !local.board.connect(id, target) {
                return Err("生成提案引用无效".into());
            }
        }
        let options = render::Options {
            service_id: choice.service_id.clone(),
            model: choice.model.clone(),
            references: Some(intent.reference_ids.clone()),
            first_frame_id: intent.first_frame_id,
            last_frame_id: intent.last_frame_id,
            text_reference_ids: intent.text_reference_ids.clone(),
            video_reference_ids: intent.video_reference_ids.clone(),
            audio_reference_ids: intent.audio_reference_ids.clone(),
            seed: choice.parameters.as_ref().and_then(|p| p.seed),
            video_mode: intent.video_mode,
            seconds: intent.seconds,
            aspect_ratio: intent.aspect_ratio.clone(),
            resolution: intent.resolution.clone(),
            generate_audio: intent.generate_audio,
            continuity_pack_id: intent.continuity_pack_id,
            anchor_strength: intent.anchor_strength,
            motion_guidance: intent.motion_guidance,
            negative_prompt: intent.negative_prompt.clone(),
            no_onscreen_text: intent.no_onscreen_text,
            shot_scale: intent.shot_scale.clone(),
            performance_mode: intent.performance_mode,
            lip_sync_window: intent.lip_sync_window,
            ..Default::default()
        };
        let mut plan = local.plan_from_inputs(target, kind, &intent.prompt, options)?;
        if plan.frozen.is_none() {
            let mut frozen = Vec::with_capacity(plan.originals.len());
            for (oid, _) in &plan.originals {
                frozen.push(
                    validated_images
                        .get(oid)
                        .cloned()
                        .ok_or("审核的参考图不完整")?,
                );
            }
            plan.frozen = Some(frozen);
        }
        if plan.assets.first_frame.is_none()
            && let Some((fid, _)) = &plan.first_frame
        {
            plan.assets.first_frame = validated_images.get(fid).cloned();
        }
        if plan.assets.last_frame.is_none()
            && let Some((lid, _)) = &plan.last_frame
        {
            plan.assets.last_frame = validated_images.get(lid).cloned();
        }
        Ok(plan)
    }
}

// Bound source dimensions before approval. Decoding, orientation correction
// and PNG encoding use these exact bytes on the worker before any upload.
fn validate_image_header(bytes: &[u8], id: Id) -> Result<()> {
    use image::{ImageDecoder, ImageReader};
    let decoder = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| format!("节点 {id} 的图片格式无法识别"))?
        .into_decoder()
        .map_err(|_| format!("节点 {id} 的图片或封面无效"))?;
    let (width, height) = decoder.dimensions();
    if width == 0
        || height == 0
        || width.max(height) > 16_384
        || u64::from(width) * u64::from(height) > 36_000_000
        || decoder.total_bytes() > 192 * 1024 * 1024
    {
        return Err(format!("节点 {id} 的参考图尺寸超出限制"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "checks.rs"]
mod checks;
