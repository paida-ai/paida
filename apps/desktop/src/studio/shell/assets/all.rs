//! Cross-project view over currently open tabs only. Never reads unopened
//! projects, writes project files, or spawns a decoder for a parked thumbnail.
use super::*;
use crate::canvas::{Kind, Node};
use rune::{ScrollSpec, SurfaceFit, col, row};
use std::path::{Component, Path, PathBuf};

fn contained(path: &Path) -> bool {
    !path.as_os_str().is_empty() && path.components().all(|c| matches!(c, Component::Normal(_)))
}

#[cfg(test)]
thread_local! {
    static SAFE_CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn safe_local_file(root: &Path, rel: &Path) -> Option<PathBuf> {
    #[cfg(test)]
    SAFE_CHECKS.with(|c| c.set(c.get() + 1));
    if !contained(rel) {
        return None;
    }
    let mut cur = root.to_path_buf();
    let mut last_meta = None;
    for comp in rel.components() {
        cur.push(comp);
        let meta = cur.symlink_metadata().ok()?;
        if meta.is_symlink() {
            return None;
        }
        last_meta = Some(meta);
    }
    last_meta.is_some_and(|m| m.is_file()).then_some(cur)
}

fn resolve_parked_thumb(root: &Path, n: &Node) -> Option<PathBuf> {
    if let Some(rel) = &n.image {
        return safe_local_file(root, rel);
    }
    let clip = n.roll.main()?;
    let png = clip.poster();
    safe_local_file(root, &png).or_else(|| safe_local_file(root, &clip.file.with_extension("jpg")))
}

fn open_projects(s: &Studio) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if !s.shell.desk.order.contains(&s.session.root)
        && (s.session.storage.project.is_some() || !s.board.nodes.is_empty())
    {
        out.push(s.session.root.clone());
    }
    for path in &s.shell.desk.order {
        if s.opened(path).is_some() && !out.contains(path) {
            out.push(path.clone());
        }
    }
    out
}

pub(in crate::studio::shell) fn node_thumb(
    s: &Studio,
    root: &Path,
    is_current: bool,
    n: &Node,
    w: f32,
    h: f32,
) -> El {
    let (_, glyph) = view::kind_meta(n);
    if is_current {
        if let Some(rel) = &n.image {
            let px = s.still_card(n.id, rel, (w * 2.).max(120.));
            return view::preview_plate(Some(&px), glyph, w, h);
        }
        if let Some(cover) = n.roll.main().and_then(|clip| s.video_poster(clip)) {
            return view::preview_plate(Some(&cover), glyph, w, h);
        }
        return view::preview_plate(None, glyph, w, h);
    }
    let Some(full) = resolve_parked_thumb(root, n) else {
        return view::preview_plate(None, glyph, w, h);
    };
    let px = ((w * 2. / 64.).ceil() * 64.).clamp(64., 256.);
    let py = ((h * 2. / 64.).ceil() * 64.).clamp(64., 256.);
    let handle = s
        .pictures
        .file_resized(&full, [px, py], 1., SurfaceFit::Fill);
    if s.snapshot {
        let _ = handle.wait();
    }
    view::preview_plate(Some(handle.pixels()), glyph, w, h)
}

struct Entry<'a> {
    proj_idx: usize,
    root: &'a Path,
    proj_title: String,
    is_current: bool,
    node: &'a Node,
}

fn open_entry(s: &mut Studio, dest: PathBuf, id: crate::canvas::Id, w: f32, h: f32) {
    if dest == s.session.root {
        if s.shell.work.stage != Stage::Canvas {
            s.enter_stage(Stage::Canvas);
        }
        s.locate_node(id, w, h);
        return;
    }
    s.launch(Some(dest), hub::Intent::Locate(id, w, h));
}

pub(super) fn draw(s: &Studio, mut panel: El, g: view::Layout, query: &str, w: f32, h: f32) -> El {
    let shelf = &s.shell.shelf;
    let projects = open_projects(s);
    let mut entries = Vec::new();
    for (proj_idx, path) in projects.iter().enumerate() {
        let Some(session) = s.opened(path) else {
            continue;
        };
        let is_current = *path == s.session.root;
        let proj_title = s.title_for(path);
        for node in session.board.nodes.values().rev() {
            if view::matches_node(node, shelf.kind, shelf.only_pano, query) {
                entries.push(Entry {
                    proj_idx,
                    root: path.as_path(),
                    proj_title: proj_title.clone(),
                    is_current,
                    node,
                });
            }
        }
    }

    let total = entries.len();
    let total_pages = total.div_ceil(PAGE).max(1);
    let page = shelf.all_page.min(total_pages - 1);
    let more_pages = total > PAGE;
    let footer_h = if more_pages { view::FOOTER_H } else { 0. };
    let list_h = (g.height - view::LIST_TOP - footer_h - 6.).max(48.);

    panel = panel.child(view::filter_chips(s, g, total, true));

    let items = &entries[(PAGE * page)..(PAGE * (page + 1)).min(total)];
    if items.is_empty() {
        let message = if projects.is_empty() {
            "暂无已打开的项目"
        } else {
            "已打开项目中没有匹配的素材"
        };
        panel = panel.child(
            center(message, font::CONTROL, MUTED, g.width, 40.)
                .absolute(0., view::LIST_TOP + list_h * 0.42),
        );
    } else if shelf.grid {
        let (cols, gap, cw, thumb_h, card_h) = g.grid_columns();
        let mut list = col()
            .key(format!("all-asset-list-{page}-{:?}", shelf.kind))
            .size(g.span, list_h)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .clip_rounded(radius::CONTROL)
            .gap(gap)
            .absolute(g.pad, view::LIST_TOP);
        for chunk in items.chunks(cols) {
            let mut r = row().size(g.span, card_h).shrink_by(0.).gap(gap);
            for e in chunk {
                let id = e.node.id;
                let dest = e.root.to_path_buf();
                let (tag, _) = view::kind_meta(e.node);
                let title = if e.node.title.trim().is_empty() {
                    tag
                } else {
                    e.node.title.as_str()
                };
                let detail = if e.is_current {
                    format!("{tag} · 当前项目")
                } else {
                    format!("{tag} · {}", e.proj_title)
                };
                let overlay_tag = match e.node.kind {
                    Kind::Image if e.node.camera().is_some() => Some(("360°", true)),
                    Kind::Video => Some(("视频", false)),
                    Kind::Audio => Some(("音频", false)),
                    Kind::Stage3D => Some(("3D", true)),
                    Kind::Timeline => Some(("剪辑", true)),
                    _ => None,
                };
                let card = view::Card {
                    key: format!("all-asset-{}-{id}", e.proj_idx),
                    a11y: if e.is_current {
                        format!("定位 {title}")
                    } else {
                        format!("切换到 {} 查看 {title}", e.proj_title)
                    },
                    tip: if e.is_current {
                        format!("定位 {title}")
                    } else {
                        format!("切换到「{}」查看 {title}", e.proj_title)
                    },
                    title,
                    detail: &detail,
                    preview: node_thumb(s, e.root, e.is_current, e.node, cw - 6., thumb_h),
                    selected: e.is_current && s.session.selected.contains(&id),
                    badge: if e.is_current {
                        view::CardBadge::None
                    } else {
                        view::CardBadge::Chevron
                    },
                    overlay_tag,
                    multi_check: None,
                };
                r = r.child(view::grid_card(card, cw, card_h, thumb_h, move |s, _| {
                    open_entry(s, dest.clone(), id, w, h);
                }));
            }
            list = list.child(r);
        }
        panel = panel.child(list);
    } else {
        let mut list = col()
            .key(format!("all-asset-list-{page}-{:?}", shelf.kind))
            .size(g.span, list_h)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .clip_rounded(radius::CONTROL)
            .gap(space::XXS)
            .absolute(g.pad, view::LIST_TOP);
        for e in items {
            let id = e.node.id;
            let dest = e.root.to_path_buf();
            let (tag, _) = view::kind_meta(e.node);
            let title = if e.node.title.trim().is_empty() {
                tag
            } else {
                e.node.title.as_str()
            };
            let detail = if e.is_current {
                format!("{tag} · 当前 · {}", e.proj_title)
            } else {
                format!("{tag} · {}", e.proj_title)
            };
            let card = view::Card {
                key: format!("all-asset-{}-{id}", e.proj_idx),
                a11y: if e.is_current {
                    format!("定位 {title}")
                } else {
                    format!("切换到 {} 查看 {title}", e.proj_title)
                },
                tip: if e.is_current {
                    format!("定位 {title}")
                } else {
                    format!("切换到「{}」查看 {title}", e.proj_title)
                },
                title,
                detail: &detail,
                preview: node_thumb(s, e.root, e.is_current, e.node, 48., 40.),
                selected: e.is_current && s.session.selected.contains(&id),
                badge: if e.is_current {
                    view::CardBadge::None
                } else {
                    view::CardBadge::Chevron
                },
                overlay_tag: None,
                multi_check: None,
            };
            list = list.child(view::row_card(card, g.span, move |s, _| {
                open_entry(s, dest.clone(), id, w, h);
            }));
        }
        panel = panel.child(list);
    }

    if more_pages {
        panel = view::pagination(
            panel,
            g,
            "all-asset-page",
            page,
            total_pages,
            0.,
            |s, next| {
                s.shell.shelf.all_page = next;
            },
        );
    }
    panel
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Board;
    use crate::video::Clip;
    use std::fs;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("paida-test-{tag}-{}", crate::project::uid()));
            fs::create_dir(&dir).expect("exclusive temp dir");
            Self(dir)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn reset_checks() {
        SAFE_CHECKS.with(|c| c.set(0));
    }
    fn checks() -> usize {
        SAFE_CHECKS.with(|c| c.get())
    }

    #[test]
    fn safe_local_file_blocks_escape_and_non_files() {
        let tmp = TempDir::new("escape");
        let media = tmp.0.join("media");
        fs::create_dir_all(&media).expect("create media dir");
        let ok_file = media.join("shot.png");
        fs::write(&ok_file, b"ok").expect("write file");

        assert!(safe_local_file(&tmp.0, Path::new("")).is_none());
        assert!(safe_local_file(&tmp.0, Path::new("/etc/passwd")).is_none());
        assert!(safe_local_file(&tmp.0, Path::new("../shot.png")).is_none());
        assert!(safe_local_file(&tmp.0, Path::new("./media/shot.png")).is_none());
        assert!(safe_local_file(&tmp.0, Path::new("media")).is_none());
        assert_eq!(
            safe_local_file(&tmp.0, Path::new("media/shot.png")),
            Some(ok_file)
        );

        #[cfg(unix)]
        {
            let outside = tmp.0.join("outside.png");
            fs::write(&outside, b"no").expect("write outside");
            let link_file = media.join("link.png");
            std::os::unix::fs::symlink(&outside, &link_file).expect("symlink file");
            assert!(safe_local_file(&tmp.0, Path::new("media/link.png")).is_none());

            let real_dir = tmp.0.join("real");
            fs::create_dir_all(&real_dir).expect("create real dir");
            fs::write(real_dir.join("inside.png"), b"no").expect("write inside");
            let link_dir = tmp.0.join("linked_dir");
            std::os::unix::fs::symlink(&real_dir, &link_dir).expect("symlink dir");
            assert!(safe_local_file(&tmp.0, Path::new("linked_dir/inside.png")).is_none());
        }
    }

    #[test]
    fn parked_video_thumb_checks_poster_once_and_falls_back_safely() {
        let tmp = TempDir::new("poster");
        let samples = tmp.0.join("samples");
        fs::create_dir_all(&samples).expect("create samples");
        let png = samples.join("window.poster.png");
        let jpg = samples.join("window.jpg");
        fs::write(&png, b"png").expect("write png");
        fs::write(&jpg, b"jpg").expect("write jpg");

        let mut board = Board::default();
        let id = board.add(Kind::Video, [0., 0.], "视频");
        board.receive(
            id,
            Clip::new(1, PathBuf::from("samples/window.mp4"), [512, 288], 2.),
        );
        let node = board.get(id).expect("video node");

        reset_checks();
        assert_eq!(resolve_parked_thumb(&tmp.0, node), Some(png.clone()));
        assert_eq!(checks(), 1);

        fs::remove_file(&png).expect("remove png");
        reset_checks();
        assert_eq!(resolve_parked_thumb(&tmp.0, node), Some(jpg.clone()));
        assert_eq!(checks(), 2);

        #[cfg(unix)]
        {
            let target = tmp.0.join("target.png");
            fs::write(&target, b"target").expect("write target");
            std::os::unix::fs::symlink(&target, &png).expect("symlink poster");
            reset_checks();
            assert_eq!(resolve_parked_thumb(&tmp.0, node), Some(jpg));
            assert_eq!(checks(), 2);
        }
    }

    #[test]
    fn open_entry_selects_and_locates_current_project_node_on_canvas() {
        let mut s = Studio::home(PathBuf::from("/tmp"));
        let root = PathBuf::from("/virtual/proj-a");
        s.session.root = root.clone();
        let id = s.session.board.add(Kind::Image, [120., 80.], "镜头");
        s.shell.work.stage = Stage::Script;

        open_entry(&mut s, root, id, 1280., 720.);
        assert_eq!(s.shell.work.stage, Stage::Canvas);
        assert_eq!(s.session.selected, vec![id]);
    }
}
