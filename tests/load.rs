//! Same 1440x900 view for all board sizes. These measurements cover input,
//! layout and CPU paint preparation; native frame pacing is a separate test.
use paida::{
    canvas::Kind,
    studio::{Studio, view},
};
use rune::{Env, PointerButton, Runtime};
use std::time::Instant;

fn busy_studio(count: u64) -> Studio {
    let mut s = Studio::demo();
    s.board = Default::default();
    s.board.view.zoom = 0.74;
    for i in 0..count {
        let kind = if i % 5 == 0 { Kind::Video } else { Kind::Image };
        let id = s.board.add(
            kind,
            [132. + (i % 10) as f32 * 278., 130. + (i / 10) as f32 * 208.],
            &format!("素材 {i:04}"),
        );
        let mut n = s.board.get(id).unwrap().clone();
        n.size = [218., 122.625];
        if kind == Kind::Video {
            n.roll.receive(paida::video::Clip::new(
                1,
                "samples/window.mp4".into(),
                [512, 288],
                2.,
            ));
        } else {
            n.image = Some(
                if i % 2 == 0 {
                    "samples/portrait.jpg"
                } else {
                    "samples/tram.jpg"
                }
                .into(),
            );
        }
        s.board.put(n);
        if i > 0 {
            s.board.connect(i, id);
        }
        if i > 9 && i % 2 == 0 {
            s.board.connect(id - 10, id);
        }
    }
    s
}

fn dist(label: &str, values: &mut [u128]) {
    values.sort_unstable();
    let at = |p: usize| values[(values.len() - 1) * p / 100];
    println!(
        "LATENCY {label}: count={} p50={}us p95={}us p99={}us max={}us >50ms={}",
        values.len(),
        at(50),
        at(95),
        at(99),
        at(100),
        values.iter().filter(|&&n| n > 50000).count()
    );
}

#[test]
fn hidden_nodes_do_not_change_the_visible_working_set() {
    let mut size = None;
    for n in [100, 500, 1000] {
        let s = busy_studio(n);
        let visible = s.board.visible([1440., 900.]).len();
        assert!(visible > 25 && visible < 60);
        assert_eq!(visible, *size.get_or_insert(visible));
    }
}

#[test]
#[ignore = "measured explicitly under an optimized build"]
fn repeatable_interaction_cost() {
    for total in [100, 500, 1000] {
        let mut rt = Runtime::new(busy_studio(total), view, (1440., 900.), Env::new(true, 1.));
        rt.frame(0.);
        for _ in 0..12 {
            rt.frame(1. / 60.);
        }
        let visible = rt.state.board.visible([1440., 900.]).len();
        let mut pan = vec![];
        let mut drag = vec![];
        let mut release = vec![];
        for i in 0..8 {
            let sign = if i % 2 == 0 { 1. } else { -1. };
            // Use the same empty strip below the rail as the soak replay.
            // The seventh column covers the old start position at this zoom.
            let (x, y) = (21., 812.);
            let before = rt.state.board.view.offset;
            rt.button_down(x, y, PointerButton::Middle);
            rt.frame(0.);
            for j in 1..=30 {
                let t = Instant::now();
                rt.pointer_move(x + sign * j as f32 * 0.75, y + sign * j as f32 * 0.4);
                rt.frame(1. / 60.);
                pan.push(t.elapsed().as_micros());
            }
            rt.button_up(x + sign * 22.5, y + sign * 12., PointerButton::Middle);
            rt.frame(1. / 60.);
            let after = rt.state.board.view.offset;
            assert!(
                (after[0] - before[0] - sign * 22.5).abs() < 0.1
                    && (after[1] - before[1] - sign * 12.).abs() < 0.1,
                "camera did not pan on {total} nodes, pass {i}: {before:?} → {after:?}"
            );
            let (x, y) = rt.find("node-body-2").unwrap();
            rt.pointer_down(x, y);
            rt.frame(1. / 60.);
            for j in 1..=30 {
                let t = Instant::now();
                rt.pointer_move(x + sign * j as f32, y + sign * j as f32 * 0.33);
                rt.frame(1. / 60.);
                drag.push(t.elapsed().as_micros());
            }
            let t = Instant::now();
            rt.pointer_up(x + sign * 30., y + sign * 9.9);
            rt.frame(1. / 60.);
            release.push(t.elapsed().as_micros());
        }
        assert!((rt.state.board.get(2).unwrap().pos[0] - 410.).abs() < 0.1);
        println!(
            "BOARD {} nodes, {} references, {visible} initially visible",
            total,
            rt.state.board.link_count()
        );
        dist("pan", &mut pan);
        dist("drag", &mut drag);
        dist("release", &mut release);
    }
}

#[test]
fn fit_all_includes_nodes_placed_far_above_and_below_the_canvas() {
    let mut s = busy_studio(1000);
    s.board.fit([1360., 850.]);
    assert_eq!(s.board.visible([1360., 850.]).len(), 1000);
    let active = s.board.view.world([630., 416.]);
    s.board.view.zoom_at([630., 416.], 1.5);
    let actual = s.board.view.world([630., 416.]);
    assert!((active[0] - actual[0]).abs() < 0.01 && (active[1] - actual[1]).abs() < 0.01);
}
