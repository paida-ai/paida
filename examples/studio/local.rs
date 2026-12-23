//! Read-only native file pickers. An associated directory is only a starting location.
//! No recursive scan, no helper process, no external request, no modification of originals.
use super::*;
use std::path::{Path, PathBuf};

pub const START: usize = 100;
pub struct Photo {
    pub title: String,
    pub image: rune::Image,
}
pub fn choose(tx: &mut Tx, directory: Option<PathBuf>) {
    let accepted = ["jpg", "jpeg", "png", "webp"];
    tx.open_files(
        rune::FileDialogOptions {
            title: "选择要引用的本机图片".into(),
            directory,
            add_to_recent: false,
            filters: vec![(
                "图片".into(),
                accepted.iter().map(|v| v.to_string()).collect(),
            )],
            ..Default::default()
        },
        |s: &mut Desk, selected, tx| {
            match selected {
                Ok(Some(paths)) => s.attach(&paths),
                _ => {
                    if s.is_canvas() {
                        s.cancel_board_action()
                    }
                    if selected.is_err() {
                        s.alert("无法打开图片选择器")
                    }
                }
            }
            tx.instant()
        },
    )
}
fn allowed(file: &Path) -> bool {
    let ext = file
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") && file.is_file()
}
impl Desk {
    pub fn display_name(&self, i: usize) -> &str {
        i.checked_sub(START)
            .and_then(|k| self.pics.local.get(k))
            .map_or_else(|| scene_name(i), |entry| entry.title.as_str())
    }
    pub fn assets(&self) -> Vec<(&str, usize, &str)> {
        let mut items = self
            .pics
            .local
            .iter()
            .enumerate()
            .rev()
            .map(|(i, v)| (v.title.as_str(), i + START, "图片"))
            .collect::<Vec<_>>();
        items.extend(IMAGES);
        items
    }
    pub fn attach(&mut self, paths: &[PathBuf]) {
        let origin = self.dialog;
        let destination = self.tabs.active;
        let mut count = 0;
        let mut photos = vec![];
        for path in paths.iter().filter(|p| allowed(p)) {
            let art = START + self.pics.local.len();
            let image = self.pics.cache.file(path, 1350., 1.);
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            let name = trim(&name, 32);
            self.pics.local.push(Photo {
                title: name.clone(),
                image,
            });
            photos.push((art, name));
            count += 1;
        }
        if photos.is_empty() {
            return self.alert("请选取 JPG、PNG 或 WebP 图片");
        }
        let first = photos[0].0;
        let dest = if self.is_canvas() {
            self.edit_ui().pending_ref.take()
        } else {
            None
        };
        // Consuming a selection is distinct from dismissing the picker. The insert
        // command still needs the original drop point and, possibly, the source port.
        self.dialog = Dialog::None;
        if let Some(i) = dest {
            for (pic, _) in &photos {
                self.attach_ref(i, *pic)
            }
        } else if origin == Dialog::ChatReference || matches!(destination, Page::Chat(_)) {
            self.quote(first);
        } else if origin == Dialog::AddShot {
            for (art, _) in photos {
                self.put_shot(art, true)
            }
        } else {
            match destination {
                Page::Canvas(_) | Page::Drama(_)
                    if matches!(destination, Page::Canvas(_)) || self.stage() == Stage::Graph =>
                {
                    for (art, _) in photos {
                        self.place_art(art)
                    }
                }
                Page::Drama(p) if self.stage() == Stage::Assets => {
                    self.projects[p]
                        .assets
                        .extend(photos.iter().map(|(i, _)| *i));
                    self.active().library_filter = 0;
                    self.active().list_scroll = 0.;
                }
                Page::Drama(_)
                    if self.stage() == Stage::Board && !self.sequence().shots.is_empty() =>
                {
                    self.shot_mut()
                        .reference
                        .extend(photos.iter().map(|(i, _)| *i));
                }
                Page::Drama(_) => self.quote(first),
                Page::Generate(mode) => {
                    for (art, _) in photos {
                        self.material(mode, art);
                    }
                    return;
                }
                Page::Home if self.home.section == Section::Shelf => self.shelf(5),
                Page::Home if origin == Dialog::Folder => {
                    self.start();
                    for (art, name) in photos {
                        self.add_node(art, &name);
                    }
                }
                _ => {
                    if self.home.section != Section::Studio {
                        self.section(Section::Create)
                    }
                    self.home.reference = Some(first);
                }
            }
        }
        self.alert(format!("已引用 {count} 张本机图片，原文件保持不变"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imported_still_can_go_to_a_node_a_draft_and_a_take_without_changing_the_edit() {
        let mut s = Desk::new();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root");
        let img = root.join("samples").join("tram.jpg");
        s.start();
        let before = std::fs::read(&img).unwrap();
        s.attach(std::slice::from_ref(&img));
        assert!(s.pics.local[0].image.wait().is_ok());
        assert_eq!(s.board().nodes.len(), 1);
        s.node_ref(0);
        assert_eq!(s.state().thread.quoted, Some(START));
        s.put_shot(START, false);
        // The new project starts without a film. Its first shot must never modify the bundled demo.
        assert_eq!(s.shot().sample(), START);
        assert_eq!(s.shot().picture(), START);
        assert_eq!(s.sequence().shots.len(), 1);
        assert_eq!(s.projects[0].episodes[0].shots[2].picture(), 18);
        s.visit(Page::Drama(0));
        s.put_shot(START, false);
        assert_eq!(s.shot().sample(), START);
        assert_eq!(s.shot().picture(), 18);
        assert_eq!(std::fs::read(img).unwrap(), before);
        assert!(
            !s.manifest()
                .to_string()
                .contains(root.to_str().expect("utf-8 workspace root"))
        );
    }
}
