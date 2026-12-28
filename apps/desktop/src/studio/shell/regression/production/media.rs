//! Independent Runtime acceptance tests for folding the generator panel on
//! imported image and video nodes on the regular canvas.
use super::*;
use crate::{canvas::Node, video::Clip};
use paida_core::{audio::AudioAsset, render::Origin};
use paida_generation::Capability;
use std::collections::BTreeMap;

const SAMPLE_IMAGE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../samples/portrait.jpg"
));
const SIZES: &[(f32, f32)] = &[(1370., 932.), (840., 560.)];

fn board_file(ui: &Ui) -> PathBuf {
    ui.state
        .session
        .root
        .join("episodes/ep01/canvases/main.canvas.json")
}

fn asset_rel(name: &str) -> PathBuf {
    PathBuf::from("episodes/ep01/assets").join(name)
}

fn write_asset(ui: &Ui, name: &str, bytes: &[u8]) -> PathBuf {
    let rel = asset_rel(name);
    let path = ui.state.session.root.join(&rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&path, bytes).unwrap();
    rel
}

fn place_media_node(ui: &mut Ui, kind: Kind, pos: [f32; 2], title: &str, prompt: &str) -> u64 {
    let id = ui.state.session.create(kind, pos, title, prompt).unwrap();
    if kind == Kind::Video {
        let mut node = ui.state.board.get(id).unwrap().clone();
        node.size = [320., 180.];
        ui.state.session.board.put(node);
    }
    ui.state.after_edit();
    step(ui);
    id
}

fn attach_imported_image(ui: &mut Ui, id: u64, name: &str) {
    let rel = write_asset(ui, name, SAMPLE_IMAGE);
    let mut node = ui.state.board.get(id).unwrap().clone();
    node.image = Some(rel);
    node.recipe = None;
    node.generation = None;
    ui.state.session.board.put(node);
    ui.state.after_edit();
    ui.state.flush().unwrap();
    step(ui);
}

fn attach_imported_video(ui: &mut Ui, id: u64, stem: &str, generation: Option<Origin>) {
    // Provide a static cover next to the clip path so rendering never spawns
    // FFmpeg or a native video decoder.
    write_asset(ui, &format!("{stem}.jpg"), SAMPLE_IMAGE);
    let mut clip = Clip::new(1, asset_rel(&format!("{stem}.mp4")), [640, 360], 2.);
    clip.generation = generation;
    assert!(ui.state.session.board.receive(id, clip));
    let mut node = ui.state.board.get(id).unwrap().clone();
    node.generation = None;
    ui.state.session.board.put(node);
    ui.state.after_edit();
    ui.state.flush().unwrap();
    step(ui);
}

fn attach_imported_media(ui: &mut Ui, id: u64, kind: Kind, stem: &str) {
    match kind {
        Kind::Image => attach_imported_image(ui, id, &format!("{stem}.jpg")),
        Kind::Video => attach_imported_video(ui, id, stem, None),
        _ => unreachable!("expected image or video node"),
    }
}

fn select_node(ui: &mut Ui, id: u64) {
    click(ui, &format!("handle-{id}"));
    assert_eq!(ui.state.session.selected, vec![id]);
}

fn assert_folded(ui: &Ui, id: u64, size: (f32, f32)) {
    assert_eq!(ui.state.session.selected, vec![id]);
    within(ui, &["shot-tools", "edit-generation"], size);
    assert!(ui.find("edit-panel").is_none());
    assert!(ui.find("node-prompt").is_none());
    assert!(ui.find("fold-generator").is_none());
}

fn assert_unfolded(ui: &Ui, id: u64, size: (f32, f32)) {
    assert_eq!(ui.state.session.selected, vec![id]);
    within(
        ui,
        &["shot-tools", "edit-panel", "node-prompt", "fold-generator"],
        size,
    );
    separate(ui, "shot-tools", "edit-panel");
    separate(ui, "view-controls", "edit-panel");
}

fn snapshot_disk(ui: &mut Ui) -> (u64, BTreeMap<u64, Node>, Vec<u8>) {
    ui.state.flush().unwrap();
    step(ui);
    (
        ui.state.session.revision,
        ui.state.board.nodes.clone(),
        std::fs::read(board_file(ui)).unwrap(),
    )
}

fn assert_unwritten_and_idle(ui: &Ui, rev: u64, nodes: &BTreeMap<u64, Node>, saved_bytes: &[u8]) {
    assert_eq!(ui.state.session.revision, rev);
    assert!(!ui.state.session.dirty);
    assert!(!ui.state.session.is_saving());
    assert_eq!(ui.state.board.nodes, *nodes);
    assert_eq!(std::fs::read(board_file(ui)).unwrap(), saved_bytes);
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
    assert!(ui.state.gen_ui.review.is_none());
}

#[test]
fn imported_media_starts_folded_and_toggling_never_requests_or_writes() {
    for &size in SIZES {
        for kind in [Kind::Image, Kind::Video] {
            run(size, size.0 > 1000., |ui| {
                click(ui, "new-canvas");
                let anchor = ui
                    .state
                    .session
                    .create(Kind::Text, [80., 220.], "锚点", "")
                    .unwrap();
                let media = place_media_node(ui, kind, [390., 180.], "导入素材", "");
                attach_imported_media(ui, media, kind, "plain-import");

                select_node(ui, anchor);
                select_node(ui, media);
                assert_folded(ui, media, size);

                let (rev, nodes, saved) = snapshot_disk(ui);
                click(ui, "edit-generation");
                assert_unfolded(ui, media, size);
                assert_unwritten_and_idle(ui, rev, &nodes, &saved);

                click(ui, "fold-generator");
                assert_folded(ui, media, size);
                assert_unwritten_and_idle(ui, rev, &nodes, &saved);
            });
        }
    }
}

#[test]
fn refolding_preserves_unicode_draft_params_and_links_and_reselection_auto_expands() {
    for &size in SIZES {
        for kind in [Kind::Image, Kind::Video] {
            run(size, kind == Kind::Image, |ui| {
                click(ui, "new-canvas");
                let anchor = ui
                    .state
                    .session
                    .create(Kind::Text, [80., 220.], "参考说明", "镜头线索")
                    .unwrap();
                let media = place_media_node(ui, kind, [390., 180.], "导入镜头", "");
                attach_imported_media(ui, media, kind, "editable-import");

                select_node(ui, anchor);
                select_node(ui, media);
                assert_folded(ui, media, size);

                click(ui, "edit-generation");
                assert_unfolded(ui, media, size);

                let draft = "雨夜窗影·林岚🚃";
                click(ui, "node-prompt");
                ui.ime(Ime::Commit(draft.into()));
                step(ui);
                assert_eq!(ui.state.draft.input.text, draft);

                click(ui, "node-params-trigger");
                within(ui, &["node-params-popover"], size);
                if ui.find("node-ratio-2").is_some() {
                    click(ui, "node-ratio-2");
                } else {
                    click(ui, "node-ratio-1");
                }
                if kind == Kind::Video {
                    click(ui, "node-count-2");
                }
                let chosen_ratio = ui
                    .state
                    .draft
                    .prefs_for(media)
                    .and_then(|p| p.aspect_ratio.clone());
                assert!(chosen_ratio.is_some());
                key(ui, Key::Escape);
                assert!(ui.find("node-params-popover").is_none());

                click(ui, &format!("port-{media}-false"));
                let ref_opt = format!("node-ref-opt-{anchor}");
                within(ui, &["node-ref-popover", &ref_opt], size);
                click(ui, &ref_opt);
                assert_eq!(ui.state.board.inputs(media), vec![anchor]);
                assert!(ui.find(&format!("ref-{anchor}")).is_some());

                let (rev, nodes, saved) = snapshot_disk(ui);
                click(ui, "fold-generator");
                assert_folded(ui, media, size);
                assert_unwritten_and_idle(ui, rev, &nodes, &saved);

                click(ui, "edit-generation");
                assert_unfolded(ui, media, size);
                assert_unwritten_and_idle(ui, rev, &nodes, &saved);
                assert_eq!(ui.state.draft.input.text, draft);
                assert_eq!(ui.state.node(media).unwrap().prompt, draft);
                assert_eq!(
                    ui.state
                        .draft
                        .prefs_for(media)
                        .and_then(|p| p.aspect_ratio.clone()),
                    chosen_ratio
                );
                if kind == Kind::Video {
                    assert_eq!(ui.state.draft.prefs_for(media).map(|p| p.count), Some(2));
                }
                assert_eq!(ui.state.board.inputs(media), vec![anchor]);
                assert!(ui.find(&format!("ref-{anchor}")).is_some());

                click(ui, "node-prompt");
                ui.ime(Ime::Commit("·续写".into()));
                step(ui);
                assert!(ui.state.draft.input.text.contains("雨夜窗影"));
                assert!(ui.state.draft.input.text.contains("🚃"));
                assert!(ui.state.draft.input.text.contains("续写"));
                key(ui, Key::Escape);
                assert!(ui.state.node(media).unwrap().prompt.contains("续写"));

                click(ui, "fold-generator");
                assert_folded(ui, media, size);
                select_node(ui, anchor);
                select_node(ui, media);
                within(ui, &["shot-tools", "edit-panel", "node-prompt"], size);
                separate(ui, "shot-tools", "edit-panel");
            });
        }
    }
}

#[test]
fn prompt_input_or_generation_origin_auto_expands_on_selection() {
    for &size in SIZES {
        for kind in [Kind::Image, Kind::Video] {
            run(size, size.0 < 1000., |ui| {
                click(ui, "new-canvas");
                let anchor = ui
                    .state
                    .session
                    .create(Kind::Text, [80., 220.], "上游参考", "")
                    .unwrap();

                // 1. Prompt only (no inputs, no generation record).
                let prompted = place_media_node(ui, kind, [390., 180.], "带词素材", "霓虹雨夜");
                attach_imported_media(ui, prompted, kind, "prompted");
                select_node(ui, anchor);
                select_node(ui, prompted);
                within(ui, &["shot-tools", "edit-panel", "node-prompt"], size);
                click(ui, "media-more");
                click(ui, "menu-delete");

                // 2. Input link only (empty prompt, no generation record).
                let linked = place_media_node(ui, kind, [390., 180.], "连线素材", "");
                attach_imported_media(ui, linked, kind, "linked");
                select_node(ui, anchor);
                select_node(ui, linked);
                assert_folded(ui, linked, size);
                click(ui, "edit-generation");
                click(ui, &format!("port-{linked}-false"));
                click(ui, &format!("node-ref-opt-{anchor}"));
                assert_eq!(ui.state.board.inputs(linked), vec![anchor]);
                assert!(ui.state.node(linked).unwrap().prompt.is_empty());
                select_node(ui, anchor);
                select_node(ui, linked);
                within(ui, &["shot-tools", "edit-panel", "node-prompt"], size);
                assert!(ui.find(&format!("ref-{anchor}")).is_some());
                click(ui, "media-more");
                click(ui, "menu-delete");

                // 3. Generation origin only (empty prompt, no inputs).
                let generated = place_media_node(ui, kind, [390., 180.], "生成素材", "");
                let origin = Origin {
                    service_id: "local-test".into(),
                    model: Some("test-model".into()),
                    capability: if kind == Kind::Video {
                        Capability::Video
                    } else {
                        Capability::Image
                    },
                    references: vec![],
                    text_reference_ids: Vec::new(),
                    workflow: None,
                    seed: Some(7),
                    continuity: None,
                };
                if kind == Kind::Image {
                    attach_imported_image(ui, generated, "generated.jpg");
                    let mut node = ui.state.board.get(generated).unwrap().clone();
                    node.generation = Some(origin);
                    ui.state.session.board.put(node);
                    ui.state.after_edit();
                    ui.state.flush().unwrap();
                    step(ui);
                } else {
                    attach_imported_video(ui, generated, "generated", Some(origin));
                }
                select_node(ui, anchor);
                select_node(ui, generated);
                within(ui, &["shot-tools", "edit-panel", "node-prompt"], size);
            });
        }
    }
}

#[test]
fn empty_media_text_audio_and_drama_assets_stay_unchanged() {
    for &size in SIZES {
        run(size, size.0 > 1000., |ui| {
            // Regular canvas: empty image, empty video, audio (blank & imported), and text.
            click(ui, "new-canvas");

            click(ui, "add-image");
            within(ui, &["shot-tools", "edit-panel", "node-prompt"], size);
            assert!(ui.find("edit-generation").is_none());
            click(ui, "media-more");
            click(ui, "menu-delete");

            click(ui, "add-video");
            within(ui, &["shot-tools", "edit-panel", "node-prompt"], size);
            assert!(ui.find("edit-generation").is_none());
            click(ui, "media-more");
            click(ui, "menu-delete");

            click(ui, "add-audio");
            let audio_id = ui.state.session.selected[0];
            within(ui, &["shot-tools", "edit-panel", "node-prompt"], size);
            assert!(ui.find("edit-generation").is_none());
            assert!(ui.find("fold-generator").is_none());
            let wav = write_asset(ui, "imported-audio.wav", b"RIFF");
            let mut audio_node = ui.state.board.get(audio_id).unwrap().clone();
            audio_node.pos = [390., 180.];
            audio_node.audio = Some(AudioAsset::new(1, wav, 1200, vec![32, 64, 48]));
            ui.state.session.board.put(audio_node);
            ui.state.after_edit();
            ui.state.flush().unwrap();
            step(ui);
            let anchor = ui
                .state
                .session
                .create(Kind::Text, [80., 220.], "锚点", "")
                .unwrap();
            ui.state.after_edit();
            step(ui);
            select_node(ui, anchor);
            select_node(ui, audio_id);
            within(ui, &["shot-tools", "edit-panel", "node-prompt"], size);
            assert!(ui.find("edit-generation").is_none());
            assert!(ui.find("fold-generator").is_none());
            click(ui, "delete-node");

            select_node(ui, anchor);
            within(ui, &["shot-tools", "edit-panel", "node-prompt"], size);
            assert!(ui.find("edit-generation").is_none());
            assert!(ui.find("fold-generator").is_none());
        });

        run(size, size.0 < 1000., |ui| {
            // Short drama assets canvas keeps media panels open even for plain imports.
            blank(ui);
            let anchor = ui
                .state
                .session
                .create(Kind::Text, [100., 220.], "短剧锚点", "")
                .unwrap();
            for (kind, stem) in [(Kind::Image, "drama-image"), (Kind::Video, "drama-video")] {
                let media = place_media_node(ui, kind, [380., 170.], "短剧导入", "");
                attach_imported_media(ui, media, kind, stem);
                select_node(ui, anchor);
                select_node(ui, media);
                assert_eq!(ui.state.shell.work.stage, Stage::Assets);
                within(ui, &["shot-tools", "edit-panel", "node-prompt"], size);
                assert!(ui.find("edit-generation").is_none());
                assert!(ui.find("fold-generator").is_none());
                // Destructive commands moved into the selected asset's More
                // menu. They must still act on that node alone.
                click(ui, "media-more");
                click(ui, "menu-delete");
                assert!(ui.state.board.get(media).is_none());
                assert!(ui.state.board.get(anchor).is_some());
            }
        });
    }
}

#[test]
fn preview_return_expanded_editor_and_layered_escape_respect_folding() {
    for &size in SIZES {
        run(size, size.0 > 1000., |ui| {
            click(ui, "new-canvas");
            let anchor = ui
                .state
                .session
                .create(Kind::Text, [80., 220.], "锚点", "")
                .unwrap();
            let img = place_media_node(ui, Kind::Image, [390., 180.], "静帧图", "");
            attach_imported_image(ui, img, "preview-still.jpg");

            select_node(ui, anchor);
            select_node(ui, img);
            assert_folded(ui, img, size);

            // Preview return preserves folded state via close button and Escape.
            click(ui, "media-preview");
            assert!(ui.find("still-preview").is_some());
            assert!(ui.find("edit-panel").is_none());
            click(ui, "close-still-preview");
            assert!(ui.find("still-preview").is_none());
            assert_folded(ui, img, size);

            click(ui, "media-preview");
            assert!(ui.find("still-preview").is_some());
            key(ui, Key::Escape);
            assert!(ui.find("still-preview").is_none());
            assert_folded(ui, img, size);

            // Preview return preserves manual unfold even while prompt is still empty.
            click(ui, "edit-generation");
            assert_unfolded(ui, img, size);

            click(ui, "media-preview");
            assert!(ui.find("still-preview").is_some());
            key(ui, Key::Escape);
            assert!(ui.find("still-preview").is_none());
            assert_unfolded(ui, img, size);

            click(ui, "media-preview");
            assert!(ui.find("still-preview").is_some());
            click(ui, "close-still-preview");
            assert!(ui.find("still-preview").is_none());
            assert_unfolded(ui, img, size);

            // Focused prompt -> Escape blurs without dropping panel or text.
            click(ui, "node-prompt");
            ui.ime(Ime::Commit("霓虹倒影".into()));
            step(ui);
            key(ui, Key::Escape);
            assert_unfolded(ui, img, size);
            assert_eq!(ui.state.draft.input.text, "霓虹倒影");
            assert_eq!(ui.state.node(img).unwrap().prompt, "霓虹倒影");

            // Expanded editor + popover unwinds layer by layer on Escape.
            click(ui, "node-expand");
            assert!(ui.state.draft.expanded);
            within(ui, &["edit-panel", "node-prompt", "node-expand"], size);
            assert!(ui.find("shot-tools").is_none());

            click(ui, "node-params-trigger");
            within(ui, &["node-params-popover"], size);
            assert!(ui.state.draft.expanded);

            key(ui, Key::Escape);
            assert!(ui.find("node-params-popover").is_none());
            assert!(ui.state.draft.expanded);
            assert!(ui.find("edit-panel").is_some());

            key(ui, Key::Escape);
            assert!(!ui.state.draft.expanded);
            assert_unfolded(ui, img, size);
            assert_eq!(ui.state.draft.input.text, "霓虹倒影");

            // Popover in normal unfolded panel closes on Escape without folding.
            click(ui, "node-params-trigger");
            within(ui, &["node-params-popover"], size);
            key(ui, Key::Escape);
            assert!(ui.find("node-params-popover").is_none());
            assert_unfolded(ui, img, size);

            click(ui, "fold-generator");
            assert_folded(ui, img, size);
            assert_eq!(ui.state.session.jobs.receipts().count(), 0);
        });
    }
}

#[test]
fn media_prompt_supports_newlines_scrolling_and_two_step_escape() {
    for &size in SIZES {
        for kind in [Kind::Image, Kind::Video] {
            run(size, true, |ui| {
                click(ui, "new-canvas");
                let id = place_media_node(ui, kind, [260., 175.], "两行提示词", "");
                attach_imported_media(ui, id, kind, "multiline");
                // The first frame after the import is interactive, before
                // any subsequent animation frames have been presented.
                separate(ui, "edit-generation", "media-mention");
                click(ui, "edit-generation");
                click(ui, "node-prompt");
                ui.ime(Ime::Commit("镜头一，留出前景。".into()));
                step(ui);
                key(ui, Key::Enter);
                ui.ime(Ime::Commit("镜头二，电车入画。".into()));
                step(ui);
                let pair = "镜头一，留出前景。\n镜头二，电车入画。";
                assert_eq!(ui.state.draft.input.text, pair);
                let extra = "\n人物停下，画面缓慢推到车窗。".repeat(24);
                ui.ime(Ime::Commit(extra.clone()));
                step(ui);
                let panel = rect(ui, "edit-panel");
                if size.0 > 1000. {
                    assert!(panel[3] > 206. && panel[3] < 350., "{panel:?}");
                }
                let scroll = format!("node-prompt-scroll-{id}");
                separate(ui, &scroll, "generate");
                separate(ui, &scroll, "node-reference-strip");
                separate(ui, "node-reference-strip", "node-copy-prompt");
                let view = ui.state.board.view;
                let (x, y) = ui.find(&scroll).unwrap();
                ui.pointer_move(x, y);
                let mut starts = vec![rect(ui, "node-prompt")[1]];
                for dy in [126., 126., -126., -126.] {
                    ui.wheel_event(WheelEvent::new(0., dy).at(x, y));
                    ui.frame(0.18);
                    step(ui);
                    assert_eq!(view, ui.state.board.view);
                    assert_eq!(panel, rect(ui, "edit-panel"));
                    starts.push(rect(ui, "node-prompt")[1]);
                }
                assert!(
                    starts.iter().any(|v| (v - starts[0]).abs() > 1.),
                    "{starts:?}"
                );
                ui.magnify_event(MagnifyEvent::new(0.15).at(x, y));
                step(ui);
                assert_eq!(view, ui.state.board.view);
                key(ui, Key::Escape);
                // Only the viewport is bounded. The scrollable text itself
                // must remain taller and free to move past both clip edges.
                within(ui, &["edit-panel", &scroll, "fold-generator"], size);
                assert!(rect(ui, "node-prompt")[3] > rect(ui, &scroll)[3]);
                assert_eq!(ui.state.session.selected, vec![id]);
                key(ui, Key::Escape);
                assert_folded(ui, id, size);
                click(ui, "edit-generation");
                assert_eq!(ui.state.draft.input.text, format!("{pair}{extra}"));
                assert!(ui.state.gen_ui.review.is_none());
                assert_eq!(ui.state.board.view, view);
            })
        }
    }
}

#[test]
fn folded_media_can_open_commands_and_send_only_a_reference_to_the_director() {
    for &size in WINDOWS {
        run(size, size.0 > 900., |ui| {
            click(ui, "new-canvas");
            let id = place_media_node(ui, Kind::Image, [150., 212.], "窗外", "");
            attach_imported_image(ui, id, "image.jpg");
            let snapshot = snapshot_disk(ui);
            click(ui, "media-mention");
            assert_eq!(ui.state.director_refs(), &[id]);
            click(ui, "media-more");
            separate(ui, "assistant", "menu-panel-0");
            within(
                ui,
                &["menu-panel-0", "menu-inspect-prompt", "menu-preview"],
                size,
            );
            click(ui, "menu-preview");
            assert_eq!(rect(ui, "still-preview"), [0., 0., size.0, size.1]);
            within(ui, &["close-still-preview"], size);
            key(ui, Key::Escape);
            assert_folded(ui, id, size);
            click(ui, "media-more");
            click(ui, "menu-inspect-prompt");
            assert_unfolded(ui, id, size);
            separate(ui, "assistant", "edit-panel");
            click(ui, "fold-generator");
            assert_eq!(ui.state.director_refs(), &[id]);
            assert_unwritten_and_idle(ui, snapshot.0, &snapshot.1, &snapshot.2);
        });
    }
}

#[test]
fn video_and_image_bodies_distinguish_first_press_tremor_move_and_hand() {
    for kind in [Kind::Image, Kind::Video] {
        run((1370., 932.), true, |ui| {
            click(ui, "new-canvas");
            let id = place_media_node(ui, kind, [450., 370.], "画面", "");
            attach_imported_media(ui, id, kind, "body");
            ui.state.session.selected.clear();
            ui.state.sync_text();
            step(ui);
            let pos = ui.state.board.get(id).unwrap().pos;
            let [x, y, w, h] = rect(ui, &format!("node-body-{id}"));
            let x = x + w * 0.22;
            let y = y + h * 0.4;
            ui.pointer_move(x, y);
            ui.pointer_down(x, y);
            ui.pointer_up(x + 1., y + 2.);
            step(ui);
            assert!(ui.state.deck.active().is_none());
            assert_folded(ui, id, (1370., 932.));
            assert_eq!(ui.state.board.get(id).unwrap().pos, pos);
            ui.pointer_down(x, y);
            ui.pointer_move(x + 40., y + 8.);
            ui.pointer_up(x + 40., y + 8.);
            step(ui);
            let moved = ui.state.board.get(id).unwrap().pos;
            assert_eq!(moved, [pos[0] + 40., pos[1] + 8.]);
            assert!(ui.state.deck.active().is_none());
            let before = ui.state.board.view;
            key(ui, Key::Text("h".into()));
            ui.pointer_down(x + 40., y + 8.);
            ui.pointer_move(x + 94., y + 20.);
            ui.pointer_up(x + 94., y + 20.);
            step(ui);
            assert_ne!(ui.state.board.view, before);
            assert_eq!(ui.state.board.get(id).unwrap().pos, moved);
            assert!(ui.state.deck.active().is_none());
        });
    }
}

#[test]
fn image_preview_and_reference_share_the_decoded_original_and_fail_visibly() {
    run((1370., 932.), true, |ui| {
        click(ui, "new-canvas");
        let id = place_media_node(ui, Kind::Image, [430., 270.], "参考图", "");
        attach_imported_image(ui, id, "portrait.jpg");
        let path = asset_rel("portrait.jpg");
        let original = ui.state.source_picture(&path, 360.);
        assert!(original.wait().is_ok());
        let preview = ui.state.source_picture(&path, 2740.);
        assert_eq!(original.id(), preview.id());
        assert!(preview.is_ready());
        click(ui, "media-preview");
        assert_eq!(rect(ui, "preview-bitmap"), [0., 0., 1370., 932.]);
        key(ui, Key::Escape);
        let bad = write_asset(ui, "broken.png", b"invalid image");
        let failed = ui.state.source_picture(&bad, 360.);
        assert!(failed.wait().is_err());
        let mut node = ui.state.board.nodes[&id].clone();
        node.image = Some(bad);
        ui.state.board.put(node);
        ui.state.after_edit();
        step(ui);
        let status = format!("image-unavailable-{id}");
        assert!(ui.find(&status).is_some());
        assert!(ui.find("replace").is_some());
        click(ui, "media-preview");
        assert!(ui.find(&status).is_some());
        key(ui, Key::Escape);
        assert_folded(ui, id, (1370., 932.));
    });
}

#[test]
fn toolbar_at_low_zoom_clears_neighboring_group_and_opens_more_at_its_new_anchor() {
    for night in [true, false] {
        run((1370., 932.), night, |ui| {
            click(ui, "new-canvas");
            let neighbor = place_media_node(ui, Kind::Image, [1725.6, 1522.], "相邻图", "");
            let gid = ui
                .state
                .session
                .group_nodes(&[neighbor], Some("人物设定".into()), None)
                .unwrap();
            let video = place_media_node(ui, Kind::Video, [2421.54, 1639.23], "主镜头", "");
            attach_imported_video(ui, video, "station", None);
            let mut node = ui.state.board.get(video).unwrap().clone();
            node.size = [426., 248.5];
            ui.state.session.board.put(node);
            ui.state.session.board.view = crate::canvas::Viewport {
                zoom: 0.26,
                offset: [0., 0.],
            };
            ui.state.session.selected = vec![video];
            ui.state.after_edit();
            step(ui);
            let group = format!("group-header-{gid}");
            let original = rect(ui, &group);
            let bar = rect(ui, "shot-tools");
            separate(ui, &group, "shot-tools");
            assert!(bar[0] >= original[0] + original[2]);
            let button = rect(ui, "media-more");
            click(ui, "media-more");
            let anchor = rect(ui, "menu-panel-0");
            assert!(
                (anchor[0] - button[0]).abs() < 40.
                    || (anchor[0] + anchor[2] - button[0]).abs() < 40.
            );
            key(ui, Key::Escape);
            click(ui, "agent-on");
            for _ in 0..4 {
                ui.frame(0.25);
            }
            separate(ui, &group, "shot-tools");
            separate(ui, "shot-tools", "assistant");
            click(ui, "agent-dock");
            for _ in 0..4 {
                ui.frame(0.25);
            }
            separate(ui, &group, "shot-tools");
            separate(ui, "shot-tools", "assistant");
            assert_eq!(ui.state.board.view.zoom, 0.26);
        });
    }
}
