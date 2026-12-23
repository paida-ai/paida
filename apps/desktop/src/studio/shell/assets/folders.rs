//! Linked local folder browser. Only accesses a folder explicitly selected by
//! the user via hub::files; never scans paths automatically and decodes only
//! thumbnails for the current page (<= 24 items).
use super::*;
use rune::{ScrollSpec, SurfaceFit, col, row};
use std::path::PathBuf;

fn file_thumb(s: &Studio, path: &PathBuf, is_image: bool, is_audio: bool, safe_image: bool, w: f32, h: f32) -> El {
    let glyph = if is_image {
        "image"
    } else if is_audio {
        "wave"
    } else {
        "video"
    };
    if !is_image || !safe_image {
        return view::preview_plate(None, glyph, w, h);
    }
    let px = ((w * 2. / 64.).ceil() * 64.).clamp(64., 256.);
    let py = ((h * 2. / 64.).ceil() * 64.).clamp(64., 256.);
    let handle = s
        .pictures
        .file_resized(path, [px, py], 1., SurfaceFit::Fill);
    if s.snapshot {
        let _ = handle.wait();
    }
    view::preview_plate(Some(handle.pixels()), glyph, w, h)
}

fn clear_folder_link(s: &mut Studio) {
    s.shell.hub.files.clear();
    s.shell.work.production.local.clear_search();
    s.shell.work.production.local.clear_filters();
    if s.shell.shelf.tab == AssetTab::Folders {
        s.shell.shelf.clear_search();
        s.shell.shelf.clear_filters();
    }
}

fn empty_state(s: &Studio, panel: El, g: view::Layout) -> El {
    let files = &s.shell.hub.files;
    let body_h = (g.height - view::TOOLBAR_Y - metrics::ROW - 24.).max(160.);
    let card_h = 186.;
    let y = view::TOOLBAR_Y + metrics::ROW + ((body_h - card_h) * 0.42).max(16.);
    let loading = files.loading();
    let heading = if loading {
        "正在读取所选文件夹…"
    } else if let Some(msg) = &files.message {
        msg.as_str()
    } else {
        "尚未关联本地文件夹"
    };
    let sub = if loading {
        "仅扫描你主动选择的目录"
    } else {
        "仅读取所选文件夹中的图片、视频和音频，不自动访问其他路径"
    };
    let button_label = if files.message.is_some() {
        "重新选择文件夹"
    } else {
        "关联本地文件夹"
    };
    panel.child(
        box_at(g.pad, y, g.span, card_h)
            .key("library-folder-empty")
            .radius(radius::CONTROL)
            .fill(c(CARD))
            .child(icon("folder", 30., SUBTLE).absolute((g.span - 30.) * 0.5, 22.))
            .child(center(heading, font::BODY, INK, g.span - 24., 24.).absolute(12., 60.))
            .child(
                box_at(18., 88., g.span - 36., 38.)
                    .center()
                    .child(label(sub, font::CAPTION, MUTED).max_w(g.span - 36.).wrap()),
            )
            .child(
                controls::button(
                    "library-folder-pick",
                    button_label,
                    144.,
                    34.,
                    true,
                    !loading,
                    |s: &mut Studio, tx| s.link_folder(hub::Source::Canvas, tx),
                )
                .absolute((g.span - 144.) * 0.5, 134.),
            ),
    )
}

pub(super) fn draw(s: &Studio, mut panel: El, g: view::Layout, query: &str) -> El {
    let files = &s.shell.hub.files;
    let Some(root) = &files.root else {
        return empty_state(s, panel, g);
    };
    let shelf = s.shell.active_shelf();
    let loading = files.loading();
    let page_view = files.folder_page(
        shelf.kind,
        shelf.only_pano,
        query,
        shelf.folder_page,
        PAGE,
        !loading && files.message.is_none(),
    );
    let total = page_view.total;
    let total_pages = page_view.total_pages;
    let page = page_view.page;
    let more_pages = total > PAGE;
    let footer_h = if more_pages { view::FOOTER_H } else { 0. };

    panel = panel.child(view::filter_chips(s, g, total, false));

    let folder_name = root
        .file_name()
        .map(|v| v.to_string_lossy().into_owned())
        .unwrap_or_else(|| "已关联文件夹".to_owned());
    let count_note = if files.limited {
        format!("前 {} 项", files.paths.len())
    } else {
        format!("{} 项", files.paths.len())
    };
    let btn_browse = 80.;
    let btn_change = 56.;
    let btn_clear = 56.;
    let header_h = 74.;
    let folder_card = box_at(g.pad, view::LIST_TOP, g.span, header_h)
        .key("library-folder-card")
        .radius(radius::CONTROL)
        .fill(c(CARD))
        .child(icon("folder", 16., LESS).absolute(10., 12.))
        .child(
            caption(&folder_name, font::BODY, font::MEDIUM, INK)
                .single_line()
                .max_w((g.span - 110.).max(48.))
                .truncate_fade()
                .absolute(32., 10.),
        )
        .child(
            box_at(g.span - 72., 10., 62., 18.).center_y().child(
                label(
                    count_note,
                    font::MICRO,
                    if files.limited { WARNING } else { MUTED },
                )
                .max_w(62.)
                .single_line()
                .truncate(),
            ),
        )
        .child(
            controls::button(
                "library-folder-browse",
                "浏览选择",
                btn_browse,
                28.,
                false,
                !loading,
                |s: &mut Studio, tx| s.link_folder(hub::Source::Canvas, tx),
            )
            .absolute(10., 38.),
        )
        .child(
            controls::button(
                "library-folder-change",
                "更换",
                btn_change,
                28.,
                false,
                !loading,
                |s: &mut Studio, tx| s.choose_media_folder(hub::Source::Canvas, tx),
            )
            .absolute(10. + btn_browse + 6., 38.),
        )
        .child(
            controls::button(
                "library-folder-clear",
                "移除",
                btn_clear,
                28.,
                false,
                !loading,
                |s: &mut Studio, _| clear_folder_link(s),
            )
            .absolute(10. + btn_browse + 6. + btn_change + 6., 38.),
        );
    panel = panel.child(folder_card);

    let list_top = view::LIST_TOP + header_h + space::XS;
    let list_h = (g.height - list_top - footer_h - 6.).max(48.);
    let items = &page_view.items;

    if loading || files.message.is_some() || items.is_empty() {
        let msg = if loading {
            "正在读取文件夹…"
        } else if let Some(err) = &files.message {
            err.as_str()
        } else if files.paths.is_empty() {
            "文件夹中没有可导入的图片、视频或音频"
        } else {
            "没有匹配的媒体文件"
        };
        panel = panel.child(
            center(msg, font::BODY, MUTED, g.width, 40.).absolute(0., list_top + list_h * 0.4),
        );
    } else if shelf.grid {
        let (cols, gap, cw, thumb_h, card_h) = g.grid_columns();
        let mut list = col()
            .key(format!("folder-asset-list-{page}-{:?}", shelf.kind))
            .size(g.span, list_h)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .clip_rounded(radius::CONTROL)
            .gap(gap)
            .absolute(g.pad, list_top);
        for (row_idx, chunk) in items.chunks(cols).enumerate() {
            let mut r = row().size(g.span, card_h).shrink_by(0.).gap(gap);
            for (col_idx, item) in chunk.iter().enumerate() {
                let i = row_idx * cols + col_idx;
                let file = item.path.clone();
                let name = item.name.as_str();
                let ext = item.ext_upper.as_str();
                let kind_label = if item.is_image {
                    "图片"
                } else if item.is_audio {
                    "音频"
                } else {
                    "视频"
                };
                let detail = if ext.is_empty() {
                    kind_label.to_owned()
                } else {
                    format!("{kind_label} · {ext}")
                };
                let overlay_tag = if item.is_video {
                    Some(("视频", false))
                } else if item.is_audio {
                    Some(("音频", false))
                } else {
                    None
                };
                let card = view::Card {
                    key: format!("folder-item-{i}"),
                    a11y: format!("导入 {name}"),
                    tip: format!("导入到画布：{name}"),
                    title: name,
                    detail: &detail,
                    preview: file_thumb(s, &file, item.is_image, item.is_audio, item.safe_image, cw - 6., thumb_h),
                    selected: false,
                    badge: if ext.is_empty() {
                        view::CardBadge::None
                    } else {
                        view::CardBadge::Corner(ext)
                    },
                    overlay_tag,
                    multi_check: None,
                };
                r = r.child(view::grid_card(card, cw, card_h, thumb_h, move |s, _| {
                    s.use_file(file.clone(), hub::Source::Canvas, None);
                }));
            }
            list = list.child(r);
        }
        panel = panel.child(list);
    } else {
        let mut list = col()
            .key(format!("folder-asset-list-{page}-{:?}", shelf.kind))
            .size(g.span, list_h)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .clip_rounded(radius::CONTROL)
            .gap(space::XXS)
            .absolute(g.pad, list_top);
        for (i, item) in items.iter().enumerate() {
            let file = item.path.clone();
            let name = item.name.as_str();
            let ext = item.ext_upper.as_str();
            let kind_label = if item.is_image {
                "图片"
            } else if item.is_audio {
                "音频"
            } else {
                "视频"
            };
            let detail = if ext.is_empty() {
                kind_label.to_owned()
            } else {
                format!("{kind_label} · {ext}")
            };
            let card = view::Card {
                key: format!("folder-item-{i}"),
                a11y: format!("导入 {name}"),
                tip: format!("导入到画布：{name}"),
                title: name,
                detail: &detail,
                preview: file_thumb(s, &file, item.is_image, item.is_audio, item.safe_image, 48., 40.),
                selected: false,
                badge: view::CardBadge::Add,
                overlay_tag: None,
                multi_check: None,
            };
            list = list.child(view::row_card(card, g.span, move |s, _| {
                s.use_file(file.clone(), hub::Source::Canvas, None);
            }));
        }
        panel = panel.child(list);
    }

    if more_pages {
        panel = view::pagination(panel, g, "folder-page", page, total_pages, 0., |s, next| {
            s.shell.active_shelf_mut().folder_page = next;
        });
    }
    panel
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Kind;

    #[test]
    fn large_folder_filters_and_paginates_without_reading_disk() {
        let mut s = Studio::home(PathBuf::from("/tmp"));
        s.shell.open_assets();
        s.shell.shelf.set_tab(AssetTab::Folders);
        let paths: Vec<PathBuf> = (0..55)
            .map(|i| {
                if i % 3 == 0 {
                    PathBuf::from(format!("/virtual/clip_{i:02}.mp4"))
                } else {
                    PathBuf::from(format!("/virtual/shot_{i:02}.png"))
                }
            })
            .collect();
        s.shell.hub.files.root = Some(PathBuf::from("/virtual"));
        s.shell.hub.files.paths = paths;
        let images = s
            .shell
            .hub
            .files
            .folder_page(Some(Kind::Image), false, "", 0, PAGE, false)
            .total;
        let videos = s
            .shell
            .hub
            .files
            .folder_page(Some(Kind::Video), false, "", 0, PAGE, false)
            .total;
        let texts = s
            .shell
            .hub
            .files
            .folder_page(Some(Kind::Text), false, "", 0, PAGE, false)
            .total;
        assert_eq!(videos, 19);
        assert_eq!(images, 36);
        assert_eq!(texts, 0);
        assert_eq!(images.div_ceil(PAGE), 2);
        assert_eq!(
            s.shell
                .hub
                .files
                .folder_page(Some(Kind::Image), true, "", 0, PAGE, false)
                .total,
            0
        );

        clear_folder_link(&mut s);
        assert!(s.shell.hub.files.root.is_none());
        assert!(s.shell.hub.files.paths.is_empty());
        assert_eq!(s.shell.shelf.folder_page, 0);
    }

    #[test]
    fn large_folder_cache_reuses_lowercase_names_filter_and_probes() {
        let mut s = Studio::home(PathBuf::from("/tmp"));
        s.shell.open_assets();
        s.shell.shelf.set_tab(AssetTab::Folders);
        let paths: Vec<PathBuf> = (0..2048)
            .map(|i| {
                if i % 3 == 0 {
                    PathBuf::from(format!("/virtual/CLIP_{i:04}.mp4"))
                } else {
                    PathBuf::from(format!("/virtual/SHOT_{i:04}.png"))
                }
            })
            .collect();
        s.shell.hub.files.root = Some(PathBuf::from("/virtual"));
        s.shell.hub.files.paths = paths;

        let p1 = s
            .shell
            .hub
            .files
            .folder_page(Some(Kind::Image), false, "shot_01", 0, PAGE, true);
        let (rebuilds, filters, probes) = s.shell.hub.files.cache_stats();
        assert_eq!(rebuilds, 1);
        assert_eq!(filters, 1);
        assert_eq!(p1.items.len(), PAGE);
        assert_eq!(probes, PAGE);

        let p2 = s
            .shell
            .hub
            .files
            .folder_page(Some(Kind::Image), false, "shot_01", 0, PAGE, true);
        assert_eq!(p1.total, p2.total);
        assert_eq!(s.shell.hub.files.cache_stats(), (1, 1, probes));

        let _ = s
            .shell
            .hub
            .files
            .folder_page(Some(Kind::Image), false, "", 0, PAGE, true);
        let (rebuilds2, filters2, probes2) = s.shell.hub.files.cache_stats();
        assert_eq!(rebuilds2, 1);
        assert_eq!(filters2, 2);
        assert_eq!(probes2, probes + PAGE);

        let _ = s
            .shell
            .hub
            .files
            .folder_page(Some(Kind::Image), false, "", 1, PAGE, true);
        let (rebuilds3, filters3, probes3) = s.shell.hub.files.cache_stats();
        assert_eq!(rebuilds3, 1);
        assert_eq!(filters3, 2);
        assert_eq!(probes3, probes2 + PAGE);

        let _ = s
            .shell
            .hub
            .files
            .folder_page(Some(Kind::Image), false, "", 2, PAGE, false);
        assert_eq!(s.shell.hub.files.cache_stats(), (1, 2, probes3));

        s.shell.hub.files.paths[1] = PathBuf::from("/virtual/renamed_0001.png");
        let refreshed = s
            .shell
            .hub
            .files
            .folder_page(Some(Kind::Image), false, "", 0, PAGE, false);
        assert_eq!(refreshed.items[0].name, "renamed_0001.png");
        assert_eq!(s.shell.hub.files.cache_stats().0, 2);

        clear_folder_link(&mut s);
        let empty = s
            .shell
            .hub
            .files
            .folder_page(None, false, "", 0, PAGE, false);
        assert_eq!(empty.total, 0);
        assert!(empty.items.is_empty());
    }
}
