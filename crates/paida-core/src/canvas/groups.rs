//! Visual grouping metadata stored directly on the board so nodes never carry
//! a duplicated `group_id` that can drift across undo/redo or deserialization.
use super::{Board, Id};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};

pub const GROUP_TITLE_LIMIT: usize = 64;
pub const GROUP_COLOR_COUNT: u8 = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub id: Id,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u8>,
    pub members: BTreeSet<Id>,
}

pub fn validate_group_title(raw: &str) -> Result<String, String> {
    if raw
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err("编组名称不能包含换行或控制字符".into());
    }
    let title = raw.trim();
    if title.is_empty() {
        return Err("请输入编组名称".into());
    }
    if title.chars().count() > GROUP_TITLE_LIMIT {
        return Err(format!("编组名称最多 {GROUP_TITLE_LIMIT} 个字"));
    }
    Ok(title.to_owned())
}

pub fn validate_group_color(color: u8) -> Result<u8, String> {
    if color < GROUP_COLOR_COUNT {
        Ok(color)
    } else {
        Err("编组颜色索引超出范围".into())
    }
}

impl Board {
    pub(super) fn validate_groups(&mut self) -> Result<(), String> {
        let mut seen = HashSet::new();
        for (&key, group) in &mut self.current.groups {
            if key != group.id || group.id > self.next {
                return Err("invalid canvas group id".into());
            }
            group.title = validate_group_title(&group.title)?;
            if let Some(color) = group.color {
                validate_group_color(color)?;
            }
            if group.members.is_empty() {
                return Err("empty canvas group".into());
            }
            for &member in &group.members {
                if !self.current.nodes.contains_key(&member) {
                    return Err("canvas group member missing".into());
                }
                if !seen.insert(member) {
                    return Err("node belongs to multiple canvas groups".into());
                }
            }
        }
        Ok(())
    }

    pub fn group_of(&self, node_id: Id) -> Option<Id> {
        self.groups
            .values()
            .find(|g| g.members.contains(&node_id))
            .map(|g| g.id)
    }

    pub fn group_bounds(&self, group_id: Id) -> Option<[f32; 4]> {
        let group = self.groups.get(&group_id)?;
        let mut l = f32::MAX;
        let mut t = f32::MAX;
        let mut r = f32::MIN;
        let mut b = f32::MIN;
        for &id in &group.members {
            let n = self.nodes.get(&id)?;
            l = l.min(n.pos[0]);
            t = t.min(n.pos[1]);
            r = r.max(n.pos[0] + n.size[0]);
            b = b.max(n.pos[1] + n.size[1]);
        }
        if l == f32::MAX {
            None
        } else {
            Some([l, t, r - l, b - t])
        }
    }

    pub(super) fn detach_from_group(&mut self, node_id: Id) {
        let Some(gid) = self.group_of(node_id) else {
            return;
        };
        if let Some(group) = self.groups.get_mut(&gid) {
            group.members.remove(&node_id);
            if group.members.is_empty() {
                self.groups.remove(&gid);
            }
        }
    }
}
