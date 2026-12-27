use super::*;
use rune::{Shape, canvas};

const PAPER: tone::Swatch = tone::INK;
const SUB: tone::Swatch = tone::LESS;
const DIM: tone::Swatch = tone::MUTED;
const LINE: tone::Swatch = tone::EDGE;
const BG: tone::Swatch = tone::PANEL;
const ACCENT: tone::Swatch = tone::BLUE;
const SIDE: f32 = 284.;
const X: f32 = 18.;

fn choice(
    name: &str,
    key: &str,
    ico: &str,
    w: f32,
    active: bool,
    act: impl Fn(&mut Studio) + 'static,
) -> El {
    let col = if active { ACCENT } else { tone::SECONDARY };
    let mut pill = row()
        .key(key.to_owned())
        .button_role()
        .label(name.to_owned())
        .size(w, 34.)
        .center()
        .gap(6.)
        .radius(9.)
        .cursor(Cursor::Pointer)
        .hover(c(tone::ACCENT_ACTIVE))
        .fill(c(if active {
            tone::ACCENT_SOFT
        } else {
            tone::PAPER
        }))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            act(s);
            tx.instant()
        });
    if !ico.is_empty() {
        pill = pill.child(glyph(ico, 16., col));
    }
    pill.child(label(name, 13., col))
}
fn divider(y: f32) -> El {
    el().size(SIDE - X * 2., 1.).absolute(X, y).fill(c(LINE))
}
fn action(text: &str, ico: &str, y: f32, enabled: bool) -> El {
    let mut item = row()
        .button_role()
        .key("confirm-picture")
        .disabled(!enabled)
        .label(text.to_owned())
        .absolute(X, y)
        .size(SIDE - 2. * X, 43.)
        .radius(12.)
        .center()
        .gap(9.)
        .fill(c(if enabled { ACCENT } else { tone::SLOT }));
    let fg = if enabled {
        tone::ON_PRIMARY
    } else {
        tone::DISABLED
    };
    if enabled {
        item = item.cursor(Cursor::Pointer).hover(c(tone::LINK)).on_press(
            |s: &mut Studio, tx: &mut Tx| {
                s.submit_picture(false);
                tx.instant();
            },
        );
    }
    item.child(glyph(ico, 18., fg)).child(label(text, 14., fg))
}
fn slider(
    key: &str,
    caption: &str,
    value: f32,
    w: f32,
    update: impl Fn(&mut Studio, f32) + 'static,
) -> El {
    let x = (w - 14.) * value.clamp(0., 1.) + 7.;
    el().key(key.to_owned())
        .role("slider")
        .label(caption.to_owned())
        .size(w, 24.)
        .cursor(Cursor::Pointer)
        .child(
            el().fill(c(tone::EDGE_STRONG))
                .size(w, 4.)
                .absolute(0., 10.)
                .radius(2.),
        )
        .child(
            el().fill(c(ACCENT))
                .size(x, 4.)
                .absolute(0., 10.)
                .radius(2.),
        )
        .child(
            el().fill(c(tone::INK))
                .size(14., 14.)
                .radius(7.)
                .absolute(x - 7., 5.),
        )
        .on_drag(move |s: &mut Studio, d, tx| {
            update(s, ((d.x - 7.) / (d.w - 14.).max(1.)).clamp(0., 1.));
            tx.instant();
        })
}
fn prompt(sheet: &Sheet, y: f32, placeholder: &str) -> El {
    el().size(SIDE - X * 2., 58.)
        .absolute(X, y)
        .fill(c(tone::BG))
        .border(1., c(tone::OUTLINE))
        .radius(10.)
        .child(
            text_input(&sheet.prompt, TextStyle::new(14., 400.))
                .on_edit(|s: &mut Studio| {
                    &mut s.lab.sheet.as_mut().expect("active picture field").prompt
                })
                .key("image-instruction")
                .label("本次图片修改要求")
                .placeholder(placeholder, c(tone::PLACEHOLDER))
                .color(c(PAPER))
                .caret(c(ACCENT), c(tone::SELECTION))
                .size(SIDE - X * 2. - 22., 35.)
                .absolute(11., 11.),
        )
}
fn paint_tools(sheet: &Sheet, p: &Paint, h: f32, mut panel: El) -> El {
    let modes = [
        ("画笔", "brush", Tool::Brush),
        ("擦除", "erase", Tool::Erase),
        ("平移", "hand", Tool::Hand),
    ];
    panel = panel.child(label("绘制选区", 15., PAPER).absolute(X, 19.));
    for (i, (name, ico, tool)) in modes.into_iter().enumerate() {
        panel = panel.child(
            choice(
                name,
                &format!("mask-{ico}"),
                ico,
                78.,
                p.tool == tool,
                move |s| {
                    if let Some(p) = s.lab.paint() {
                        p.tool = tool;
                    }
                },
            )
            .absolute(X + i as f32 * 85., 54.),
        );
    }
    panel = panel
        .child(label("笔刷直径", 13., SUB).absolute(X, 108.))
        .child(
            label(
                format!(
                    "{} px",
                    (p.diameter * p.source_size[0].min(p.source_size[1]) as f32)
                        .round()
                        .max(1.)
                ),
                13.,
                ACCENT,
            )
            .absolute(205., 108.),
        )
        .child(
            slider(
                "brush-size",
                "笔刷直径",
                p.diameter * 2.,
                248.,
                |s, v| {
                    if let Some(p) = s.lab.paint() {
                        p.change_size(v * 0.5);
                    }
                },
            )
            .absolute(X, 129.),
        )
        .child(divider(166.))
        .child(label("修改方式", 15., PAPER).absolute(X, 181.));
    for (i, (title, mode)) in [
        ("局部调色", Edit::Tint),
        ("柔焦", Edit::Blur),
        ("AI 重绘", Edit::Inpaint),
    ]
    .into_iter()
    .enumerate()
    {
        panel = panel.child(
            choice(
                title,
                &format!("edit-{i}"),
                "",
                78.,
                p.edit == mode,
                move |s| {
                    if let Some(p) = s.lab.paint() {
                        p.adjust(mode);
                    }
                },
            )
            .absolute(X + i as f32 * 85., 215.),
        );
    }
    let ai = p.edit == Edit::Inpaint;
    if ai {
        panel = panel
            .child(label("修改要求", 13., SUB).absolute(X, 262.))
            .child(prompt(sheet, 285., "描述选区内的新内容…"))
            .child(
                label(
                    if sheet.has_service {
                        "生成时发送原图、蒙版和修改要求"
                    } else {
                        "请先连接重绘服务，可先导出蒙版"
                    },
                    12.,
                    if sheet.has_service {
                        SUB
                    } else {
                        tone::WARNING
                    },
                )
                .absolute(X, 352.),
            );
    } else {
        if p.edit == Edit::Tint {
            for (i, swatch) in tone::artwork::TINTS.into_iter().enumerate() {
                let val = swatch.resolve(false);
                let value = [(val >> 16) as u8, (val >> 8) as u8, val as u8];
                panel = panel.child(
                    el().key(format!("tone-{i}"))
                        .button_role()
                        .label(format!("色板 {}", i + 1))
                        .size(30., 30.)
                        .center()
                        .absolute(X + 36. * i as f32, 264.)
                        .radius(15.)
                        .cursor(Cursor::Pointer)
                        .border(1.6, c(if p.colour == value { PAPER } else { BG }))
                        .child(el().size(22., 22.).radius(11.).fill(c(swatch)))
                        .on_press(move |s: &mut Studio, tx: &mut Tx| {
                            if let Some(p) = s.lab.paint() {
                                p.colour = value;
                                p.preview = true;
                                p.refresh();
                            }
                            tx.instant();
                        }),
                );
            }
        } else {
            panel =
                panel.child(label("模糊涂抹的区域，保留原始透明度", 12., SUB).absolute(X, 271.));
        }
        panel = panel
            .child(label("强度", 13., SUB).absolute(X, 309.))
            .child(label(format!("{:.0}%", p.amount * 100.), 13., ACCENT).absolute(216., 309.))
            .child(
                slider("edit-amount", "修改强度", p.amount, 248., |s, v| {
                    if let Some(p) = s.lab.paint() {
                        p.amount = v;
                        p.preview = true;
                        p.refresh();
                    }
                })
                .absolute(X, 330.),
            );
    }
    let allowed = !p.active().is_empty()
        && (!ai || sheet.has_service && !sheet.prompt.text.trim().is_empty());
    panel
        .child(
            choice(
                "导出蒙版到画布",
                "export-mask",
                "export",
                248.,
                false,
                |s| s.submit_picture(true),
            )
            .absolute(X, h - 106.),
        )
        .child(action(
            if ai {
                "重绘并新建图片"
            } else {
                "生成新图片"
            },
            "star",
            h - 60.,
            allowed,
        ))
}
fn scene_tools(sheet: &Sheet, p: &Projector, h: f32, mut panel: El) -> El {
    if let Some(method) = p.method {
        let choices = [
            ("已有全景", "直接环视 2∶1 全景图", Method::Existing, "pano"),
            ("快速构图", "未拍范围以网格标示", Method::Frame, "grid"),
            ("AI 扩景", "发送给扩景服务并修缝", Method::Extend, "star"),
        ];
        panel = panel.child(label("建立场景", 15., PAPER).absolute(X, 18.));
        for (i, (text, detail, pick, icon)) in choices.into_iter().enumerate() {
            let can = match pick {
                Method::Existing => sheet.dims[0] == sheet.dims[1] * 2,
                Method::Extend => sheet.has_service,
                _ => true,
            };
            let chosen = method == pick;
            let mut item = el()
                .key(format!("scene-method-{i}"))
                .button_role()
                .disabled(!can)
                .label(text)
                .absolute(X, 51. + 64. * i as f32)
                .size(248., 56.)
                .radius(12.)
                .fill(c(if chosen { tone::PAPER } else { tone::SURF }))
                .border(1., c(if chosen { tone::BLUE } else { tone::EDGE }))
                .child(glyph(icon, 19., if chosen { ACCENT } else { SUB }).absolute(14., 18.))
                .child(
                    label(
                        text,
                        14.,
                        if chosen {
                            ACCENT
                        } else if can {
                            PAPER
                        } else {
                            DIM
                        },
                    )
                    .absolute(44., 7.),
                )
                .child(
                    label(
                        match pick {
                            Method::Extend if !can => "请先配置扩景服务",
                            Method::Existing if !can => "当前原图不是 2∶1 全景图",
                            _ => detail,
                        },
                        12.,
                        if can { SUB } else { DIM },
                    )
                    .absolute(44., 29.),
                );
            if chosen {
                item = item.child(glyph("check", 15., ACCENT).absolute(219., 11.));
            }
            if can {
                item = item
                    .cursor(Cursor::Pointer)
                    .hover(c(tone::ROW.hover))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        if let Some(p) = s.lab.sphere() {
                            p.method = Some(pick);
                            p.send(false);
                        }
                        tx.instant();
                    });
            }
            panel = panel.child(item);
        }
        if method == Method::Extend {
            panel = panel
                .child(label("场景描述  ·  可选", 13., SUB).absolute(X, 255.))
                .child(prompt(sheet, 278., "例如，雨后的霓虹街道…"))
                .child(label("空白处由 AI 推测，建议用英文描述", 12., SUB).absolute(X, 349.));
        } else {
            panel = panel
                .child(
                    label(
                        if method == Method::Frame {
                            "保留原图的视角，便于试镜头。"
                        } else {
                            "直接使用原全景，不重新生成。"
                        },
                        13.,
                        SUB,
                    )
                    .absolute(X, 260.),
                )
                .child(label("场景可环视、变焦并拍照到画布。", 13., SUB).absolute(X, 286.));
        }
        panel.child(action(
            if method == Method::Extend {
                "扩景并创建场景"
            } else {
                "创建 3D 场景"
            },
            "pano",
            h - 60.,
            true,
        ))
    } else {
        panel = panel
            .child(label("相机", 15., PAPER).absolute(X, 20.))
            .child(label("取景画幅", 13., SUB).absolute(X, 61.));
        for (i, (name, aspect)) in [
            ("16∶9", Aspect::Wide),
            ("9∶16", Aspect::Vertical),
            ("1∶1", Aspect::Square),
        ]
        .into_iter()
        .enumerate()
        {
            panel = panel.child(
                choice(
                    name,
                    &format!("aspect-{i}"),
                    "",
                    78.,
                    p.aspect == aspect,
                    move |s| {
                        if let Some(p) = s.lab.sphere() {
                            p.aspect = aspect;
                            p.send(false);
                        }
                    },
                )
                .absolute(X + i as f32 * 85., 85.),
            );
        }
        for (i, (name, v, min, max)) in [
            ("水平", p.lens.yaw, -180., 180.),
            ("俯仰", p.lens.pitch, -89., 89.),
            ("视野", p.lens.fov, 24., 115.),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 151. + 71. * i as f32;
            panel = panel
                .child(label(name, 13., SUB).absolute(X, y))
                .child(label(format!("{v:.0}°"), 13., ACCENT).absolute(210., y))
                .child(
                    slider(
                        &format!("angle-{i}"),
                        name,
                        (v - min) / (max - min),
                        248.,
                        move |s, t| {
                            if let Some(p) = s.lab.sphere() {
                                let value = min + (max - min) * t;
                                match i {
                                    0 => p.lens.yaw = value,
                                    1 => p.lens.pitch = value,
                                    _ => p.lens.fov = value,
                                }
                                p.send(true);
                                p.finish_at = Some(Instant::now() + Duration::from_millis(150));
                            }
                        },
                    )
                    .absolute(X, y + 23.),
                );
        }
        let [pw, ph] = p.aspect.size();
        panel
            .child(divider(363.))
            .child(label(format!("PNG  ·  {pw} × {ph}"), 13., SUB).absolute(X, 381.))
            .child(action("拍照到画布", "camera", h - 60., true))
    }
}

fn scene_input(layer: El) -> El {
    layer
        .cursor(Cursor::Grab)
        .pointer_buttons([PointerButton::Middle])
        .on_drag(|s: &mut Studio, d, tx| {
            if let Some(p) = s.lab.sphere() {
                p.navigate(d);
            }
            if d.phase == Phase::Up {
                s.commit_camera();
            }
            tx.instant();
        })
        .on_wheel(|s: &mut Studio, e, tx| {
            if let Some(p) = s.lab.sphere() {
                p.zoom((e.dy * 0.004).clamp(-0.6, 0.6).exp());
            }
            tx.wake_after(Duration::from_millis(155));
            tx.instant();
            true
        })
        .on_magnify(|s: &mut Studio, e, tx| {
            if let Some(p) = s.lab.sphere() {
                p.zoom(1. + e.delta);
            }
            tx.wake_after(Duration::from_millis(155));
            tx.instant();
            true
        })
}
pub(in crate::studio) fn card(s: &Studio, id: Id, w: f32, h: f32) -> Option<El> {
    if !s.lab.in_card(id) {
        return None;
    }
    let Stage::Sphere(p) = &s.lab.sheet.as_ref()?.view else {
        return None;
    };
    // Once selected, keep the orbit gesture even before the first frame.
    let px = if p.pixels.size().0 == 0 {
        s.still_card(id, s.session.board.get(id)?.image.as_deref()?, 384.)
    } else {
        p.pixels.clone()
    };
    Some(scene_input(
        el().size(w, h)
            .radius(11.)
            .clip_rounded(11.)
            .key(format!("node-body-{id}"))
            .pixels_fit(&px, SurfaceFit::Fill),
    ))
}
fn paint_stage(p: &Paint, w: f32, h: f32, mut area: El) -> El {
    let size = [w, h];
    let [x, y, iw, ih] = p.bounds(size);
    let mut img = el()
        .size(iw, ih)
        .absolute(x, y)
        .pixels_fit(&p.input, SurfaceFit::Stretch);
    if p.layer.size().0 != 0 {
        img = img.child(
            el().absolute(0., 0.)
                .size(iw, ih)
                .pixels_fit(&p.layer, SurfaceFit::Stretch),
        );
    }
    area = area.child(img);
    if let Some([cx, cy]) = p.cursor
        && p.tool != Tool::Hand
        && cx >= x
        && cx <= x + iw
        && cy >= y
        && cy <= y + ih
    {
        let d = (p.diameter * iw.min(ih)).max(3.);
        area = area.child(
            el().size(d + 2., d + 2.)
                .radius(d + 2.)
                .border(1., c(tone::SHADE).alpha(0.72))
                .absolute(cx - d / 2. - 1., cy - d / 2. - 1.)
                .child(el().size(d, d).radius(d).absolute(1., 1.).border(
                    1.3,
                    c(if p.tool == Tool::Erase {
                        tone::MEDIA_WARNING
                    } else {
                        tone::ON_MEDIA
                    }),
                )),
        );
    }
    area.child(
        el().size(w, h)
            .absolute(0., 0.)
            .key("mask-surface")
            .label("绘制修改蒙版")
            .cursor(if p.tool == Tool::Hand {
                Cursor::Grab
            } else {
                Cursor::Crosshair
            })
            .pointer_buttons([PointerButton::Middle, PointerButton::Secondary])
            .on_pointer_move_local(|s: &mut Studio, ev, tx| {
                if let Some(p) = s.lab.paint() {
                    p.cursor = Some([ev.x, ev.y]);
                }
                tx.instant();
            })
            .on_hover_change(|s: &mut Studio, over, tx| {
                if !over && let Some(p) = s.lab.paint() {
                    p.cursor = None;
                    tx.instant();
                }
            })
            .on_drag(|s: &mut Studio, d, tx| {
                let space = s.lab.space;
                if let Some(p) = s.lab.paint() {
                    p.drag(d, tx, space);
                }
            })
            .on_wheel(move |s: &mut Studio, e, tx| {
                if let Some(p) = s.lab.paint() {
                    p.magnify([e.x, e.y], size, (e.dy * 0.004).clamp(-0.6, 0.6).exp());
                }
                tx.instant();
                true
            })
            .on_magnify(move |s: &mut Studio, e, tx| {
                if let Some(p) = s.lab.paint() {
                    p.magnify([e.x, e.y], size, 1. + e.delta);
                }
                tx.instant();
                true
            }),
    )
}

pub(in crate::studio) fn view(s: &Studio, w: f32, h: f32) -> El {
    let mut root = el().size(w, h).fill(c(tone::BG));
    let Some(sheet) = s.lab.sheet.as_ref() else {
        return root.center().child(label("正在读取图片…", 15., SUB)).child(
            button("close-picture", "返回画布", 104., Studio::leave_sheet).absolute(20., 17.),
        );
    };
    let (title, hint) = match &sheet.view {
        Stage::Edit(_) => ("局部修改", "滚轮缩放  ·  空格拖动画面  ·  右键擦除"),
        Stage::Sphere(p) if p.method.is_some() => {
            ("图片转 3D 场景", "拖动原图调整方位  ·  滚轮调整范围")
        }
        _ => ("场景取景", "拖动环视  ·  滚轮变焦  ·  方向键微调"),
    };
    let panel_h = h - 82.;
    let left = w - SIDE - 52.;
    let height = panel_h - 56.;
    let mut area = el()
        .size(left, height)
        .absolute(18., 64.)
        .radius(15.)
        .fill(c(tone::MEDIA))
        .border(1., c(tone::EDGE))
        .clip_rounded(15.);
    let mut panel = el()
        .key("picture-settings")
        .size(SIDE, panel_h)
        .absolute(w - SIDE - 18., 64.)
        .fill(c(BG))
        .border(1., c(tone::EDGE))
        .radius(16.);
    let mut bottom = row().items_center().gap(5.).absolute(18., h - 56.).h(38.);
    let external = sheet.work(false).service_capability();
    let title_room = if external.is_some() {
        w - 770.
    } else {
        w - 670.
    };
    if let Some(capability) = external {
        let node_id = sheet.id;
        root = root.child(
            button("lab-generation-options", "生成参数", 98., move |s| {
                if let Some(sheet) = s.lab.sheet.as_ref()
                    && sheet.id == node_id
                    && sheet.work(false).service_capability() == Some(capability)
                {
                    s.review_picture(node_id, capability, sheet.prompt.text.clone());
                }
            })
            .absolute(w - 446., 14.),
        );
    }
    root = root
        .child(
            row()
                .key("close-picture")
                .button_role()
                .label("返回画布")
                .cursor(Cursor::Pointer)
                .absolute(18., 14.)
                .size(103., 36.)
                .radius(10.)
                .center()
                .gap(5.)
                .hover(c(tone::PAPER))
                .child(glyph("left", 15., PAPER))
                .child(label("返回画布", 14., PAPER))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.leave_sheet();
                    tx.instant();
                }),
        )
        .child(
            el().size(1., 18.)
                .absolute(137., 23.)
                .fill(c(tone::EDGE_STRONG)),
        )
        .child(label(title, 16., PAPER).absolute(154., 20.))
        .child(button("lab-services", "生成服务", 98., Studio::configure).absolute(w - 340., 14.))
        .child(
            label(&sheet.title, 13., SUB)
                .size(title_room.clamp(0., 440.), 24.)
                .truncate()
                .absolute(302., 22.),
        )
        .child(
            label(
                format!("{} × {}  ·  原图保留", sheet.dims[0], sheet.dims[1]),
                13.,
                SUB,
            )
            .absolute(w - 214., 22.),
        );
    match &sheet.view {
        Stage::Edit(p) => {
            area = paint_stage(p, left, height, area);
            panel = paint_tools(sheet, p, panel_h, panel);
            bottom = bottom
                .child(icon("mask-undo", "undo", "撤回涂抹", false, |s, _| {
                    if let Some(p) = s.lab.paint() {
                        p.back(false);
                    }
                }))
                .child(icon("mask-redo", "redo", "重做涂抹", false, |s, _| {
                    if let Some(p) = s.lab.paint() {
                        p.back(true);
                    }
                }))
                .child(icon(
                    "mask-clear",
                    "trash",
                    "清空选区",
                    false,
                    |s, _| {
                        if let Some(p) = s.lab.paint() {
                            p.clear();
                        }
                    },
                ))
                .child(el().size(1., 17.).fill(c(LINE)))
                .child(icon("mask-fit", "fit", "适应窗口", false, |s, _| {
                    if let Some(p) = s.lab.paint() {
                        p.reset();
                    }
                }))
                .child(label(format!(" {:.0}% ", 100. * p.zoom), 13., SUB));
            if p.edit != Edit::Inpaint {
                bottom = bottom.child(choice(
                    if p.preview {
                        "查看选区"
                    } else {
                        "预览效果"
                    },
                    "mask-preview",
                    "compare",
                    104.,
                    p.preview,
                    |s| {
                        if let Some(p) = s.lab.paint() {
                            p.preview = !p.preview;
                            p.refresh();
                        }
                    },
                ));
            }
        }
        Stage::Sphere(p) => {
            panel = scene_tools(sheet, p, panel_h, panel);
            let aspect = if p.method.is_some() {
                2.
            } else {
                p.aspect.ratio()
            };
            let width = (left - 30.).min((height - 30.) * aspect);
            let ht = width / aspect;
            let mut scene = el()
                .key("panorama-view")
                .size(width, ht)
                .absolute((left - width) * 0.5, (height - ht) * 0.5)
                .fill(c(tone::SLOT))
                .radius(7.)
                .clip_rounded(7.)
                .center();
            if p.pixels.size().0 > 0 {
                scene = scene.pixels_fit(&p.pixels, SurfaceFit::Stretch);
            } else {
                scene = scene.child(label("正在计算视角…", 13., SUB));
            }
            if p.method != Some(Method::Existing) {
                scene = scene_input(scene);
            }
            area = area.child(scene);
            let mut guides = Shape::new();
            let x = left / 2.;
            let y = height / 2.;
            if p.method.is_none() {
                for i in 1..=2 {
                    let k = i as f32 / 3. - 0.5;
                    let tint = c(tone::ON_MEDIA).alpha(0.17);
                    guides = guides
                        .stroke(
                            vec![[x + k * width, y - ht / 2.], [x + k * width, y + ht / 2.]],
                            1.,
                            tint,
                        )
                        .stroke(
                            vec![[x - width / 2., y + k * ht], [x + width / 2., y + k * ht]],
                            1.,
                            tint,
                        );
                }
                area = area.child(canvas(guides).size(left, height).absolute(0., 0.));
            }
            bottom = bottom
                .child(choice(
                    "重置视角",
                    "reset-lens",
                    "fit",
                    105.,
                    false,
                    |s| {
                        if let Some(p) = s.lab.sphere() {
                            p.origin();
                        }
                        s.commit_camera();
                    },
                ))
                .child(label(
                    format!(
                        "  {:.0}°  /  {:.0}°  ·  视野 {:.0}°",
                        p.lens.yaw, p.lens.pitch, p.lens.fov
                    ),
                    13.,
                    SUB,
                ));
        }
    }
    if left > 620. {
        root = root.child(label(hint, 12., tone::LESS).absolute(left - 230., h - 46.));
    }
    root = root.child(area).child(panel).child(bottom);
    if !s.session.jobs.message.is_empty()
        && s.session.jobs.changed.elapsed() < Duration::from_secs(5)
    {
        root = root.child(
            el().size((left - 54.).min(450.), 34.)
                .absolute(40., h - 116.)
                .center()
                .radius(10.)
                .fill(c(tone::MENU).alpha(0.96))
                .child(label(&s.session.jobs.message, 13., tone::SECONDARY).truncate()),
        );
    }
    root
}

pub(in crate::studio) fn status(s: &Studio, w: f32, h: f32, root: El) -> El {
    let mut bar = shell()
        .key("picture-events")
        .size(312., 42.)
        .absolute(w - 334., h - 65.);
    if let Some((task, _)) = s.session.jobs.picture_task() {
        let msg = s
            .session
            .jobs
            .receipt(task)
            .map(|r| r.message.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("正在处理图片");
        bar = bar
            .child(
                label(msg, 13., ACCENT)
                    .size(193., 23.)
                    .truncate()
                    .absolute(15., 11.),
            )
            .child(
                button("stop-picture", "停止", 79., move |s| {
                    s.session.jobs.cancel(task);
                })
                .absolute(226., 5.),
            );
    } else if let Some((id, _)) = s.lab.result {
        bar = bar
            .child(label("新素材已添加到画布", 13., PAPER).absolute(15., 11.))
            .child(
                choice(
                    "定位结果",
                    "locate-picture",
                    "fit",
                    106.,
                    true,
                    move |s| s.center_result(id),
                )
                .absolute(201., 4.),
            );
    } else if s.lab.retry.is_some() {
        bar = bar
            .child(label("上次修改未完成", 13., SUB).absolute(15., 11.))
            .child(
                button("retry-picture", "继续编辑", 102., |s| {
                    if let Some(sheet) = s.lab.retry.take()
                        && Lab::valid(&sheet, &s.session)
                    {
                        s.lab.sheet = Some(sheet);
                        s.lab.expanded = true;
                    }
                })
                .absolute(160., 5.),
            )
            .child(
                icon("dismiss-retry", "close", "放弃草稿", false, |s, _| {
                    s.lab.retry = None
                })
                .absolute(269., 4.),
            );
    } else {
        return root;
    }
    root.child(bar)
}
