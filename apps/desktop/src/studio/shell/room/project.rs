//! Project navigation reads live pages. Only an explicit selection switches
//! the editing graph. A video in the library is not yet a cut decision.
use super::*;
use crate::canvas::{AssetRole, Node};
use paida_service::{Operation, operations::ProjectCut};

pub(super) fn documents(s: &Studio, storyboards: bool) -> Vec<&Node> {
    if !s.shell.work.production.active {
        return s
            .board
            .nodes
            .values()
            .filter(|n| n.kind == Kind::Text)
            .collect();
    }
    let role = if storyboards {
        AssetRole::Storyboard
    } else {
        AssetRole::Script
    };
    let mut pages = s
        .board
        .project_nodes()
        .filter(|n| n.role() == role)
        .collect::<Vec<_>>();
    pages.sort_by_key(|n| n.id);
    pages
}

pub(super) fn videos(s: &Studio, cut: bool) -> Vec<&Node> {
    if !s.shell.work.production.active {
        return s
            .board
            .nodes
            .values()
            .filter(|n| n.kind == Kind::Video)
            .collect();
    }
    if cut && !s.shell.work.media_bin {
        return s.board.cut_nodes();
    }
    let mut media = s
        .board
        .project_nodes()
        .filter(|n| n.kind == Kind::Video)
        .collect::<Vec<_>>();
    media.sort_by_key(|n| n.id);
    media
}

impl Studio {
    pub(super) fn prepare_project_stage(&mut self, stage: Stage) {
        let selected = self.session.selected.first().copied();
        let is_board = selected
            .and_then(|id| self.board.get(id))
            .is_some_and(|n| n.role() == AssetRole::Storyboard);
        if stage == Stage::Shots {
            self.shell.work.storyboards =
                is_board || !self.board.project_nodes().any(|n| n.kind == Kind::Video);
        }
        if stage == Stage::Edit {
            self.shell.work.media_bin = self.board.cut_nodes().is_empty();
        }
        self.shell.work.offset = 0;
        self.select_local_document(stage);
    }

    fn select_local_document(&mut self, stage: Stage) {
        let storyboard = stage == Stage::Shots && self.shell.work.storyboards;
        let writing = stage == Stage::Script || storyboard;
        let rows = if writing {
            documents(self, storyboard)
        } else {
            videos(self, stage == Stage::Edit)
        };
        let remembered = if writing {
            self.shell.work.script_id
        } else {
            self.shell.work.shot_id
        };
        let valid = |id: &Id| self.board.get(*id).is_some() && rows.iter().any(|n| n.id == *id);
        let id = self
            .session
            .selected
            .first()
            .copied()
            .filter(valid)
            .or(remembered.filter(valid))
            .or_else(|| {
                rows.iter()
                    .find(|n| {
                        self.board.get(n.id).is_some() && (writing || n.roll.main().is_some())
                    })
                    .map(|n| n.id)
            })
            .or_else(|| {
                rows.iter()
                    .find(|n| self.board.get(n.id).is_some())
                    .map(|n| n.id)
            });
        if let Some(id) = id {
            self.focus_document(id);
        } else {
            self.session.selected.clear();
            self.sync_text();
        }
    }

    fn change_collection(&mut self, cut: bool, secondary: bool) {
        if (if cut {
            self.shell.work.media_bin
        } else {
            !self.shell.work.storyboards
        }) == secondary
        {
            return;
        }
        self.sync_text();
        self.deck.stop();
        self.reconcile();
        if cut {
            self.shell.work.media_bin = secondary;
        } else {
            self.shell.work.storyboards = !secondary;
        }
        self.shell.work.offset = 0;
        self.select_local_document(self.shell.work.stage);
    }

    pub(super) fn select_for_cut(&mut self, id: Id, include: bool) {
        let mut ids = self.board.cut_ids();
        if include {
            if ids.contains(&id)
                || self
                    .board
                    .project_node(id)
                    .and_then(|n| n.roll.main())
                    .is_none()
            {
                return;
            }
            ids.push(id);
        } else {
            ids.retain(|&item| item != id);
        }
        if self.edit(Operation::ProjectCut(ProjectCut { node_ids: ids })) {
            self.session.save_soon();
            if self.shell.work.stage == Stage::Edit && !self.shell.work.media_bin {
                self.deck.stop();
                self.reconcile();
                self.select_local_document(Stage::Edit);
            }
        }
    }

    fn shift_clip(&mut self, id: Id, to_left: bool) {
        let mut ids = self.board.cut_ids();
        let Some(idx) = ids.iter().position(|&v| v == id) else {
            return;
        };
        let next = if to_left {
            idx.saturating_sub(1)
        } else {
            (idx + 1).min(ids.len() - 1)
        };
        if idx != next {
            ids.swap(idx, next);
            if self.edit(Operation::ProjectCut(ProjectCut { node_ids: ids })) {
                self.session.save_soon();
            }
        }
    }
}

pub(super) fn tabs(s: &Studio, cut: bool, root: El) -> El {
    let selected = if cut {
        s.shell.work.media_bin
    } else {
        !s.shell.work.storyboards
    };
    let titles = if cut {
        [
            format!("已选片段 {}", s.board.cut_nodes().len()),
            "项目视频".into(),
        ]
    } else {
        [
            format!("故事板 {}", documents(s, true).len()),
            format!("项目视频 {}", videos(s, false).len()),
        ]
    };
    let left = if cut { 122. } else { 76. };
    let mut strip = rect(left, 10., 208., metrics::ROW, radius::CONTROL, INPUT)
        .key("shot-collections")
        .role("group")
        .label("内容范围");
    for (i, title) in titles.into_iter().enumerate() {
        let active = selected == (i == 1);
        let mut tab = controls::action(
            if i == 0 {
                if cut {
                    "cut-sequence"
                } else {
                    "storyboard-list"
                }
            } else {
                "project-videos"
            },
            &title,
            100.,
            metrics::PROMPT_TOOL,
            move |s: &mut Studio, tx| {
                tx.blur();
                s.change_collection(cut, i == 1);
            },
        )
        .a11y_selected(active)
        .radius(radius::ELEMENT)
        .hover(c(TOOL.hover))
        .press(c(TOOL.pressed))
        .child(center(
            &title,
            font::BODY,
            if active { INK } else { LESS },
            100.,
            metrics::PROMPT_TOOL,
        ));
        if active {
            tab = tab.fill(c(PAPER));
        }
        strip = strip.child(tab.absolute(space::XXS + 100. * i as f32, space::XXS));
    }
    root.child(strip)
}

pub(super) fn cut_button(s: &Studio, node: &Node, w: f32, root: El) -> El {
    let id = node.id;
    let included = s.board.cut_nodes().iter().any(|n| n.id == id);
    let (key, title) = if included {
        ("cut-remove", "移出剪辑")
    } else {
        ("cut-add", "加入剪辑")
    };
    root.child(
        controls::button(
            key,
            title,
            96.,
            metrics::HIT,
            !included,
            included || node.roll.main().is_some(),
            move |s: &mut Studio, _| s.select_for_cut(id, !included),
        )
        .absolute(w - 434., space::SM),
    )
}

pub(super) fn edit_summary(s: &Studio, mut bar: El, w: f32, h: f32, clip: Option<&Node>) -> El {
    let clips = s.board.cut_nodes();
    let duration = clips
        .iter()
        .filter_map(|n| n.roll.main())
        .fold(0., |total, c| total + c.duration);
    let summary = format!("已选 {} 个片段  ·  {duration:.1} 秒", clips.len());
    let y = h - 47.;
    let line = box_at(space::MD, y, w - 2. * space::MD, metrics::HIT)
        .key("cut-summary")
        .label(&summary)
        .child(txt(summary, font::BODY, LESS, 0., 7.));
    bar = bar.child(line);
    if !s.shell.work.media_bin
        && let Some(n) = clip
    {
        let id = n.id;
        if let Some(idx) = clips.iter().position(|v| v.id == id) {
            for (i, (key, icon, tip, enabled)) in [
                ("cut-move-left", "left", "前移片段", idx > 0),
                ("cut-move-right", "right", "后移片段", idx + 1 < clips.len()),
            ]
            .into_iter()
            .enumerate()
            {
                bar = bar.child(
                    controls::tool(
                        key,
                        icon,
                        tip,
                        metrics::HIT,
                        metrics::HIT,
                        if enabled {
                            Style::Plain
                        } else {
                            Style::Disabled
                        },
                        move |s: &mut Studio, _| s.shift_clip(id, i == 0),
                    )
                    .absolute(w - 88. + i as f32 * metrics::ROW, y),
                );
            }
        }
    }
    bar
}
