//! Only the local prompt opts into image mentions. Text arriving from
//! other nodes cannot change the upload list or refer to local node IDs.
use crate::{Session, canvas::Id, generation::Driver, session::Result};
use std::{borrow::Cow, collections::BTreeMap};

const PREFIX: &str = "@图片[";
const VIDEO: &str = "@视频[";
const AUDIO: &str = "@音频[";

pub fn video_mention(id: Id) -> String {
    format!("{VIDEO}{id}]")
}

pub fn audio_mention(id: Id) -> String {
    format!("{AUDIO}{id}]")
}

pub fn video_mentions(text: &str) -> impl Iterator<Item = (std::ops::Range<usize>, Id)> + '_ {
    markers(text, VIDEO)
}

pub fn audio_mentions(text: &str) -> impl Iterator<Item = (std::ops::Range<usize>, Id)> + '_ {
    markers(text, AUDIO)
}

pub fn image_mention(id: Id) -> String {
    format!("{PREFIX}{id}]")
}

pub fn has_image_mentions(text: &str) -> bool {
    text.contains(PREFIX)
}

/// Byte ranges are also used to rebuild atomic chips when opening a project.
pub fn image_mentions(text: &str) -> impl Iterator<Item = (std::ops::Range<usize>, Id)> + '_ {
    markers(text, PREFIX)
}

fn markers<'a>(
    text: &'a str,
    prefix: &'static str,
) -> impl Iterator<Item = (std::ops::Range<usize>, Id)> + 'a {
    text.match_indices(prefix).filter_map(move |(start, _)| {
        let value = &text[start + prefix.len()..];
        let len = value
            .as_bytes()
            .iter()
            .take(21)
            .position(|&ch| ch == b']')?;
        let raw = &value[..len];
        let id = raw.parse::<Id>().ok()?;
        (id != 0 && raw == id.to_string())
            .then_some((start..start + prefix.len() + raw.len() + 1, id))
    })
}

/// An existing image normally edits itself. When the user points to linked
/// pictures, the default selection must include exactly the ones they named.
pub fn mentioned_images(local: &str, candidates: &[Id]) -> Vec<Id> {
    let mut named = Vec::new();
    for (_, id) in image_mentions(local) {
        if candidates.contains(&id) && !named.contains(&id) {
            named.push(id);
        }
    }
    named
}

/// Rebind local markers during a multi-node copy. Omitted external
/// inputs stay unresolved until the user explicitly connects them.
pub(crate) fn remap(local: &str, ids: &BTreeMap<Id, Id>) -> String {
    let mut result = local.to_owned();
    for prefix in [PREFIX, VIDEO, AUDIO] {
        result = remap_kind(&result, ids, prefix);
    }
    result
}

fn remap_kind(local: &str, ids: &BTreeMap<Id, Id>, prefix: &'static str) -> String {
    let mut rewritten = String::with_capacity(local.len());
    let mut prior = 0;
    for (range, id) in markers(local, prefix) {
        if let Some(&dest) = ids.get(&id) {
            rewritten.push_str(&local[prior..range.start]);
            rewritten.push_str(&format!("{prefix}{dest}]"));
            prior = range.end;
        }
    }
    rewritten.push_str(&local[prior..]);
    rewritten
}

/// Translate only local, explicit chips. The order of independent upload
/// lists is authoritative, including when one source is mentioned twice.
pub fn workflow_prompt(local: &str, images: &[Id], videos: &[Id], audios: &[Id]) -> Result<String> {
    workflow_prompt_with_anchors(local, images, None, None, videos, audios)
}

/// Authoritative `<Picture N>` compilation matching Tela `codecs.cpp:648-665`:
/// `images[0..K]` -> `<Picture 1..K>`, `first_frame` -> `<Picture K+1>`,
/// `last_frame` -> `<Picture K+2>`.
pub fn workflow_prompt_with_anchors(
    local: &str,
    images: &[Id],
    first_frame: Option<Id>,
    last_frame: Option<Id>,
    videos: &[Id],
    audios: &[Id],
) -> Result<String> {
    let mut pictures = Vec::with_capacity(
        images.len() + usize::from(first_frame.is_some()) + usize::from(last_frame.is_some()),
    );
    pictures.extend_from_slice(images);
    if let Some(first) = first_frame {
        pictures.push(first);
    }
    if let Some(last) = last_frame {
        pictures.push(last);
    }
    let mut result = local.to_owned();
    for (prefix, label, ids) in [
        (PREFIX, "Picture", pictures.as_slice()),
        (VIDEO, "Video", videos),
        (AUDIO, "Audio", audios),
    ] {
        if !result.contains(prefix) {
            continue;
        }
        let mut text = String::with_capacity(result.len());
        let mut prior = 0;
        for (range, source) in markers(&result, prefix) {
            let gap = &result[prior..range.start];
            if gap.contains(prefix) {
                return Err("素材标记不完整，请移除后重新插入".into());
            }
            let index = ids
                .iter()
                .position(|&id| id == source)
                .ok_or_else(|| format!("请勾选 {prefix}{source}] 对应的素材，或移除标记"))?
                + 1;
            text.push_str(gap);
            text.push_str(&format!("<{label} {index}>"));
            prior = range.end;
        }
        if result[prior..].contains(prefix) {
            return Err("素材标记不完整，请移除后重新插入".into());
        }
        text.push_str(&result[prior..]);
        result = text;
    }
    Ok(result)
}

pub(super) fn has_av_mentions(text: &str) -> bool {
    text.contains(VIDEO) || text.contains(AUDIO)
}

impl Session {
    pub(super) fn expand_image_mentions<'a>(
        &self,
        target: Id,
        local: &'a str,
        uploads: &[Id],
        pack_assets: &[Id],
        driver: Driver,
    ) -> Result<Cow<'a, str>> {
        if !has_image_mentions(local) {
            return Ok(Cow::Borrowed(local));
        }
        let mut text = String::with_capacity(local.len());
        let mut prior = 0;
        for (range, source) in image_mentions(local) {
            let prefix = &local[prior..range.start];
            if has_image_mentions(prefix) {
                return Err("图片标记不完整，请移除后重新插入".into());
            }
            let in_pack = pack_assets.contains(&source);
            let node = if in_pack {
                self.board.project_node(source)
            } else {
                self.board.get(source)
            };
            if (!in_pack && source != target && !self.board.has_link(source, target))
                || node.is_none_or(|n| n.image.is_none())
            {
                return Err(format!(
                    "图片 [{source}] 已断开或为空，请重新连接或移除标记"
                ));
            }
            let index = uploads
                .iter()
                .position(|&id| id == source)
                .ok_or_else(|| format!("提示词使用了图片 [{source}]，请勾选该图或移除标记"))?
                + 1;
            text.push_str(prefix);
            if driver == Driver::Tela {
                text.push_str(&format!("<Picture {index}>"));
            } else {
                text.push_str(&format!("参考图 {index}"));
            }
            prior = range.end;
        }
        if has_image_mentions(&local[prior..]) {
            return Err("图片标记不完整，请移除后重新插入".into());
        }
        text.push_str(&local[prior..]);
        Ok(Cow::Owned(text))
    }
}
