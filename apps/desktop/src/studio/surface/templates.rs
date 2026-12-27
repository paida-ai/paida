use super::*;
use paida_core::template::TemplateKind;
use paida_service::{
    Operation,
    operations::{ApplyTemplate, TemplateKind as ServiceTemplate},
};
use paida_ui::{
    appearance::Elevation,
    controls::{self as kit, Style},
    tokens::{font, radius, space},
};
use rune::{col, row};

fn to_service(kind: TemplateKind) -> ServiceTemplate {
    match kind {
        TemplateKind::ShotPipeline => ServiceTemplate::ShotPipeline,
        TemplateKind::StoryboardStrip => ServiceTemplate::StoryboardStrip,
        TemplateKind::CharacterSheet => ServiceTemplate::CharacterSheet,
        TemplateKind::SceneLighting => ServiceTemplate::SceneLighting,
    }
}

impl Studio {
    pub(super) fn apply_canvas_template(&mut self, kind: TemplateKind) {
        let [w, h] = self.editor.viewport.get();
        let anchor = self
            .session
            .board
            .view
            .world([(w + self.shell.left(w)) * 0.5, h * 0.5]);
        self.editor.template_open = false;
        let ok = self.edit(Operation::ApplyTemplate(ApplyTemplate {
            template: to_service(kind),
            anchor: Some(anchor),
        }));
        if ok {
            self.session
                .jobs
                .note(format!("已应用「{}」（撤销可整组清空）", kind.title()));
        }
    }
}

fn mini_diagram(kind: TemplateKind, w: f32, h: f32) -> El {
    let bp = kind.blueprint();
    let [bw, bh] = kind.bounds();
    let sx = (w - 28.) / bw.max(1.);
    let sy = (h - 24.) / bh.max(1.);
    let scale = sx.min(sy);
    let ox = (w - bw * scale) * 0.5;
    let oy = (h - bh * scale) * 0.5;
    let mut canvas_el = el()
        .size(w, h)
        .radius(radius::ELEMENT)
        .fill(c(tone::CARD))
        .border(space::HAIR, c(tone::EDGE_SOFT));
    let mut links = rune::Shape::new();
    for &(a, b) in bp.links {
        let na = &bp.nodes[a];
        let nb = &bp.nodes[b];
        let [aw, ah] = na.kind.default_size();
        let [_bw, bh] = nb.kind.default_size();
        links = links.stroke(
            vec![
                [
                    ox + (na.offset[0] + aw) * scale,
                    oy + (na.offset[1] + ah * 0.5) * scale,
                ],
                [
                    ox + nb.offset[0] * scale,
                    oy + (nb.offset[1] + bh * 0.5) * scale,
                ],
            ],
            1.2,
            c(tone::CONNECTOR),
        );
    }
    canvas_el = canvas_el.child(rune::canvas(links).size(w, h).absolute(0., 0.));
    for spec in bp.nodes {
        let [nw, nh] = spec.kind.default_size();
        let tint = match spec.kind {
            Kind::Text => tone::VIOLET,
            Kind::Image => tone::GRID,
            Kind::Video => tone::BLUE,
            Kind::Audio => tone::TAGS[0],
            Kind::Stage3D | Kind::Timeline => tone::BLUE,
        };
        canvas_el = canvas_el.child(
            el().size((nw * scale).max(10.), (nh * scale).max(8.))
                .absolute(ox + spec.offset[0] * scale, oy + spec.offset[1] * scale)
                .radius(3.)
                .fill(c(tint).alpha(0.32))
                .border(1., c(tint).alpha(0.8)),
        );
    }
    canvas_el
}

pub(super) fn overlay(s: &Studio, w: f32, h: f32) -> El {
    let dw = (w - 64.).clamp(480., 760.);
    let cols = if dw >= 660. { 2 } else { 1 };
    let card_w = if cols == 2 {
        (dw - 56.) * 0.5
    } else {
        dw - 40.
    };
    let card_h = 152.;
    let rows = TemplateKind::ALL.len().div_ceil(cols);
    let dh = 86. + rows as f32 * card_h + (rows - 1) as f32 * 14. + 24.;
    let dx = (w - dw) * 0.5;
    let dy = ((h - dh) * 0.5).max(48.);

    let mut panel = el()
        .key("template-picker")
        .role("dialog")
        .label("从模板开始")
        .size(dw, dh)
        .absolute(dx, dy)
        .fill(c(tone::SURF))
        .border(space::HAIR, c(tone::EDGE))
        .radius(radius::TILE)
        .elevation(tone::WINDOW_SHADOW)
        .hit()
        .child(
            row()
                .items_center()
                .gap(8.)
                .absolute(20., 18.)
                .child(controls::glyph("template", 18., tone::BLUE))
                .child(label("从模板开始", font::TITLE, tone::INK)),
        )
        .child(
            label(
                "仅生成节点、连线与编组，不含示例媒体，可一次撤销清空",
                font::CAPTION,
                tone::MUTED,
            )
            .absolute(20., 48.),
        )
        .child(
            kit::tool(
                "template-close",
                "close",
                "关闭模板选择器",
                32.,
                32.,
                Style::Plain,
                |s: &mut Studio, _| s.editor.template_open = false,
            )
            .absolute(dw - 46., 16.),
        );

    for (idx, kind) in TemplateKind::ALL.into_iter().enumerate() {
        let r = idx / cols;
        let col_i = idx % cols;
        let cx = 20. + col_i as f32 * (card_w + 16.);
        let cy = 80. + r as f32 * (card_h + 14.);
        let hot = s.editor.template_hot == idx;
        let bp = kind.blueprint();
        let meta = format!("{} 节点 · {} 连线", bp.nodes.len(), bp.links.len());
        let card = kit::action(
            format!("template-card-{idx}"),
            kind.title(),
            card_w,
            card_h,
            move |s: &mut Studio, _| s.apply_canvas_template(kind),
        )
        .radius(radius::CONTROL)
        .fill(c(if hot { tone::ROW.hover } else { tone::PAPER }).alpha(0.65))
        .border(1., c(if hot { tone::BLUE } else { tone::EDGE_SOFT }))
        .hover_fill(c(tone::ROW.hover))
        .on_hover_change(move |s: &mut Studio, over, tx| {
            if over {
                s.editor.template_hot = idx;
                tx.instant();
            }
        })
        .child(
            col()
                .size(card_w - 20., card_h - 18.)
                .absolute(10., 9.)
                .gap(6.)
                .child(mini_diagram(kind, card_w - 20., 76.))
                .child(
                    row()
                        .items_center()
                        .gap(8.)
                        .child(label(kind.title(), font::CONTROL, tone::INK))
                        .child(label(meta, font::MICRO, tone::MUTED)),
                )
                .child(
                    label(kind.summary(), font::CAPTION, tone::LESS)
                        .max_w(card_w - 24.)
                        .single_line()
                        .truncate(),
                ),
        );
        panel = panel.child(card.absolute(cx, cy));
    }

    el().key("template-overlay")
        .size(w, h)
        .absolute(0., 0.)
        .fill(c(tone::SCRIM).alpha(0.45))
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            s.editor.template_open = false;
            tx.instant();
        })
        .child(panel)
}
