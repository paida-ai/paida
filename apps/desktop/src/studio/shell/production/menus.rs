use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    View,
    Add,
    Node,
    Category,
    Group,
    Tools,
    Edit(Id),
}

#[derive(Clone, Copy)]
enum Intent {
    Stage(Stage),
    Add(AssetRole),
    Node(Kind),
    Filter(Category),
    Group(Option<Id>),
    Reclassify(Id, AssetRole),
    Tool(hub::Tool),
    Import,
    Reveal,
}

struct Choice {
    name: String,
    glyph: &'static str,
    intent: Intent,
    active: bool,
}
fn choice(name: impl Into<String>, glyph: &'static str, intent: Intent, active: bool) -> Choice {
    Choice {
        name: name.into(),
        glyph,
        intent,
        active,
    }
}
fn add(role: AssetRole) -> Choice {
    let (label, glyph) = Category::Role(role).spec();
    choice(format!("新建{label}"), glyph, Intent::Add(role), false)
}

impl Menu {
    fn choices(self, s: &Studio) -> Vec<Choice> {
        let state = &s.shell.work.production;
        use AssetRole::*;
        match self {
            Self::View => vec![
                choice(
                    "短剧主画布",
                    "clip",
                    Intent::Stage(Stage::Assets),
                    !state.list,
                ),
                choice(
                    "普通创作画布",
                    "project-mark",
                    Intent::Stage(Stage::Canvas),
                    false,
                ),
            ],
            Self::Add => vec![
                add(Character),
                add(Scene),
                add(Prop),
                choice("新建音频", "wave", Intent::Node(Kind::Audio), false),
                choice("本地上传", "import", Intent::Import, false),
            ],
            Self::Node => vec![
                add(Script),
                add(Storyboard),
                add(Character),
                add(Scene),
                add(Prop),
                choice("文本", "text", Intent::Node(Kind::Text), false),
                choice("图片", "image", Intent::Node(Kind::Image), false),
                choice("视频", "video", Intent::Node(Kind::Video), false),
                choice("音频", "wave", Intent::Node(Kind::Audio), false),
                add(Dialogue),
                choice("剪辑工作台", "filmstrip", Intent::Stage(Stage::Edit), false),
            ],
            Self::Category => CATEGORIES
                .iter()
                .map(|&cat| {
                    let (label, glyph) = cat.spec();
                    choice(label, glyph, Intent::Filter(cat), cat == state.category)
                })
                .collect(),
            Self::Group => {
                let mut items = vec![choice(
                    "全部编组",
                    "group",
                    Intent::Group(None),
                    state.group.is_none(),
                )];
                for (&id, g) in &s.board.groups {
                    items.push(choice(
                        &g.title,
                        "group",
                        Intent::Group(Some(id)),
                        state.group == Some(id),
                    ));
                }
                items
            }
            Self::Tools => vec![
                choice(
                    "工作流模板",
                    "template",
                    Intent::Tool(hub::Tool::Template),
                    false,
                ),
                choice("局部修改", "brush", Intent::Tool(hub::Tool::Retouch), false),
                choice("图片转场景", "cube", Intent::Tool(hub::Tool::Scene), false),
                choice("查看分镜列表", "video", Intent::Stage(Stage::Shots), false),
                choice("剪辑工作台", "filmstrip", Intent::Stage(Stage::Edit), false),
            ],
            Self::Edit(id) => {
                let Some(node) = s.board.get(id) else {
                    return Vec::new();
                };
                let mut items = vec![choice("在画布中定位", "aim", Intent::Reveal, false)];
                for role in [
                    Character, Scene, Prop, Script, Dialogue, Storyboard, Note, Plain,
                ] {
                    if role.allows(node.kind) && !matches!(node.kind, Kind::Video | Kind::Audio) {
                        let (label, glyph) = Category::Role(role).spec();
                        let label = if role == Plain {
                            if node.kind == Kind::Text {
                                "文本"
                            } else {
                                "图片"
                            }
                        } else {
                            label
                        };
                        items.push(choice(
                            format!("归为{label}"),
                            glyph,
                            Intent::Reclassify(id, role),
                            node.role() == role,
                        ));
                    }
                }
                items
            }
        }
    }
}

impl Studio {
    fn production_choose(&mut self, index: usize, tx: &mut Tx) {
        let Some((menu, _)) = self.shell.work.production.menu else {
            return;
        };
        self.shell.work.production.close_menu();
        let choices = menu.choices(self);
        let Some(c) = choices.get(index) else {
            return;
        };
        tx.blur();
        match c.intent {
            Intent::Stage(stage) => self.enter_stage(stage),
            Intent::Add(role) => self.add_asset(role, None, ""),
            Intent::Node(kind) => self.add_node(kind),
            Intent::Filter(cat) => self.shell.work.production.set_category(cat),
            Intent::Group(id) => {
                self.shell.work.production.group = id;
                self.shell.work.production.page = 0;
            }
            Intent::Tool(tool) => self.choose_tool(tool, tx),
            Intent::Reclassify(id, role) => self.mark_asset(id, role),
            Intent::Import => {
                if self.shell.work.stage == Stage::AssetList {
                    self.enter_stage(Stage::Assets);
                }
                self.pick(None, tx);
            }
            Intent::Reveal => {
                if let Menu::Edit(id) = menu {
                    let [w, h] = self.editor.viewport.get();
                    self.locate_asset(id, w, h);
                }
            }
        }
        tx.instant();
    }

    pub(super) fn production_menu_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        let Some((which, _)) = self.shell.work.production.menu else {
            return false;
        };
        let n = which.choices(self).len();
        let state = &mut self.shell.work.production;
        match e.key {
            Key::Escape => state.close_menu(),
            Key::Up | Key::Down | Key::Tab => {
                let up = e.key == Key::Up || (e.key == Key::Tab && e.mods.shift);
                state.hot = menu::advance(state.hot, n, up, |_| true);
            }
            Key::Enter => {
                let i = state.hot.unwrap_or(0);
                self.production_choose(i, tx);
            }
            _ => {}
        }
        tx.instant();
        true
    }
}

pub(in crate::studio::shell) fn popover(s: &Studio, w: f32, h: f32, root: El) -> El {
    let state = &s.shell.work.production;
    let Some((which, [x, y])) = state.menu else {
        return root;
    };
    let choices = which.choices(s);
    let width = 196.;
    let pitch = metrics::ROW;
    let max_rows = (((h - metrics::TITLE_BAR - 40.) / pitch).floor() as usize).max(1);
    let visible = choices.len().min(max_rows).max(1);
    let height = pitch * visible as f32 + space::XS;
    let x = x.clamp(space::XS, w - width - space::XS);
    let y = if matches!(which, Menu::Node | Menu::Tools) {
        y - height - space::XS
    } else {
        y
    };
    let y = y.clamp(
        metrics::TITLE_BAR + space::XS,
        (h - height - space::SM).max(metrics::TITLE_BAR + space::XS),
    );
    let mut list = rune::col()
        .size(width - space::XS, height - space::XS)
        .clip_rounded(radius::ELEMENT)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        });
    let hot = state.hot;
    for (i, item) in choices.into_iter().enumerate() {
        let selected = hot == Some(i);
        let mut row = menu::item(
            format!("production-choice-{i}"),
            &item.name,
            [width - space::XS, pitch],
            true,
            selected,
            move |s: &mut Studio, tx| s.production_choose(i, tx),
        )
        .shrink_by(0.)
        .on_hover_change(move |s: &mut Studio, on, tx| {
            if on {
                s.shell.work.production.hot = Some(i);
                tx.instant();
            }
        })
        .child(icon(item.glyph, font::SECTION, INK).absolute(space::SM, 10.))
        .child(
            txt(&item.name, font::BODY, INK, 38., space::XS)
                .single_line()
                .max_w(width - 80.)
                .truncate_fade(),
        );
        if item.active {
            row = row.child(icon("check", 15., INK).absolute(width - 39., 10.));
        }
        list = list.child(row);
    }
    let panel = menu::panel(
        "production-menu",
        [x, y, width, height],
        state.transition.read(true),
    )
    .child(super::super::panel_backing(width, height))
    .child(list.absolute(space::XXS, space::XXS));
    let overlay = box_at(0., 0., w, h)
        .key("production-popup")
        .modal_tx(true, |s: &mut Studio, tx| {
            s.shell.work.production.close_menu();
            tx.instant();
        })
        .key_layer(Studio::production_menu_key)
        .child(
            super::super::scrim(w, h).on_press(|s: &mut Studio, tx: &mut Tx| {
                s.shell.work.production.close_menu();
                tx.instant();
            }),
        )
        .child(panel);
    root.child(overlay)
}
