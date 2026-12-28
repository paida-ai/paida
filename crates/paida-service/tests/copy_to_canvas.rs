//! Cross-page copy has its own grant and one undo on the destination.
//! It cannot accept payloads, read a host file, or start a model.
use paida_core::{
    Session,
    audio::AudioAsset,
    canvas::{AssetRole, Board, Id, Kind, ProjectKind},
    generation::Capability,
    imagery::Operation as PictureOp,
    project::{MEDIA, uid},
    render::{AlternateShot, Origin, ShotSettings, VideoMode},
    stage::{StageCaptureOptions, stage_dir},
    video::Clip,
};
use paida_service::{
    Access, Permission, catalogue,
    dispatch::{Request, execute},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

const NAME: &str = "nodes_copy_to_canvas";
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn setup() -> (Temp, Session, Id) {
    let temp = Temp(std::env::temp_dir().join(format!("paida-test-send-{}", uid())));
    let mut s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
    let target = s.create_canvas("第二场").unwrap();
    s.switch_canvas(0).unwrap();
    (temp, s, target)
}
fn write() -> Access {
    Access {
        write: true,
        ..Default::default()
    }
}
fn send(s: &mut Session, args: Value) -> Result<Value, String> {
    execute(s, Request::parse(write(), NAME, args)?)
}
fn reject(s: &mut Session, args: Value) -> String {
    let before = (
        s.board.to_json().unwrap(),
        s.revision,
        s.dirty,
        s.selected.clone(),
        s.can_undo(),
        s.can_redo(),
    );
    let error = send(s, args).unwrap_err();
    let after = (
        s.board.to_json().unwrap(),
        s.revision,
        s.dirty,
        s.selected.clone(),
        s.can_undo(),
        s.can_redo(),
    );
    assert_eq!(before, after, "failed request left a partial edit: {error}");
    error
}
fn asset(s: &Session, name: &str, bytes: &[u8]) -> PathBuf {
    let path = Path::new(MEDIA).join(name);
    fs::create_dir_all(s.root.join(MEDIA)).unwrap();
    fs::write(s.root.join(&path), bytes).unwrap();
    path
}
fn mapped(result: &Value, id: Id) -> Id {
    result["node_map"][id.to_string()].as_u64().unwrap()
}

#[test]
fn restricted_to_project_nodes_and_write_never_media_or_export_permissions() {
    let args = json!({"node_ids":[1],"target_canvas_id":2});
    for access in [
        Access::default(),
        Access {
            allow_copy: true,
            read_media: true,
            allow_generation: true,
            ..Default::default()
        },
    ] {
        assert!(catalogue(access).iter().all(|op| op.name != NAME));
        assert!(Request::parse(access, NAME, args.clone()).is_err());
    }
    let spec = catalogue(write())
        .into_iter()
        .find(|op| op.name == NAME)
        .unwrap();
    assert_eq!(spec.permission, Permission::Write);
    let fields = &spec.input_schema["properties"];
    assert!(fields["include_upstream"].is_object());
    assert!(fields["anchor"].is_object());
    Request::parse(write(), NAME, args.clone()).unwrap();
    for key in [
        "path",
        "root",
        "source",
        "nodes",
        "project",
        "file",
        "service_id",
        "blob",
    ] {
        let mut bad = args.clone();
        bad[key] = json!("/unapproved/path");
        assert!(Request::parse(write(), NAME, bad).is_err(), "{key}");
    }
}

#[test]
fn stale_or_invalid_targets_and_read_only_projects_are_side_effect_free() {
    let (_dir, mut s, target) = setup();
    let id = s.create(Kind::Text, [0., 0.], "分场", "雨停了。").unwrap();
    let args = json!({"node_ids":[id],"target_canvas_id":target});
    let raw = s.board.to_json().unwrap();
    let mut preview = Session::preview(Board::from_json(&raw).unwrap(), s.root.clone());
    assert!(reject(&mut preview, args.clone()).contains("可写"));
    for (key, value) in [
        ("target_canvas_id", json!(0)),
        ("target_canvas_id", json!(98765)),
        ("node_ids", json!([])),
        ("node_ids", json!([id, id])),
        ("node_ids", json!([98765])),
        ("node_ids", json!((1..=65).collect::<Vec<_>>())),
        ("if_revision", json!(s.revision + 1)),
        ("anchor", json!([-1e9, 0.])),
    ] {
        let mut bad = args.clone();
        bad[key] = value;
        reject(&mut s, bad);
    }
    let timeline = s.create(Kind::Timeline, [0., 500.], "剪辑", "").unwrap();
    let err = reject(
        &mut s,
        json!({"node_ids":[timeline],"target_canvas_id":target}),
    );
    assert!(err.contains("剪辑器"));
    s.delete_canvas(target, "第二场").unwrap();
    reject(&mut s, args);
}

#[test]
fn copied_nodes_keep_all_takes_and_upstream_media_and_undo_as_one_step() {
    let (_dir, mut s, target) = setup();
    let text = s.create(Kind::Text, [15., 22.], "台词", "等车。").unwrap();
    let image = s
        .create_with_role(
            Kind::Image,
            [480., 20.],
            "林岚",
            "",
            Some(AssetRole::Character),
        )
        .unwrap();
    let sound = s.create(Kind::Audio, [480., 502.], "雨声", "").unwrap();
    let video = s
        .create(
            Kind::Video,
            [960., 20.],
            "站台",
            &format!("@图片[{image}] 入画"),
        )
        .unwrap();
    let picture = asset(
        &s,
        "still.jpg",
        include_bytes!("../../../samples/portrait.jpg"),
    );
    let wave = asset(&s, "rain.wav", b"wave");
    s.board.nodes.get_mut(&image).unwrap().image = Some(picture.clone());
    s.board.nodes.get_mut(&sound).unwrap().audio =
        Some(AudioAsset::new(78, wave.clone(), 1000, vec![2, 4, 2]));
    s.link(text, image, true).unwrap();
    s.link(image, video, true).unwrap();
    let source_group = s
        .group_nodes(&[text, image], Some("设定".into()), Some(2))
        .unwrap();
    let selected = s.board.nodes.get_mut(&video).unwrap();
    selected.shot = Some(Box::new(ShotSettings {
        image_reference_ids: Some(vec![image]),
        director_sources: vec![text],
        alternate: Some(AlternateShot {
            prompt: format!("@图片[{image}] 尾帧"),
            settings: Box::new(ShotSettings {
                video_mode: VideoMode::FirstLastFrame,
                keyframes: Some((None, Some(image))),
                ..Default::default()
            }),
        }),
        ..Default::default()
    }));
    let mut a = Clip::new(55, asset(&s, "a.mp4", b"a"), [768, 448], 5.);
    a.generation = Some(Origin {
        service_id: "studio".into(),
        model: Some("local".into()),
        capability: Capability::ImageToVideo,
        references: vec![image],
        text_reference_ids: vec![text],
        workflow: None,
        seed: Some(12),
        continuity: None,
    });
    a.prompt = Some(format!("@图片[{image}]"));
    let mut b = Clip::new(56, asset(&s, "b.mp4", b"b"), [768, 448], 5.);
    // Sound belongs to an unselected take, with no wire visible on the card.
    b.recut = Some(Box::new(
        serde_json::from_value(json!({
            "source_take_id":55,"source_sha256":"0".repeat(64),"source_frames":120,
            "ambience_node_id":sound,"ambience_asset_id":78,"fps":24,"spans":[]
        }))
        .unwrap(),
    ));
    assert!(s.board.receive(video, a));
    assert!(s.board.receive(video, b));
    s.selected = vec![video];
    let before = s.board.nodes.clone();
    let upstream = s.copy_upstream(&[video]).unwrap();
    assert_eq!(upstream, vec![text, image, sound]);
    let mut args = json!({"node_ids":[video],"target_canvas_id":target,"anchor":[18.,52.]});
    let error = reject(&mut s, args.clone());
    assert!(error.contains("include_upstream") && error.contains(&format!("{upstream:?}")));
    args["include_upstream"] = json!(true);
    let rev = s.revision;
    let result = send(&mut s, args).unwrap();
    assert_eq!(result["included_upstream"], json!(upstream));
    assert_eq!(s.board.nodes, before);
    assert_eq!(s.selected, vec![video]);
    assert_eq!(s.board.active_canvas_id(), 0);
    assert_eq!(s.revision, rev + 1);
    assert!(!result.to_string().contains(MEDIA));
    assert_eq!(s.board.groups[&source_group].title, "设定");
    let [t, i, a, v] = [text, image, sound, video].map(|id| mapped(&result, id));
    let group = result["group_ids"][0].as_u64().unwrap();
    s.switch_canvas(target).unwrap();
    assert_eq!(s.board.nodes.len(), 4);
    assert_eq!(s.node(t).unwrap().pos, [18., 54.]);
    assert_eq!(s.board.groups[&group].members, [t, i].into_iter().collect());
    assert_eq!(s.board.inputs(v), vec![i]);
    assert_eq!(s.board.inputs(i), vec![t]);
    assert_eq!(s.node(i).unwrap().asset_role, Some(AssetRole::Character));
    assert_eq!(s.node(i).unwrap().image.as_ref(), Some(&picture));
    assert_eq!(s.node(a).unwrap().audio.as_ref().unwrap().file, wave);
    let copy = s.node(v).unwrap();
    assert_eq!(copy.prompt, format!("@图片[{i}] 入画"));
    let shot = copy.shot.as_ref().unwrap();
    assert_eq!(shot.image_reference_ids, Some(vec![i]));
    assert_eq!(shot.director_sources, vec![t]);
    let alternate = shot.alternate.as_ref().unwrap();
    assert_eq!(alternate.settings.keyframes, Some((None, Some(i))));
    assert_eq!(alternate.prompt, format!("@图片[{i}] 尾帧"));
    assert_eq!(copy.roll.len(), 2);
    let main = copy.roll.main().unwrap();
    assert_eq!(main.id, 55);
    assert_eq!(main.prompt, Some(format!("@图片[{i}]")));
    let origin = main.generation.as_ref().unwrap();
    assert_eq!(origin.references, vec![i]);
    assert_eq!(origin.text_reference_ids, vec![t]);
    assert_eq!(
        copy.roll
            .clip(56)
            .unwrap()
            .recut
            .as_ref()
            .unwrap()
            .ambience_node_id,
        a
    );
    let copied = s.board.nodes.clone();
    assert!(s.undo());
    assert!(s.board.nodes.is_empty() && s.board.groups.is_empty());
    assert!(s.redo());
    assert_eq!(s.board.nodes, copied);
    assert!(s.board.groups.contains_key(&group));
    assert_eq!(s.board.inputs(v), vec![i]);
    s.flush().unwrap();
    let path = s.root.clone();
    drop(s);
    let mut opened = Session::open(path).unwrap();
    assert_eq!(opened.board.nodes, copied);
    opened.switch_canvas(0).unwrap();
    assert_eq!(opened.board.nodes, before);
}

#[test]
fn a_stage_copy_rebinds_archived_cast_and_capture_history_in_an_independent_scene() {
    let (_dir, mut s, target) = setup();
    let old_cast = s
        .create_with_role(
            Kind::Image,
            [0., 0.],
            "旧造型",
            "",
            Some(AssetRole::Character),
        )
        .unwrap();
    let new_cast = s
        .create_with_role(
            Kind::Image,
            [0., 500.],
            "新造型",
            "",
            Some(AssetRole::Character),
        )
        .unwrap();
    let stage = s
        .stage_create([560., 0.], Some("候车室"), Some("dialogue"))
        .unwrap();
    let mut scene = s.stage_load(stage).unwrap();
    scene.actors[0].character_node = Some(old_cast);
    s.stage_save_scene(stage, scene.clone()).unwrap();
    let take = s
        .stage_capture(
            stage,
            StageCaptureOptions {
                width: Some(160),
                height: Some(128),
                ..Default::default()
            },
        )
        .unwrap();
    let shot = take.created_nodes[0];
    scene.actors[0].character_node = Some(new_cast);
    s.stage_save_scene(stage, scene.clone()).unwrap();
    let source = s.node(stage).unwrap().stage.clone().unwrap();
    let history = s.stage_list_history(stage).unwrap();
    assert_eq!(history[0].node_id, Some(shot));
    let before = fs::read(s.root.join(stage_dir(&source.stage_id)).join("scene.json")).unwrap();

    let missing = s.copy_upstream(&[stage]).unwrap();
    assert_eq!(missing, vec![old_cast, new_cast, shot]);
    reject(
        &mut s,
        json!({"node_ids":[stage],"target_canvas_id":target}),
    );
    let result = send(
        &mut s,
        json!({"node_ids":[shot],"target_canvas_id":target,"include_upstream":true}),
    )
    .unwrap();
    let [old_copy, new_copy, stage_copy, shot_copy] =
        [old_cast, new_cast, stage, shot].map(|id| mapped(&result, id));
    s.switch_canvas(target).unwrap();
    let dest = s.node(stage_copy).unwrap().stage.clone().unwrap();
    assert_ne!(source.stage_id, dest.stage_id);
    assert_ne!(source.poster, dest.poster);
    assert_eq!(
        s.stage_load(stage_copy).unwrap().actors[0].character_node,
        Some(new_copy)
    );
    assert_eq!(s.board.inputs(shot_copy), vec![stage_copy]);
    let h = s.stage_list_history(stage_copy).unwrap();
    assert_eq!(h[0].node_id, Some(shot_copy));
    assert_eq!(h[0].file, history[0].file);
    assert!(
        matches!(&s.node(shot_copy).unwrap().recipe.as_ref().unwrap().operation,
        PictureOp::StageShot{stage_node_id,stage_id,snapshot_id,..} if *stage_node_id==stage_copy&&*stage_id==dest.stage_id&&*snapshot_id==take.snapshot_id)
    );
    assert!(s.undo());
    assert!(s.board.nodes.is_empty());
    assert!(s.redo());
    s.stage_snapshot_restore(stage_copy, &take.snapshot_id)
        .unwrap();
    assert_eq!(
        s.stage_load(stage_copy).unwrap().actors[0].character_node,
        Some(old_copy)
    );
    s.switch_canvas(0).unwrap();
    assert_eq!(
        s.stage_load(stage).unwrap().actors[0].character_node,
        Some(new_cast)
    );
    assert_eq!(s.stage_list_history(stage).unwrap(), history);
    assert_eq!(
        fs::read(s.root.join(stage_dir(&source.stage_id)).join("scene.json")).unwrap(),
        before
    );
    s.flush().unwrap();
    let root = s.root.clone();
    drop(s);
    let mut reopened = Session::open(root).unwrap();
    reopened.switch_canvas(target).unwrap();
    assert_eq!(
        reopened.stage_load(stage_copy).unwrap().actors[0].character_node,
        Some(old_copy)
    );
    assert_eq!(reopened.stage_list_history(stage_copy).unwrap(), h);
}

#[test]
fn missing_assets_or_bindings_are_named_and_incomplete_copies_roll_back_the_cursor() {
    let (_dir, mut s, target) = setup();
    let image = s.create(Kind::Image, [0., 0.], "主图", "").unwrap();
    let video = s
        .create(Kind::Video, [700., 0.], "运动", "@图片[999]")
        .unwrap();
    let args = json!({"node_ids":[video],"target_canvas_id":target,"include_upstream":true});
    let err = reject(&mut s, args.clone());
    assert!(
        err.contains("999") && err.contains(&video.to_string()),
        "{err}"
    );
    s.board.nodes.get_mut(&video).unwrap().prompt = format!("@图片[{image}]");
    s.board.nodes.get_mut(&image).unwrap().image = Some(Path::new(MEDIA).join("missing.jpg"));
    let err = reject(&mut s, args.clone());
    assert!(
        err.contains("缺失") && err.contains(&image.to_string()),
        "{err}"
    );
    s.board.nodes.get_mut(&image).unwrap().image = None;
    let mut invalid = args.clone();
    invalid["anchor"] = json!([9_999_999., 20.]);
    assert!(reject(&mut s, invalid).contains("超出"));
    let result = send(&mut s, args).unwrap();
    assert_eq!(mapped(&result, image), video + 1);
    assert_eq!(mapped(&result, video), video + 2);
    s.switch_canvas(target).unwrap();
    assert!(s.undo());
    assert!(s.board.nodes.is_empty());
    assert!(!s.can_undo());
}

#[cfg(unix)]
#[test]
fn symlinked_project_media_cannot_be_projected_to_other_pages() {
    let (temp, mut s, target) = setup();
    let node = s.create(Kind::Image, [0., 0.], "主图", "").unwrap();
    let elsewhere = temp.0.join("external.jpg");
    fs::write(&elsewhere, b"untouched").unwrap();
    fs::create_dir_all(s.root.join(MEDIA)).unwrap();
    let link = Path::new(MEDIA).join("link.jpg");
    std::os::unix::fs::symlink(&elsewhere, s.root.join(&link)).unwrap();
    s.board.nodes.get_mut(&node).unwrap().image = Some(link);
    let err = reject(&mut s, json!({"node_ids":[node],"target_canvas_id":target}));
    assert!(err.contains("符号链接"));
    assert_eq!(fs::read(elsewhere).unwrap(), b"untouched");
}
