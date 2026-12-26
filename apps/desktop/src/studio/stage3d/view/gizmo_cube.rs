//! 1:1 Jimeng-aligned Bottom-Right 3D XYZ Orientation Gizmo + FOV badge + `重置视角` pill.
//! Uses semantic media/status swatches only and projects world X/Y/Z axes through
//! the live camera basis so clicking X/Y/Z snaps to canonical orthographic-like angles.
use crate::studio::{Studio, controls::glyph, stage3d::pick::ViewportCamera};
use paida_core::stage3d::{OrbitCamera, Vec3};
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, font},
};
use rune::{Cursor, El, LineCap, Shape, Tx, canvas, el, row};

pub fn draw(cam: ViewportCamera, x: f32, y: f32) -> El {
    let box_w = 68.0;
    let box_h = 78.0;
    let cx = box_w * 0.5;
    let cy = 29.0;
    let arm = 18.0;

    let r = cam.right();
    let u = cam.up();
    let f = cam.forward();

    let mut axes = [
        ("X", Vec3::X, tone::DANGER, 90.0_f32, 8.0_f32),
        ("Y", Vec3::Y, tone::TAGS[0], 0.0_f32, 80.0_f32),
        ("Z", Vec3::Z, tone::BLUE, 0.0_f32, 14.0_f32),
    ];
    // Sort back-to-front by projection along camera forward
    axes.sort_by(|a, b| {
        let da = a.1.dot(f);
        let db = b.1.dot(f);
        db.partial_cmp(&da).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut shp = Shape::new();
    for &(_, axis, swatch, _, _) in &axes {
        let sx = cx + axis.dot(r) * arm;
        let sy = cy - axis.dot(u) * arm;
        shp = shp.line([cx, cy], [sx, sy], 2.0, LineCap::Round, c(swatch));
    }

    let mut cube = el()
        .key("stage3d-xyz-gizmo")
        .absolute(0.0, 0.0)
        .size(box_w, box_h)
        .radius(10.0)
        .fill(c(tone::SCRIM).alpha(0.70))
        .border(1.0, c(tone::ON_MEDIA).alpha(0.08))
        .child(canvas(shp).absolute(0.0, 0.0).size(box_w, 56.0));

    for (idx, &(lbl, axis, swatch, snap_yaw, snap_pitch)) in axes.iter().enumerate() {
        let sx = cx + axis.dot(r) * arm;
        let sy = cy - axis.dot(u) * arm;
        cube = cube.child(
            el().key(format!("stage3d-axis-{idx}"))
                .button_role()
                .label(format!("对齐 {lbl} 轴视角"))
                .absolute(sx - 7.5, sy - 7.5)
                .size(15.0, 15.0)
                .center()
                .radius(7.5)
                .fill(c(swatch))
                .cursor(Cursor::Pointer)
                .child(caption(lbl, 9.0, font::BOLD, tone::ON_MEDIA))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if let Some(sc) = s.stage3d.scene.as_mut() {
                        sc.director_view.yaw_deg = snap_yaw;
                        sc.director_view.pitch_deg = snap_pitch;
                        s.stage3d.dirty_gesture = true;
                        s.stage3d.bump_view();
                    }
                    tx.instant();
                }),
        );
    }

    cube = cube.child(
        el().absolute(8.0, 58.0)
            .size(box_w - 16.0, 15.0)
            .center()
            .child(caption(
                format!("FOV {:.0}°", cam.fov_deg),
                9.0,
                font::NORMAL,
                tone::MEDIA_DIM,
            )),
    );

    let reset_btn = row()
        .key("stage3d-reset-view")
        .button_role()
        .label("重置视角")
        .absolute(0.0, box_h + 6.0)
        .size(box_w, 24.0)
        .center()
        .gap(3.0)
        .radius(6.0)
        .fill(c(tone::SCRIM).alpha(0.70))
        .hover(c(tone::MEDIA_BUTTON))
        .border(1.0, c(tone::ON_MEDIA).alpha(0.08))
        .cursor(Cursor::Pointer)
        .child(glyph("reset", 10.5, tone::ON_MEDIA))
        .child(caption("重置视角", 9.5, font::MEDIUM, tone::ON_MEDIA))
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            if let Some(sc) = s.stage3d.scene.as_mut() {
                sc.director_view = OrbitCamera::default();
                s.stage3d.dirty_gesture = true;
                s.stage3d.bump_view();
            }
            tx.instant();
        });

    el().absolute(x, y)
        .size(box_w, box_h + 32.0)
        .child(cube)
        .child(reset_btn)
}
