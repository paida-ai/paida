use paida_core::{
    Session,
    canvas::{Id, Kind},
    stage::{StageCaptureOptions, StageVideoOptions},
    stage3d::{GeometrySource, PropShape, StageOp, glb::encode_minimal_glb, mesh::build_prop_mesh},
    video::Clip,
};
use std::{
    io::Cursor,
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub struct Scene {
    pub stage: Id,
    pub shot: Id,
    pub depth: Id,
    pub video: Id,
    pub main: Clip,
    pub script: Id,
    pub style: Id,
    pub empty: Id,
}

impl Scene {
    pub fn create(s: &mut Session) -> Self {
        let stage = s
            .stage_create([0., 0.], Some("车站排练"), Some("dialogue"))
            .unwrap();
        let mesh = build_prop_mesh(PropShape::Box, [0.4, 1.0, 0.4], [0.7, 0.3, 0.2, 1.0]);
        let asset = s
            .stage_import_model_bytes("候车箱", &encode_minimal_glb(&mesh))
            .unwrap();
        s.stage_apply(
            stage,
            &[StageOp::AddProp {
                id: Some("luggage".into()),
                name: "候车箱".into(),
                shape: PropShape::GlbModel,
                dimensions: Some([0.4, 1.0, 0.4]),
                position: [0.5, 0., 0.],
                rotation_deg: [0., 20., 0.],
                source: GeometrySource::Manual,
                model_asset: Some(asset.file),
                material_node: None,
                material_label: None,
            }],
            false,
        )
        .unwrap();
        let capture = s
            .stage_capture(
                stage,
                StageCaptureOptions {
                    camera_id: Some("cam-1".into()),
                    all_cameras: false,
                    frame: 0,
                    width: Some(320),
                    height: Some(180),
                    include_depth: true,
                    show_labels: true,
                },
            )
            .unwrap();
        let shot = capture.created_nodes[0];
        let depth = capture.depth_nodes[0];
        let task = s
            .stage_render_video(
                stage,
                StageVideoOptions {
                    camera_id: Some("cam-1".into()),
                    use_shot_cuts: false,
                    start_frame: Some(0),
                    end_frame: Some(8),
                    fps: Some(24),
                    width: Some(320),
                    height: Some(180),
                    target_video_node: None,
                    ..Default::default()
                },
            )
            .unwrap();
        let video = wait_task(s, task);
        let main = s.node(video).unwrap().roll.main().unwrap().clone();
        assert!(s.root.join(main.poster()).is_file());
        let script = s
            .create(Kind::Text, [0., 580.], "剧情", "旅客走向站台")
            .unwrap();
        let style = s
            .create(Kind::Text, [400., 580.], "光线", "日落暖光")
            .unwrap();
        let empty = s
            .create(Kind::Image, [840., 580.], "车站效果图", "")
            .unwrap();
        s.flush().unwrap();
        Self {
            stage,
            shot,
            depth,
            video,
            main,
            script,
            style,
            empty,
        }
    }
}

pub fn wait_task(s: &mut Session, id: Id) -> Id {
    let until = Instant::now() + Duration::from_secs(45);
    loop {
        s.collect_media();
        if let Some(r) = s.jobs.receipt(id)
            && r.status != "running"
        {
            assert_eq!(r.status, "completed", "media task {id}: {r:?}");
            return r.node_id.unwrap();
        }
        assert!(Instant::now() < until, "media task {id} stalled");
        thread::sleep(Duration::from_millis(10));
    }
}

/// Compare every PNG byte of the wire image against the independent source on disk.
/// The headless core intentionally has no direct base64 dependency.
pub fn png_url(path: &Path) -> String {
    let rgba = image::open(path).unwrap().into_rgba8();
    let mut png = Cursor::new(Vec::new());
    rgba.write_to(&mut png, image::ImageFormat::Png).unwrap();
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut url = String::from("data:image/png;base64,");
    for chunk in png.into_inner().chunks(3) {
        let mut group = [0; 4];
        group[1..=chunk.len()].copy_from_slice(chunk);
        let value = u32::from_be_bytes(group);
        for i in 0..4 {
            let symbol = (value >> (18 - i * 6)) & 63;
            url.push(if i <= chunk.len() {
                ALPHABET[symbol as usize] as char
            } else {
                '='
            });
        }
    }
    url
}
