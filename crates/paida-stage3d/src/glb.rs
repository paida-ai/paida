//! Zero-dependency pure-Rust glTF 2.0 binary (`.glb`) parser & validator.
//! Enforces file-size, triangle-budget, and self-contained URI security limits.
use crate::{
    math::{Mat4, Quat, Vec3},
    mesh::{MeshData, Vertex},
    rig::bone_from_mixamo,
};
use serde_json::Value;
use std::fs;
use std::path::Path;

pub const MAX_GLB_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_GLB_TRIANGLES: usize = 150_000;
const GLB_MAGIC: u32 = 0x4654_6C67; // "glTF"
const CHUNK_JSON: u32 = 0x4E4F_534A; // "JSON"
const CHUNK_BIN: u32 = 0x004E_4942; // "BIN\0"

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlbError(pub String);
impl std::fmt::Display for GlbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for GlbError {}

#[derive(Clone, Debug)]
pub struct LoadedGlb {
    pub mesh: MeshData,
    pub triangles: u32,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub has_skeleton: bool,
}

pub fn load_glb(path: &Path) -> Result<LoadedGlb, GlbError> {
    let meta = fs::metadata(path).map_err(|_| GlbError("无法读取 GLB 模型文件".into()))?;
    if meta.len() > MAX_GLB_BYTES {
        return Err(GlbError("GLB 模型超过 64 MiB 限制".into()));
    }
    let bytes = fs::read(path).map_err(|_| GlbError("读取 GLB 模型失败".into()))?;
    load_glb_bytes(&bytes)
}

pub fn load_glb_bytes(bytes: &[u8]) -> Result<LoadedGlb, GlbError> {
    if bytes.len() < 20 || bytes.len() as u64 > MAX_GLB_BYTES {
        return Err(GlbError("GLB 文件头无效或体积超限".into()));
    }
    let magic = read_u32(bytes, 0)?;
    let version = read_u32(bytes, 4)?;
    let total_len = read_u32(bytes, 8)? as usize;
    if magic != GLB_MAGIC || version != 2 || total_len > bytes.len() {
        return Err(GlbError("仅支持标准 glTF 2.0 二进制 (.glb) 文件".into()));
    }

    let mut offset = 12usize;
    let mut json_slice: Option<&[u8]> = None;
    let mut bin_slice: &[u8] = &[];
    while offset + 8 <= total_len {
        let chunk_len = read_u32(bytes, offset)? as usize;
        let chunk_type = read_u32(bytes, offset + 4)?;
        offset += 8;
        if offset + chunk_len > total_len {
            return Err(GlbError("GLB 数据块越界".into()));
        }
        let data = &bytes[offset..offset + chunk_len];
        if chunk_type == CHUNK_JSON && json_slice.is_none() {
            json_slice = Some(data);
        } else if chunk_type == CHUNK_BIN && bin_slice.is_empty() {
            bin_slice = data;
        }
        offset += chunk_len;
    }

    let json_bytes = json_slice.ok_or_else(|| GlbError("GLB 缺少 JSON 描述块".into()))?;
    let doc: Value =
        serde_json::from_slice(json_bytes).map_err(|_| GlbError("GLB JSON 描述损坏".into()))?;

    // Reject any external URI references for offline/security safety.
    for key in ["buffers", "images"] {
        if let Some(arr) = doc[key].as_array() {
            for item in arr {
                if let Some(uri) = item["uri"].as_str()
                    && !uri.starts_with("data:")
                {
                    return Err(GlbError("GLB 包含外部路径引用，已拒绝导入".into()));
                }
            }
        }
    }

    let has_skeleton = doc["skins"].as_array().is_some_and(|s| !s.is_empty())
        || doc["nodes"].as_array().is_some_and(|nodes| {
            nodes
                .iter()
                .filter_map(|n| n["name"].as_str())
                .filter(|n| bone_from_mixamo(n).is_some())
                .count()
                >= 6
        });

    let accessors = doc["accessors"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let views = doc["bufferViews"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let meshes = doc["meshes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let materials = doc["materials"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let nodes = doc["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);

    // Compute world transforms for all scene nodes (depth-bounded traversal).
    let mut node_mats = vec![Mat4::IDENTITY; nodes.len()];
    let mut visited = vec![false; nodes.len()];
    let roots: Vec<usize> = doc["scenes"]
        .as_array()
        .and_then(|s| s.first())
        .and_then(|sc| sc["nodes"].as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_u64().map(|x| x as usize))
                .collect()
        })
        .unwrap_or_else(|| (0..nodes.len()).collect());

    for root in roots {
        compute_node_mats(nodes, root, Mat4::IDENTITY, &mut node_mats, &mut visited, 0);
    }

    let mut out = MeshData::default();
    let mut texture_loaded = false;
    let mut min_p = Vec3::new(f32::MAX, f32::MAX, f32::MAX);
    let mut max_p = Vec3::new(f32::MIN, f32::MIN, f32::MIN);

    let mut mesh_instances: Vec<(usize, Mat4)> = Vec::new();
    for (idx, n) in nodes.iter().enumerate() {
        if let Some(mi) = n["mesh"].as_u64() {
            mesh_instances.push((mi as usize, node_mats[idx]));
        }
    }
    if mesh_instances.is_empty() {
        for i in 0..meshes.len() {
            mesh_instances.push((i, Mat4::IDENTITY));
        }
    }

    for (mesh_idx, world) in mesh_instances {
        let Some(mesh_obj) = meshes.get(mesh_idx) else {
            continue;
        };
        let Some(prims) = mesh_obj["primitives"].as_array() else {
            continue;
        };
        for prim in prims {
            if prim["mode"].as_u64().unwrap_or(4) != 4 {
                continue; // TRIANGLES only
            }
            let Some(pos_acc) = prim["attributes"]["POSITION"].as_u64() else {
                continue;
            };
            let positions = read_vec3_accessor(accessors, views, bin_slice, pos_acc as usize)?;
            let normals = prim["attributes"]["NORMAL"]
                .as_u64()
                .and_then(|i| read_vec3_accessor(accessors, views, bin_slice, i as usize).ok());
            let uvs = prim["attributes"]["TEXCOORD_0"]
                .as_u64()
                .and_then(|i| read_vec2_accessor(accessors, views, bin_slice, i as usize).ok());
            let mut color = [0.76f32, 0.78, 0.82, 1.0];
            if let Some(mat_idx) = prim["material"].as_u64()
                && let Some(mat) = materials.get(mat_idx as usize)
            {
                if let Some(cf) = mat["pbrMetallicRoughness"]["baseColorFactor"].as_array()
                    && cf.len() >= 3
                {
                    color = [
                        cf[0].as_f64().unwrap_or(0.76) as f32,
                        cf[1].as_f64().unwrap_or(0.78) as f32,
                        cf[2].as_f64().unwrap_or(0.82) as f32,
                        cf.get(3).and_then(Value::as_f64).unwrap_or(1.0) as f32,
                    ];
                }
                if !texture_loaded
                    && let Some(tex_idx) =
                        mat["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64()
                    && let Some(rgba) = decode_glb_texture(&doc, views, bin_slice, tex_idx as usize)
                {
                    out.texture_rgba = Some(rgba);
                    texture_loaded = true;
                }
            }

            let raw_indices: Vec<u32> = if let Some(idx_acc) = prim["indices"].as_u64() {
                read_index_accessor(accessors, views, bin_slice, idx_acc as usize)?
            } else {
                (0..positions.len() as u32).collect()
            };

            let new_tris = raw_indices.len() / 3;
            if out.indices.len() / 3 + new_tris > MAX_GLB_TRIANGLES {
                return Err(GlbError(format!(
                    "GLB 三角面数超出上限（{MAX_GLB_TRIANGLES}），请先减面后导入"
                )));
            }

            let base = out.vertices.len() as u32;
            let mut vertex = |i: usize| {
                let p = world.transform_point(Vec3::from_array(positions[i]));
                min_p = min_p.min(p);
                max_p = max_p.max(p);
                let n = normals
                    .as_ref()
                    .and_then(|arr| arr.get(i))
                    .map(|v| {
                        world
                            .transform_dir(Vec3::from_array(*v))
                            .normalized()
                            .to_array()
                    })
                    .unwrap_or([0.0, 1.0, 0.0]);
                let uv = uvs
                    .as_ref()
                    .and_then(|arr| arr.get(i))
                    .copied()
                    .unwrap_or([0.0, 0.0]);
                Vertex {
                    pos: p.to_array(),
                    normal: n,
                    uv,
                    color,
                }
            };
            if normals.is_some() {
                out.vertices.extend((0..positions.len()).map(&mut vertex));
            }
            for tri in raw_indices.chunks_exact(3) {
                let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
                    return Err(GlbError("GLB 顶点索引越界".into()));
                }
                if normals.is_some() {
                    out.indices
                        .extend_from_slice(&[base + tri[0], base + tri[1], base + tri[2]]);
                    continue;
                }
                // A shared position may meet several flat faces. Keep a copy
                // per corner so one face never overwrites the previous normal.
                let corners = [i0, i1, i2].map(&mut vertex);
                let [a, b, c] = corners.map(|v| Vec3::from_array(v.pos));
                let normal = (b - a).cross(c - a).normalized().to_array();
                for corner in corners {
                    out.indices.push(out.vertices.len() as u32);
                    out.vertices.push(Vertex { normal, ..corner });
                }
            }
        }
    }

    if out.indices.len() < 3 {
        return Err(GlbError("GLB 中不包含有效的三角网格".into()));
    }
    Ok(LoadedGlb {
        triangles: (out.indices.len() / 3) as u32,
        mesh: out,
        bounds_min: min_p.to_array(),
        bounds_max: max_p.to_array(),
        has_skeleton,
    })
}

fn compute_node_mats(
    nodes: &[Value],
    idx: usize,
    parent: Mat4,
    out: &mut [Mat4],
    visited: &mut [bool],
    depth: usize,
) {
    if idx >= nodes.len() || visited[idx] || depth > 64 {
        return;
    }
    visited[idx] = true;
    let n = &nodes[idx];
    let local = if let Some(m) = n["matrix"].as_array()
        && m.len() == 16
    {
        let mut cols = [[0.0f32; 4]; 4];
        for c in 0..4 {
            for r in 0..4 {
                cols[c][r] = m[c * 4 + r].as_f64().unwrap_or(0.0) as f32;
            }
        }
        Mat4 { cols }
    } else {
        let t = arr3(&n["translation"], [0.0, 0.0, 0.0]);
        let r = arr4(&n["rotation"], [0.0, 0.0, 0.0, 1.0]);
        let s = arr3(&n["scale"], [1.0, 1.0, 1.0]);
        Mat4::from_trs(
            Vec3::from_array(t),
            Quat::from_array(r).normalized(),
            Vec3::from_array(s),
        )
    };
    let world = parent.mul_mat4(local);
    out[idx] = world;
    if let Some(children) = n["children"].as_array() {
        for ch in children {
            if let Some(ci) = ch.as_u64() {
                compute_node_mats(nodes, ci as usize, world, out, visited, depth + 1);
            }
        }
    }
}

fn decode_glb_texture(
    doc: &Value,
    views: &[Value],
    bin: &[u8],
    tex_idx: usize,
) -> Option<(u32, u32, Vec<u8>)> {
    let img_idx = doc["textures"].get(tex_idx)?["source"].as_u64()? as usize;
    let img = doc["images"].get(img_idx)?;
    let bv_idx = img["bufferView"].as_u64()? as usize;
    let bv = views.get(bv_idx)?;
    let off = bv["byteOffset"].as_u64().unwrap_or(0) as usize;
    let len = bv["byteLength"].as_u64()? as usize;
    let slice = bin.get(off..off.checked_add(len)?)?;
    let decoded = image::load_from_memory(slice).ok()?.into_rgba8();
    let (w, h) = decoded.dimensions();
    if w > 2048 || h > 2048 {
        let resized = image::imageops::resize(
            &decoded,
            w.min(1024),
            h.min(1024),
            image::imageops::FilterType::Triangle,
        );
        let (rw, rh) = resized.dimensions();
        return Some((rw, rh, resized.into_raw()));
    }
    Some((w, h, decoded.into_raw()))
}

fn accessor_slice<'a>(
    accessors: &[Value],
    views: &[Value],
    bin: &'a [u8],
    idx: usize,
) -> Result<(&'a [u8], usize, usize, u64), GlbError> {
    let acc = accessors
        .get(idx)
        .ok_or_else(|| GlbError("GLB accessor 越界".into()))?;
    let bv_idx = acc["bufferView"]
        .as_u64()
        .ok_or_else(|| GlbError("GLB 缺少 bufferView".into()))? as usize;
    let bv = views
        .get(bv_idx)
        .ok_or_else(|| GlbError("GLB bufferView 越界".into()))?;
    let count = acc["count"].as_u64().unwrap_or(0) as usize;
    let comp = acc["componentType"].as_u64().unwrap_or(0);
    let base = bv["byteOffset"].as_u64().unwrap_or(0) as usize
        + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
    let bv_len = bv["byteLength"].as_u64().unwrap_or(0) as usize;
    let end = (bv["byteOffset"].as_u64().unwrap_or(0) as usize).saturating_add(bv_len);
    if base > end || end > bin.len() {
        return Err(GlbError("GLB 缓冲区切片越界".into()));
    }
    let stride = bv["byteStride"].as_u64().unwrap_or(0) as usize;
    Ok((&bin[base..end], count, stride, comp))
}

fn read_vec3_accessor(
    accessors: &[Value],
    views: &[Value],
    bin: &[u8],
    idx: usize,
) -> Result<Vec<[f32; 3]>, GlbError> {
    let (data, count, stride, comp) = accessor_slice(accessors, views, bin, idx)?;
    if comp != 5126 {
        return Err(GlbError("GLB 仅支持 FLOAT 顶点坐标".into()));
    }
    let step = stride.max(12);
    if count.saturating_mul(step) > data.len().saturating_add(step.saturating_sub(12)) {
        return Err(GlbError("GLB 顶点数据长度不足".into()));
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let o = i * step;
        if o + 12 > data.len() {
            return Err(GlbError("GLB 顶点读取越界".into()));
        }
        out.push([
            read_f32(data, o),
            read_f32(data, o + 4),
            read_f32(data, o + 8),
        ]);
    }
    Ok(out)
}

fn read_vec2_accessor(
    accessors: &[Value],
    views: &[Value],
    bin: &[u8],
    idx: usize,
) -> Result<Vec<[f32; 2]>, GlbError> {
    let (data, count, stride, comp) = accessor_slice(accessors, views, bin, idx)?;
    if comp != 5126 {
        return Err(GlbError("GLB UV 格式无效".into()));
    }
    let step = stride.max(8);
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let o = i * step;
        if o + 8 > data.len() {
            return Err(GlbError("GLB UV 读取越界".into()));
        }
        out.push([read_f32(data, o), read_f32(data, o + 4)]);
    }
    Ok(out)
}

fn read_index_accessor(
    accessors: &[Value],
    views: &[Value],
    bin: &[u8],
    idx: usize,
) -> Result<Vec<u32>, GlbError> {
    let (data, count, stride, comp) = accessor_slice(accessors, views, bin, idx)?;
    let elem = match comp {
        5121 => 1,
        5123 => 2,
        5125 => 4,
        _ => return Err(GlbError("GLB 索引类型不受支持".into())),
    };
    let step = stride.max(elem);
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let o = i * step;
        if o + elem > data.len() {
            return Err(GlbError("GLB 索引读取越界".into()));
        }
        let v = match comp {
            5121 => u32::from(data[o]),
            5123 => u32::from(u16::from_le_bytes([data[o], data[o + 1]])),
            _ => u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]),
        };
        out.push(v);
    }
    Ok(out)
}

fn read_u32(b: &[u8], o: usize) -> Result<u32, GlbError> {
    let s = b
        .get(o..o + 4)
        .ok_or_else(|| GlbError("GLB 读取截断".into()))?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
fn read_f32(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn arr3(v: &Value, def: [f32; 3]) -> [f32; 3] {
    v.as_array()
        .filter(|a| a.len() == 3)
        .map(|a| {
            [
                a[0].as_f64().unwrap_or(def[0] as f64) as f32,
                a[1].as_f64().unwrap_or(def[1] as f64) as f32,
                a[2].as_f64().unwrap_or(def[2] as f64) as f32,
            ]
        })
        .unwrap_or(def)
}
fn arr4(v: &Value, def: [f32; 4]) -> [f32; 4] {
    v.as_array()
        .filter(|a| a.len() == 4)
        .map(|a| {
            [
                a[0].as_f64().unwrap_or(def[0] as f64) as f32,
                a[1].as_f64().unwrap_or(def[1] as f64) as f32,
                a[2].as_f64().unwrap_or(def[2] as f64) as f32,
                a[3].as_f64().unwrap_or(def[3] as f64) as f32,
            ]
        })
        .unwrap_or(def)
}

/// Encode a `MeshData` into a valid self-contained glTF 2.0 `.glb` binary (for tests & export).
pub fn encode_minimal_glb(mesh: &MeshData) -> Vec<u8> {
    let mut bin = Vec::new();
    let mut min_p = [f32::MAX; 3];
    let mut max_p = [f32::MIN; 3];
    for v in &mesh.vertices {
        for i in 0..3 {
            min_p[i] = min_p[i].min(v.pos[i]);
            max_p[i] = max_p[i].max(v.pos[i]);
            bin.extend_from_slice(&v.pos[i].to_le_bytes());
        }
    }
    let pos_len = bin.len();
    for v in &mesh.vertices {
        for n in v.normal {
            bin.extend_from_slice(&n.to_le_bytes());
        }
    }
    let nrm_len = bin.len() - pos_len;
    let idx_off = bin.len();
    for &i in &mesh.indices {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    let idx_len = bin.len() - idx_off;
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let json_doc = serde_json::json!({
        "asset": { "version": "2.0" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0 }],
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": [
            { "buffer": 0, "byteOffset": 0, "byteLength": pos_len },
            { "buffer": 0, "byteOffset": pos_len, "byteLength": nrm_len },
            { "buffer": 0, "byteOffset": idx_off, "byteLength": idx_len }
        ],
        "accessors": [
            { "bufferView": 0, "componentType": 5126, "count": mesh.vertices.len(), "type": "VEC3", "min": min_p, "max": max_p },
            { "bufferView": 1, "componentType": 5126, "count": mesh.vertices.len(), "type": "VEC3" },
            { "bufferView": 2, "componentType": 5125, "count": mesh.indices.len(), "type": "SCALAR" }
        ],
        "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0, "NORMAL": 1 }, "indices": 2 }] }]
    });
    let mut json_bytes = serde_json::to_vec(&json_doc).unwrap();
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    let total = (12 + 8 + json_bytes.len() + 8 + bin.len()) as u32;
    let mut out = Vec::with_capacity(total as usize);
    out.extend_from_slice(&GLB_MAGIC.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&total.to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(&CHUNK_BIN.to_le_bytes());
    out.extend_from_slice(&bin);
    out
}
