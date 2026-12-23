use paida_core::{
    Session,
    canvas::Kind,
    project::{MEDIA, Project, uid},
    video::Clip,
};
use std::fs;

#[test]
fn indexing_a_gallery_is_read_only_and_prefers_the_selected_take() {
    let base = std::env::temp_dir().join(format!("paida-brief-{}", uid()));
    assert!(Project::summary(&base).is_err());
    assert!(!base.exists());
    let mut session = Session::open(base.clone()).unwrap();
    let title = "试拍 / 日落";
    session.rename_project(title).unwrap();
    let text = session.create(Kind::Text, [0., 0.], "舞台", "").unwrap();
    let movie = session.create(Kind::Video, [0., 0.], "落日", "").unwrap();
    let first = std::path::Path::new(MEDIA).join("one.mp4");
    let second = std::path::Path::new(MEDIA).join("two.mp4");
    for (i, rel) in [(1, first), (2, second.clone())] {
        let clip = Clip::new(i, rel, [10, 10], 2.);
        fs::write(base.join(&clip.file), b"source").unwrap();
        fs::write(base.join(clip.poster()), b"poster").unwrap();
        assert!(session.board.receive(movie, clip));
    }
    assert!(session.choose(movie, 2));
    session.flush().unwrap();
    let info = Project::summary(&base).unwrap();
    assert_eq!(info.title.as_deref(), Some(title));
    assert_eq!(
        info.cover.unwrap(),
        base.join(second.with_extension("poster.png"))
    );
    assert_eq!(session.node(text).unwrap().title, "舞台");
    assert!(Project::open(base.clone()).is_err());
    #[cfg(unix)]
    {
        let poster = base.join(second.with_extension("poster.png"));
        fs::remove_file(&poster).unwrap();
        std::os::unix::fs::symlink("/etc/hosts", &poster).unwrap();
        assert!(Project::summary(&base).unwrap().cover.is_none());
    }
    drop(session);
    fs::remove_dir_all(base).unwrap();
}
