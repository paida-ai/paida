//! Short-drama entry points use an existing project stage. Editing a camera,
//! importing geometry or applying an action remains a deliberate stage action.
use super::*;
use paida_core::canvas::Id;
use paida_feature_stage3d::{LeftTab, StageMode};
use paida_ui::{
    controls::action,
    glyph::scaled,
    paint::label,
    tokens::{drama as ink, metrics, space},
};

#[derive(Clone, Copy, PartialEq)]
enum Launch {
    Open,
    Upload,
    Assets,
    Set,
    Preview,
    Motion,
    Model,
}
impl Launch {
    fn describe(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::Open => ("open", "打开导演台", "expand", "打开此节点的 3D 导演台"),
            Self::Upload => ("upload", "上传", "export", "在这个片场导入本机 GLB 模型"),
            Self::Assets => ("assets", "素材库", "folder", "打开项目共享模型库"),
            Self::Set => ("set", "3D 搭景", "cube", "打开物体库，布置场景"),
            Self::Preview => ("preview", "3D 预演", "stage3d", "打开动态预演和机位时间轴"),
            Self::Motion => (
                "motion",
                "生成人物动作",
                "person",
                "在动作库中选择动作，应用到片场角色",
            ),
            Self::Model => (
                "seed",
                "Seed 3D 建模",
                "cubes",
                "尚未接入 Seed 3D 建模服务，可上传本机 GLB 模型",
            ),
        }
    }
    fn run(self, s: &mut Studio, id: Id, tx: &mut Tx) {
        if self == Self::Model
            || s.project_transition_pending()
            || s.prompt_composing()
            || !s
                .board
                .get(id)
                .is_some_and(|n| n.kind == crate::canvas::Kind::Stage3D)
        {
            return;
        }
        s.sync_text();
        s.editor.selected_link = None;
        s.session.selected = vec![id];
        s.after_edit();
        tx.blur();
        s.stage_open(id);
        tx.instant();
        if s.stage3d.ui.open_node_id != Some(id) {
            return;
        }
        if self != Self::Open {
            s.stage3d.ui.left_collapsed = false;
            s.stage3d.asset_search = rune::TextEdit::new("");
        }
        match self {
            Self::Open | Self::Model => {}
            Self::Upload | Self::Assets | Self::Set => {
                s.stage3d.ui.left_tab = LeftTab::Props;
                s.stage3d.ui.asset_subfilter = if self == Self::Assets { 4 } else { 0 };
                if self == Self::Upload {
                    s.stage_import_glb_dialog(tx);
                }
            }
            Self::Preview => {
                s.stage3d.ui.set_mode(StageMode::Dynamic);
                s.stage3d.ui.left_tab = LeftTab::Cameras;
                s.stage3d.ui.asset_subfilter = 1;
            }
            Self::Motion => {
                s.stage3d.ui.set_mode(StageMode::Dynamic);
                s.stage3d.ui.left_tab = LeftTab::Actors;
                s.stage3d.ui.asset_subfilter = 2;
                if let Some(actor) = s.stage3d.scene.as_ref().and_then(|v| v.actors.first()) {
                    s.stage3d.ui.select_entity(Some(actor.id.clone()));
                } else {
                    s.stage3d.set_notice("请先添加角色，再从动作库选择动作");
                }
            }
        }
        s.stage3d.bump();
    }
    fn button(self, id: Id, z: f32, media: bool) -> El {
        let (suffix, name, glyph, hint) = self.describe();
        let key = format!("stage3d-{suffix}-{id}");
        let primary = matches!(self, Self::Upload | Self::Assets | Self::Open);
        let (w, h) = match self {
            Self::Open => (118. * z, 32. * z),
            Self::Upload | Self::Assets => (160. * z, metrics::ROW * z),
            _ => (170. * z, 30. * z),
        };
        let enabled = self != Self::Model;
        let fg = if media {
            tone::ON_MEDIA
        } else if !enabled {
            tone::DISABLED
        } else if primary {
            ink::INK
        } else {
            ink::MUTED
        };
        let base = if enabled {
            action(&key, name, w, h, move |s: &mut Studio, tx| {
                self.run(s, id, tx)
            })
            .hover_fill(c(if media {
                tone::MEDIA_BUTTON
            } else {
                ink::ACTION.hover
            }))
            .press_fill(c(if media {
                tone::MEDIA
            } else {
                ink::ACTION.pressed
            }))
        } else {
            el().size(w, h)
                .key(key.clone())
                .role("button")
                .label(format!("{name} · {hint}"))
                .disabled(true)
        };
        let base = if media {
            base.fill(c(tone::SCRIM).alpha(0.72))
                .focus_ring(1.5, 1., c(tone::ON_MEDIA))
        } else if primary {
            base.fill(c(ink::CONTROL))
        } else {
            base
        };
        let cell = base.center().radius(radius::ELEMENT * z).child(
            row()
                .items_center()
                .gap(space::XS * z)
                .child(scaled(glyph, font::SECTION * z, fg))
                .child(label(
                    name,
                    if self == Self::Open {
                        font::BODY * z
                    } else {
                        font::CONTROL * z
                    },
                    fg,
                )),
        );
        paida_ui::hint::<Studio>(cell, &key, hint)
    }
}

pub(super) fn view(s: &Studio, n: &Node, [x, y, w, h]: [f32; 4]) -> El {
    let id = n.id;
    let active = s.session.selected.as_slice() == [id];
    let below = s.editor.viewport.get()[1]
        - y
        - crate::studio::panel::drama_composer_reserve(n.kind)
        - space::XS;
    let room = if active && !s.moving_nodes() && below >= 118. {
        h.min(below)
    } else {
        h
    };
    let z = if active && w >= 140. && room >= 118. {
        s.board
            .view
            .zoom
            .max(0.4)
            .min(w / 326.)
            .min(room / 294.)
            .min(1.5)
    } else {
        s.board.view.zoom.min(w / 326.).min(h / 312.).min(1.5)
    };
    let corner = radius::CONTROL * z;
    let mut card = el()
        .key(format!("stage3d-card-{id}"))
        .size(w, h)
        .radius(corner)
        .clip_rounded(corner)
        .on_secondary_press_local(move |s: &mut Studio, p, tx| {
            s.open_node_popup(id, [x + p.x, y + p.y]);
            tx.instant();
        });
    let stage = n.stage.as_ref();
    let poster = stage.and_then(|v| v.poster.as_deref());
    let ready = poster.is_some_and(|file| s.session.root.join(file).is_file());
    if let Some(file) = poster.filter(|_| ready) {
        let px = s.source_picture(file, w.max(h).clamp(240., 640.));
        card = card
            .fill(c(tone::MEDIA_TILE))
            .pixels_fit(px.pixels(), SurfaceFit::Fit);
        if z >= 0.4 && !s.session.jobs.waiting(id) {
            let count = stage.map_or(1, |v| v.camera_count.max(1));
            card = card.child(
                row()
                    .absolute(space::SM * z, space::SM * z)
                    .h(space::XL * z)
                    .px(space::XS * z)
                    .gap(space::XXS * z)
                    .items_center()
                    .radius(radius::SMALL * z)
                    .fill(c(tone::SCRIM).alpha(0.66))
                    .child(scaled("stage3d", font::CONTROL * z, tone::ON_MEDIA))
                    .child(label(
                        format!("3D · {count} 机位"),
                        font::CAPTION * z,
                        tone::ON_MEDIA,
                    )),
            );
        }
    } else {
        card = card.linear_gradient(
            3. * std::f32::consts::FRAC_PI_4,
            [(0., c(ink::CARD)), (1., c(ink::SCREEN))],
        );
        if z < 0.4 {
            return card
                .center()
                .child(scaled("stage3d", (h * 0.18).min(32.), ink::PLACEHOLDER));
        }
        if poster.is_some() {
            card = card.center().child(label(
                "机位预览图缺失，请打开导演台检查场景",
                font::BODY * z,
                ink::MUTED,
            ));
        } else {
            let center = w * 0.5;
            let top = (room - 320. * z) * 0.5;
            card = card
                .child(
                    Launch::Upload
                        .button(id, z, false)
                        .absolute(center - 80. * z, top + 24. * z),
                )
                .child(
                    Launch::Assets
                        .button(id, z, false)
                        .absolute(center - 80. * z, top + 68. * z),
                )
                .child(
                    el().size(180. * z, 28. * z)
                        .absolute(center - 90. * z, top + 114. * z)
                        .center()
                        .child(label("你还可以试试", font::BODY * z, ink::PLACEHOLDER)),
                );
            for (i, item) in [Launch::Set, Launch::Preview, Launch::Motion, Launch::Model]
                .into_iter()
                .enumerate()
            {
                card = card.child(
                    item.button(id, z, false)
                        .absolute(center - 85. * z, top + (142. + i as f32 * 30.) * z),
                );
            }
        }
    }
    if z >= 0.4 {
        card = card.child(
            Launch::Open
                .button(id, z, ready)
                .absolute(w - 130. * z, room - 44. * z),
        );
    }
    card
}
