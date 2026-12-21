use paida::video::{Clip, Roll};
use std::path::PathBuf;

fn take(id: u64) -> Clip {
    Clip::new(id, PathBuf::from(format!("{id}.mp4")), [1280, 720], 3.5)
}
#[test]
fn out_of_order_returns_and_preview_do_not_replace_the_main_video() {
    let mut roll = Roll::default();
    assert!(roll.receive(take(1)));
    assert!(roll.receive(take(3)));
    assert!(roll.receive(take(2)));
    assert!(!roll.receive(take(2)));
    assert_eq!(roll.main().unwrap().id, 1);
    assert_eq!(roll.len(), 3);
    assert!(roll.choose(2));
    assert_eq!(roll.main().unwrap().id, 2);
    assert!(!roll.choose(99));
    assert_eq!(roll.main().unwrap().id, 2);
}

use paida::video::{Deck, Mode, Target};
#[test]
fn explicit_play_survives_pointer_exit_and_fullscreen_does_not_change_source() {
    let mut player = Deck::default();
    let a = Target { node: 2, take: 8 };
    let b = Target { node: 2, take: 9 };
    player.hover(a, 0);
    player.clock(75);
    assert!(player.active().is_none());
    player.clock(250);
    assert_eq!(player.active(), Some(a));
    assert_eq!(player.mode(), Mode::Preview);
    assert!(player.muted());
    player.toggle(a);
    player.leave(a);
    player.hover(b, 400);
    player.clock(800);
    assert_eq!(player.mode(), Mode::Playing);
    assert_eq!(player.active(), Some(a));
    player.enlarge(a);
    assert!(player.expanded());
    player.collapse();
    assert_eq!(player.active(), Some(a));
    player.toggle(b);
    assert_eq!(player.active(), Some(b));
}
