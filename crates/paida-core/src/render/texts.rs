//! Text sent with a media request is selected independently from image data.
//! Never concatenate sources into editable node state or the recovery journal.
use crate::{
    Session,
    canvas::{Id, Kind},
    generation::{Driver, MAX_MEDIA_PROMPT_BYTES},
    session::Result,
};
use std::collections::BTreeSet;

pub(super) struct MediaPrompt {
    pub(super) wire: String,
    pub(super) source_chars: usize,
}

impl Session {
    /// Only committed text bodies on this canvas are eligible. No drafts,
    /// grandchildren, captions, media prompts or implicit conversation history.
    pub fn linked_texts(&self, id: Id) -> Vec<Id> {
        self.board
            .inputs(id)
            .into_iter()
            .filter(|&source| {
                source != id
                    && self.board.get(source).is_some_and(|node| {
                        node.kind == Kind::Text && !node.prompt.trim().is_empty()
                    })
            })
            .collect()
    }

    /// Preserve the order of the selected result, then append other current
    /// inputs. Historical IDs alone never make a node an eligible source.
    pub fn ordered_text_inputs(&self, id: Id) -> Vec<Id> {
        let connected = self.linked_texts(id);
        let Some(origin) = self.board.get(id).and_then(|n| match n.kind {
            Kind::Image => n.generation.as_ref(),
            Kind::Video => n.roll.main()?.generation.as_ref(),
            _ => None,
        }) else {
            return connected;
        };
        let mut remaining = BTreeSet::from_iter(connected);
        let mut ordered = Vec::with_capacity(remaining.len());
        for &source in &origin.text_reference_ids {
            if remaining.remove(&source) {
                ordered.push(source);
            }
        }
        ordered.extend(remaining);
        ordered
    }

    /// Only inherit a still-live edge on this canvas, including when results
    /// are recovered as new nodes after an interruption.
    pub(super) fn inherit_text_links(&mut self, from: Id, dest: Id, sources: &[Id]) -> bool {
        let mut intact = true;
        for &source in sources {
            if self.board.has_link(source, from)
                && self.board.get(source).is_some_and(|n| n.kind == Kind::Text)
            {
                self.board.connect(source, dest);
            } else {
                intact = false;
            }
        }
        intact
    }

    /// The review sheet and dispatch use the very same validation and order.
    /// This is local only. The public generation plan never contains this text.
    pub fn preview_media_prompt(
        &self,
        target: Id,
        local: &str,
        sources: &[Id],
        uploads: &[Id],
        driver: Driver,
    ) -> Result<String> {
        Ok(self
            .media_prompt(target, local, sources, uploads, &[], driver)?
            .wire)
    }

    pub fn preview_workflow_prompt(
        &self,
        target: Id,
        local: &str,
        sources: &[Id],
        images: &[Id],
        videos: &[Id],
        audios: &[Id],
    ) -> Result<String> {
        Ok(self
            .workflow_media_prompt(target, local, sources, images, &[], None, None, videos, audios)?
            .wire)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn workflow_media_prompt(
        &self,
        target: Id,
        local: &str,
        sources: &[Id],
        images: &[Id],
        pack_assets: &[Id],
        first_frame: Option<Id>,
        last_frame: Option<Id>,
        videos: &[Id],
        audios: &[Id],
    ) -> Result<MediaPrompt> {
        let mut seen = BTreeSet::new();
        let mut all_images = images.to_vec();
        if let Some(f) = first_frame {
            all_images.push(f);
        }
        if let Some(l) = last_frame {
            all_images.push(l);
        }
        for (ids, kind) in [
            (all_images.as_slice(), Kind::Image),
            (videos, Kind::Video),
            (audios, Kind::Audio),
        ] {
            for &id in ids {
                if !seen.insert(id) {
                    return Err("请勿重复引用同一个素材节点".into());
                }
                let in_pack = kind == Kind::Image && pack_assets.contains(&id);
                let own_image = id == target && kind == Kind::Image;
                if !in_pack && !own_image && (id == target || !self.board.has_link(id, target)) {
                    return Err("请先将所选参考素材直接连入当前节点".into());
                }
                let item = if in_pack {
                    self.board
                        .project_node(id)
                        .ok_or_else(|| format!("找不到锁定包资产节点 {id}"))?
                } else {
                    self.node(id)?
                };
                let ready = match kind {
                    Kind::Image => item.image.is_some(),
                    Kind::Video => item.kind == kind && item.roll.main().is_some(),
                    Kind::Audio => item.kind == kind && item.audio.is_some(),
                    _ => false,
                };
                if !ready {
                    return Err(format!("参考节点 {id} 为空或类型不符，请重新选择"));
                }
            }
        }
        let wire = super::workflow_prompt_with_anchors(
            local,
            images,
            first_frame,
            last_frame,
            videos,
            audios,
        )?;
        self.compose_media_prompt(target, &wire, sources)
    }

    pub(super) fn media_prompt(
        &self,
        target: Id,
        local: &str,
        sources: &[Id],
        uploads: &[Id],
        pack_assets: &[Id],
        driver: Driver,
    ) -> Result<MediaPrompt> {
        if local.len() > MAX_MEDIA_PROMPT_BYTES {
            return Err(format!("生成提示词不能超过 {MAX_MEDIA_PROMPT_BYTES} 字节"));
        }
        if super::mentions::has_av_mentions(local) {
            return Err("当前模型不支持视频或音频标记，请选择全能参考工作流".into());
        }
        let expanded = self.expand_image_mentions(target, local, uploads, pack_assets, driver)?;
        self.compose_media_prompt(target, &expanded, sources)
    }

    fn compose_media_prompt(&self, target: Id, local: &str, sources: &[Id]) -> Result<MediaPrompt> {
        if local.len() > MAX_MEDIA_PROMPT_BYTES {
            return Err(format!("生成提示词不能超过 {MAX_MEDIA_PROMPT_BYTES} 字节"));
        }
        if sources.is_empty() {
            return Ok(MediaPrompt {
                wire: local.to_owned(),
                source_chars: 0,
            });
        }
        let mut seen = BTreeSet::new();
        let mut wire = String::new();
        let mut source_chars = 0;
        for &id in sources {
            if id == target || !self.board.has_link(id, target) {
                return Err("文字参考只能选择本画布直接连入的文本节点".into());
            }
            if !seen.insert(id) {
                return Err("请勿重复引用同一个文本节点".into());
            }
            let node = self.node(id)?;
            let text = node.prompt.trim();
            if node.kind != Kind::Text || text.is_empty() {
                return Err("请选择已有正文的文本节点".into());
            }
            append(&mut wire, text)?;
            source_chars += text.chars().count();
        }
        if !local.trim().is_empty() {
            append(&mut wire, local.trim())?;
        }
        Ok(MediaPrompt { wire, source_chars })
    }
}

fn append(target: &mut String, text: &str) -> Result<()> {
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err("生成内容包含无法发送的控制字符".into());
    }
    let gap = if target.is_empty() { "" } else { "\n\n" };
    if target.len() + gap.len() + text.len() > MAX_MEDIA_PROMPT_BYTES {
        return Err(format!(
            "参考正文与指令合计不能超过 {MAX_MEDIA_PROMPT_BYTES} 字节，请缩短或取消部分引用"
        ));
    }
    target.push_str(gap);
    target.push_str(text);
    Ok(())
}
