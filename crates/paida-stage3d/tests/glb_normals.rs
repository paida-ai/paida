//! Adjacent triangle faces may share positions and still require separate normals.
use paida_stage3d::glb::load_glb_bytes;
use serde_json::json;

fn corner(explicit_normals: bool) -> Vec<u8> {
    let mut body = Vec::new();
    for value in [
        0f32, 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 1., 0., 0., 1., 1., 1.,
    ] {
        body.extend_from_slice(&value.to_le_bytes());
    }
    for index in [0u16, 1, 2, 0, 3, 1] {
        body.extend_from_slice(&index.to_le_bytes());
    }
    let mut attributes = json!({"POSITION": 0, "TEXCOORD_0": 1});
    let mut views = vec![
        json!({"buffer": 0, "byteLength": 48}),
        json!({"buffer": 0, "byteOffset": 48, "byteLength": 32}),
        json!({"buffer": 0, "byteOffset": 80, "byteLength": 12}),
    ];
    let mut accessors = vec![
        json!({"bufferView": 0, "componentType": 5126, "type": "VEC3", "count": 4,
               "min": [0,0,0], "max": [1,1,1]}),
        json!({"bufferView": 1, "componentType": 5126, "type": "VEC2", "count": 4}),
        json!({"bufferView": 2, "componentType": 5123, "type": "SCALAR", "count": 6}),
    ];
    if explicit_normals {
        attributes["NORMAL"] = json!(3);
        for value in [0f32, 0.6, 0.8].repeat(4) {
            body.extend_from_slice(&value.to_le_bytes());
        }
        views.push(json!({"buffer":0, "byteOffset":92, "byteLength":48}));
        accessors.push(json!({"bufferView":3, "componentType":5126, "type":"VEC3", "count":4}));
    }
    let doc = json!({
        "asset": {"version":"2.0"},
        "scene":0, "scenes":[{"nodes":[0]}], "nodes":[{"mesh":0}],
        "meshes":[{"primitives":[{"attributes":attributes,"indices":2}]}],
        "buffers":[{"byteLength":body.len()}],
        "bufferViews":views, "accessors":accessors,
    });
    let mut meta = serde_json::to_vec(&doc).unwrap();
    while !meta.len().is_multiple_of(4) {
        meta.push(b' ');
    }
    let mut out = b"glTF".to_vec();
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&((28 + meta.len() + body.len()) as u32).to_le_bytes());
    for (kind, content) in [(b"JSON", meta), (b"BIN\0", body)] {
        out.extend_from_slice(&(content.len() as u32).to_le_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(&content);
    }
    out
}

#[test]
fn missing_normals_follow_each_face_even_at_a_shared_vertex() {
    let model = load_glb_bytes(&corner(false)).unwrap();
    assert_eq!(model.triangles, 2);
    let points = model
        .mesh
        .indices
        .iter()
        .map(|&i| model.mesh.vertices[i as usize])
        .collect::<Vec<_>>();
    assert_eq!(points[0].pos, points[3].pos);
    assert_eq!(points[1].uv, points[5].uv);
    assert_eq!(points[4].uv, [1., 1.]);
    assert!(points[..3].iter().all(|v| v.normal == [0., 0., 1.]));
    assert!(points[3..].iter().all(|v| v.normal == [0., 1., 0.]));
}

#[test]
fn supplied_smooth_normals_and_shared_indices_are_kept() {
    let model = load_glb_bytes(&corner(true)).unwrap();
    assert_eq!(model.mesh.indices, [0, 1, 2, 0, 3, 1]);
    assert_eq!(model.mesh.vertices.len(), 4);
    assert!(
        model
            .mesh
            .vertices
            .iter()
            .all(|v| v.normal == [0., 0.6, 0.8])
    );
}
