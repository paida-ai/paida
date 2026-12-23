//! Local project and tab commands. The target is captured at opening time,
//! so a changed sort order can never redirect a click to another project.
use super::*;
use gallery::{Filter, Order};
use paida_ui::menu;
use rename::Source;
use std::path::Path;

#[derive(Clone)]
enum Command {
    Visit(PathBuf),
    New,
    Browse,
    Save,
    Reopen,
    Rename(Source),
    Star,
    Remove,
    Relocate,
    Duplicate,
    CopyPath,
    Reveal,
    Close,
    Others,
    Right,
    Filter(Filter),
    Order(Order),
    Time(u32),
}
use Command::*;

struct Row {
    key: String,
    label: String,
    icon: &'static str,
    command: Command,
    enabled: bool,
    section: bool,
    marked: bool,
}
impl Row {
    fn item(
        key: impl Into<String>,
        label: impl Into<String>,
        icon: &'static str,
        command: Command,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            icon,
            command,
            enabled: true,
            section: false,
            marked: false,
        }
    }
    fn enabled(mut self, value: bool) -> Self {
        self.enabled = value;
        self
    }
    fn section(mut self) -> Self {
        self.section = true;
        self
    }
    fn mark(mut self, value: bool) -> Self {
        self.marked = value;
        self
    }
}
pub(super) struct Panel {
    target: PathBuf,
    at: [f32; 2],
    width: f32,
    title: &'static str,
    rows: Vec<Row>,
    hot: Option<usize>,
    slide: Slide,
    pub anchor: Option<String>,
}
impl Panel {
    pub(super) fn poll(&mut self, now: f64, reduce: bool) -> bool {
        self.slide.step(now, true, duration::MENU, reduce)
    }
    pub(super) fn highlights(&self, path: &Path) -> bool {
        self.target == path
    }
}
impl Studio {
    fn show_projects(
        &mut self,
        at: [f32; 2],
        title: &'static str,
        width: f32,
        target: PathBuf,
        rows: Vec<Row>,
    ) {
        self.shell.reset_hover();
        let mut panel = Panel {
            at,
            width,
            title,
            rows,
            target,
            hot: None,
            slide: Slide::default(),
            anchor: None,
        };
        panel.slide.snap(0.);
        self.shell.projects = Some(panel);
    }
    pub(in crate::studio) fn project_menu(&mut self) {
        self.sync_text();
        let mut paths = vec![self.session.root.clone()];
        paths.extend(
            self.shell
                .recent
                .iter()
                .filter(|p| p != &&self.session.root)
                .take(4)
                .cloned(),
        );
        let mut rows = self.project_rows(paths);
        rows.extend([
            Row::item("project-open", "打开项目", "folder", Browse).section(),
            Row::item("project-save", "保存项目", "check", Save),
            Row::item("project-close", "关闭项目", "close", Close),
            Row::item("project-new", "新建画布", "add", New).section(),
        ]);
        self.show_projects(
            [space::XL, 96.],
            "项目",
            metrics::PROJECT_LIST,
            self.session.root.clone(),
            rows,
        );
    }
    fn project_rows(&self, paths: Vec<PathBuf>) -> Vec<Row> {
        paths
            .into_iter()
            .enumerate()
            .map(|(i, path)| {
                let live = self.session.root == path && !self.shell.home_visible;
                Row::item(
                    format!("visit-project-{i}"),
                    self.title_for(&path),
                    "frame",
                    Visit(path),
                )
                .mark(live)
            })
            .collect()
    }
    pub(super) fn all_tabs(&mut self, end: f32) {
        let rows = self.project_rows(self.shell.desk.order.clone());
        self.show_projects(
            [end - metrics::PROJECT_LIST, metrics::TITLE_BAR],
            "所有标签页",
            metrics::PROJECT_LIST,
            PathBuf::new(),
            rows,
        );
    }
    pub(super) fn tab_context(&mut self, i: usize, at: [f32; 2]) {
        let order = &self.shell.desk.order;
        let Some(path) = order.get(i).cloned() else {
            return;
        };
        let available = self.opened(&path).is_some() || self.shell.index.issue(&path).is_none();
        let rows = vec![
            Row::item("tab-rename", "重命名", "pencil", Rename(Source::Recent)).enabled(available),
            Row::item("tab-copy-path", "复制项目路径", "link", CopyPath),
            if available {
                Row::item("tab-show", "在文件夹中显示", "folder", Reveal)
            } else {
                Row::item("tab-relocate", "重新定位项目", "folder", Relocate)
            },
            Row::item("tab-close", "关闭", "close", Close).section(),
            Row::item("tab-close-others", "关闭其他标签页", "", Others).enabled(order.len() > 1),
            Row::item("tab-close-right", "关闭右侧标签页", "", Right).enabled(i + 1 < order.len()),
            Row::item("tab-reopen", "重新打开关闭的标签页", "undo", Reopen)
                .section()
                .enabled(!self.shell.desk.closed.is_empty()),
        ];
        self.show_projects(at, "", metrics::PROJECT_MENU, path, rows);
    }
    pub(super) fn card_menu(&mut self, path: PathBuf, at: [f32; 2], library: bool) {
        let starred = self.shell.favorites.contains(&path);
        let source = if library {
            Source::Library
        } else {
            Source::Recent
        };
        let available = self.opened(&path).is_some() || self.shell.index.issue(&path).is_none();
        let rows = vec![
            Row::item("card-rename", "重命名", "pencil", Rename(source)).enabled(available),
            Row::item(
                "card-favorite",
                if starred { "取消收藏" } else { "收藏" },
                "favorite",
                Star,
            ),
            Row::item("card-duplicate", "复制项目", "copy", Duplicate).enabled(available),
            if available {
                Row::item("card-show", "在文件夹中显示", "folder", Reveal)
            } else {
                Row::item("card-relocate", "重新定位项目", "folder", Relocate)
            },
            Row::item("card-copy-path", "复制项目路径", "link", CopyPath),
            Row::item("card-forget", "从列表移除", "remove-item", Remove).section(),
        ];
        self.show_projects(at, "", metrics::PROJECT_MENU, path, rows);
    }
    pub(super) fn gallery_menu(&mut self, anchor: [f32; 2], key: &str) {
        let states = &self.shell.gallery;
        let rows = match key {
            "filter" => Filter::ALL
                .iter()
                .map(|&(kind, id, name)| {
                    Row::item(id, name, "", Filter(kind)).mark(states.filter == kind)
                })
                .collect(),
            "order" => Order::ALL
                .iter()
                .map(|&(kind, id, name)| {
                    Row::item(id, name, "", Order(kind)).mark(states.order == kind)
                })
                .collect(),
            _ => gallery::TIMES
                .iter()
                .map(|&(days, name)| {
                    Row::item(format!("days-{days}"), name, "", Time(days))
                        .mark(states.days == days)
                })
                .collect(),
        };
        self.show_projects(anchor, "", 156., PathBuf::new(), rows);
    }
    pub(super) fn toggle_star(&mut self, path: PathBuf) {
        if !self.shell.favorites.remove(&path) {
            self.shell.favorites.insert(path);
        }
        self.shell.save_device();
    }
    fn run_project_action(&mut self, i: usize, tx: &mut Tx) {
        let Some(menu) = &self.shell.projects else {
            return;
        };
        let Some(row) = menu.rows.get(i).filter(|r| r.enabled) else {
            return;
        };
        let path = menu.target.clone();
        let command = row.command.clone();
        self.shell.projects = None;
        self.shell.reset_hover();
        match command {
            Visit(target) => self.visit_project(target),
            Browse => self.choose_folder(tx),
            New => self.create_workspace(),
            Reopen => self.reopen(),
            Rename(source) => self.start_title(path, source, tx),
            Star => self.toggle_star(path),
            Duplicate => {
                let result = self.duplicate_card(path);
                self.note_result(result);
            }
            Relocate => tx.open_folder(
                rune::FileDialogOptions {
                    title: "重新定位 · 选择项目现在所在的文件夹".into(),
                    ..Default::default()
                },
                move |s: &mut Studio, answer, tx| {
                    match answer {
                        Ok(Some(new)) => {
                            let result = s.begin_relocate(path.clone(), new);
                            s.note_result(result);
                        }
                        Ok(None) => {}
                        Err(err) => s.session.jobs.note(format!("无法重新定位 · {err}")),
                    }
                    tx.instant();
                },
            ),
            Remove => {
                if self.opened(&path).is_none() {
                    self.shell.desk.order.retain(|p| p != &path);
                    self.shell.desk.closed.retain(|(p, _)| p != &path);
                }
                self.shell.recent.retain(|p| *p != path);
                self.shell.favorites.remove(&path);
                self.shell.index.forget(&path);
                self.shell.save_device();
                self.session.jobs.note("已从列表移除，项目文件仍在原处");
            }
            CopyPath => tx.copy_then(path.display().to_string(), |s: &mut Studio, outcome, tx| {
                s.session.jobs.note(if outcome.is_ok() {
                    "已复制项目路径"
                } else {
                    "未能写入剪贴板"
                });
                tx.instant();
            }),
            Reveal => {
                if !path.is_dir() || tx.reveal_path(&path).is_err() {
                    self.session.jobs.note("项目文件夹不可用，请检查磁盘连接");
                }
            }
            Save => {
                if self.edit(paida_service::Operation::Save(
                    paida_service::operations::Empty {},
                )) {
                    self.session.jobs.note("项目已保存");
                    self.shell.index.request(self.session.root.clone());
                }
            }
            Close => {
                let result = if path == self.session.root {
                    self.close_project()
                } else {
                    self.close_tabs(vec![path], None)
                };
                self.note_result(result);
            }
            Others | Right => {
                let order = &self.shell.desk.order;
                if let Some(index) = order.iter().position(|p| *p == path) {
                    let closing = order
                        .iter()
                        .enumerate()
                        .filter(|(n, _)| *n != index && (matches!(command, Others) || *n > index))
                        .map(|(_, p)| p.clone())
                        .collect();
                    let result = self.close_tabs(closing, Some(path));
                    self.note_result(result);
                }
            }
            Filter(kind) => self.shell.gallery.filter = kind,
            Order(kind) => self.shell.gallery.order = kind,
            Time(days) => self.shell.gallery.days = days,
        }
        tx.instant();
    }
    pub(super) fn project_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(panel) = &mut self.shell.projects else {
            return false;
        };
        match e.key {
            Key::Escape | Key::Left => self.shell.projects = None,
            Key::Up | Key::Down | Key::Tab => {
                panel.hot = menu::advance(
                    panel.hot,
                    panel.rows.len(),
                    e.key == Key::Up || (e.key == Key::Tab && e.mods.shift),
                    |i| panel.rows[i].enabled,
                );
                if let Some(i) = panel.hot {
                    tx.focus(&panel.rows[i].key, false);
                    tx.scroll_into_view(&panel.rows[i].key);
                }
            }
            Key::Enter => {
                if let Some(i) = panel.hot {
                    self.run_project_action(i, tx);
                }
            }
            _ => {}
        }
        tx.instant();
        true
    }
}

pub(super) fn overlay(s: &Studio, panel: &Panel, w: f32, h: f32, cx: &mut Cx<Studio>) -> El {
    let width = panel.width;
    let margin = space::XS;
    let head = if panel.title.is_empty() {
        0.
    } else {
        metrics::HIT
    };
    let n = panel.rows.iter().filter(|r| r.section).count();
    let full = head + space::XS + panel.rows.len() as f32 * metrics::COMMAND + n as f32 * space::SM;
    let height = full.min(h - metrics::TITLE_BAR - 2. * margin);
    let [px, py] = panel
        .anchor
        .as_deref()
        .and_then(|key| cx.layout(key))
        .map(|[x, y, bw, bh]| {
            let top = if y + bh + margin + height < h {
                y + bh + space::XXS
            } else {
                y - height - space::XXS
            };
            [x + bw - width, top]
        })
        .unwrap_or(panel.at);
    let x = px.clamp(margin, w - width - margin);
    let y = py.clamp(margin, h - height - margin);
    let close = |s: &mut Studio, tx: &mut Tx| {
        s.shell.projects = None;
        s.shell.reset_hover();
        tx.instant();
    };
    let mut scroll = rune::col()
        .size(width - space::XS, height - head - space::XS)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.);
    for (i, item) in panel.rows.iter().enumerate() {
        let selected = panel.hot == Some(i);
        let ink = if item.enabled { INK } else { DISABLED };
        if item.section {
            scroll = scroll.child(
                el().size(width - space::XS, space::SM)
                    .shrink_by(0.)
                    .child(border(space::SM, 5., width - space::XXL, 1.)),
            );
        }
        let mut row = menu::item(
            &item.key,
            &item.label,
            [width - space::XS, metrics::ROW],
            item.enabled,
            selected,
            move |s: &mut Studio, tx| s.run_project_action(i, tx),
        )
        .on_hover_change(move |s: &mut Studio, over, tx| {
            if let Some(panel) = &mut s.shell.projects
                && over
                && panel.rows.get(i).is_some_and(|r| r.enabled)
            {
                panel.hot = Some(i);
                tx.instant();
            }
        });
        let more =
            selected && matches!(item.command, Visit(_)) && !panel.target.as_os_str().is_empty();
        let lead = if let Visit(ref path) = item.command {
            let target = path.clone();
            row = row.on_secondary_press(move |s: &mut Studio, p, tx| {
                s.card_menu(target.clone(), [p.x, p.y], false);
                tx.instant();
            });
            if more {
                let target = path.clone();
                row = row.child(
                    controls::tool(
                        format!("switch-more-{i}"),
                        "more",
                        "项目操作",
                        28.,
                        28.,
                        Style::Plain,
                        move |s: &mut Studio, _| {
                            s.card_menu(
                                target.clone(),
                                [
                                    x + width + space::XXS,
                                    y + head + metrics::COMMAND * i as f32,
                                ],
                                false,
                            )
                        },
                    )
                    .absolute(width - 42., space::XXS),
                );
            }
            row = row.child(
                gallery::thumb(s, path, space::XL, space::XL, radius::CHIP).absolute(space::SM, 6.),
            );
            46.
        } else if item.icon.is_empty() {
            if matches!(item.command, Others | Right) {
                36.
            } else {
                space::SM
            }
        } else {
            row = row.child(icon(item.icon, 16., ink).absolute(space::SM, 10.));
            36.
        };
        let text_width = width - lead - if item.marked || more { 42. } else { space::XL };
        row = row.child(
            box_at(lead, 0., text_width, metrics::ROW).center_y().child(
                caption(&item.label, font::BODY, font::NORMAL, ink)
                    .max_w(text_width)
                    .single_line()
                    .truncate_fade(),
            ),
        );
        if item.marked && !more {
            row = row.child(icon("check", 16., INK).absolute(width - 38., 10.));
        }
        scroll = scroll.child(
            el().size(width - space::XS, metrics::COMMAND)
                .shrink_by(0.)
                .center()
                .child(row),
        );
    }
    let mut card = menu::panel("project-menu", [x, y, width, height], panel.slide.at());
    if head > 0. {
        card = card.child(txt(panel.title, font::CAPTION, MUTED, space::MD, space::SM));
    }
    box_at(0., 0., w, h)
        .key("project-popover")
        .role("dialog")
        .modal_tx(true, close)
        .key_layer(Studio::project_key)
        .child(
            box_at(0., 0., w, h)
                .key("dismiss-project-menu")
                .on_press(close),
        )
        .child(card.child(scroll.absolute(space::XXS, head + space::XXS)))
}
