use super::*;

fn push_armored_limb(
    m: &mut MeshData,
    a: Vec3,
    b: Vec3,
    r_a: f32,
    r_b: f32,
    trim: f32,
    ref_dir: Vec3,
    color: [f32; 4],
    segs: u32,
) {
    let axis = b - a;
    let len = axis.length();
    if len < 1e-4 {
        return;
    }
    let dir = axis / len;
    let inset = (len * trim).min(len * 0.24);
    let p0 = a + dir * inset;
    let p1 = b - dir * inset;
    let mid = p0 + (p1 - p0) * 0.38;
    let r_mid = (r_a * 0.58 + r_b * 0.42) * 1.11;
    m.push_smooth_frustum(
        p0,
        mid,
        r_a,
        r_a * 0.94,
        r_mid,
        r_mid * 0.98,
        Some(ref_dir),
        color,
        segs,
    );
    m.push_smooth_frustum(
        mid,
        p1,
        r_mid,
        r_mid * 0.98,
        r_b,
        r_b * 0.94,
        Some(ref_dir),
        color,
        segs,
    );
}

/// Build Jimeng-style smoothly sculpted anatomical studio artist mannequin in
/// world space from `SkeletonWorld`, with tight dark charcoal joints, sculpted
/// chest cuirass, tapered limbs, and anatomical head.
pub fn build_mannequin_mesh(
    skel: &SkeletonWorld,
    preset: ActorPreset,
    color: [f32; 4],
) -> MeshData {
    build_mannequin_mesh_lod(skel, preset, color, false)
}

pub fn build_mannequin_mesh_lod(
    skel: &SkeletonWorld,
    preset: ActorPreset,
    color: [f32; 4],
    low_lod: bool,
) -> MeshData {
    let seg_hi = if low_lod { 7 } else { 12 };
    let seg_mid = if low_lod { 6 } else { 10 };
    let seg_lo = if low_lod { 6 } else { 8 };
    let ring_hi = if low_lod { 5 } else { 8 };
    let ring_lo = if low_lod { 4 } else { 5 };

    let mut m = MeshData {
        vertices: Vec::with_capacity(if low_lod { 640 } else { 1480 }),
        indices: Vec::with_capacity(if low_lod { 1800 } else { 4200 }),
        texture_rgba: None,
    };
    let s = skel.height_scale;
    let [sh_w, depth_s, girth] = preset.body_factors();
    let joint_col = [0.15, 0.16, 0.20, color[3]];
    let plate_hi = [
        (color[0] * 1.06).min(1.0),
        (color[1] * 1.06).min(1.0),
        (color[2] * 1.08).min(1.0),
        color[3],
    ];
    let pos = |b: BoneId| skel.positions[&b];
    let rot = |b: BoneId| skel.rotations[&b];
    let body_fwd = rot(BoneId::Chest).rotate(Vec3::Z);

    // 1. Sculpted Pelvis & Tightly Joined Waist Core (no jagged rib/waist gap!)
    let hips = pos(BoneId::Hips);
    let spine = pos(BoneId::Spine);
    let chest = pos(BoneId::Chest);
    let neck = pos(BoneId::Neck);
    let hip_bot = hips + rot(BoneId::Hips).rotate(Vec3::new(0.0, -0.088 * s, 0.0));
    let hip_top = hips + rot(BoneId::Hips).rotate(Vec3::new(0.0, 0.072 * s, 0.0));
    m.push_smooth_frustum(
        hip_bot,
        hip_top,
        0.106 * s * girth,
        0.086 * s * depth_s,
        0.132 * s * girth,
        0.100 * s * depth_s,
        Some(body_fwd),
        color,
        seg_hi,
    );

    // Recessed charcoal abdomen core seated cleanly inside pelvis & ribcage
    m.push_cylinder(
        hip_top - Vec3::new(0.0, 0.025 * s, 0.0),
        chest - Vec3::new(0.0, 0.02 * s, 0.0),
        0.090 * s * girth,
        0.100 * s * girth,
        joint_col,
        seg_mid,
    );

    // Sculpted Chest Cuirass overlapping cleanly over waist core
    let rib_low = spine + (chest - spine) * 0.06;
    let chest_hi = chest + (neck - chest) * 0.42;
    m.push_smooth_frustum(
        rib_low,
        chest,
        0.116 * s * girth,
        0.095 * s * depth_s,
        0.162 * s * sh_w,
        0.114 * s * depth_s,
        Some(body_fwd),
        plate_hi,
        seg_hi,
    );
    m.push_smooth_frustum(
        chest,
        chest_hi,
        0.162 * s * sh_w,
        0.114 * s * depth_s,
        0.118 * s * sh_w,
        0.084 * s * depth_s,
        Some(body_fwd),
        plate_hi,
        seg_hi,
    );

    // Slim recessed neck & anatomical head (cranium + tapered jaw)
    m.push_cylinder(
        chest_hi - Vec3::new(0.0, 0.015 * s, 0.0),
        pos(BoneId::Head),
        0.042 * s,
        0.038 * s,
        joint_col,
        seg_lo,
    );
    let hrot = rot(BoneId::Head);
    let hfwd = hrot.rotate(Vec3::Z);
    let hbase = pos(BoneId::Head);
    let chin = hbase + hrot.rotate(Vec3::new(0.0, -0.018 * s, 0.024 * s));
    let cheek = hbase + hrot.rotate(Vec3::new(0.0, 0.056 * s, 0.008 * s));
    let crown = hbase + hrot.rotate(Vec3::new(0.0, 0.102 * s, -0.002 * s));
    m.push_smooth_frustum(
        chin,
        cheek,
        0.040 * s,
        0.050 * s,
        0.080 * s,
        0.090 * s,
        Some(hfwd),
        plate_hi,
        seg_hi,
    );
    m.push_sphere(
        crown,
        Vec3::new(0.086 * s, 0.094 * s, 0.096 * s),
        plate_hi,
        seg_hi,
        ring_hi,
    );

    // 2. Shoulder Pauldrons & Tapered Arms (tight recessed joints matching Jimeng)
    for (sh, ua, la, ha) in [
        (
            BoneId::LeftShoulder,
            BoneId::LeftUpperArm,
            BoneId::LeftLowerArm,
            BoneId::LeftHand,
        ),
        (
            BoneId::RightShoulder,
            BoneId::RightUpperArm,
            BoneId::RightLowerArm,
            BoneId::RightHand,
        ),
    ] {
        m.push_smooth_frustum(
            pos(sh),
            pos(ua),
            0.055 * s * girth,
            0.052 * s * depth_s,
            0.058 * s * girth,
            0.055 * s * depth_s,
            Some(body_fwd),
            plate_hi,
            seg_mid,
        );
        m.push_sphere(
            pos(ua),
            Vec3::new(0.042 * s, 0.042 * s, 0.042 * s),
            joint_col,
            seg_lo,
            ring_lo,
        );
        let arm_fwd = rot(ua).rotate(Vec3::Z);
        push_armored_limb(
            &mut m,
            pos(ua),
            pos(la),
            0.048 * s * girth,
            0.039 * s * girth,
            0.10,
            arm_fwd,
            color,
            seg_mid,
        );
        m.push_sphere(
            pos(la),
            Vec3::new(0.034 * s, 0.034 * s, 0.034 * s),
            joint_col,
            seg_lo,
            ring_lo,
        );
        let fore_fwd = rot(la).rotate(Vec3::Z);
        push_armored_limb(
            &mut m,
            pos(la),
            pos(ha),
            0.040 * s * girth,
            0.029 * s * girth,
            0.10,
            fore_fwd,
            plate_hi,
            seg_mid,
        );
        let hand_tip = pos(ha) + rot(ha).rotate(Vec3::new(0.0, -0.092 * s, 0.008 * s));
        m.push_smooth_frustum(
            pos(ha),
            hand_tip,
            0.030 * s,
            0.019 * s,
            0.024 * s,
            0.012 * s,
            Some(rot(ha).rotate(Vec3::Z)),
            plate_hi,
            seg_lo,
        );
    }

    // 3. Recessed Hip/Knee Joints, Sculpted Thighs/Shins & Boots
    for (ul, ll, ft) in [
        (BoneId::LeftUpperLeg, BoneId::LeftLowerLeg, BoneId::LeftFoot),
        (
            BoneId::RightUpperLeg,
            BoneId::RightLowerLeg,
            BoneId::RightFoot,
        ),
    ] {
        m.push_sphere(
            pos(ul),
            Vec3::new(0.054 * s * girth, 0.054 * s, 0.054 * s),
            joint_col,
            seg_lo,
            ring_lo,
        );
        let thigh_fwd = rot(ul).rotate(Vec3::Z);
        push_armored_limb(
            &mut m,
            pos(ul),
            pos(ll),
            0.076 * s * girth,
            0.053 * s * girth,
            0.08,
            thigh_fwd,
            color,
            seg_mid,
        );
        m.push_sphere(
            pos(ll),
            Vec3::new(0.043 * s * girth, 0.043 * s, 0.043 * s),
            joint_col,
            seg_lo,
            ring_lo,
        );
        let shin_fwd = rot(ll).rotate(Vec3::Z);
        push_armored_limb(
            &mut m,
            pos(ll),
            pos(ft),
            0.054 * s * girth,
            0.037 * s * girth,
            0.08,
            shin_fwd,
            plate_hi,
            seg_mid,
        );
        let heel = pos(ft) + rot(ft).rotate(Vec3::new(0.0, -0.034 * s, -0.024 * s));
        let toe = pos(ft) + rot(ft).rotate(Vec3::new(0.0, -0.034 * s, 0.132 * s));
        m.push_smooth_frustum(
            heel,
            toe,
            0.042 * s,
            0.030 * s,
            0.034 * s,
            0.019 * s,
            Some(Vec3::Y),
            plate_hi,
            seg_lo,
        );
    }
    m
}
