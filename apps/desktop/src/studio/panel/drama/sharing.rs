//! The media and manuscript toolbars expose the same project-bound commands.
//! A saved tool is a reference to the original, not a copy or a paid job.
use super::*;
use draw::{action, item_text, symbol};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Share {
    Sync,
    Send,
    Save,
}
impl Share {
    pub(super) const ACTIONS: [Self; 3] = [Self::Sync, Self::Send, Self::Save];
    pub(super) fn width(self) -> f32 {
        match self {
            Self::Sync => 121.,
            Self::Send => 129.,
            Self::Save => 94.,
        }
    }
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Sync => "shot-sync",
            Self::Send => "shot-send-copy",
            Self::Save => "shot-toolbox",
        }
    }
    fn perform(self, s: &mut Studio, id: Id, tx: &mut Tx) {
        if s.project_transition_pending()
            || !s.drama_canvas()
            || !s.session.selected.contains(&id)
            || s.prompt_composing()
        {
            return;
        }
        s.draft.close_popover();
        s.sync_text();
        match self {
            Self::Save if s.current() == Some(id) => s.toggle_saved_tool(id),
            Self::Send => s.send_to_canvas(id, tx),
            _ => return,
        }
        tx.instant();
    }
    pub(super) fn button(self, s: &Studio, id: Id, w: f32, h: f32, compact: bool) -> El {
        let saved = self == Self::Save && s.is_tool_saved(id);
        let (name, tip, icon, reason) = match self {
            Self::Sync => (
                "创建同步块",
                "创建同步块",
                "sync",
                Some("当前项目不支持跨节点同步块"),
            ),
            Self::Send => (
                "发送到其他画布",
                "发送到其他画布 · 选择目标画布",
                "send-copy",
                s.send_to_canvas_reason(id),
            ),
            Self::Save if saved => ("从工具箱移除", "从工具箱移除 · 保留原节点", "toolbox", None),
            Self::Save => (
                "添加到工具箱",
                "添加到工具箱 · 在本项目内复用时独立复制",
                "toolbox",
                None,
            ),
        };
        let reason = reason.or_else(|| s.prompt_composing().then_some("请先确认当前输入"));
        let color = if reason.is_some() {
            ink::PLACEHOLDER
        } else {
            ink::INK
        };
        let mut content = row().size(w, h).gap(space::XXS).center();
        if compact || self != Self::Save {
            content = content.child(symbol(icon, font::SECTION, color));
        }
        if !compact {
            content = content.child(item_text(name, font::BODY, color));
            if self == Self::Sync {
                content = content.child(symbol("help", font::BODY, color));
            }
        }
        action(self.key(), tip, w, h, saved, reason, move |s, tx| {
            self.perform(s, id, tx)
        })
        .child(content)
    }
}
pub(in crate::studio::panel) fn send_selection(s: &Studio, id: Id) -> El {
    Share::Send.button(s, id, 30., 30., true)
}
