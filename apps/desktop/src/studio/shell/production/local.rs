//! Device-local defaults contain only catalog labels and project node IDs.
//! Opening another project, including one with identical IDs, cannot reuse them.
use super::*;
use paida_service::operations::One;
use serde::{Deserialize, Serialize};

const RATIOS: [&str; 6] = ["21:9", "16:9", "4:3", "1:1", "3:4", "9:16"];

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::studio::shell) struct Local {
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ratio: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    saved: Vec<Id>,
}

fn allowed(value: Option<&str>, choices: &[&'static str]) -> Option<&'static str> {
    choices.iter().copied().find(|&v| Some(v) == value)
}

impl Local {
    pub(in crate::studio::shell) fn validated(mut self) -> Self {
        self.style = allowed(self.style.as_deref(), Studio::drama_styles()).map(str::to_owned);
        self.ratio = allowed(self.ratio.as_deref(), &RATIOS).map(str::to_owned);
        let mut seen = std::collections::BTreeSet::new();
        self.saved.retain(|id| *id > 0 && seen.insert(*id));
        self
    }
}

impl Studio {
    fn local_choices(&self) -> Option<&Local> {
        if !self.drama_canvas() {
            return None;
        }
        self.shell.drama_choices.get(&self.session.root)
    }

    fn adjust_choices(&mut self, apply: impl FnOnce(&mut Local)) {
        if !self.drama_canvas() || self.project_transition_pending() {
            return;
        }
        let root = self.session.root.clone();
        let value = self.shell.drama_choices.entry(root.clone()).or_default();
        apply(value);
        if *value == Local::default() {
            self.shell.drama_choices.remove(&root);
        }
        self.shell.save_device();
    }

    pub(in crate::studio) fn drama_style(&self) -> Option<&'static str> {
        allowed(self.local_choices()?.style.as_deref(), Self::drama_styles())
    }

    pub(in crate::studio) fn drama_styles() -> &'static [&'static str] {
        &[
            "国产都市写实",
            "东方武侠",
            "胶片纪实",
            "水墨动画",
            "复古港风",
            "未来科幻",
        ]
    }

    pub(in crate::studio) fn set_drama_style(&mut self, style: Option<&'static str>) {
        self.adjust_choices(|p| p.style = allowed(style, Self::drama_styles()).map(str::to_owned));
    }

    pub(in crate::studio) fn drama_ratio(&self) -> Option<&'static str> {
        allowed(self.local_choices()?.ratio.as_deref(), &RATIOS)
    }

    pub(super) fn drama_ratios() -> [&'static str; 6] {
        RATIOS
    }

    pub(super) fn set_drama_ratio(&mut self, ratio: Option<&'static str>) {
        self.adjust_choices(|p| p.ratio = allowed(ratio, &RATIOS).map(str::to_owned));
    }

    pub(in crate::studio) fn is_tool_saved(&self, id: Id) -> bool {
        self.local_choices().is_some_and(|p| p.saved.contains(&id))
    }

    pub(in crate::studio) fn toggle_saved_tool(&mut self, id: Id) {
        if self.board.get(id).is_none() || !self.drama_canvas() || self.project_transition_pending()
        {
            return;
        }
        let remove = self.is_tool_saved(id);
        self.adjust_choices(|prefs| {
            prefs.saved.retain(|i| *i != id);
            if !remove {
                prefs.saved.insert(0, id);
            }
        });
        self.session.jobs.note(if remove {
            "已从工具箱移除，保留原节点"
        } else {
            "已加入本项目工具箱。再次使用会复制节点，不会提交生成。"
        });
    }

    pub(super) fn saved_tools(&self) -> impl Iterator<Item = &Node> {
        self.local_choices()
            .into_iter()
            .flat_map(|local| local.saved.iter())
            .filter_map(|id| self.board.project_node(*id))
    }

    pub(super) fn reuse_tool(&mut self, id: Id) {
        if self.project_transition_pending()
            || !self.is_tool_saved(id)
            || self.board.project_node(id).is_none()
            || !self.activate_origin(id)
        {
            self.session.jobs.note("找不到收藏的原节点，请重新选择");
            return;
        }
        if self.edit(Operation::Duplicate(One { node_id: id }))
            && let [copy] = self.session.selected.as_slice()
        {
            self.reveal_drama_card(*copy, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_only_allow_builtin_style_and_ratio() {
        let bad = Local {
            style: Some("来自导入文件的额外文字".into()),
            ratio: Some("无限".into()),
            saved: vec![0, 12, 7, 12],
        }
        .validated();
        assert!(bad.style.is_none() && bad.ratio.is_none());
        assert_eq!(bad.saved, [12, 7]);
        let intended = Local {
            style: Some("胶片纪实".into()),
            ratio: Some("3:4".into()),
            saved: vec![8],
        };
        let data = serde_json::to_vec(&intended).unwrap();
        assert_eq!(
            serde_json::from_slice::<Local>(&data).unwrap().validated(),
            intended
        );
    }
}
