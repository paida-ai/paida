//! Only the local prompt opts into image mentions. Text arriving from
//! other nodes cannot change the upload list or refer to local node IDs.
use crate::{Session, canvas::Id, generation::Driver, session::Result};
use std::{borrow::Cow, collections::BTreeMap};

const PREFIX: &str = "@图片[";

pub fn image_mention(id: Id) -> String {
    format!("{PREFIX}{id}]")
}

pub fn has_image_mentions(text: &str) -> bool {
    text.contains(PREFIX)
}

/// Byte ranges are also used to rebuild atomic chips when opening a project.
pub fn image_mentions(text: &str) -> impl Iterator<Item = (std::ops::Range<usize>, Id)> + '_ {
    text.match_indices(PREFIX).filter_map(|(start, _)| {
        let value = &text[start + PREFIX.len()..];
        let len = value
            .as_bytes()
            .iter()
            .take(21)
            .position(|&ch| ch == b']')?;
        let raw = &value[..len];
        let id = raw.parse::<Id>().ok()?;
        (id != 0 && raw == id.to_string())
            .then_some((start..start + PREFIX.len() + raw.len() + 1, id))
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
    let mut rewritten = String::with_capacity(local.len());
    let mut prior = 0;
    for (range, id) in image_mentions(local) {
        if let Some(&dest) = ids.get(&id) {
            rewritten.push_str(&local[prior..range.start]);
            rewritten.push_str(&image_mention(dest));
            prior = range.end;
        }
    }
    rewritten.push_str(&local[prior..]);
    rewritten
}

impl Session {
    pub(super) fn expand_image_mentions<'a>(
        &self,
        target: Id,
        local: &'a str,
        uploads: &[Id],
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
            if (source != target && !self.board.has_link(source, target))
                || self.board.get(source).is_none_or(|n| n.image.is_none())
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
