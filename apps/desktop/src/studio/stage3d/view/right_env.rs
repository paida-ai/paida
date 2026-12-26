//! 1:1 Jimeng-aligned Environment & 3-Point Studio Lighting Inspector (`属性` when
//! no entity is selected, matching `jm_deep_00.png` & `jm_deep_20_cam_view.png`):
//! - `环境预设` dropdown (`影棚 / 暗调影棚 / 明亮影棚 / 2D 平面图 / 360° 全景`)
//! - `背景颜色` & `地面颜色` swatches + `#HEX`
//! - `显示地面`, `地面不透明度 %`, `曝光`, `显示网格`
//! - `主光` (`灯光颜色`, `强度`, `水平角度`, `仰角`, `阴影`), `补光`, `轮廓光`
//! - `实尺房间校准` & `全机位连拍`
use super::right_widgets::{color_swatch_row, scrub_field, section_hdr, toggle_row};
use crate::studio::{Studio, controls::glyph};
use paida_core::stage3d::{BackgroundMode, GeometrySource, StageOp, StageScene};
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, Swatch, font, radius},
};
use rune::{Cursor, El, Tx, col, el, row};

const BG_PALETTE: &[([u8; 3], &str, Swatch)] = &[
    ([23, 23, 23], "#171717", tone::MEDIA),
    ([12, 12, 16], "#0C0C10", tone::SCRIM),
    ([32, 36, 44], "#20242C", tone::MEDIA_TILE),
    ([26, 38, 52], "#1A2634", tone::ACCENT_SOFT),
];

const GROUND_PALETTE: &[([u8; 3], &str, Swatch)] = &[
    ([36, 36, 36], "#242424", tone::MEDIA_TILE),
    ([22, 22, 26], "#16161A", tone::MEDIA),
    ([48, 52, 58], "#30343A", tone::MEDIA_BUTTON),
];

const LIGHT_PALETTE: &[([u8; 3], &str, Swatch)] = &[
    ([255, 255, 255], "#FFFFFF", tone::ON_MEDIA),
    ([255, 234, 206], "#FFEACE", tone::WARNING),
    ([206, 228, 255], "#CEE4FF", tone::MEDIA_ACTIVE),
    ([224, 212, 255], "#E0D4FF", tone::VIOLET),
];

pub(super) fn build(s: &Studio, scene: &StageScene, w: f32) -> El {
    let env = &scene.environment;
    let mut stack = col().w(w).gap(8.0);

    // 1. `环境预设` dropdown selector (`影棚 v`)
    let preset_name = match env.bg_mode {
        BackgroundMode::Color if env.bg_color[0] <= 16 => "暗调影棚",
        BackgroundMode::Color if env.bg_color[0] >= 30 => "明亮影棚",
        BackgroundMode::Color => "影棚",
        BackgroundMode::Image => "2D 平面背景",
        BackgroundMode::Panorama => "360° 全景背景",
    };
    stack = stack
        .child(caption("环境预设", 10.5, font::NORMAL, tone::MUTED))
        .child(
            row()
                .key("stage3d-env-preset-dd")
                .button_role()
                .label(format!("环境预设：{preset_name}"))
                .size(w, 26.0)
                .px(10.0)
                .items_center()
                .radius(5.0)
                .fill(c(tone::CARD))
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(caption(preset_name, font::MICRO, font::MEDIUM, tone::INK))
                .child(el().grow(1.0))
                .child(glyph(
                    if s.stage3d.ui.env_preset_menu_open {
                        "up"
                    } else {
                        "drop"
                    },
                    10.0,
                    tone::MUTED,
                ))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.env_preset_menu_open = !s.stage3d.ui.env_preset_menu_open;
                    tx.instant();
                }),
        );

    if s.stage3d.ui.env_preset_menu_open {
        let mut menu = col()
            .w(w)
            .px(4.0)
            .py(4.0)
            .gap(2.0)
            .radius(radius::SMALL)
            .fill(c(tone::PANEL))
            .border(1.0, c(tone::EDGE));
        let options: &[(&str, &str, BackgroundMode, [u8; 3], f32)] = &[
            (
                "stage3d-bg-color",
                "影棚（默认）",
                BackgroundMode::Color,
                [23, 23, 23],
                1.05,
            ),
            (
                "stage3d-bg-dark",
                "暗调影棚",
                BackgroundMode::Color,
                [12, 12, 16],
                0.92,
            ),
            (
                "stage3d-bg-bright",
                "明亮影棚",
                BackgroundMode::Color,
                [34, 36, 42],
                1.22,
            ),
            (
                "stage3d-bg-image",
                "2D 平面图",
                BackgroundMode::Image,
                [23, 23, 23],
                1.05,
            ),
            (
                "stage3d-bg-pano",
                "360° 全景",
                BackgroundMode::Panorama,
                [23, 23, 23],
                1.05,
            ),
        ];
        for &(key, name, mode, bg, exp) in options {
            menu = menu.child(
                row()
                    .key(key)
                    .button_role()
                    .label(name)
                    .w(w - 10.0)
                    .h(24.0)
                    .px(8.0)
                    .items_center()
                    .radius(4.0)
                    .hover(c(tone::HOVER))
                    .cursor(Cursor::Pointer)
                    .child(caption(name, font::MICRO, font::NORMAL, tone::INK))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.stage_apply_ops(
                            &[
                                StageOp::SetEnvironment {
                                    bg_mode: Some(mode),
                                    bg_color: Some(bg),
                                    bg_source_node: None,
                                    bg_image: None,
                                    ground_visible: None,
                                    ground_snap: None,
                                    ground_opacity: None,
                                    ground_height: None,
                                    show_labels: None,
                                    show_skeleton: None,
                                    key_light_intensity: None,
                                    key_light_yaw_deg: None,
                                    key_light_pitch_deg: None,
                                    fill_light_intensity: None,
                                },
                                StageOp::SetStudioLighting {
                                    ground_color: None,
                                    exposure: Some(exp),
                                    shadows_enabled: None,
                                    key_light_color: None,
                                    fill_light_color: None,
                                    rim_light_intensity: None,
                                    rim_light_color: None,
                                },
                            ],
                            false,
                        );
                        s.stage3d.ui.env_preset_menu_open = false;
                        tx.instant();
                    }),
            );
        }
        stack = stack.child(menu);
    }

    // 2. 背景颜色 + 地面颜色 + 显示地面 + 地面不透明度 + 曝光 + 显示网格
    let (bg_hex, bg_sw) = rgb_hex_swatch(env.bg_color, BG_PALETTE);
    let (gr_hex, gr_sw) = rgb_hex_swatch(env.ground_color, GROUND_PALETTE);
    let bg_cur = env.bg_color;
    let gr_cur = env.ground_color;

    stack = stack
        .child(color_swatch_row(
            "stage3d-env-bg-color",
            "背景颜色",
            bg_sw,
            &bg_hex,
            w,
            move |s, tx| {
                let next = next_in_palette(bg_cur, BG_PALETTE);
                s.stage_apply_ops(
                    &[StageOp::SetEnvironment {
                        bg_mode: None,
                        bg_color: Some(next),
                        bg_source_node: None,
                        bg_image: None,
                        ground_visible: None,
                        ground_snap: None,
                        ground_opacity: None,
                        ground_height: None,
                        show_labels: None,
                        show_skeleton: None,
                        key_light_intensity: None,
                        key_light_yaw_deg: None,
                        key_light_pitch_deg: None,
                        fill_light_intensity: None,
                    }],
                    false,
                );
                tx.instant();
            },
            None,
        ))
        .child(color_swatch_row(
            "stage3d-env-ground-color",
            "地面颜色",
            gr_sw,
            &gr_hex,
            w,
            move |s, tx| {
                let next = next_in_palette(gr_cur, GROUND_PALETTE);
                s.stage_apply_ops(
                    &[StageOp::SetStudioLighting {
                        ground_color: Some(next),
                        exposure: None,
                        shadows_enabled: None,
                        key_light_color: None,
                        fill_light_color: None,
                        rim_light_intensity: None,
                        rim_light_color: None,
                    }],
                    false,
                );
                tx.instant();
            },
            None,
        ))
        .child(toggle_row(
            "显示地面",
            "stage3d-env-ground",
            env.ground_visible,
            w,
            |s, tx| {
                let next = s
                    .stage3d
                    .scene
                    .as_ref()
                    .map_or(true, |sc| !sc.environment.ground_visible);
                s.stage_apply_ops(
                    &[StageOp::SetEnvironment {
                        bg_mode: None,
                        bg_color: None,
                        bg_source_node: None,
                        bg_image: None,
                        ground_visible: Some(next),
                        ground_snap: None,
                        ground_opacity: None,
                        ground_height: None,
                        show_labels: None,
                        show_skeleton: None,
                        key_light_intensity: None,
                        key_light_yaw_deg: None,
                        key_light_pitch_deg: None,
                        fill_light_intensity: None,
                    }],
                    false,
                );
                tx.instant();
            },
        ))
        .child(scrub_field(
            "stage3d-env-ground-opacity".into(),
            "地面不透明度",
            env.ground_opacity * 100.0,
            "%",
            5.0,
            0.0,
            100.0,
            0,
            w,
            |s, next| {
                s.stage_apply_ops(
                    &[StageOp::SetEnvironment {
                        bg_mode: None,
                        bg_color: None,
                        bg_source_node: None,
                        bg_image: None,
                        ground_visible: None,
                        ground_snap: None,
                        ground_opacity: Some((next / 100.0).clamp(0.0, 1.0)),
                        ground_height: None,
                        show_labels: None,
                        show_skeleton: None,
                        key_light_intensity: None,
                        key_light_yaw_deg: None,
                        key_light_pitch_deg: None,
                        fill_light_intensity: None,
                    }],
                    false,
                );
            },
        ))
        .child(scrub_field(
            "stage3d-env-exposure".into(),
            "曝光",
            env.exposure,
            "",
            0.05,
            0.5,
            2.2,
            2,
            w,
            |s, next| {
                s.stage_apply_ops(
                    &[StageOp::SetStudioLighting {
                        ground_color: None,
                        exposure: Some(next),
                        shadows_enabled: None,
                        key_light_color: None,
                        fill_light_color: None,
                        rim_light_intensity: None,
                        rim_light_color: None,
                    }],
                    false,
                );
            },
        ))
        .child(toggle_row(
            "显示网格",
            "stage3d-env-grid",
            s.stage3d.ui.show_grid,
            w,
            |s, tx| {
                s.stage3d.ui.show_grid = !s.stage3d.ui.show_grid;
                s.stage3d.bump();
                tx.instant();
            },
        ));

    // 3. `主光` (`灯光颜色`, `强度`, `水平角度`, `仰角`, `阴影`)
    let (key_hex, key_sw) = rgb_hex_swatch(env.key_light.color, LIGHT_PALETTE);
    let key_cur = env.key_light.color;
    stack = stack
        .child(section_hdr("主光"))
        .child(color_swatch_row(
            "stage3d-env-key-col",
            "灯光颜色",
            key_sw,
            &key_hex,
            w,
            move |s, tx| {
                let next = next_in_palette(key_cur, LIGHT_PALETTE);
                s.stage_apply_ops(
                    &[StageOp::SetStudioLighting {
                        ground_color: None,
                        exposure: None,
                        shadows_enabled: None,
                        key_light_color: Some(next),
                        fill_light_color: None,
                        rim_light_intensity: None,
                        rim_light_color: None,
                    }],
                    false,
                );
                tx.instant();
            },
            None,
        ))
        .child(scrub_field(
            "stage3d-env-key-int".into(),
            "强度",
            env.key_light.intensity,
            "",
            0.15,
            0.0,
            4.0,
            2,
            w,
            |s, next| {
                s.stage_apply_ops(
                    &[StageOp::SetEnvironment {
                        bg_mode: None,
                        bg_color: None,
                        bg_source_node: None,
                        bg_image: None,
                        ground_visible: None,
                        ground_snap: None,
                        ground_opacity: None,
                        ground_height: None,
                        show_labels: None,
                        show_skeleton: None,
                        key_light_intensity: Some(next),
                        key_light_yaw_deg: None,
                        key_light_pitch_deg: None,
                        fill_light_intensity: None,
                    }],
                    false,
                );
            },
        ))
        .child(scrub_field(
            "stage3d-env-key-yaw".into(),
            "水平角度",
            env.key_light.yaw_deg,
            "°",
            10.0,
            -180.0,
            180.0,
            0,
            w,
            |s, next| {
                s.stage_apply_ops(
                    &[StageOp::SetEnvironment {
                        bg_mode: None,
                        bg_color: None,
                        bg_source_node: None,
                        bg_image: None,
                        ground_visible: None,
                        ground_snap: None,
                        ground_opacity: None,
                        ground_height: None,
                        show_labels: None,
                        show_skeleton: None,
                        key_light_intensity: None,
                        key_light_yaw_deg: Some(next),
                        key_light_pitch_deg: None,
                        fill_light_intensity: None,
                    }],
                    false,
                );
            },
        ))
        .child(scrub_field(
            "stage3d-env-key-pitch".into(),
            "仰角",
            env.key_light.pitch_deg,
            "°",
            8.0,
            5.0,
            85.0,
            0,
            w,
            |s, next| {
                s.stage_apply_ops(
                    &[StageOp::SetEnvironment {
                        bg_mode: None,
                        bg_color: None,
                        bg_source_node: None,
                        bg_image: None,
                        ground_visible: None,
                        ground_snap: None,
                        ground_opacity: None,
                        ground_height: None,
                        show_labels: None,
                        show_skeleton: None,
                        key_light_intensity: None,
                        key_light_yaw_deg: None,
                        key_light_pitch_deg: Some(next),
                        fill_light_intensity: None,
                    }],
                    false,
                );
            },
        ))
        .child(toggle_row(
            "阴影",
            "stage3d-env-shadows",
            env.shadows_enabled,
            w,
            |s, tx| {
                let next = s
                    .stage3d
                    .scene
                    .as_ref()
                    .map_or(true, |sc| !sc.environment.shadows_enabled);
                s.stage_apply_ops(
                    &[StageOp::SetStudioLighting {
                        ground_color: None,
                        exposure: None,
                        shadows_enabled: Some(next),
                        key_light_color: None,
                        fill_light_color: None,
                        rim_light_intensity: None,
                        rim_light_color: None,
                    }],
                    false,
                );
                tx.instant();
            },
        ));

    // 4. `补光` + `轮廓光`
    let (fill_hex, fill_sw) = rgb_hex_swatch(env.fill_light.color, LIGHT_PALETTE);
    let fill_cur = env.fill_light.color;
    let (rim_hex, rim_sw) = rgb_hex_swatch(env.rim_light.color, LIGHT_PALETTE);
    let rim_cur = env.rim_light.color;
    stack = stack
        .child(section_hdr("补光"))
        .child(color_swatch_row(
            "stage3d-env-fill-col",
            "灯光颜色",
            fill_sw,
            &fill_hex,
            w,
            move |s, tx| {
                let next = next_in_palette(fill_cur, LIGHT_PALETTE);
                s.stage_apply_ops(
                    &[StageOp::SetStudioLighting {
                        ground_color: None,
                        exposure: None,
                        shadows_enabled: None,
                        key_light_color: None,
                        fill_light_color: Some(next),
                        rim_light_intensity: None,
                        rim_light_color: None,
                    }],
                    false,
                );
                tx.instant();
            },
            None,
        ))
        .child(scrub_field(
            "stage3d-env-fill-int".into(),
            "强度",
            env.fill_light.intensity,
            "",
            0.15,
            0.0,
            3.0,
            2,
            w,
            |s, next| {
                s.stage_apply_ops(
                    &[StageOp::SetEnvironment {
                        bg_mode: None,
                        bg_color: None,
                        bg_source_node: None,
                        bg_image: None,
                        ground_visible: None,
                        ground_snap: None,
                        ground_opacity: None,
                        ground_height: None,
                        show_labels: None,
                        show_skeleton: None,
                        key_light_intensity: None,
                        key_light_yaw_deg: None,
                        key_light_pitch_deg: None,
                        fill_light_intensity: Some(next),
                    }],
                    false,
                );
            },
        ))
        .child(section_hdr("轮廓光"))
        .child(color_swatch_row(
            "stage3d-env-rim-col",
            "灯光颜色",
            rim_sw,
            &rim_hex,
            w,
            move |s, tx| {
                let next = next_in_palette(rim_cur, LIGHT_PALETTE);
                s.stage_apply_ops(
                    &[StageOp::SetStudioLighting {
                        ground_color: None,
                        exposure: None,
                        shadows_enabled: None,
                        key_light_color: None,
                        fill_light_color: None,
                        rim_light_intensity: None,
                        rim_light_color: Some(next),
                    }],
                    false,
                );
                tx.instant();
            },
            None,
        ))
        .child(scrub_field(
            "stage3d-env-rim-int".into(),
            "强度",
            env.rim_light.intensity,
            "",
            0.15,
            0.0,
            3.0,
            2,
            w,
            |s, next| {
                s.stage_apply_ops(
                    &[StageOp::SetStudioLighting {
                        ground_color: None,
                        exposure: None,
                        shadows_enabled: None,
                        key_light_color: None,
                        fill_light_color: None,
                        rim_light_intensity: Some(next),
                        rim_light_color: None,
                    }],
                    false,
                );
            },
        ));

    // 5. Paida extension: real-scale room calibration & multi-cam capture
    let room_txt = match &scene.calibration.room {
        Some(r) => format!(
            "{:.1}×{:.1}×{:.1}m（{}）",
            r.width_m,
            r.depth_m,
            r.height_m,
            if r.source == GeometrySource::Measured {
                "实测锁定"
            } else {
                "估算"
            }
        ),
        None => "未设定房间（物体→实尺可套用）".into(),
    };
    stack
        .child(toggle_row(
            "全机位连拍",
            "stage3d-opt-allcam",
            s.stage3d.ui.capture_all_cameras,
            w,
            |s, tx| {
                s.stage3d.ui.capture_all_cameras = !s.stage3d.ui.capture_all_cameras;
                tx.instant();
            },
        ))
        .child(section_hdr("实尺房间校准"))
        .child(
            caption(room_txt, font::MICRO, font::NORMAL, tone::SECONDARY)
                .w(w)
                .wrap(),
        )
}

fn rgb_hex_swatch(rgb: [u8; 3], palette: &[([u8; 3], &str, Swatch)]) -> (String, Swatch) {
    let hex = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
    let sw = palette
        .iter()
        .min_by_key(|(p, _, _)| {
            (p[0] as i32 - rgb[0] as i32).abs()
                + (p[1] as i32 - rgb[1] as i32).abs()
                + (p[2] as i32 - rgb[2] as i32).abs()
        })
        .map_or(tone::MEDIA, |(_, _, s)| *s);
    (hex, sw)
}

fn next_in_palette(cur: [u8; 3], palette: &[([u8; 3], &str, Swatch)]) -> [u8; 3] {
    let idx = palette
        .iter()
        .position(|(p, _, _)| *p == cur)
        .map_or(0, |i| (i + 1) % palette.len());
    palette[idx].0
}
