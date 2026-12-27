//! The storyboard is a view of the live video cards connected to its left.
//! Both views use the same project nodes, including the chosen takes.
use super::*;
use paida_ui::glyph::scaled as glyph;
mod actions;
mod authoring;
mod canvas;
pub(super) use actions::Action;
pub(super) use authoring::Stories;
use authoring::clips;

fn active(s: &Studio, id: Id, nodes: &[&Node]) -> usize {
    s.shell
        .work
        .production
        .stories
        .selected
        .get(&id)
        .and_then(|pick| nodes.iter().position(|node| node.id == *pick))
        .unwrap_or(0)
}

fn story_label(ic: &str, text: &str, w: f32, z: f32) -> El {
    rune::row()
        .size(w * z, metrics::HIT * z)
        .center()
        .gap(space::XXS * z)
        .child(glyph(ic, font::SECTION * z, drama::INK))
        .child(label(text, font::BODY * z, drama::INK).single_line())
}

pub(in crate::studio) fn storyboard_card(s: &Studio, n: &Node, card: El, size: [f32; 2]) -> El {
    if s.shell.work.production.stories.screen == Some(n.id) {
        return card;
    }
    canvas::content(s, n, card, size, false)
}

const BAR_WIDTH: f32 = 246.;

fn header(s: &Studio, id: Id, x: f32, y: f32, screen: bool) -> El {
    let nodes = clips(s, id);
    let video = nodes.get(active(s, id, &nodes)).map_or(0, |n| n.id);
    let tiled = s.shell.work.production.stories.tiled.contains(&id);
    let mode = if tiled {
        "平铺模式"
    } else {
        "单片段模式"
    };
    let mut bar = rect(x, y, BAR_WIDTH, drama::STORY_BAR, radius::MENU, drama::BAR)
        .border(space::HAIR, c(drama::BAR_EDGE))
        .role("toolbar")
        .label("分镜故事板")
        .key("storyboard-toolbar")
        .elevation(BUTTON_SHADOW)
        .child(super::super::panel_backing(BAR_WIDTH, drama::STORY_BAR))
        .child(border(126., 14., space::HAIR, space::SM));
    for (key, ic, name, which, left, width) in [
        (
            "storyboard-mode",
            "list",
            mode,
            Menu::StoryView(id),
            4.,
            118.,
        ),
        (
            "storyboard-export",
            "download",
            "导出",
            Menu::StoryExport(id, video),
            130.,
            76.,
        ),
    ] {
        let open = s
            .shell
            .work
            .production
            .menu
            .is_some_and(|(m, _)| m == which);
        let mut button =
            controls::action(key, name, width, metrics::HIT, move |s: &mut Studio, tx| {
                s.finish_story_edit(tx);
                s.shell
                    .work
                    .production
                    .show_menu(which, [x + left, y + drama::STORY_BAR]);
            })
            .a11y_selected(open)
            .hover(c(drama::ACTION.hover))
            .press(c(drama::ACTION.pressed))
            .radius(radius::ELEMENT);
        if open {
            button = button.fill(c(drama::SELECTED));
        }
        bar = bar.child(
            button
                .child(
                    rune::row()
                        .size(width, metrics::HIT)
                        .center()
                        .child(story_label(ic, name, width - space::LG, 1.))
                        .child(glyph("down", font::CAPTION, drama::INK)),
                )
                .absolute(left, space::XXS),
        );
    }
    bar.child(
        controls::tool(
            "storyboard-expand",
            if screen { "float-hide" } else { "float-expand" },
            if screen {
                "退出全屏编辑"
            } else {
                "全屏编辑"
            },
            metrics::HIT,
            metrics::HIT,
            Style::Plain,
            move |s: &mut Studio, tx| s.run_story(id, video, Action::Screen, tx),
        )
        .absolute(BAR_WIDTH - metrics::ROW, space::XXS),
    )
}

impl Studio {
    pub(in crate::studio) fn storyboard_inspector(
        &self,
        n: &Node,
        w: f32,
        h: f32,
        stage: El,
    ) -> El {
        if self.shell.work.production.stories.screen.is_some() {
            return stage;
        }
        let [x, y] = self.location(n.id);
        let center = x + n.size[0] * self.board.view.zoom * 0.5;
        let min = self.shell.left(w) + space::SM;
        let px = (center - BAR_WIDTH * 0.5).clamp(min, (w - BAR_WIDTH - space::SM).max(min));
        let py = (y - 84.).clamp(104., (h - 130.).max(104.));
        stage.child(header(self, n.id, px, py, false))
    }

    pub(in crate::studio::shell) fn story_screen(&self, w: f32, h: f32, root: El) -> El {
        let Some(id) = self
            .shell
            .work
            .production
            .stories
            .screen
            .filter(|id| self.valid_story(*id))
        else {
            return root;
        };
        let n = &self.board.nodes[&id];
        let top = metrics::TITLE_BAR + space::SM;
        let y = top + drama::STORY_BAR + space::MD;
        let z = ((w - 2. * space::XL) / 1200.)
            .min((h - y - space::XL) / 680.)
            .clamp(0.18, 1.75);
        let [cw, ch] = [1200. * z, 680. * z];
        let content = canvas::content(
            self,
            n,
            el().size(cw, ch)
                .fill(c(drama::STORY))
                .radius(radius::PANEL)
                .clip_rounded(radius::PANEL),
            [cw, ch],
            true,
        );
        let overlay = el()
            .size(w, h)
            .key("storyboard-fullscreen")
            .role("dialog")
            .label("全屏编辑分镜故事板")
            .modal_tx(true, |s: &mut Studio, tx| {
                if s.shell.work.production.stories.input.is_composing() {
                    return;
                }
                let was_editing = s.shell.work.production.stories.input.focused
                    || tx.focused() == Some("story-prompt");
                s.finish_story_edit(tx);
                if !was_editing {
                    s.shell.work.production.stories.screen = None;
                }
                tx.instant();
            })
            .child(super::super::panel_backing(w, h).fill(c(drama::CANVAS)))
            .child(
                txt(&n.title, font::LEAD, drama::INK, space::XL, top + space::SM)
                    .single_line()
                    .max_w(((w - BAR_WIDTH) * 0.5 - space::XL * 2.).max(10.))
                    .truncate_fade(),
            )
            .child(content.absolute((w - cw) * 0.5, y + (h - y - ch) * 0.5))
            .child(header(self, id, (w - BAR_WIDTH) * 0.5, top, true));
        el().size(w, h)
            .child(root.inert())
            .child(overlay.absolute(0., 0.))
    }
}
