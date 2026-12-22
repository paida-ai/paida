use image::{GrayImage, Rgba, RgbaImage};
use paida_core::{
    Session,
    imagery::{self, Aspect, Edit, Lens, Method, Operation, Stroke, Work, mask, panorama},
    project::uid,
};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

struct Sandbox(PathBuf);
impl Sandbox {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("paida image test {}", uid()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn stroke() -> Stroke {
    Stroke {
        points: vec![
            [0.562, 0.423],
            [0.68, 0.423],
            [0.68, 0.53],
            [0.562, 0.53],
            [0.562, 0.65],
            [0.68, 0.65],
            [0.68, 0.765],
            [0.562, 0.765],
        ],
        diameter: 0.193,
        erase: false,
    }
}
fn wait(s: &mut Session, id: u64) -> u64 {
    let start = Instant::now();
    let mut previous = String::new();
    loop {
        s.collect_media();
        let r = s.jobs.receipt(id).unwrap();
        if r.message != previous {
            eprintln!(
                "{:.2}s {} {}",
                start.elapsed().as_secs_f32(),
                r.status,
                r.message
            );
            previous = r.message.clone();
        }
        match r.status {
            "completed" => return r.node_id.unwrap(),
            "running" | "stopping" => {}
            _ => panic!("{}", r.message),
        }
        assert!(start.elapsed() < Duration::from_secs(1200));
        std::thread::sleep(Duration::from_millis(20));
    }
}
fn project(path: &Path) -> (Session, u64) {
    let mut s = Session::open(path.into()).unwrap();
    let task = s
        .queue_import(
            None,
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/tram.jpg"),
        )
        .unwrap();
    let id = wait(&mut s, task);
    (s, id)
}
fn image(s: &Session, id: u64) -> RgbaImage {
    imagery::load(&s.root.join(s.node(id).unwrap().image.as_ref().unwrap())).unwrap()
}
fn patch(s: &mut Session, source: u64, mode: Edit) -> u64 {
    let original = image(s, source);
    let task=s.derive_image(source,Work::Retouch{mode,strokes:vec![stroke()],base:None,color:[198,50,160],amount:1.},
        "front view of a single vintage blue and teal electric tram with gold lights, rain reflections, street at night, detailed urban architectural illustration".into(),Some(85250)).unwrap();
    let id = wait(s, task);
    let edited = image(s, id);
    let Operation::Retouch { ref mask, .. } =
        s.node(id).unwrap().recipe.as_ref().unwrap().operation
    else {
        panic!()
    };
    let mask = imagery::load(&s.root.join(mask)).unwrap();
    assert_eq!(original.dimensions(), edited.dimensions());
    let mut changed = 0;
    let mut outside = 0;
    for ((a, b), m) in original.pixels().zip(edited.pixels()).zip(mask.pixels()) {
        if m[0] == 0 {
            outside += 1;
            assert_eq!(a, b);
        }
        if a != b {
            changed += 1;
        }
    }
    assert!(outside > 100000 && changed > 500);
    eprintln!("original pixels preserved outside mask {outside}, changed inside {changed}");
    assert_eq!(image(s, source), original);
    assert_eq!(s.board.inputs(id), vec![source]);
    id
}
fn scene(s: &mut Session, source: u64, method: Method) -> u64 {
    let task=s.derive_image(source,Work::Scene{method,placement:Lens{fov:106.,..Lens::default()}},
        "night photo, middle of a broad wet city street, continuous tram rails along the main avenue, tall neon signs, glowing shop windows, reflections, dark sky, Tokyo, cinematic lighting".into(),Some(2311)).unwrap();
    let id = wait(s, task);
    let texture = image(s, id);
    assert_eq!(texture.width(), texture.height() * 2);
    assert_eq!(s.board.inputs(id), vec![source]);
    if method == Method::Extend {
        for y in 0..texture.height() {
            assert_eq!(
                texture.get_pixel(0, y),
                texture.get_pixel(texture.width() - 1, y)
            );
        }
    }
    id
}
fn capture(s: &mut Session, id: u64, lens: Lens) -> u64 {
    s.set_camera(id, lens).unwrap();
    let task = s
        .derive_image(
            id,
            Work::Photo {
                camera: lens,
                aspect: Aspect::Wide,
            },
            String::new(),
            None,
        )
        .unwrap();
    let shot = wait(s, task);
    assert_eq!(image(s, shot).dimensions(), (1920, 1080));
    assert_eq!(s.board.inputs(shot), vec![id]);
    shot
}

#[test]
fn no_gaps_across_long_strokes_or_eraser() {
    let line = Stroke {
        points: vec![[0., 0.], [1., 1.]],
        diameter: 0.05,
        erase: false,
    };
    let mut mask = mask::render(400, 200, &[line], GrayImage::new(400, 200)).unwrap();
    for i in 0..200 {
        assert_eq!(mask.get_pixel(i * 2, i)[0], 255);
    }
    mask::line(&mut mask, [0.5, 0.5], [0.5, 0.5], 0.2, true);
    assert_eq!(mask.get_pixel(200, 100)[0], 0);
    assert_eq!(mask.get_pixel(140, 70)[0], 255);
    assert_eq!(mask.get_pixel(399, 0)[0], 0);
}
#[test]
fn placement_and_projection_are_inverse_even_around_seam() {
    let frame = RgbaImage::from_fn(256, 144, |x, y| Rgba([x as u8, y as u8, 44, 255]));
    for yaw in [0., 173., -90.] {
        let lens = Lens {
            yaw,
            pitch: 23.,
            fov: 86.,
        };
        let (texture, _) = panorama::place(&frame, lens, 1024, true);
        let result = panorama::project(&texture, lens, 256, 144);
        for y in (8..135).step_by(5) {
            for x in (8..247).step_by(5) {
                let p = result.get_pixel(x, y);
                assert!(
                    p[0].abs_diff(x as u8) <= 2 && p[1].abs_diff(y as u8) <= 2,
                    "{x} {y} {p:?}"
                );
            }
        }
        let moved = Lens {
            yaw: yaw + 360.,
            ..lens
        }
        .checked()
        .unwrap();
        assert_eq!(moved, lens);
        assert_eq!(result, panorama::project(&texture, moved, 256, 144));
    }
}
#[test]
fn outputs_have_independent_files_and_undoable_links() {
    let tmp = Sandbox::new();
    let (mut s, source) = project(&tmp.0);
    let edit = patch(&mut s, source, Edit::Tint);
    let scene = scene(&mut s, edit, Method::Frame);
    let view = Lens {
        yaw: 18.,
        pitch: -10.,
        fov: 65.,
    };
    let shot = capture(&mut s, scene, view);
    assert!(s.undo());
    assert!(s.node(shot).is_err());
    assert!(s.redo());
    assert_eq!(s.board.inputs(shot), vec![scene]);
    s.flush().unwrap();
    drop(s);
    let s = Session::open(tmp.0.clone()).unwrap();
    assert_eq!(s.node(scene).unwrap().camera(), Some(view));
    assert_eq!(s.board.inputs(shot), vec![scene]);
    assert!(matches!(
        s.node(edit).unwrap().recipe.as_ref().unwrap().operation,
        Operation::Retouch { .. }
    ));
}
#[test]
fn late_output_cannot_replace_or_attach_to_another_image() {
    let tmp = Sandbox::new();
    let (mut s, source) = project(&tmp.0);
    let task = s
        .derive_image(
            source,
            Work::Scene {
                method: Method::Frame,
                placement: Lens::default(),
            },
            String::new(),
            None,
        )
        .unwrap();
    s.delete(&[source]).unwrap();
    while s.busy() {
        s.collect_media();
        std::thread::sleep(Duration::from_millis(8));
    }
    assert_eq!(s.jobs.receipt(task).unwrap().status, "failed");
    assert!(s.board.nodes.is_empty());
}
#[test]
#[ignore = "uses already installed offline weights and PAIDA_STILL_TEST_DIR"]
fn actual_model_retouch_and_panorama() {
    let path = PathBuf::from(std::env::var_os("PAIDA_STILL_TEST_DIR").unwrap());
    fs::create_dir(&path).unwrap();
    let (mut s, source) = project(&path);
    let pano = scene(&mut s, source, Method::Extend);
    let camera = Lens {
        yaw: 36.,
        pitch: 1.,
        fov: 82.,
    };
    capture(&mut s, pano, camera);
    s.flush().unwrap();
    let _edit = patch(&mut s, source, Edit::Inpaint);
    s.flush().unwrap();
    drop(s);
    let s = Session::open(path).unwrap();
    assert_eq!(s.node(pano).unwrap().camera(), Some(camera));
}
