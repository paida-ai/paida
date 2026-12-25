use super::references::{StripPlan, plan_strip, slot_capacity};
use crate::{
    canvas::{Id, Kind},
    project::uid,
    studio::{Studio, panel::NodePopover, view},
};
use paida_ui::tokens as tone;
use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime};
use std::path::PathBuf;

fn test_view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    view(s, cx).key_layer(crate::studio::on_key)
}

struct Harness {
    dir: PathBuf,
    rt: Runtime<Studio>,
    target: Id,
    inputs: Vec<Id>,
    clock: f64,
}

impl Harness {
    fn open(target_kind: Kind, input_kinds: &[Kind], size: (f32, f32), dark: bool) -> Self {
        let dir = std::env::temp_dir().join(format!("paida-composer-refs-{}", uid()));
        let mut s = Studio::open_project(dir.clone()).unwrap();
        let target_pos = if size.0 < 640. {
            [140., 140.]
        } else {
            [520., 140.]
        };
        let target = s
            .create(target_kind, target_pos, "目标节点", "测试提示词")
            .unwrap();
        let mut inputs = Vec::with_capacity(input_kinds.len());
        for (i, &kind) in input_kinds.iter().enumerate() {
            let col = (i % 4) as f32;
            let row = (i / 4) as f32;
            let title = format!("参考 {i:02}");
            let from = s
                .create(kind, [80. + col * 64., 120. + row * 48.], &title, "")
                .unwrap();
            s.link(from, target, true).unwrap();
            inputs.push(from);
        }
        s.session.selected = vec![target];
        s.after_edit();
        let mut rt = Runtime::new(s, test_view, size, Env::new(dark, 1.));
        rt.poll = Some(crate::studio::poll);
        rt.frame(0.);
        Self {
            dir,
            rt,
            target,
            inputs,
            clock: 0.,
        }
    }

    fn step(&mut self, dt: f64) {
        self.clock += dt;
        self.rt.frame(self.clock);
    }

    fn click(&mut self, key: &str) {
        let (x, y) = self
            .rt
            .find(key)
            .unwrap_or_else(|| panic!("missing clickable {key}"));
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.step(0.016);
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing presented {key}"))
            .0
    }

    fn press_key(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.step(0.016);
    }

    fn close(self) {
        drop(self.rt);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

fn inside(rect: [f32; 4], w: f32, h: f32) -> bool {
    rect[0] >= -0.5
        && rect[1] >= -0.5
        && rect[0] + rect[2] <= w + 0.5
        && rect[1] + rect[3] <= h + 0.5
}

fn assert_strip_clear_of_top_actions(h: &Harness) {
    let strip = h.rect("node-reference-strip");
    let copy = h.rect("node-copy-prompt");
    let expand = h.rect("node-expand");
    assert!(
        !overlaps(strip, copy) && !overlaps(strip, expand),
        "strip {strip:?} overlaps top actions copy={copy:?} expand={expand:?}"
    );
    assert!(
        strip[0] + strip[2] <= copy[0] - tone::space::SM + 0.5,
        "strip right edge too close to copy: strip={strip:?}, copy={copy:?}"
    );
}

#[test]
fn slot_capacity_and_plan_use_real_width_and_preserve_all_invariants() {
    assert_eq!(slot_capacity(680., 48.), 9);
    assert_eq!(slot_capacity(824., 48.), 12);
    assert_eq!(slot_capacity(680., 36.), 12);
    assert_eq!(slot_capacity(680., 28.), 15);
    assert_eq!(slot_capacity(436., 48.), 5);
    assert_eq!(slot_capacity(200., 48.), 1);
    assert_eq!(slot_capacity(150., 48.), 0);

    assert_eq!(
        plan_strip(680., 48., 9),
        StripPlan {
            capacity: 9,
            visible: 9,
            hidden: 0,
        }
    );
    assert_eq!(
        plan_strip(680., 48., 10),
        StripPlan {
            capacity: 9,
            visible: 8,
            hidden: 2,
        }
    );
    assert_eq!(
        plan_strip(824., 48., 12),
        StripPlan {
            capacity: 12,
            visible: 12,
            hidden: 0,
        }
    );
    assert_eq!(
        plan_strip(824., 48., 15),
        StripPlan {
            capacity: 12,
            visible: 11,
            hidden: 4,
        }
    );
    assert_eq!(
        plan_strip(436., 48., 9),
        StripPlan {
            capacity: 5,
            visible: 4,
            hidden: 5,
        }
    );

    for side in [28., 36., 48.] {
        let step = side + tone::space::XS;
        for pw in (140..=1100).step_by(20) {
            let pw = pw as f32;
            let limit = pw - 64. - tone::space::SM;
            for total in 0..=30 {
                let plan = plan_strip(pw, side, total);
                assert!(plan.slots_rendered() <= plan.capacity);
                if plan.capacity > 0 {
                    assert_eq!(plan.visible + plan.hidden, total);
                    let right = tone::space::MD + side + plan.slots_rendered() as f32 * step;
                    assert!(
                        right <= limit + 0.001,
                        "overflowed right bound: pw={pw}, side={side}, total={total}, plan={plan:?}, right={right}, limit={limit}"
                    );
                }
            }
        }
    }
}

#[test]
fn nine_valid_inputs_all_render_in_normal_and_expanded_modes_across_themes() {
    let kinds = [
        Kind::Image,
        Kind::Video,
        Kind::Audio,
        Kind::Text,
        Kind::Image,
        Kind::Video,
        Kind::Audio,
        Kind::Text,
        Kind::Image,
    ];
    for dark in [true, false] {
        let mut h = Harness::open(Kind::Text, &kinds, (1360., 850.), dark);
        let panel = h.rect("edit-panel");
        assert!((panel[2] - 680.).abs() < 0.5 && (panel[3] - 206.).abs() < 0.5);
        assert!(h.rt.find("add-ref").is_some());
        assert!(h.rt.find("node-ref-overflow").is_none());
        for &from in &h.inputs {
            assert!(
                h.rt.find(&format!("ref-{from}")).is_some(),
                "missing ref-{from} in normal mode (dark={dark})"
            );
        }
        assert_strip_clear_of_top_actions(&h);

        // Expand editor: all 9 still visible with room to spare.
        h.click("node-expand");
        assert!(h.rt.state.draft.expanded);
        assert!(h.rt.find("node-ref-overflow").is_none());
        for &from in &h.inputs {
            assert!(
                h.rt.find(&format!("ref-{from}")).is_some(),
                "missing ref-{from} in expanded mode (dark={dark})"
            );
        }
        assert_strip_clear_of_top_actions(&h);

        // Clicking a reference thumbnail locates that node without auto-submitting.
        let ninth = h.inputs[8];
        h.click(&format!("ref-{ninth}"));
        assert_eq!(h.rt.state.session.selected, vec![ninth]);
        assert!(!h.rt.state.draft.expanded);
        assert_eq!(h.rt.state.jobs.receipts().count(), 0);
        h.close();
    }
}

#[test]
fn overflow_in_normal_expanded_and_narrow_opens_full_all_types_picker() {
    // Last 4 inputs are distinct kinds so all 4 overflow types sit at the top of
    // `node-ref-popover` (which lists nodes in reverse ID order).
    let kinds = [
        Kind::Text,
        Kind::Image,
        Kind::Video,
        Kind::Audio,
        Kind::Text,
        Kind::Image,
        Kind::Video,
        Kind::Audio,
        Kind::Text,
        Kind::Image,
        Kind::Text,
        Kind::Image,
        Kind::Video,
        Kind::Audio,
    ];

    for target_kind in [Kind::Text, Kind::Image] {
        let mut h = Harness::open(target_kind, &kinds, (1360., 850.), true);
        // Normal 680x206 -> capacity 9 -> 8 visible + 1 overflow (+6).
        for &from in &h.inputs[..8] {
            assert!(h.rt.find(&format!("ref-{from}")).is_some());
        }
        for &from in &h.inputs[8..] {
            assert!(h.rt.find(&format!("ref-{from}")).is_none());
        }
        assert!(h.rt.find("node-ref-overflow").is_some());
        assert_strip_clear_of_top_actions(&h);

        // Opening overflow reaches all 4 node kinds even on an Image node.
        h.click("node-ref-overflow");
        let pop = h.rect("node-ref-popover");
        assert!(inside(pop, 1360., 850.), "popover clipped: {pop:?}");
        for &hidden in &h.inputs[10..] {
            assert!(
                h.rt.find(&format!("node-ref-opt-{hidden}")).is_some(),
                "missing hidden input {hidden} for {target_kind:?}"
            );
        }
        h.press_key(Key::Escape);
        assert!(h.rt.find("node-ref-popover").is_none());

        // Expanded 824 -> capacity 12 -> 11 visible + 1 overflow (+3).
        h.click("node-expand");
        assert!(h.rt.state.draft.expanded);
        for &from in &h.inputs[..11] {
            assert!(h.rt.find(&format!("ref-{from}")).is_some());
        }
        for &from in &h.inputs[11..] {
            assert!(h.rt.find(&format!("ref-{from}")).is_none());
        }
        assert!(h.rt.find("node-ref-overflow").is_some());
        assert_strip_clear_of_top_actions(&h);

        // Clicking overflow in expanded mode opens the popover on top without
        // collapsing expanded mode; Escape unwinds popover first, then expanded.
        h.click("node-ref-overflow");
        let exp_pop = h.rect("node-ref-popover");
        assert!(
            inside(exp_pop, 1360., 850.),
            "expanded popover clipped: {exp_pop:?}"
        );
        assert!(h.rt.state.draft.expanded);
        for &hidden in &h.inputs[11..] {
            assert!(
                h.rt.find(&format!("node-ref-opt-{hidden}")).is_some(),
                "missing expanded hidden input {hidden} for {target_kind:?}"
            );
        }
        h.press_key(Key::Escape);
        assert!(h.rt.find("node-ref-popover").is_none());
        assert!(h.rt.state.draft.expanded);

        // Clicking outside closes only the popover while keeping expanded mode.
        h.click("node-ref-overflow");
        assert!(h.rt.find("node-ref-popover").is_some());
        h.rt.pointer_down(1300., 145.);
        h.rt.pointer_up(1300., 145.);
        h.step(0.016);
        assert!(h.rt.find("node-ref-popover").is_none());
        assert!(h.rt.state.draft.expanded);

        // Reopen overflow in expanded mode and disconnect one hidden input cleanly.
        let last_hidden = *h.inputs.last().unwrap();
        h.click("node-ref-overflow");
        h.click(&format!("node-ref-opt-{last_hidden}"));
        assert!(h.rt.find("node-ref-popover").is_none());
        assert!(h.rt.state.draft.expanded);
        assert!(!h.rt.state.board.has_link(last_hidden, h.target));
        assert_eq!(h.rt.state.board.inputs(h.target).len(), 13);
        assert_eq!(h.rt.state.jobs.receipts().count(), 0);

        // Second Escape collapses expanded mode.
        h.press_key(Key::Escape);
        assert!(!h.rt.state.draft.expanded);
        h.close();
    }

    // Narrow viewport (pw = 436, capacity = 5) with 9 inputs -> 4 visible + 1 overflow (+5).
    let nine = &kinds[..9];
    let mut narrow = Harness::open(Kind::Text, nine, (520., 680.), false);
    for &from in &narrow.inputs[..4] {
        assert!(narrow.rt.find(&format!("ref-{from}")).is_some());
    }
    for &from in &narrow.inputs[4..] {
        assert!(narrow.rt.find(&format!("ref-{from}")).is_none());
    }
    assert!(narrow.rt.find("node-ref-overflow").is_some());
    assert_strip_clear_of_top_actions(&narrow);
    narrow.click("node-ref-overflow");
    assert!(inside(narrow.rect("node-ref-popover"), 520., 680.));
    assert!(
        narrow
            .rt
            .find(&format!("node-ref-opt-{}", narrow.inputs[8]))
            .is_some()
    );
    let inputs = narrow.rt.state.board.inputs(narrow.target);
    let last = narrow.inputs[8];
    narrow.click(&format!("node-ref-locate-{last}"));
    assert!(narrow.rt.find("node-ref-popover").is_none());
    assert_eq!(narrow.rt.state.selected, vec![last]);
    assert_eq!(narrow.rt.state.board.inputs(narrow.target), inputs);
    narrow.close();
}

#[test]
fn tooltips_hidden_wires_text_add_ref_and_audio_exclusion_remain_intact() {
    let kinds = [Kind::Image; 10];
    let mut h = Harness::open(Kind::Text, &kinds, (1360., 850.), true);

    // Hovering a thumbnail and the overflow slot reveals tooltips.
    let (rx, ry) = h.rt.find(&format!("ref-{}", h.inputs[0])).unwrap();
    h.rt.pointer_move(rx, ry);
    h.step(0.016);
    h.step(0.5);
    h.step(0.3);
    assert!(h.rt.find("action-hint").is_some());

    let (ox, oy) = h.rt.find("node-ref-overflow").unwrap();
    h.rt.pointer_move(ox, oy);
    h.step(0.016);
    h.step(0.5);
    h.step(0.3);
    assert!(h.rt.find("action-hint").is_some());

    // Text node's add-ref keeps its direct RefPicker action.
    h.click("add-ref");
    assert_eq!(h.rt.state.draft.popover, Some(NodePopover::RefPicker));
    assert!(h.rt.find("node-ref-popover").is_some());
    h.press_key(Key::Escape);

    // Hidden wires still allow opening the full overflow picker safely.
    h.rt.state.editor.toggle_wires();
    h.rt.invalidate();
    h.step(0.016);
    h.click("node-ref-overflow");
    assert!(inside(h.rect("node-ref-popover"), 1360., 850.));
    assert!(
        h.rt.find(&format!("node-ref-opt-{}", h.inputs[9]))
            .is_some()
    );
    h.close();

    // Audio node still renders no reference strip.
    let audio = Harness::open(Kind::Audio, &[Kind::Text], (1360., 850.), true);
    assert!(audio.rt.find("node-reference-strip").is_none());
    assert!(audio.rt.find("add-ref").is_none());
    assert!(audio.rt.find("node-ref-overflow").is_none());
    audio.close();
}
