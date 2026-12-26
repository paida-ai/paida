//! High-throughput zero-allocation CPU rasterizer kernel:
//! - Reusable `CpuRasterScratch` (zero steady-state allocations across frames & thumbnails)
//! - Fused single-pass horizontal-band workers (`std::thread::scope`): each core clears its own
//!   depth band, paints its own studio backdrop band (directly RGBA or BGRA), and rasterizes ONLY
//!   triangles binned to that band while the slice stays L1/L2 cache-hot
//! - Flat-shaded constant-color fast-path (eliminates per-pixel `sqrt`/dot/`pow` on cubes, tables,
//!   walls, and faceted limbs) + analytical exact scanline X-span clipping + incremental normals
use crate::{
    math::{Mat4, Vec3, Vec4},
    mesh::{MeshData, RenderInstance},
};

/// Reusable scratch buffers for zero-allocation steady-state CPU rendering & thumbnail batches.
#[derive(Default)]
pub struct CpuRasterScratch {
    pub color: Vec<u8>,
    pub depth: Vec<f32>,
    pub pick_ids: Vec<u32>,
    projected: Vec<[f32; 3]>,
    tris: Vec<ProjectedTri>,
    bins: Vec<Vec<u32>>,
    #[cfg(test)]
    worker_limit: Option<usize>,
}

impl CpuRasterScratch {
    pub(super) fn prepare(&mut self, w: u32, h: u32, write_pick: bool) {
        let px = (w as usize) * (h as usize);
        let bytes = px * 4;
        if self.color.len() != bytes {
            self.color.resize(bytes, 0);
        }
        if self.depth.len() != px {
            self.depth.resize(px, 1.0);
        }
        if write_pick {
            if self.pick_ids.len() != px {
                self.pick_ids.resize(px, 0);
            }
        } else {
            self.pick_ids.clear();
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct StudioBackdrop {
    pub bg: [u8; 3],
    pub ground: [u8; 3],
    pub ground_alpha: f32,
}

struct ProjectedTri {
    s0: [f32; 3],
    s1: [f32; 3],
    s2: [f32; 3],
    min_x: u32,
    max_x: u32,
    min_y: u32,
    max_y: u32,
    inv_area: f32,
    dw0_dx: f32,
    dw0_dy: f32,
    dw1_dx: f32,
    dw1_dy: f32,
    dw2_dx: f32,
    dw2_dy: f32,
    dz_dx: f32,
    dz_dy: f32,
    wn0: Vec3,
    wn1: Vec3,
    wn2: Vec3,
    tri_view: Vec3,
    tri_half: Vec3,
    c0: [f32; 4],
    c1: [f32; 4],
    c2: [f32; 4],
    flat_color: bool,
    flat_px: Option<[u8; 4]>,
    uv0: [f32; 2],
    uv1: [f32; 2],
    uv2: [f32; 2],
    pick_id: u32,
    inst_idx: usize,
    is_shadow: bool,
    highlight: bool,
    spec_scale: f32,
}

#[inline(always)]
fn edge_fn(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
    (c[0] - a[0]) * (b[1] - a[1]) - (c[1] - a[1]) * (b[0] - a[0])
}

#[inline(always)]
fn pow24_fast(x: f32) -> f32 {
    let x2 = x * x;
    let x4 = x2 * x2;
    let x8 = x4 * x4;
    x8 * x8 * x8
}

#[inline(always)]
fn pack_px(r: u8, g: u8, b: u8, bgra: bool) -> [u8; 4] {
    if bgra { [b, g, r, 255] } else { [r, g, b, 255] }
}

/// Solves `w_i(t) = w_i_row + t * dw_i_dx <= 0` for `t in [0, span]` across all 3 edges to
/// obtain a tight scanline X range (with 1px safety pad to guarantee bit-exact edge coverage).
#[inline(always)]
fn tight_span_t(
    w0_row: f32,
    dw0_dx: f32,
    w1_row: f32,
    dw1_dx: f32,
    w2_row: f32,
    dw2_dx: f32,
    max_t: i32,
) -> Option<(i32, i32)> {
    let mut lo = 0i32;
    let mut hi = max_t;
    for (a, d) in [(w0_row, dw0_dx), (w1_row, dw1_dx), (w2_row, dw2_dx)] {
        if d > 1e-6 {
            let lim = (-a / d).ceil() as i32;
            if lim < hi {
                hi = lim;
            }
        } else if d < -1e-6 {
            let lim = (-a / d).floor() as i32;
            if lim > lo {
                lo = lim;
            }
        } else if a > 0.0 {
            return None;
        }
    }
    if lo > hi {
        None
    } else {
        Some((lo.max(0), hi.min(max_t)))
    }
}

#[inline(always)]
fn fill_band_backdrop(
    raw: &mut [u8],
    w: usize,
    total_h: u32,
    band_y0: u32,
    band_y1: u32,
    bd: StudioBackdrop,
    bgra: bool,
) {
    let row_bytes = w * 4;
    let [br, bg, bb] = bd.bg;
    let [gr, gg, gb] = bd.ground;
    let gr_alpha = bd.ground_alpha;
    let hf = total_h.max(1) as f32;
    let hor = (hf * 0.42).max(1.0);
    let inv_h = 1.0 / hf;
    let inv_gf = 1.0 / (hf * 0.16);
    for py in band_y0..band_y1 {
        let t = py as f32 * inv_h;
        let lift = (1.0 - t) * 10.0 - 4.0;
        let mut r = (br as f32 + lift).clamp(0.0, 255.0);
        let mut g = (bg as f32 + lift).clamp(0.0, 255.0);
        let mut b = (bb as f32 + lift).clamp(0.0, 255.0);
        if gr_alpha > 0.01 && (py as f32) > hor {
            let gf = (((py as f32) - hor) * inv_gf).clamp(0.0, 1.0) * gr_alpha;
            r += (gr as f32 - r) * gf;
            g += (gg as f32 - g) * gf;
            b += (gb as f32 - b) * gf;
        }
        let px = pack_px(r as u8, g as u8, b as u8, bgra);
        let row_off = (py - band_y0) as usize * row_bytes;
        let row = &mut raw[row_off..row_off + row_bytes];
        // Exponential doubling memcpy fill — utilizes Apple Silicon neon/memcpy bandwidth
        if row_bytes >= 4 {
            row[0..4].copy_from_slice(&px);
            let mut filled = 4;
            while filled < row_bytes {
                let copy = filled.min(row_bytes - filled);
                row.copy_within(0..copy, filled);
                filled += copy;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn rasterize_fused_bands(
    instances: &[RenderInstance],
    vp: Mat4,
    eye: Vec3,
    key_dir: Vec3,
    key_int: f32,
    fill_dir: Vec3,
    fill_int: f32,
    exposure: f32,
    w: u32,
    h: u32,
    backdrop: Option<StudioBackdrop>,
    bgra: bool,
    write_pick: bool,
    scratch: &mut CpuRasterScratch,
) {
    let (wf, hf) = (w as f32, h as f32);
    let key_scale = 0.68 * key_int;
    let fill_scale = 0.28 * fill_int;

    scratch.tris.clear();
    let est_tris: usize = instances.iter().map(|i| i.mesh.indices.len() / 3).sum();
    // Many copies of a large GLB may be outside the frame. Grow beyond this
    // initial budget only as visible triangles actually enter the bins.
    scratch.tris.reserve(est_tris.min(8192));

    // Stage 1: Project, frustum cull, and pre-shade flat triangles ONCE
    for (inst_idx, inst) in instances.iter().enumerate() {
        let mvp = vp.mul_mat4(inst.model);
        let mesh: &MeshData = &inst.mesh;
        let is_shadow = inst.entity_id == "__shadows__";
        let highlight = inst.highlight;
        let has_tex = mesh.texture_rgba.is_some();
        let spec_scale = if inst.is_actor { 0.22 } else { 0.08 };
        let pick_id = inst.pick_id;
        let is_identity = inst.model.cols
            == [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ];

        let project = |[x, y, z]: [f32; 3]| {
            let c = mvp.mul_vec4(Vec4 { x, y, z, w: 1.0 });
            if c.w <= 0.08 {
                // Non-finite area below rejects every triangle sharing this vertex.
                return [f32::NAN; 3];
            }
            let inv_w = 1.0 / c.w;
            [
                (c.x * inv_w * 0.5 + 0.5) * wf,
                (0.5 - c.y * inv_w * 0.5) * hf,
                c.z * inv_w,
            ]
        };
        // Shared vertices only need one projection. Reuse one instance's
        // storage, and skip the cache for sparse or unindexed model data.
        scratch.projected.clear();
        if mesh.vertices.len() < mesh.indices.len() {
            scratch
                .projected
                .extend(mesh.vertices.iter().map(|v| project(v.pos)));
        }

        for tri in mesh.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            let (s0, s1, s2) = if scratch.projected.is_empty() {
                (
                    project(mesh.vertices[i0].pos),
                    project(mesh.vertices[i1].pos),
                    project(mesh.vertices[i2].pos),
                )
            } else {
                (
                    scratch.projected[i0],
                    scratch.projected[i1],
                    scratch.projected[i2],
                )
            };

            let area = edge_fn(s0, s1, s2);
            if !area.is_finite() || area.abs() <= 1e-3 {
                continue;
            }
            let min_xf = s0[0].min(s1[0]).min(s2[0]);
            let max_xf = s0[0].max(s1[0]).max(s2[0]);
            let min_yf = s0[1].min(s1[1]).min(s2[1]);
            let max_yf = s0[1].max(s1[1]).max(s2[1]);
            // The rasterizer samples at half-pixel centers. Reject subpixel
            // bounds containing no sample before computing world-space shading.
            if max_xf < 0.5 || min_xf > wf - 0.5 || max_yf < 0.5 || min_yf > hf - 0.5 {
                continue;
            }
            let min_x = (min_xf - 0.5).ceil().max(0.0) as u32;
            let max_x = (max_xf - 0.5).floor().min(wf - 1.0) as u32;
            let min_y = (min_yf - 0.5).ceil().max(0.0) as u32;
            let max_y = (max_yf - 0.5).floor().min(hf - 1.0) as u32;
            if min_x > max_x || min_y > max_y {
                continue;
            }

            let v0 = mesh.vertices[i0];
            let v1 = mesh.vertices[i1];
            let v2 = mesh.vertices[i2];
            // Desktop draws both windings. Canonicalize once for the scanline
            // kernels (inside <= 0), keeping UVs, colors and normals attached.
            let (s1, s2, v1, v2) = if area > 0.0 {
                (s2, s1, v2, v1)
            } else {
                (s1, s2, v1, v2)
            };
            let flat_color = v0.color == v1.color && v1.color == v2.color;
            let (wn0, wn1, wn2, tri_view, tri_half, flat_px) = if is_shadow {
                (Vec3::Y, Vec3::Y, Vec3::Y, Vec3::Y, Vec3::Y, None)
            } else {
                let (wp0, wp1, wp2, n0, n1, n2) = if is_identity {
                    (
                        Vec3::from_array(v0.pos),
                        Vec3::from_array(v1.pos),
                        Vec3::from_array(v2.pos),
                        Vec3::from_array(v0.normal),
                        Vec3::from_array(v1.normal),
                        Vec3::from_array(v2.normal),
                    )
                } else {
                    (
                        inst.model.transform_point(Vec3::from_array(v0.pos)),
                        inst.model.transform_point(Vec3::from_array(v1.pos)),
                        inst.model.transform_point(Vec3::from_array(v2.pos)),
                        inst.model
                            .transform_dir(Vec3::from_array(v0.normal))
                            .normalized(),
                        inst.model
                            .transform_dir(Vec3::from_array(v1.normal))
                            .normalized(),
                        inst.model
                            .transform_dir(Vec3::from_array(v2.normal))
                            .normalized(),
                    )
                };
                let center = (wp0 + wp1 + wp2) * (1.0 / 3.0);
                let tv = (eye - center).normalized();
                let th = (key_dir + tv).normalized();
                let fp =
                    if flat_color && !has_tex && v0.normal == v1.normal && v1.normal == v2.normal {
                        let ndl = n0.dot(key_dir).max(0.0);
                        let ndf = n0.dot(fill_dir).max(0.0);
                        let hemi = 0.24 + 0.14 * (n0.y * 0.5 + 0.5);
                        let ndv_inv = (1.0 - n0.dot(tv).abs()).max(0.0);
                        let rim = ndv_inv * ndv_inv * 0.18;
                        let spec = pow24_fast(n0.dot(th).max(0.0)) * spec_scale;
                        let light = hemi + ndl * key_scale + ndf * fill_scale;
                        let mut r = ((v0.color[0] * light + spec + rim) * exposure).clamp(0.0, 1.0);
                        let mut g = ((v0.color[1] * light + spec + rim) * exposure).clamp(0.0, 1.0);
                        let mut b = ((v0.color[2] * light + spec + rim) * exposure).clamp(0.0, 1.0);
                        if highlight {
                            let edge = ((ndv_inv - 0.62) * (1.0 / 0.26)).clamp(0.0, 1.0) * 0.84;
                            r += (0.96 - r) * edge;
                            g += (0.86 - g) * edge;
                            b += (0.38 - b) * edge;
                        }
                        Some(pack_px(
                            (r * 255.0) as u8,
                            (g * 255.0) as u8,
                            (b * 255.0) as u8,
                            bgra,
                        ))
                    } else {
                        None
                    };
                (n0, n1, n2, tv, th, fp)
            };

            let inv_area = -1.0 / area.abs();
            let dw0_dx = s2[1] - s1[1];
            let dw0_dy = s1[0] - s2[0];
            let dw1_dx = s0[1] - s2[1];
            let dw1_dy = s2[0] - s0[0];
            let dw2_dx = s1[1] - s0[1];
            let dw2_dy = s0[0] - s1[0];
            let dz_dx = (dw0_dx * s0[2] + dw1_dx * s1[2] + dw2_dx * s2[2]) * inv_area;
            let dz_dy = (dw0_dy * s0[2] + dw1_dy * s1[2] + dw2_dy * s2[2]) * inv_area;

            scratch.tris.push(ProjectedTri {
                s0,
                s1,
                s2,
                min_x,
                max_x,
                min_y,
                max_y,
                inv_area,
                dw0_dx,
                dw0_dy,
                dw1_dx,
                dw1_dy,
                dw2_dx,
                dw2_dy,
                dz_dx,
                dz_dy,
                wn0,
                wn1,
                wn2,
                tri_view,
                tri_half,
                c0: v0.color,
                c1: v1.color,
                c2: v2.color,
                flat_color,
                flat_px,
                uv0: v0.uv,
                uv1: v1.uv,
                uv2: v2.uv,
                pick_id,
                inst_idx,
                is_shadow,
                highlight,
                spec_scale,
            });
        }
    }

    if u64::from(w) * u64::from(h) < 48_000 {
        if let Some(bd) = backdrop {
            fill_band_backdrop(&mut scratch.color, w as usize, h, 0, h, bd, bgra);
        }
        scratch.depth.fill(1.0);
        if write_pick {
            scratch.pick_ids.fill(0);
        }
        rasterize_band_all(
            &scratch.tris,
            None,
            instances,
            key_dir,
            key_scale,
            fill_dir,
            fill_scale,
            exposure,
            w,
            0,
            h,
            bgra,
            &mut scratch.color,
            &mut scratch.depth,
            if write_pick {
                Some(&mut scratch.pick_ids[..])
            } else {
                None
            },
        );
        return;
    }

    // A band starts with a fresh edge/depth evaluation and advances by f32 addition.
    // Moving a boundary changes rounding, including which triangle owns a pixel.
    // Keep the existing eight-band layout even under a single-core quota.
    let band_rows = h.div_ceil(8).max(16);
    let band_count = h.div_ceil(band_rows) as usize;
    let workers = std::thread::available_parallelism().map_or(4, usize::from);
    #[cfg(test)]
    let workers = scratch.worker_limit.unwrap_or(workers);
    let workers = workers.clamp(1, band_count);
    if scratch.bins.len() < band_count {
        scratch.bins.resize_with(band_count, Vec::new);
    }
    for bin in &mut scratch.bins[..band_count] {
        bin.clear();
    }
    for (ti, t) in scratch.tris.iter().enumerate() {
        let b0 = (t.min_y / band_rows) as usize;
        let b1 = ((t.max_y / band_rows) as usize).min(band_count - 1);
        for bin in &mut scratch.bins[b0..=b1] {
            bin.push(ti as u32);
        }
    }

    let px_per_row = w as usize;
    let tris_ref = &scratch.tris;
    let bins_ref = &scratch.bins[..band_count];
    let color_slice = &mut scratch.color[..];
    let depth_slice = &mut scratch.depth[..];
    let pick_slice = if write_pick {
        Some(&mut scratch.pick_ids[..])
    } else {
        None
    };

    std::thread::scope(|scope| {
        let mut rem_raw = color_slice;
        let mut rem_depth = depth_slice;
        let mut rem_pick = pick_slice;
        for worker in 0..workers {
            // Schedule whole consecutive bands. A worker never splits a band.
            let first = worker * band_count / workers;
            let end = (worker + 1) * band_count / workers;
            let group = &bins_ref[first..end];
            let y0 = first as u32 * band_rows;
            let y1 = h.min(end as u32 * band_rows);
            let px_cnt = (y1 - y0) as usize * px_per_row;
            let (b_raw, rest_raw) = rem_raw.split_at_mut(px_cnt * 4);
            let (b_depth, rest_depth) = rem_depth.split_at_mut(px_cnt);
            let b_pick = rem_pick.take().map(|slice| {
                let (bp, rp) = slice.split_at_mut(px_cnt);
                rem_pick = Some(rp);
                bp
            });
            rem_raw = rest_raw;
            rem_depth = rest_depth;
            let paint = move || {
                b_depth.fill(1.0);
                if let Some(bd) = backdrop {
                    fill_band_backdrop(b_raw, px_per_row, h, y0, y1, bd, bgra);
                }
                let mut b_pick = b_pick;
                if let Some(ref mut bp) = b_pick {
                    bp.fill(0);
                }
                for (offset, bin) in group.iter().enumerate() {
                    let top = y0 + offset as u32 * band_rows;
                    let bottom = y1.min(top + band_rows);
                    let lo = (top - y0) as usize * px_per_row;
                    let hi = (bottom - y0) as usize * px_per_row;
                    rasterize_band_all(
                        tris_ref,
                        Some(bin.as_slice()),
                        instances,
                        key_dir,
                        key_scale,
                        fill_dir,
                        fill_scale,
                        exposure,
                        w,
                        top,
                        bottom,
                        bgra,
                        &mut b_raw[lo * 4..hi * 4],
                        &mut b_depth[lo..hi],
                        b_pick.as_deref_mut().map(|ids| &mut ids[lo..hi]),
                    );
                }
            };
            if worker + 1 == workers {
                paint();
            } else {
                scope.spawn(paint);
            }
        }
    });
}

#[cfg(test)]
mod tests;

#[allow(clippy::too_many_arguments)]
fn rasterize_band_all(
    tris: &[ProjectedTri],
    bin: Option<&[u32]>,
    instances: &[RenderInstance],
    key_dir: Vec3,
    key_scale: f32,
    fill_dir: Vec3,
    fill_scale: f32,
    exposure: f32,
    w: u32,
    band_y0: u32,
    band_y1: u32,
    bgra: bool,
    raw: &mut [u8],
    depth: &mut [f32],
    mut pick_ids: Option<&mut [u32]>,
) {
    let w_usize = w as usize;
    let count = bin.map_or(tris.len(), |b| b.len());

    for bi in 0..count {
        let t = match bin {
            Some(b) => &tris[b[bi] as usize],
            None => &tris[bi],
        };
        if t.max_y < band_y0 || t.min_y >= band_y1 {
            continue;
        }
        let y_start = t.min_y.max(band_y0);
        let y_end = t.max_y.min(band_y1 - 1);
        let max_t = (t.max_x - t.min_x) as i32;
        let start_p = [t.min_x as f32 + 0.5, y_start as f32 + 0.5, 0.0];
        let mut w0_row = edge_fn(t.s1, t.s2, start_p);
        let mut w1_row = edge_fn(t.s2, t.s0, start_p);
        let mut w2_row = edge_fn(t.s0, t.s1, start_p);
        let inv_area = t.inv_area;
        let mut z_row = (w0_row * t.s0[2] + w1_row * t.s1[2] + w2_row * t.s2[2]) * inv_area;

        if let Some(flat_px) = t.flat_px {
            // Ultra-fast flat-shaded opaque loop: ZERO sqrt, ZERO dot, ZERO pow per pixel!
            for py in y_start..=y_end {
                if let Some((t0, t1)) =
                    tight_span_t(w0_row, t.dw0_dx, w1_row, t.dw1_dx, w2_row, t.dw2_dx, max_t)
                {
                    let tf = t0 as f32;
                    let mut w0 = w0_row + t.dw0_dx * tf;
                    let mut w1 = w1_row + t.dw1_dx * tf;
                    let mut w2 = w2_row + t.dw2_dx * tf;
                    let mut z = z_row + t.dz_dx * tf;
                    let row_base = (py - band_y0) as usize * w_usize + (t.min_x as usize);
                    for ti in t0..=t1 {
                        if w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0 {
                            let idx = row_base + ti as usize;
                            if z >= 0.0 && z <= 1.0 && z < depth[idx] {
                                depth[idx] = z;
                                if let Some(ref mut pids) = pick_ids {
                                    pids[idx] = t.pick_id;
                                }
                                let o = idx * 4;
                                raw[o..o + 4].copy_from_slice(&flat_px);
                            }
                        }
                        w0 += t.dw0_dx;
                        w1 += t.dw1_dx;
                        w2 += t.dw2_dx;
                        z += t.dz_dx;
                    }
                }
                w0_row += t.dw0_dy;
                w1_row += t.dw1_dy;
                w2_row += t.dw2_dy;
                z_row += t.dz_dy;
            }
            continue;
        }

        if t.is_shadow {
            for py in y_start..=y_end {
                if let Some((t0, t1)) =
                    tight_span_t(w0_row, t.dw0_dx, w1_row, t.dw1_dx, w2_row, t.dw2_dx, max_t)
                {
                    let tf = t0 as f32;
                    let mut w0 = w0_row + t.dw0_dx * tf;
                    let mut w1 = w1_row + t.dw1_dx * tf;
                    let mut w2 = w2_row + t.dw2_dx * tf;
                    let mut z = z_row + t.dz_dx * tf;
                    let row_base = (py - band_y0) as usize * w_usize + (t.min_x as usize);
                    for ti in t0..=t1 {
                        if w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0 {
                            let idx = row_base + ti as usize;
                            if z >= 0.0 && z <= 1.0 && z < depth[idx] {
                                let a = ((t.c0[3] * w0 + t.c1[3] * w1 + t.c2[3] * w2) * inv_area)
                                    .clamp(0.0, 0.85);
                                let keep = 1.0 - a;
                                let o = idx * 4;
                                raw[o] = (raw[o] as f32 * keep) as u8;
                                raw[o + 1] = (raw[o + 1] as f32 * keep) as u8;
                                raw[o + 2] = (raw[o + 2] as f32 * keep) as u8;
                            }
                        }
                        w0 += t.dw0_dx;
                        w1 += t.dw1_dx;
                        w2 += t.dw2_dx;
                        z += t.dz_dx;
                    }
                }
                w0_row += t.dw0_dy;
                w1_row += t.dw1_dy;
                w2_row += t.dw2_dy;
                z_row += t.dz_dy;
            }
            continue;
        }

        // Smooth-shaded / textured triangle with incremental barycentrics & skip-normalize fast-path
        let tex_ref = instances[t.inst_idx].mesh.texture_rgba.as_ref();
        let view_v = t.tri_view;
        let half_v = t.tri_half;
        let db0_dx = t.dw0_dx * inv_area;
        let db1_dx = t.dw1_dx * inv_area;
        let db2_dx = t.dw2_dx * inv_area;
        let dnx_dx = t.wn0.x * db0_dx + t.wn1.x * db1_dx + t.wn2.x * db2_dx;
        let dny_dx = t.wn0.y * db0_dx + t.wn1.y * db1_dx + t.wn2.y * db2_dx;
        let dnz_dx = t.wn0.z * db0_dx + t.wn1.z * db1_dx + t.wn2.z * db2_dx;

        for py in y_start..=y_end {
            if let Some((t0, t1)) =
                tight_span_t(w0_row, t.dw0_dx, w1_row, t.dw1_dx, w2_row, t.dw2_dx, max_t)
            {
                let tf = t0 as f32;
                let mut w0 = w0_row + t.dw0_dx * tf;
                let mut w1 = w1_row + t.dw1_dx * tf;
                let mut w2 = w2_row + t.dw2_dx * tf;
                let mut z = z_row + t.dz_dx * tf;
                let mut b0 = w0 * inv_area;
                let mut b1 = w1 * inv_area;
                let mut b2 = w2 * inv_area;
                let mut nx = t.wn0.x * b0 + t.wn1.x * b1 + t.wn2.x * b2;
                let mut ny = t.wn0.y * b0 + t.wn1.y * b1 + t.wn2.y * b2;
                let mut nz = t.wn0.z * b0 + t.wn1.z * b1 + t.wn2.z * b2;
                let row_base = (py - band_y0) as usize * w_usize + (t.min_x as usize);
                for ti in t0..=t1 {
                    if w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0 {
                        let idx = row_base + ti as usize;
                        if z >= 0.0 && z <= 1.0 && z < depth[idx] {
                            depth[idx] = z;
                            if let Some(ref mut pids) = pick_ids {
                                pids[idx] = t.pick_id;
                            }
                            let len_sq = nx * nx + ny * ny + nz * nz;
                            let n = if (len_sq - 1.0).abs() <= 0.04 {
                                Vec3::new(nx, ny, nz)
                            } else if len_sq > 1e-8 {
                                let inv_l = 1.0 / len_sq.sqrt();
                                Vec3::new(nx * inv_l, ny * inv_l, nz * inv_l)
                            } else {
                                Vec3::Y
                            };
                            let ndl = n.dot(key_dir).max(0.0);
                            let ndf = n.dot(fill_dir).max(0.0);
                            let hemi = 0.24 + 0.14 * (n.y * 0.5 + 0.5);
                            let ndv_inv = (1.0 - n.dot(view_v).abs()).max(0.0);
                            let rim = ndv_inv * ndv_inv * 0.18;
                            let spec = pow24_fast(n.dot(half_v).max(0.0)) * t.spec_scale;
                            let light = hemi + ndl * key_scale + ndf * fill_scale;

                            let mut base_col = if t.flat_color {
                                [t.c0[0], t.c0[1], t.c0[2]]
                            } else {
                                [
                                    t.c0[0] * b0 + t.c1[0] * b1 + t.c2[0] * b2,
                                    t.c0[1] * b0 + t.c1[1] * b1 + t.c2[1] * b2,
                                    t.c0[2] * b0 + t.c1[2] * b1 + t.c2[2] * b2,
                                ]
                            };
                            if let Some((tw, th, tex_bytes)) = tex_ref {
                                let u =
                                    (t.uv0[0] * b0 + t.uv1[0] * b1 + t.uv2[0] * b2).rem_euclid(1.0);
                                let v =
                                    (t.uv0[1] * b0 + t.uv1[1] * b1 + t.uv2[1] * b2).rem_euclid(1.0);
                                let tx = ((u * *tw as f32) as u32).min(tw.saturating_sub(1));
                                let ty = ((v * *th as f32) as u32).min(th.saturating_sub(1));
                                let to = ((ty * *tw + tx) * 4) as usize;
                                if to + 3 < tex_bytes.len() {
                                    base_col[0] *= tex_bytes[to] as f32 * (1.0 / 255.0);
                                    base_col[1] *= tex_bytes[to + 1] as f32 * (1.0 / 255.0);
                                    base_col[2] *= tex_bytes[to + 2] as f32 * (1.0 / 255.0);
                                }
                            }
                            let mut r =
                                ((base_col[0] * light + spec + rim) * exposure).clamp(0.0, 1.0);
                            let mut g =
                                ((base_col[1] * light + spec + rim) * exposure).clamp(0.0, 1.0);
                            let mut b =
                                ((base_col[2] * light + spec + rim) * exposure).clamp(0.0, 1.0);
                            if t.highlight {
                                let edge = ((ndv_inv - 0.62) * (1.0 / 0.26)).clamp(0.0, 1.0) * 0.84;
                                r += (0.96 - r) * edge;
                                g += (0.86 - g) * edge;
                                b += (0.38 - b) * edge;
                            }
                            let px = pack_px(
                                (r * 255.0) as u8,
                                (g * 255.0) as u8,
                                (b * 255.0) as u8,
                                bgra,
                            );
                            let o = idx * 4;
                            raw[o..o + 4].copy_from_slice(&px);
                        }
                    }
                    w0 += t.dw0_dx;
                    w1 += t.dw1_dx;
                    w2 += t.dw2_dx;
                    z += t.dz_dx;
                    b0 += db0_dx;
                    b1 += db1_dx;
                    b2 += db2_dx;
                    nx += dnx_dx;
                    ny += dny_dx;
                    nz += dnz_dx;
                }
            }
            w0_row += t.dw0_dy;
            w1_row += t.dw1_dy;
            w2_row += t.dw2_dy;
            z_row += t.dz_dy;
        }
    }
}
