//! Timeline drawing coordinates use the unscaled 1200 × 232 card.
//! The header and draggable body belong to the shared canvas surface.
use super::*;
use crate::canvas::TimelineItem;
use paida_ui::controls::ButtonExt;
use rune::{LineCap, Shape, SurfaceFit, canvas};

const LEFT: f32 = 40.;
const BASE_TRACK: f32 = 1160.;

fn glyph(name: &str, z: f32, color: tone::Swatch) -> El {
    let path = match name {
        "splice" => "M5 5H9V19H5 M19 5H15V19H19",
        "subtitles" => {
            "M6 5H18Q22 5 22 9V16Q22 20 18 20H6Q2 20 2 16V9Q2 5 6 5 M10 10C5 7 5 18 10 15 M18 10C13 7 13 18 18 15"
        }
        _ => return icon(name, 16. * z, color),
    };
    let symbol = Shape::new().stroke_svg(path, 1.95, LineCap::Round, c(color));
    canvas(symbol.view_box(24., 24.)).size(16. * z, 16. * z)
}

pub(super) fn button(id: Id, name: &str, title: &str, action: Option<Action>, control: El) -> El {
    let key = format!("timeline-{name}-{id}");
    let button = control.key(key.clone()).label(title.to_owned());
    let button = if let Some(action) = action {
        button
            .button_role()
            .focus_ring(1.5, 1., c(ink::ACTION.focus))
            .cursor(Cursor::Pointer)
            .hover(c(ink::ACTION.hover))
            .press(c(ink::ACTION.pressed))
            .press_scale(tone::duration::PRESS_SCALE)
            .on_press(move |s: &mut Studio, tx: &mut Tx| act(s, id, action, tx))
    } else {
        button.role("button").disabled(true).cursor(Cursor::Default)
    };
    paida_ui::hint::<Studio>(button, &key, title)
}

#[derive(Clone, Copy)]
struct Layout {
    id: Id,
    z: f32,
    win: Window,
    extent: f32,
}

impl Layout {
    fn box_at(self, x: f32, y: f32, w: f32, h: f32) -> El {
        box_at(x * self.z, y * self.z, w * self.z, h * self.z)
    }
    fn mark(self, name: &str, title: &str, x: f32, y: f32, action: Option<Action>) -> El {
        let z = self.z;
        let image = glyph(
            name,
            z,
            if action.is_some() {
                ink::INK
            } else {
                ink::MUTED
            },
        );
        button(
            self.id,
            name,
            title,
            action,
            self.box_at(x - 14., y - 14., 28., 28.)
                .radius(6. * z)
                .center()
                .child(if action.is_some() {
                    image
                } else {
                    image.layer_opacity(0.28)
                }),
        )
    }
    fn tool(self, name: &str, title: &str, x: f32, width: f32, action: Option<Action>) -> El {
        button(
            self.id,
            name,
            title,
            action,
            self.box_at(x, 9., width, 30.)
                .radius(6. * self.z)
                .center()
                .child(label(title, 12. * self.z, ink::INK).single_line()),
        )
    }
    fn toolbar(self, s: &Studio, info: &TimelineInfo, root: El) -> El {
        let (id, z) = (self.id, self.z);
        let state = &s.timeline;
        let extra = self.extent - BASE_TRACK;
        let center = extra * 0.5;
        let mine = state.owner == Some(id);
        let current = if mine { state.cursor } else { 0. };
        let selected = mine.then_some(state.selected).flatten();
        let position = info.videos.iter().position(|v| Some(v.node_id) == selected);
        let local = selected
            .and_then(|source| s.board.get(source))
            .filter(|n| n.roll.main().is_some());
        let running = state.running(id);
        let active = info.duration > 0.;
        let play = if running { "pause" } else { "play" };
        let muted = mine && state.silent;
        let (export_tip, export_action) = export::available(s, id, info);
        let mut row = root
            .child(self.mark(
                "splice",
                if local.is_some() {
                    "重剪选中镜头"
                } else {
                    "请选择当前画布上有主候选的视频进行重剪"
                },
                32.,
                24.,
                local.map(|_| Action::Recut),
            ))
            .child(self.mark(
                "trash",
                if selected.is_some() {
                    "从剪辑中移除所选素材，保留原文件"
                } else {
                    "先选择要移除的片段"
                },
                68.,
                24.,
                selected.map(|_| Action::Remove),
            ))
            .child(self.mark(
                "undo",
                "撤销上一次剪辑",
                104.,
                24.,
                s.can_undo_timeline(id).then_some(Action::Undo),
            ))
            .child(self.mark(
                "redo",
                "恢复上一次剪辑",
                140.,
                24.,
                s.can_redo_timeline(id).then_some(Action::Redo),
            ))
            .child(button(
                id,
                "subtitle",
                "智能识别字幕尚未接入",
                None,
                self.box_at(158., 9., 120., 30.)
                    .child(glyph("subtitles", z, ink::MUTED).absolute(4. * z, 7. * z))
                    .child(
                        self.box_at(25., 0., 73., 30.)
                            .center()
                            .child(label("智能识别字幕", 12. * z, ink::MUTED).single_line()),
                    )
                    .child(icon("sparkle", 13. * z, tone::BRAND).absolute(102. * z, 8.5 * z))
                    .layer_opacity(0.28),
            ))
            .child(button(
                id,
                "play",
                if !active {
                    "添加视频或声音后播放"
                } else if running {
                    "暂停预览 · 空格"
                } else {
                    "播放预览 · 空格"
                },
                active.then_some(Action::Play),
                self.box_at(512. + center, 8., 30., 32.)
                    .radius(6. * z)
                    .center()
                    .child(glyph(play, z, ink::INK)),
            ))
            .child(
                self.box_at(548. + center, 8., 147., 32.)
                    .center()
                    .key(format!("timeline-time-{id}"))
                    .child(
                        label(
                            format!("{}  /  {}", stamp(current), stamp(info.duration)),
                            14. * z,
                            tone::MUTED,
                        )
                        .single_line(),
                    ),
            )
            .child(self.zoom(
                if mine {
                    state.scale.unwrap_or(DEFAULT_ZOOM)
                } else {
                    DEFAULT_ZOOM
                },
                active,
            ))
            .child(self.mark(
                if muted { "mute" } else { "volume" },
                if muted {
                    "恢复剪辑预览声音"
                } else {
                    "静音剪辑预览"
                },
                1047. + extra,
                24.,
                active.then_some(Action::Sound),
            ))
            .child(self.mark("download", export_tip, 1079. + extra, 24., export_action))
            .child(button(
                id,
                "expand",
                if state.screen.open {
                    "返回画布"
                } else {
                    "全屏编辑"
                },
                Some(Action::Expand),
                self.box_at(1100. + extra, 8., 86., 32.)
                    .radius(6. * z)
                    .child(
                        glyph(
                            if state.screen.open { "close" } else { "expand" },
                            z,
                            ink::INK,
                        )
                        .absolute(6. * z, 8. * z),
                    )
                    .child(
                        self.box_at(25., 0., 52., 32.).center().child(
                            label(
                                if state.screen.open {
                                    "返回画布"
                                } else {
                                    "全屏编辑"
                                },
                                12. * z,
                                ink::INK,
                            )
                            .single_line(),
                        ),
                    ),
            ));
        if !info.videos.is_empty() || !info.audio.is_empty() {
            row = row
                .child(self.tool(
                    "append",
                    "＋ 添加素材",
                    289.,
                    86.,
                    Some(Action::Add(Choice::Video)),
                ))
                .child(self.tool(
                    "soundtrack",
                    "＋ 添加声音",
                    379.,
                    86.,
                    Some(Action::Add(Choice::Audio)),
                ));
        }
        if let Some(i) = position {
            row = row
                .child(self.mark(
                    "left",
                    "将片段前移 · Shift + ←",
                    729. + center,
                    24.,
                    (i > 0).then_some(Action::Shift(true)),
                ))
                .child(self.mark(
                    "right",
                    "将片段后移 · Shift + →",
                    760. + center,
                    24.,
                    (i + 1 < info.videos.len()).then_some(Action::Shift(false)),
                ))
                .child(self.tool(
                    "replace",
                    "替换",
                    779. + center,
                    45.,
                    Some(Action::Add(Choice::Replace(info.videos[i].node_id))),
                ));
            if local.is_some_and(|n| n.roll.len() > 1) {
                row = row.child(self.tool(
                    "take",
                    "切换选片",
                    828. + center,
                    76.,
                    Some(Action::Take),
                ));
            }
        }
        row
    }

    fn zoom(self, value: f32, active: bool) -> El {
        let (id, z) = (self.id, self.z);
        let key = format!("timeline-scale-{id}");
        let control = self
            .box_at(940. + self.extent - BASE_TRACK, 10., 80., 28.)
            .key(key.clone())
            .role("slider")
            .label("缩放时间尺")
            .range_value(f64::from(value), 0., 1.)
            .range_step(0.05)
            .child(rect(0., 13. * z, 80. * z, 2. * z, z, ink::TRACK))
            .child(rect(
                0.,
                13. * z,
                80. * value * z,
                2. * z,
                z,
                ink::TRACK_FILL,
            ))
            .child(
                rect(
                    (80. * value - 4.5) * z,
                    9.5 * z,
                    9. * z,
                    9. * z,
                    4.5 * z,
                    ink::CARD,
                )
                .border(z, c(ink::TRACK_FILL)),
            );
        let control = if active {
            control
                .focus_ring(1., 0., c(ink::ACTION.focus))
                .cursor(Cursor::Pointer)
                .on_set_value(move |s: &mut Studio, at, tx| scale(s, id, at as f32, tx))
                .on_drag(move |s: &mut Studio, d, tx| {
                    if d.phase == Phase::Down {
                        d.data = value;
                    }
                    let at = if d.cancelled() {
                        d.data
                    } else {
                        d.x / (80. * z)
                    };
                    scale(s, id, at, tx);
                })
        } else {
            control.disabled(true).layer_opacity(0.82)
        };
        paida_ui::hint::<Studio>(
            control,
            &key,
            if active {
                "缩放时间尺"
            } else {
                "添加素材后可以缩放时间尺"
            },
        )
    }

    fn ruler(self, duration: f64, cursor: f64) -> El {
        let (id, z, win) = (self.id, self.z, self.win);
        let mut ruler = self
            .box_at(LEFT, 48., self.extent, 36.)
            .clip_rounded(0.)
            .child(self.box_at(0., 35., self.extent, 1.).fill(c(ink::TRACK)));
        let tick = major_tick(win.span);
        let step = tick / 8.;
        let begin = (win.start / step).floor().max(0.) as usize;
        for i in begin..begin.saturating_add(176) {
            let time = i as f64 * step;
            let x = win.fraction(time) * self.extent;
            if x > self.extent - 0.1 {
                break;
            }
            if x < 0. {
                continue;
            }
            let full = i % 8 == 0;
            if full {
                let title = if tick < 1. {
                    format!("{:02}:{:04.1}", (time / 60.) as usize, time % 60.)
                } else {
                    format!("{:02}:{:02}", (time / 60.) as usize, (time % 60.) as usize)
                };
                ruler = ruler.child(
                    self.box_at(x + 4., 0., 66., 18.).child(
                        label(title, 10. * z, tone::MUTED)
                            .single_line()
                            .absolute(0., 2. * z),
                    ),
                );
            }
            let height = if full { 11. } else { 6. };
            ruler = ruler.child(self.box_at(x, 36. - height, 1., height).fill(c(ink::TRACK)));
        }
        let key = format!("timeline-ruler-{id}");
        ruler = ruler.key(key.clone()).role("slider").label("剪辑时间尺");
        if duration > 0. {
            ruler = ruler
                .cursor(Cursor::Pointer)
                .focus_ring(1., 0., c(ink::ACTION.focus))
                .range_value(cursor, 0., duration)
                .range_step(1. / 24.)
                .on_set_value(move |s: &mut Studio, at, tx| {
                    transport::seek(s, id, at, false, false);
                    tx.instant();
                })
                .on_drag(move |s: &mut Studio, d, tx| {
                    if !bind(s, id) {
                        return;
                    }
                    if d.phase == Phase::Down {
                        d.data = s.timeline.cursor as f32;
                        s.timeline.drag_window = Some(win);
                    }
                    let range = s.timeline.drag_window.unwrap_or(win);
                    let at = if d.cancelled() {
                        f64::from(d.data)
                    } else {
                        range.time(d.x / (self.extent * z))
                    };
                    let rough = d.phase != Phase::Up;
                    transport::seek(s, id, at, false, rough);
                    if !rough {
                        s.timeline.drag_window = None;
                    }
                    tx.instant();
                });
        } else {
            ruler = ruler.disabled(true);
        }
        paida_ui::hint::<Studio>(
            ruler,
            &key,
            if duration > 0. {
                "拖动定位，方向键逐帧查看"
            } else {
                "添加素材后拖动播放头"
            },
        )
    }

    fn track(self, s: &Studio, info: &TimelineInfo, root: El) -> El {
        let (id, z) = (self.id, self.z);
        let active = s.timeline.owner == Some(id);
        let visible = !active || !s.timeline.picture_hidden;
        let has_clips = !info.videos.is_empty();
        let mut root = root.child(self.mark(
            if visible { "eye" } else { "eye-off" },
            if visible {
                "隐藏预览画面，继续播放声音"
            } else {
                "显示预览画面"
            },
            20.,
            130.,
            has_clips.then_some(Action::Eye),
        ));
        let add = button(
            id,
            "add",
            "添加素材",
            Some(Action::Add(Choice::Video)),
            self.box_at(44., 90., self.extent - 10., 80.)
                .radius(4. * z)
                .center()
                .fill(c(ink::SEGMENTS))
                .border(z, c(ink::TRACK))
                .child(
                    label("＋ 添加素材", 13. * z, ink::PLACEHOLDER)
                        .single_line()
                        .layer_opacity(0.56),
                ),
        );
        if has_clips {
            let mut track = self
                .box_at(LEFT, 90., self.extent - 4., 80.)
                .clip_rounded(4. * z);
            track = track.child(
                self.box_at(4., 0., self.extent - 10., 80.)
                    .radius(4. * z)
                    .fill(c(ink::SEGMENTS)),
            );
            for cue in &info.videos {
                if cue.duration <= 0. {
                    continue;
                }
                let start = self.win.fraction(cue.start) * self.extent;
                let end = self.win.fraction(cue.end()) * self.extent;
                let x = start.max(2.);
                let width = end.min(self.extent - 4.) - x - 2.;
                if width < 0.6 {
                    continue;
                }
                track = track.child(self.clip(s, *cue, width, visible).absolute(x * z, 0.));
            }
            root = root.child(track);
            if let Some(cue) = info.videos.iter().find(|v| v.duration <= 0.) {
                root = root.child(button(
                    id,
                    "waiting",
                    "选择未选片镜头，可从剪辑中移除",
                    Some(Action::Select(cue.node_id)),
                    self.box_at(51., 100., 184., 32.)
                        .radius(6. * z)
                        .center()
                        .fill(c(ink::CARD))
                        .child(label(
                            format!("镜头 {} · 待选片", cue.node_id),
                            12. * z,
                            ink::MUTED,
                        )),
                ));
            }
        } else {
            root = root.child(add);
        }
        for (index, cue) in info.audio.iter().enumerate() {
            let y = 174. + index as f32 * 25.;
            let muted = active && s.timeline.muted.contains(&cue.node_id);
            let sound = button(
                id,
                &format!("lane-mute-{}", cue.node_id),
                if muted {
                    "恢复这条声音轨"
                } else {
                    "静音这条声音轨"
                },
                Some(Action::MuteLane(cue.node_id)),
                self.box_at(7., y - 1., 26., 24.)
                    .radius(4. * z)
                    .center()
                    .child(glyph(if muted { "mute" } else { "volume" }, z, ink::MUTED)),
            );
            root = root.child(sound);
            let width =
                (self.win.fraction(cue.duration) * self.extent).clamp(42., self.extent - 10.);
            let Some(source) = s.board.get(cue.node_id) else {
                continue;
            };
            let mut body = self
                .box_at(44., y, width, 22.)
                .radius(4. * z)
                .clip_rounded(4. * z)
                .fill(c(tone::ACCENT_SOFT));
            if let Some(asset) = &source.audio {
                let bars = ((width / 4.).floor() as usize).min(asset.peaks.len());
                for i in 0..bars {
                    let size =
                        2. + f32::from(asset.peaks[i * asset.peaks.len() / bars]) / 255. * 16.;
                    body = body.child(
                        self.box_at(2. + i as f32 * 4., 11. - size / 2., 2., size)
                            .fill(c(tone::BLUE).alpha(0.46)),
                    );
                }
            }
            let title = if source.title.is_empty() {
                "声音"
            } else {
                source.title.as_str()
            };
            body = body.child(
                self.box_at(6., 0., width - 12., 22.).center().child(
                    label(title, 11. * z, ink::INK)
                        .max_w((width - 14.) * z)
                        .single_line()
                        .truncate_fade(),
                ),
            );
            if muted {
                body = body.layer_opacity(0.46);
            }
            if active && s.timeline.selected == Some(cue.node_id) {
                body = body.border(1.5 * z, c(ink::INK));
            }
            root = root.child(button(
                id,
                &format!("sound-{}", cue.node_id),
                title,
                Some(Action::Select(cue.node_id)),
                body,
            ));
        }
        root
    }

    fn clip(self, s: &Studio, cue: TimelineItem, width: f32, visible: bool) -> El {
        let (id, z) = (self.id, self.z);
        let Some(source) = s.board.project_node(cue.node_id) else {
            return el();
        };
        let mut card = el()
            .size(width * z, 80. * z)
            .clip_rounded(5. * z)
            .radius(5. * z)
            .fill(c(tone::MEDIA));
        if let Some(clip) = source.roll.main()
            && visible
        {
            let poster = s.source_picture(&clip.poster(), 112.);
            card = card.child(
                self.box_at(0., 0., width, 80.)
                    .pixels_fit(poster.pixels(), SurfaceFit::Fill),
            );
        }
        let title = if source.title.is_empty() {
            "视频"
        } else {
            source.title.as_str()
        };
        if width > 24. {
            card = card.child(
                self.box_at(0., 57., width, 23.)
                    .fill(c(tone::MEDIA).alpha(0.7))
                    .child(
                        label(title, 12. * z, tone::ON_MEDIA)
                            .max_w((width - 12.) * z)
                            .single_line()
                            .truncate_fade()
                            .absolute(6. * z, 3. * z),
                    ),
            );
        }
        if s.timeline.owner == Some(id) && s.timeline.selected == Some(cue.node_id) {
            card = card.border(2. * z, c(ink::INK));
        }
        button(
            id,
            &format!("clip-{}", cue.node_id),
            &format!("{} · {:.2} 秒", title, cue.duration),
            Some(Action::Select(cue.node_id)),
            card,
        )
    }
}

fn scale(s: &mut Studio, id: Id, value: f32, tx: &mut Tx) {
    if !bind(s, id) || !value.is_finite() {
        return;
    }
    let t = &mut s.timeline;
    let old = t.window(id, t.snapshot.duration);
    let ratio = f64::from(old.fraction(t.cursor)).clamp(0., 1.);
    t.scale = Some(value.clamp(0., 1.));
    let window = t.window(id, t.snapshot.duration);
    t.offset =
        (t.cursor - window.span * ratio).clamp(0., (t.snapshot.duration - window.span).max(0.));
    tx.instant();
}

fn major_tick(span: f64) -> f64 {
    let desired = (span / 10.).max(0.1);
    let base = 10_f64.powf(desired.log10().floor());
    [1., 2., 5., 10.]
        .into_iter()
        .map(|step| step * base)
        .find(|step| *step >= desired)
        .unwrap_or(1.)
}

pub(super) fn stamp(t: f64) -> String {
    let seconds = t.max(0.).floor() as u64;
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

pub(in crate::studio) fn view(s: &Studio, node: &Node, zoom: f32) -> El {
    let [w, h] = node.size.map(|v| v * zoom);
    fit(s, node, w, h)
}

pub(super) fn fit(s: &Studio, node: &Node, w: f32, h: f32) -> El {
    let z = (w / 1200.).min(h / 232.);
    let id = node.id;
    let root = el()
        .key(format!("timeline-axis-{id}"))
        .size(w, h)
        .radius(24. * z)
        .clip_rounded(24. * z)
        .fill(c(ink::CARD))
        .border(z, c(ink::TRACK));
    if z < 0.07 {
        return root;
    }
    let Some(info) = s.board.timeline(id) else {
        return root;
    };
    let win = s.timeline.window(id, info.duration);
    let extent = w / z - LEFT;
    let layout = Layout { id, z, win, extent };
    let cursor = if s.timeline.owner == Some(id) {
        s.timeline.cursor
    } else {
        0.
    };
    let x = LEFT + win.fraction(cursor).clamp(0., 1.) * (extent - 3.);
    let bottom = if info.audio.is_empty() {
        178.
    } else {
        174. + 25. * info.audio.len() as f32
    };
    let body = el().size(w, 232. * z).absolute(0., (h - 232. * z) * 0.5);
    let body = layout
        .toolbar(s, &info, body)
        .child(layout.ruler(info.duration, cursor));
    let body = layout
        .track(s, &info, body)
        .child(
            rect((x - 0.5) * z, 55. * z, z, (bottom - 55.) * z, 0., ink::INK)
                .key(format!("timeline-head-{id}")),
        )
        .child(rect(
            (x - 3.) * z,
            48. * z,
            6. * z,
            16. * z,
            3. * z,
            ink::INK,
        ));
    if info.duration <= 0. {
        return root.child(body);
    }
    let handle = layout
        .box_at(x - 5., 48., 10., bottom - 48.)
        .key(format!("timeline-grab-{id}"))
        .label("拖动播放头")
        .cursor(Cursor::Pointer)
        .on_drag(move |s: &mut Studio, d, tx| {
            if !bind(s, id) {
                return;
            }
            if d.phase == Phase::Down {
                d.data = s.timeline.cursor as f32;
                s.timeline.drag_window = Some(win);
            }
            let origin = f64::from(d.data);
            let range = s.timeline.drag_window.unwrap_or(win);
            let target = if d.cancelled() {
                origin
            } else {
                origin + f64::from(d.dx / (extent * z)) * range.span
            };
            let rough = d.phase != Phase::Up;
            transport::seek(s, id, target, false, rough);
            if !rough {
                s.timeline.drag_window = None;
            }
            tx.instant();
        });
    root.child(body.child(handle))
}
