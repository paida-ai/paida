use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    View,
    Add,
    Node,
    Category,
    Group,
    Tools,
    Style,
    Ratio,
    Theme,
    StoryView(Id),
    StoryExport(Id, Id),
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
    AssetCard(Id),
    CreateVariant(Id),
    Reuse(Id),
    Tool(hub::Tool),
    Import,
    Style(Option<&'static str>),
    Ratio(Option<&'static str>),
    Theme(Appearance),
    Story(Id, Id, storyboard::Action),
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
    pub(super) fn width(self) -> f32 {
        match self {
            Self::View => metrics::CANVAS_LIST,
            Self::Node => drama::MENU_WIDTH,
            Self::Tools => 240.,
            Self::StoryView(_) | Self::StoryExport(_, _) => 192.,
            Self::Ratio | Self::Style => 180.,
            _ => 196.,
        }
    }

    fn choices(self, s: &Studio) -> Vec<Choice> {
        let state = &s.shell.work.production;
        use AssetRole::*;
        match self {
            Self::View => Vec::new(),
            Self::Add => vec![
                add(Character),
                add(Scene),
                add(Prop),
                choice("新建音频", "wave", Intent::Node(Kind::Audio), false),
                choice(
                    "新建 3D 导演台",
                    "stage3d",
                    Intent::Node(Kind::Stage3D),
                    false,
                ),
                choice("本地上传", "import", Intent::Import, false),
            ],
            Self::Node => vec![
                choice("剧本", "book", Intent::Add(Script), false),
                choice("分镜故事板", "board", Intent::Add(Storyboard), false),
                choice("角色", "person", Intent::Add(Character), false),
                choice("场景", "panels", Intent::Add(Scene), false),
                choice("3D 导演台", "stage3d", Intent::Node(Kind::Stage3D), false),
                choice("文本", "text", Intent::Node(Kind::Text), false),
                choice("图片", "image", Intent::Node(Kind::Image), false),
                choice("视频", "video", Intent::Node(Kind::Video), false),
                choice("音频", "wave", Intent::Node(Kind::Audio), false),
                choice(
                    "多轨剪辑器",
                    "filmstrip",
                    Intent::Node(Kind::Timeline),
                    false,
                ),
            ],
            Self::StoryView(id) => {
                let tiled = state.stories.tiled.contains(&id);
                [(false, "单片段模式", "list"), (true, "平铺模式", "grid")]
                    .into_iter()
                    .map(|(on, name, ic)| {
                        choice(
                            name,
                            ic,
                            Intent::Story(id, 0, storyboard::Action::Tile(on)),
                            tiled == on,
                        )
                    })
                    .collect()
            }
            Self::StoryExport(id, video) => {
                use storyboard::Action;
                let mut options = Vec::new();
                if s.board.get(video).is_some_and(|n| n.roll.main().is_some()) {
                    options.push(choice(
                        "导出当前视频",
                        "download",
                        Intent::Story(id, video, Action::Download),
                        false,
                    ));
                }
                options.push(choice(
                    "导出分镜清单",
                    "list",
                    Intent::Story(id, video, Action::SaveList),
                    false,
                ));
                options.push(choice(
                    "编辑分镜脚本",
                    "book",
                    Intent::Story(id, video, Action::Notes),
                    false,
                ));
                options
            }
            Self::Style => {
                let current = s.drama_style();
                let mut list = vec![choice(
                    "无风格",
                    "close",
                    Intent::Style(None),
                    current.is_none(),
                )];
                for &name in Studio::drama_styles() {
                    list.push(choice(
                        name,
                        "palette",
                        Intent::Style(Some(name)),
                        current == Some(name),
                    ));
                }
                list
            }
            Self::Ratio => {
                let selected = s.drama_ratio();
                let mut list = vec![choice(
                    "默认比例",
                    "frame",
                    Intent::Ratio(None),
                    selected.is_none(),
                )];
                for name in Studio::drama_ratios() {
                    list.push(choice(
                        name,
                        "frame",
                        Intent::Ratio(Some(name)),
                        selected == Some(name),
                    ));
                }
                list
            }
            Self::Theme => [
                (Appearance::System, "跟随系统", "display"),
                (Appearance::Day, "白天", "day"),
                (Appearance::Night, "暗夜", "night"),
            ]
            .into_iter()
            .map(|(mode, name, ic)| {
                choice(name, ic, Intent::Theme(mode), s.shell.appearance == mode)
            })
            .collect(),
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
                for g in s.board.project_groups() {
                    let id = g.id;
                    let title = if s.board.has_multiple_canvases() {
                        let page = g
                            .members
                            .first()
                            .and_then(|id| s.board.source_name(*id))
                            .unwrap_or_default();
                        format!("{} · {page}", g.title)
                    } else {
                        g.title.clone()
                    };
                    items.push(choice(
                        title,
                        "group",
                        Intent::Group(Some(id)),
                        state.group == Some(id),
                    ));
                }
                items
            }
            Self::Tools => {
                let mut items = s
                    .saved_tools()
                    .map(|n| {
                        let (_, ic) = Category::of(n).spec();
                        let title = if s.board.get(n.id).is_some() {
                            format!("复用 · {}", n.title)
                        } else {
                            let source = s.board.source_name(n.id).unwrap_or("原画布");
                            format!("前往「{source}」复用 · {}", n.title)
                        };
                        choice(title, ic, Intent::Reuse(n.id), false)
                    })
                    .collect::<Vec<_>>();
                items.extend([
                    choice(
                        "工作流模板",
                        "template",
                        Intent::Tool(hub::Tool::Template),
                        false,
                    ),
                    choice("局部修改", "brush", Intent::Tool(hub::Tool::Retouch), false),
                    choice("图片转场景", "cube", Intent::Tool(hub::Tool::Scene), false),
                    add(Prop),
                    add(Dialogue),
                    add(Note),
                    choice("从本机导入素材", "import", Intent::Import, false),
                    choice("查看分镜列表", "video", Intent::Stage(Stage::Shots), false),
                    choice("剪辑工作台", "filmstrip", Intent::Stage(Stage::Edit), false),
                ]);
                items
            }
            Self::Edit(id) => {
                let Some(node) = s.board.project_node(id) else {
                    return Vec::new();
                };
                let mut items = vec![choice("在画布中定位", "aim", Intent::Reveal, false)];
                for role in [
                    Character, Scene, Prop, Script, Dialogue, Storyboard, Note, Plain,
                ] {
                    if role.allows(node.kind)
                        && !matches!(
                            node.kind,
                            Kind::Video | Kind::Audio | Kind::Stage3D | Kind::Timeline
                        )
                    {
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
                if node.kind == Kind::Image
                    && matches!(node.role(), Character | Scene | Prop)
                    && node.camera().is_none()
                {
                    items.push(choice(
                        "编辑资产锁定卡",
                        "lock",
                        Intent::AssetCard(id),
                        false,
                    ));
                    items.push(choice(
                        "创建变体（换装/换态）",
                        "copy",
                        Intent::CreateVariant(id),
                        false,
                    ));
                }
                items
            }
        }
    }
}

impl Studio {
    fn production_run(&mut self, menu: Menu, intent: Intent, tx: &mut Tx) {
        if !self
            .shell
            .work
            .production
            .menu
            .is_some_and(|(open, _)| open == menu)
        {
            return;
        }
        self.shell.work.production.close_menu();
        tx.blur();
        match intent {
            Intent::Stage(stage) => self.enter_stage(stage),
            Intent::Add(role) => self.add_asset(role, None, ""),
            Intent::Node(kind) => self.add_drama_media(kind),
            Intent::Style(style) => self.set_drama_style(style),
            Intent::Ratio(ratio) => self.set_drama_ratio(ratio),
            Intent::Reuse(id) => self.reuse_tool(id),
            Intent::Theme(mode) => {
                self.shell.appearance = mode;
                tx.set_color_scheme(appearance::native(mode));
                self.shell.save_device();
            }
            Intent::Filter(cat) => self.shell.work.production.set_category(cat),
            Intent::Group(id) => {
                self.shell.work.production.group = id;
                self.shell.work.production.page = 0;
            }
            Intent::Tool(tool) => self.choose_tool(tool, tx),
            Intent::Reclassify(id, role) => self.mark_asset(id, role),
            Intent::AssetCard(id) => self.open_asset_card(id, tx),
            Intent::CreateVariant(id) => self.open_variant_creator(id, tx),
            Intent::Import => {
                if self.shell.work.stage == Stage::AssetList {
                    self.enter_stage(Stage::Assets);
                }
                self.pick(None, tx);
            }
            Intent::Story(id, video, action) => self.run_story(id, video, action, tx),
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
        if which == Menu::View {
            return self.canvas_picker_key(e, tx);
        }
        let choices = which.choices(self);
        let n = choices.len();
        match e.key {
            Key::Escape => {
                self.shell.work.production.close_menu();
            }
            Key::Up | Key::Down | Key::Tab => {
                let up = e.key == Key::Up || (e.key == Key::Tab && e.mods.shift);
                let next = menu::advance(self.shell.work.production.hot, n, up, |_| true);
                self.shell.work.production.hot = next;
                if let Some(i) = next {
                    let key = choice_key(which, i);
                    tx.focus(&key, false);
                    tx.scroll_into_view(&key);
                }
            }
            Key::Enter => {
                let i = self.shell.work.production.hot.unwrap_or(0);
                if let Some(item) = choices.get(i) {
                    let intent = item.intent;
                    self.production_run(which, intent, tx);
                }
            }
            _ => {}
        }
        tx.instant();
        true
    }
}

// Automation and accessibility IDs are independent of visual ordering.
// Retain the established stage ID when inserting it into the first group.
fn choice_key(which: Menu, index: usize) -> String {
    let stable = if which == Menu::Node {
        match index {
            4 => 9,
            9 => 11,
            _ => index,
        }
    } else {
        index
    };
    format!("production-choice-{stable}")
}

fn render_row(which: Menu, i: usize, item: Choice, row_w: f32, pitch: f32, selected: bool) -> El {
    let key = choice_key(which, i);
    let intent = item.intent;
    let check_slot = if item.active { 15. + space::XS } else { 0. };
    let title_max_w = (row_w - 2. * space::SM - font::SECTION - space::XS - check_slot).max(48.);
    let mut content = rune::row()
        .size(row_w, pitch)
        .items_center()
        .px(space::SM)
        .gap(space::XS)
        .child(paida_ui::glyph::scaled(item.glyph, font::SECTION, INK).shrink_by(0.))
        .child(
            caption(
                &item.name,
                font::BODY,
                if item.active {
                    font::MEDIUM
                } else {
                    font::NORMAL
                },
                INK,
            )
            .max_w(title_max_w)
            .single_line()
            .truncate_fade(),
        )
        .child(el().grow(1.));
    if which == Menu::Node {
        let mut stack = rune::col().gap(space::XXS).child(
            caption(&item.name, font::CONTROL, font::MEDIUM, drama::MENU_TEXT).single_line(),
        );
        if i == 0 {
            stack = stack.child(label("放置剧本内容", font::CAPTION, LESS).single_line());
        }
        let tile = el()
            .size(metrics::HIT, metrics::HIT)
            .radius(radius::ELEMENT)
            .fill(c(drama::MENU_TILE))
            .center()
            .child(paida_ui::glyph::scaled(item.glyph, font::TITLE, drama::INK));
        content = rune::row()
            .size(row_w, pitch)
            .items_center()
            .px(space::SM)
            .gap(space::SM)
            .child(tile)
            .child(stack);
    }
    if item.active {
        content = content.child(paida_ui::glyph::scaled("check", 15., INK).shrink_by(0.));
    }
    menu::item(
        key,
        &item.name,
        [row_w, pitch],
        true,
        selected,
        move |s: &mut Studio, tx| s.production_run(which, intent, tx),
    )
    .shrink_by(0.)
    .on_hover_change(move |s: &mut Studio, on, tx| {
        if on {
            s.shell.work.production.hot = Some(i);
            tx.instant();
        }
    })
    .child(content)
}

pub(in crate::studio::shell) fn popover(s: &Studio, w: f32, h: f32, root: El) -> El {
    let state = &s.shell.work.production;
    let Some((which, [x, y])) = state.menu else {
        return root;
    };
    if which == Menu::View {
        return picker::view(s, w, h, [x, y], root);
    }
    let choices = which.choices(s);
    let width = which.width().min((w - 2. * space::XS).max(160.));
    let row_w = width - space::XS;
    let has_title = matches!(which, Menu::Node | Menu::Tools);
    let title_h = if has_title {
        metrics::HIT - space::XXS
    } else {
        0.
    };
    let popup_room = y - metrics::TITLE_BAR - 2. * space::XS - space::XXS;
    let pitch = if which == Menu::Node {
        // Keep the last item above the dock at laptop heights. At the minimum
        // window size the caption and 32pt glyph still have breathing room.
        ((popup_room - title_h - space::XS) / choices.len() as f32)
            .floor()
            .clamp(metrics::ROW + space::XXS, drama::MENU_PITCH)
    } else {
        metrics::ROW
    };
    let hot = state.hot;
    let (height, body) = {
        let room = if matches!(which, Menu::Node | Menu::Tools | Menu::Theme) {
            popup_room - title_h - space::XS
        } else {
            h - metrics::TITLE_BAR - title_h - 66.
        };
        let max_rows = ((room / pitch).floor() as usize).max(1);
        let visible = choices.len().min(max_rows).max(1);
        let height = title_h + pitch * visible as f32 + space::XS;
        let mut list = rune::col()
            .size(row_w, height - title_h - space::XS)
            .clip_rounded(radius::ELEMENT)
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .absolute(space::XXS, space::XXS + title_h);
        for (i, item) in choices.into_iter().enumerate() {
            list = list.child(render_row(which, i, item, row_w, pitch, hot == Some(i)));
        }
        (height, list)
    };
    let x = if which == Menu::Node {
        x + (metrics::PRODUCTION_DOCK[0] - width) * 0.5
    } else {
        x
    };
    let x = x.clamp(space::XS, (w - width - space::XS).max(space::XS));
    let y = if matches!(which, Menu::Node | Menu::Tools | Menu::Theme) {
        y - height - space::XS
    } else {
        y
    };
    let min_y = metrics::TITLE_BAR + space::XS;
    let y = y.clamp(min_y, (h - height - space::SM).max(min_y));
    let panel = menu::panel(
        "production-menu",
        [x, y, width, height],
        state.transition.read(true),
    )
    .border(space::HAIR, c(EDGE_SOFT))
    .child(super::super::panel_backing(width, height))
    .child(body);
    let panel = if has_title {
        let label = if which == Menu::Node {
            "添加节点"
        } else {
            "工具箱"
        };
        panel.child(txt(label, font::CAPTION, MUTED, space::MD, space::SM))
    } else {
        panel
    };
    let overlay = box_at(0., 0., w, h)
        .key("production-popup")
        .modal_tx(true, move |s: &mut Studio, tx| {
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
