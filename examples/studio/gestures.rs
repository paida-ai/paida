//! Keep dragging an on-screen tool and dragging a file from Finder on the same projection.
use super::*;
use graph::{Eye, Kind};
use rune::{Drag, Phase};
impl Desk {
    pub fn drag_tool(&mut self, kind: Kind, eye: Eye, d: &mut Drag, tx: &mut Tx) {
        tx.instant();
        let at = eye.point(d.window_point(), true);
        let inside = at[0] > 64. && at[1] > 54. && at[0] < eye.size[0] && at[1] < eye.size[1];
        match d.phase {
            Phase::Down => {
                self.tabs.over = None;
                self.cancel_board_action();
                d.data = 0.;
            }
            Phase::Move => {
                if d.dx.hypot(d.dy) > 4. {
                    d.data = 1.;
                }
                self.edit_ui().ghost = (inside && d.data > 0.).then_some((kind, at));
            }
            Phase::Up => {
                self.edit_ui().ghost = None;
                if d.cancelled() {
                    return;
                }
                if d.data > 0. || d.dx.hypot(d.dy) > 4. {
                    if !inside {
                        return;
                    }
                    self.edit_ui().placement = Some(eye.world(at));
                }
                self.make_node(kind, tx);
            }
        }
    }
    pub fn document_drop(&mut self, paths: &[std::path::PathBuf], tx: &mut Tx) {
        if self.is_canvas()
            && let Some(p) = tx.drop_point()
        {
            let eye = self.current_eye();
            let at = eye.point([p.x, p.y], matches!(self.tabs.active, Page::Canvas(_)));
            self.cancel_board_action();
            if at[0] < 0. || at[0] > eye.size[0] || at[1] < 0. || at[1] > eye.size[1] {
                return;
            }
            let target = eye.hit(self.board(), at, usize::MAX);
            if let Some(i) = target
                && self.board().nodes[i].art == graph::EMPTY
            {
                self.focus_node(i);
                if self.board().nodes[i].kind != Kind::Image {
                    self.edit_ui().pending_ref = Some(i);
                }
            } else {
                self.clear_selection();
                self.edit_ui().placement = Some(eye.world(at));
            }
        }
        self.attach(paths);
        if self.is_canvas() {
            self.edit_ui().ghost = None;
            self.edit_ui().placement = None;
        }
    }
}
pub fn preview(s: &Desk, kind: Kind, at: [f32; 2], eye: Eye) -> El {
    let item = s.draft(kind, String::new());
    let xy = s.guarded_position(&item, eye, eye.world(at));
    let [x, y] = eye.map(xy);
    let w = item.width * eye.z;
    let h = item.height() * eye.z;
    let mut view = box_at(x, y, w, h)
        .radius(12.)
        .fill(c(0x466a82).alpha(0.25))
        .key("placement-preview")
        .border(1.4, c(BLUE))
        .center()
        .inert();
    if w > 74. && h > 49. {
        view = view.child(icon(kind.glyph(), 21., BLUE)).child(label(
            format!("　放置{}", kind.label()),
            13.,
            INK,
        ));
    }
    view
}
