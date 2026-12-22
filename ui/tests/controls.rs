use paida_ui::{Hints, Window, appearance, controls};
use rune::{Cx, El, Env, Runtime, el};

#[derive(Default)]
struct Fixture {
    hints: Hints,
    count: usize,
}

impl Window for Fixture {
    fn hints(&mut self) -> &mut Hints {
        &mut self.hints
    }
}

fn view(_: &Fixture, cx: &mut Cx<Fixture>) -> El {
    appearance::render(cx.system_dark(), || {
        let mut root = el().size(300., 150.);
        for (key, x, enabled) in [("save", 10., true), ("blocked", 160., false)] {
            root = root.child(
                controls::button(
                    key,
                    "保存项目",
                    120.,
                    36.,
                    true,
                    enabled,
                    |s: &mut Fixture, _| s.count += 1,
                )
                .absolute(x, 20.),
            );
        }
        root
    })
}

#[test]
fn only_enabled_controls_can_execute_with_either_palette() {
    for dark in [true, false] {
        let mut app = Runtime::new(Fixture::default(), view, (300., 150.), Env::new(dark, 1.));
        app.frame(0.);
        for (x, count) in [(192., 0), (63., 1), (203., 1)] {
            app.pointer_down(x, 32.);
            app.pointer_up(x, 32.);
            app.frame(0.);
            assert_eq!(app.state.count, count);
        }
    }
}
