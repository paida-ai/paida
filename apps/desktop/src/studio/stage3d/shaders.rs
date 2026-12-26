//! Single consolidated HLSL SM 5.1 / Metal MSL / Vulkan SPIR-V compatible WGSL
//! shader module for the entire 3D Director Stage viewport (sky, 3-point lit clay
//! meshes + Fresnel rim, stencil planar floor shadows, fading studio grid/gizmos,
//! and sRGB-aware offscreen blit) — cuts cold WGSL parse/compile calls by 5x.

pub(super) const STAGE_ALL_WGSL: &str = r#"
struct SkyUniforms {
    eye_mode: vec4<f32>,
    fwd_fov: vec4<f32>,
    right_aspect: vec4<f32>,
    up_pad: vec4<f32>,
    bg_color: vec4<f32>,
    ground_color: vec4<f32>,
};

struct MeshUniforms {
    vp: mat4x4<f32>,
    eye: vec4<f32>,
    key_dir: vec4<f32>,
    fill_dir: vec4<f32>,
    rim_dir: vec4<f32>,
    key_col_exp: vec4<f32>,
    fill_col_sel: vec4<f32>,
    bg_fog: vec4<f32>,
};

struct ShadowUniforms {
    vp: mat4x4<f32>,
    light_ground: vec4<f32>,
    fade_alpha: vec4<f32>,
};

struct LineUniforms {
    vp: mat4x4<f32>,
    eye_fade: vec4<f32>,
};

struct BlitUniforms {
    rect_px: vec4<f32>,
    meta: vec4<f32>,
};

@group(0) @binding(0) var<uniform> sky: SkyUniforms;
@group(0) @binding(1) var bg_tex: texture_2d<f32>;
@group(0) @binding(2) var bg_samp: sampler;

@group(0) @binding(3) var<uniform> mesh_u: MeshUniforms;
@group(0) @binding(4) var<uniform> shadow_u: ShadowUniforms;
@group(0) @binding(5) var<uniform> line_u: LineUniforms;

@group(0) @binding(6) var<uniform> blit_u: BlitUniforms;
@group(0) @binding(7) var blit_tex: texture_2d<f32>;
@group(0) @binding(8) var blit_samp: sampler;

// ---- 1. Studio Horizon Sky & 360° Panorama ----
struct SkyOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) vid: u32) -> SkyOut {
    var out: SkyOut;
    let x = f32(i32(vid & 1u) * 4 - 1);
    let y = f32(i32(vid >> 1u) * 4 - 1);
    out.pos = vec4<f32>(x, y, 0.9999, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);
    return out;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let mode = i32(sky.eye_mode.w + 0.5);
    if (mode == 1) {
        return textureSample(bg_tex, bg_samp, clamp(in.uv, vec2<f32>(0.0), vec2<f32>(1.0)));
    }
    let ndc_x = in.uv.x * 2.0 - 1.0;
    let ndc_y = 1.0 - in.uv.y * 2.0;
    let tan_half = tan(sky.fwd_fov.w * 0.5);
    let dir = normalize(
        sky.fwd_fov.xyz
        + sky.right_aspect.xyz * (ndc_x * sky.right_aspect.w * tan_half)
        + sky.up_pad.xyz * (ndc_y * tan_half)
    );
    if (mode == 2) {
        let u = atan2(dir.x, dir.z) / 6.2831853 + 0.5;
        let v = acos(clamp(dir.y, -1.0, 1.0)) / 3.14159265;
        return textureSample(bg_tex, bg_samp, vec2<f32>(fract(u), clamp(v, 0.0, 1.0)));
    }
    let sky_top = sky.bg_color.rgb * 0.48;
    let sky_hor = sky.bg_color.rgb * 0.72;
    var rgb = mix(sky_hor, sky_top, smoothstep(0.0, 0.35, max(dir.y, 0.0)));
    if (dir.y < 0.0 && sky.ground_color.w > 0.01) {
        let ground_fade = smoothstep(0.0, 0.09, -dir.y);
        rgb = mix(rgb, sky.ground_color.rgb, ground_fade * min(sky.ground_color.w * 1.45, 1.0));
    }
    return vec4<f32>(rgb, 1.0);
}

// ---- 2. Three-Point Lit Clay Mesh + Warm-Gold Fresnel Selection Contour ----
struct MeshIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct MeshOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

@vertex
fn vs_mesh(in: MeshIn) -> MeshOut {
    var out: MeshOut;
    out.clip = mesh_u.vp * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.normal = in.normal;
    out.color = in.color;
    return out;
}

@fragment
fn fs_mesh(in: MeshOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let to_eye = mesh_u.eye.xyz - in.world_pos;
    let dist = length(to_eye);
    let v = to_eye / max(dist, 0.0001);
    let k_dir = normalize(mesh_u.key_dir.xyz);
    let f_dir = normalize(mesh_u.fill_dir.xyz);
    let r_dir = normalize(mesh_u.rim_dir.xyz);

    let hemi = vec3<f32>(0.20 + 0.16 * (n.y * 0.5 + 0.5));
    let k_nd = max(dot(n, k_dir), 0.0) * mesh_u.key_dir.w;
    let f_nd = max(dot(n, f_dir), 0.0) * mesh_u.fill_dir.w;
    let r_nd = max(dot(n, r_dir), 0.0) * mesh_u.rim_dir.w;
    let half_v = normalize(k_dir + v);
    let spec = pow(max(dot(n, half_v), 0.0), 28.0) * 0.16 * mesh_u.key_dir.w;
    let fres = pow(clamp(1.0 - abs(dot(n, v)), 0.0, 1.0), 2.4);

    let light_rgb = hemi
        + mesh_u.key_col_exp.rgb * (k_nd * 0.66)
        + mesh_u.fill_col_sel.rgb * (f_nd * 0.34)
        + vec3<f32>(0.85, 0.90, 1.0) * (r_nd * 0.24 + fres * 0.20 * mesh_u.rim_dir.w);
    var lit = clamp((in.color.rgb * light_rgb + vec3<f32>(spec)) * mesh_u.key_col_exp.w, vec3<f32>(0.0), vec3<f32>(1.0));

    if (mesh_u.fill_col_sel.w > 0.5) {
        let edge = smoothstep(0.68, 0.90, clamp(1.0 - abs(dot(n, v)), 0.0, 1.0));
        lit = mix(lit, vec3<f32>(0.96, 0.86, 0.38), edge * 0.88);
    }

    let fog = smoothstep(20.0, 52.0, dist);
    let rgb = mix(lit, mesh_u.bg_fog.rgb, fog * 0.75);
    return vec4<f32>(rgb, in.color.a);
}

// ---- 3. Stencil-Masked Directional Planar Floor Shadows ----
struct ShadowOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_xz: vec2<f32>,
};

@vertex
fn vs_shadow(in: MeshIn) -> ShadowOut {
    let gy = shadow_u.light_ground.w;
    let dy = max(in.pos.y - gy, 0.0);
    let ly = max(shadow_u.light_ground.y, 0.42);
    let t = dy / ly;
    let sp = vec3<f32>(
        in.pos.x - shadow_u.light_ground.x * t,
        gy + 0.0025,
        in.pos.z - shadow_u.light_ground.z * t,
    );
    var out: ShadowOut;
    out.clip = shadow_u.vp * vec4<f32>(sp, 1.0);
    out.world_xz = sp.xz;
    return out;
}

@fragment
fn fs_shadow(in: ShadowOut) -> @location(0) vec4<f32> {
    let d = length(in.world_xz - shadow_u.fade_alpha.xy);
    let fade = 1.0 - smoothstep(14.0, 34.0, d);
    return vec4<f32>(0.0, 0.0, 0.0, shadow_u.fade_alpha.z * fade);
}

// ---- 4. Studio Grid, Overlays & Topmost Solid/Wire Gizmos ----
struct LineIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct LineOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_line(in: LineIn) -> LineOut {
    var out: LineOut;
    out.clip = line_u.vp * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.color = in.color;
    return out;
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4<f32> {
    var a = in.color.a;
    if (line_u.eye_fade.w > 0.5) {
        let d = length(in.world_pos.xz - line_u.eye_fade.xz);
        a = a * (1.0 - smoothstep(14.0, 36.0, d));
    }
    return vec4<f32>(in.color.rgb, a);
}

// ---- 5. Offscreen Slot Blit into Rune UI RenderPass ----
@vertex
fn vs_blit(@builtin(vertex_index) vid: u32) -> SkyOut {
    var uv = vec2<f32>(0.0, 0.0);
    if (vid == 1u) {
        uv = vec2<f32>(1.0, 0.0);
    } else if (vid == 2u) {
        uv = vec2<f32>(0.0, 1.0);
    } else if (vid == 3u) {
        uv = vec2<f32>(1.0, 1.0);
    }
    let px = blit_u.rect_px.xy + uv * blit_u.rect_px.zw;
    let ndc_x = (px.x / max(blit_u.meta.x, 1.0)) * 2.0 - 1.0;
    let ndc_y = 1.0 - (px.y / max(blit_u.meta.y, 1.0)) * 2.0;
    var out: SkyOut;
    out.pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = uv;
    return out;
}

fn srgb_to_linear_ch(c: f32) -> f32 {
    if (c <= 0.04045) {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

@fragment
fn fs_blit(in: SkyOut) -> @location(0) vec4<f32> {
    let sample = textureSample(blit_tex, blit_samp, in.uv);
    let a = clamp(blit_u.meta.z, 0.0, 1.0);
    var rgb = sample.rgb;
    if (blit_u.meta.w > 0.5) {
        rgb = vec3<f32>(
            srgb_to_linear_ch(rgb.r),
            srgb_to_linear_ch(rgb.g),
            srgb_to_linear_ch(rgb.b)
        );
    }
    return vec4<f32>(rgb * a, a);
}
"#;
