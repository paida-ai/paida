//! Exercise the real keyboard dispatcher including the fallthrough contract
//! when an input needs the platform to handle text composition.
use super::*;
use crate::{canvas::Kind, project::uid};
use rune::{Env, Ime, Mods, Runtime};

fn key_view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    crate::studio::view(s, cx).key_layer(crate::studio::on_key)
}
fn step(ui: &mut Runtime<Studio>) {
    ui.invalidate();
    ui.frame(0.);
}
fn hit(ui: &mut Runtime<Studio>, id: &str) {
    step(ui);
    let (x, y) = ui.find(id).unwrap_or_else(|| panic!("missing {id}"));
    ui.pointer_down(x, y);
    ui.pointer_up(x, y);
    step(ui);
}
fn key(ui: &mut Runtime<Studio>, key: Key) {
    ui.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    step(ui);
}
fn trial(run: impl FnOnce(&mut Runtime<Studio>)) {
    let path = std::env::temp_dir().join(format!("paida-fields-{}", uid()));
    let mut s = Studio::open_project(path.clone()).unwrap();
    s.create(Kind::Text, [200., 250.], "剧本", "台词").unwrap();
    s.after_edit();
    let mut ui = Runtime::new(s, key_view, (1370., 932.), Env::new(true, 1.));
    step(&mut ui);
    run(&mut ui);
    drop(ui);
    std::fs::remove_dir_all(&path).unwrap();
}
#[test]
fn settings_and_group_name_editing_never_fall_through_to_hidden_canvas() {
    trial(|ui| {
        hit(ui, "preferences");
        hit(ui, "settings-search");
        ui.ime(Ime::Commit("设置".into()));
        key(ui, Key::Backspace);
        key(ui, Key::Delete);
        key(ui, Key::Text("n".into()));
        assert!(ui.state.shell.preferences);
        assert_eq!(ui.state.session.selected, vec![1]);
        assert_eq!(ui.state.session.board.nodes.len(), 1);
        assert_eq!(ui.state.node(1).unwrap().prompt, "台词");
        hit(ui, "settings-back");
        ui.state.session.selected = vec![1];
        let id = ui.state.session.group_nodes(&[1], None, None).unwrap();
        step(ui);
        let (x, y) = ui
            .find(&format!("group-header-{id}"))
            .expect("group header");
        ui.secondary_down(x, y);
        ui.secondary_up(x, y);
        step(ui);
        hit(ui, "menu-group-rename");
        hit(ui, "group-name");
        key(ui, Key::Delete);
        key(ui, Key::Text("i".into()));
        assert_eq!(ui.state.board.nodes.len(), 1);
        assert_eq!(ui.state.node(1).unwrap().title, "剧本");
    });
}
#[test]
fn escape_is_first_delivered_to_active_filter_or_multi_select() {
    trial(|ui| {
        hit(ui, "agent-on");
        hit(ui, "open-assets");
        hit(ui, "library-search");
        ui.ime(Ime::Commit("海洋".into()));
        step(ui);
        assert!(ui.find("locate-node-1").is_none());
        key(ui, Key::Escape);
        assert!(ui.find("assistant").is_some());
        assert!(ui.find("locate-node-1").is_some());
        hit(ui, "library-action-0");
        key(ui, Key::Escape);
        assert!(ui.find("asset-multi-bar").is_none());
        assert!(ui.find("assistant").is_some());
        hit(ui, "library-action-2");
        key(ui, Key::Escape);
        assert!(ui.find("library-popover").is_none());
        assert!(ui.find("assistant").is_some());
    });
}

#[test]
fn script_keeps_line_breaks_on_selection_rebind_and_undo() {
    trial(|ui| {
        // Editing a script is also available from a regular project's text node.
        ui.state.enter_stage(Stage::Script);
        step(ui);
        assert!(ui.state.draft.input.return_inserts_newline());
        hit(ui, "new-page");
        ui.state.undo();
        step(ui);
        assert!(ui.state.draft.input.return_inserts_newline());
        hit(ui, "chapter-1");
        hit(ui, "script-field");
        key(ui, Key::Enter);
        ui.state.sync_text();
        assert!(ui.state.node(1).unwrap().prompt.contains('\n'));
    })
}

#[test]
fn script_file_import_never_partially_overwrites_an_existing_draft() {
    trial(|ui| {
        let path = ui.state.root.join("script.md");
        std::fs::write(&path, "\u{feff}第一场\n电车进站。").unwrap();
        ui.state.append_script(&path).unwrap();
        assert_eq!(ui.state.shell.hub.script.text, "第一场\n电车进站。");
        let before = ui.state.shell.hub.script.text.clone();
        for invalid in [vec![0xff, 0xfe], vec![b'A'; 32769], vec![0, 1, 0], vec![]] {
            std::fs::write(&path, invalid).unwrap();
            assert!(ui.state.append_script(&path).is_err());
            assert_eq!(ui.state.shell.hub.script.text, before);
        }
        std::fs::write(&path, "第二场").unwrap();
        ui.state.append_script(&path).unwrap();
        assert_eq!(
            ui.state.shell.hub.script.text,
            format!("{before}\n\n第二场")
        );
    });
}
mod production;
