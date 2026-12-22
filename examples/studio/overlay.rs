use super::*;
use Dialog as D;

impl Desk {
    pub fn dismiss(&mut self) {
        self.providers.sheet = None;
        self.pending_creation = None;
        self.motion.forget();
        if matches!(self.dialog, D::Compare | D::Asset(_))
            && self.tv.place == Some(transport::Source::Preview)
        {
            self.stop_media()
        }
        self.dialog = D::None;
        if self.is_canvas() {
            self.edit_ui().pending_ref = None;
            self.edit_ui().placement = None;
            self.edit_ui().source = None;
            self.edit_ui().wire = None;
            self.edit_ui().hover_template = None;
        }
    }
}
pub fn show(s: &Desk, w: f32, h: f32, mut page: El) -> El {
    let v = s.dialog;
    if matches!(v, D::Settings(_)) || (v == D::None && s.motion.settings.at() > 0.) {
        page = preferences::show(s, page, w, h);
    } else if v != D::None {
        let under = matches!(v, D::New(_) | D::Tab(_, _, _) | D::AllTabs);
        let alert = match v {
            D::New(x) => pop_new(x, w),
            D::Tab(p, x, y) => pop_tab(s, p, x, y, w, h),
            D::AllTabs => pop_all(s, w, h),
            D::Zoom => tools::zoom(s, w, h),
            D::Templates => start::templates(s, w, h),
            _ => {
                let (label, width, height): (&str, f32, f32) = match v {
                    D::CreateTrial => ("确认生成", 523., 396.),
                    D::Approval => ("助手操作权限", 448., 296.),
                    D::Help => ("帮助与快捷键", 525., 432.),
                    D::Search => ("查找项目与素材", 574., 519.),
                    D::Skills => ("创作技能", 385., 418.),
                    D::Folder => ("关联本地文件夹", 518., 372.),
                    D::Project => ("打开项目", 530., 472.),
                    D::BoardName => ("重命名项目", 404., 217.),
                    D::ChatReference | D::Reference => ("选择参考素材", 746., 557.),
                    D::AddShot => ("添加片段", 746., 557.),
                    D::Asset(a) => (s.display_name(a), 620., 488.),
                    D::Tasks => ("任务中心", 524., 423.),
                    D::Memory => ("项目记忆", 508., 342.),
                    D::Layers => ("图层编辑", 488., 486.),
                    D::Scene => ("新建一集", 420., 220.),
                    D::BoardList => ("选择画布", 495., 444.),
                    D::Compare => ("比较候选", 808., 390.),
                    D::Panorama => ("全景取景", 796., 518.),
                    D::Mask => ("局部修改", 724., 542.),
                    D::Work(i) => (TOOLS[i].1, 532., 401.),
                    D::Plan(_) => ("试拍确认", 484., 376.),
                    D::Batch => ("批量试拍", 506., 513.),
                    D::Trim => ("裁剪片段", 490., 413.),
                    D::Dialogue => ("对白与声音", 500., 367.),
                    D::Shot => ("片段要求", 534., 474.),
                    D::Export => ("导出本集", 535., 484.),
                    D::Delivery => ("交付检查", 559., 436.),
                    _ => unreachable!(),
                };
                let height = height.min(h - 58.);
                let bw = width - 48.;
                let bh = height - 82.;
                let contents = match v {
                    D::CreateTrial => creation_page::review(s, bw, bh),
                    D::Approval => agent::permission(s, bw),
                    D::Layers => node_extras::layers(s, bw, bh),
                    D::Tasks => jobs::tasks(s, bw, bh),
                    D::Plan(target) => jobs::controls(s, target, bw, bh),
                    D::Mask | D::Compare | D::Work(_) | D::Panorama | D::Asset(_) => {
                        tools::draw(s, bw, bh)
                    }
                    D::Shot | D::Batch | D::Trim | D::Dialogue | D::Export | D::Delivery => {
                        delivery::view(s, bw, bh)
                    }
                    _ => panels::view(s, bw, bh),
                };
                rect(
                    (w - width) / 2.,
                    (h - height) / 2.,
                    width,
                    height,
                    18.,
                    SURF,
                )
                .border(1., c(OUTLINE))
                .elevation(WINDOW_SHADOW)
                .clip_rounded(18.)
                .child(title(label, 17., 24., 19.))
                .child(
                    tool("dismiss-modal", "close", "关闭", 31., 31., |s| {
                        s.dismiss()
                    })
                    .absolute(width - 49., 13.),
                )
                .child(contents.absolute(24., 62.))
            }
        };
        if !under {
            page =
                page.child(box_at(0., 0., w, h).fill(c(SCRIM).alpha(appearance::dim(0.63, 0.32))))
        }
        page = page.child(
            alert
                .key("app-popup")
                .role("dialog")
                .modal(true, |s: &mut Desk| s.dismiss()),
        );
    }
    if let Some((_, message)) = &s.toast {
        let width = (message.chars().count() as f32 * 14. + 48.).min(w - 100.);
        let top = if s.creation().is_some() {
            BAR + space::XL
        } else {
            h - 87.
        };
        page = page.child(
            box_at((w - width) / 2., top, width, 39.)
                .radius(19.5)
                .fill(c(HOVER))
                .border(1., c(PRESSED))
                .elevation(POPOVER_SHADOW)
                .center()
                .child(label(message, font::BODY, INK)),
        );
    }
    page
}
pub fn popup(x: f32, y: f32, w: f32, h: f32) -> El {
    rect(x, y, w, h, 12., MENU)
        .elevation(POPOVER_SHADOW)
        .border(1., c(SLOT))
}
pub fn option(name: &str, ic: &str, w: f32, job: impl Fn(&mut Desk) + 'static) -> El {
    hit(format!("pick-{name}"), name, w, 38., job)
        .hover(c(HOVER))
        .radius(7.)
        .child(icon(ic, 17., INK).absolute(12., 10.))
        .child(txt(
            trim(name, ((w - 49.) / 13.) as usize),
            13.,
            INK,
            40.,
            9.,
        ))
}
fn pop_new(x: f32, w: f32) -> El {
    popup(x.min(w - 185.), 42., 172., 91.)
        .child(option("新建画布项目", "frame", 160., |s| s.start()).absolute(6., 6.))
        .child(option("新建对话创作", "sparkle", 160., |s| s.new_chat("")).absolute(6., 46.))
}
fn pop_tab(s: &Desk, p: Page, x: f32, y: f32, w: f32, h: f32) -> El {
    let bw = 208.;
    let mut menu = popup(x.clamp(10., w - bw - 10.), y.clamp(6., h - 232.), bw, 221.);
    for (i, (caption, icon)) in [
        ("刷新视图", "reset"),
        ("关闭", "close"),
        ("关闭其他标签页", "panels"),
        ("关闭右侧标签页", "right"),
        ("项目文件夹", "folder"),
    ]
    .into_iter()
    .enumerate()
    {
        let off = match i {
            2 => s.tabs.order.len() == 1,
            3 => s.tabs.order.last() == Some(&p),
            4 => matches!(p, Page::Chat(_)),
            _ => false,
        };
        let btn = option(caption, icon, bw - 12., move |s| {
            s.dismiss();
            match i {
                0 => {
                    s.visit(p);
                    s.fit();
                    s.active().list_scroll = 0.
                }
                1 => s.close_page(p),
                2 | 3 => {
                    s.stop_media();
                    s.tabs.other(p, i == 3);
                    s.settings[2..5].fill(false);
                }
                _ => {
                    s.visit(p);
                    s.dialog = D::Folder;
                }
            }
        });
        let item = if off {
            btn.inert().layer_opacity(0.38)
        } else {
            btn
        };
        menu = menu.child(item.absolute(6., 7. + i as f32 * 41. + if i >= 4 { 5. } else { 0. }));
    }
    menu.child(border(10., 171., bw - 20., 1.))
}
fn pop_all(s: &Desk, w: f32, h: f32) -> El {
    let len = s.tabs.order.len();
    let max = ((h - 92.) / 40.) as usize;
    let mut p = popup(w - 302., 44., 270., 40. * len.min(max) as f32 + 16.);
    for (i, label) in s.tabs.order.iter().rev().take(max).enumerate() {
        let k = *label;
        p = p.child(
            option(&s.tab_name(k), "panels", 258., move |s| s.visit(k))
                .absolute(6., 7. + i as f32 * 40.),
        )
    }
    p
}
