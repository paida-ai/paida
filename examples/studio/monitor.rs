use super::*;
use rune::Phase;
use transport::{Source, code};

pub fn page(s: &Desk, w: f32, h: f32, cut: bool) -> El {
    let ep = s.sequence();
    let sh = s.shot();
    let bottom = if cut { 204. } else { 179. };
    let area = h - bottom - 118.;
    let ww = w - 46.;
    let stage = s.stage();
    let compare = !cut && s.state().compare;
    let pic = if cut { sh.picture() } else { sh.sample() };
    let pw = (if compare { 0.5 * (ww - 10.) } else { ww }).min(area * 16. / 9.);
    let ph = pw * 0.5625;
    let px = if compare {
        (ww - 2. * pw - 10.) / 2.
    } else {
        (ww - pw) / 2.
    };
    let py = (area - ph) / 2.;
    let mut player = rect(23., 52., ww, area, 11., MEDIA).clip_rounded(11.);
    if compare {
        player = player
            .child(s.img(sh.picture(), px, py, pw, ph, 8.))
            .child(badge(
                format!("已选用 · V{}", sh.chosen + 1),
                px + 10.,
                py + 10.,
                97.,
            ));
    }
    let x = if compare { px + pw + 10. } else { px };
    player = player
        .child(transport::screen(s, Source::Screen, pic, pw, ph, 5.).absolute(x, py))
        .child(hit("screen", "播放或暂停", pw, ph, |s| s.toggle_screen()).absolute(x, py))
        .child(badge(
            format!(
                "片段 {:02}  ·  V{}",
                ep.active + 1,
                if cut { sh.chosen + 1 } else { sh.preview + 1 }
            ),
            x + 10.,
            py + 10.,
            103.,
        ));
    if cut && !sh.line.text.is_empty() && s.settings[0] {
        player = player.child(
            center(trim(&sh.line.text, 35), 15., ON_MEDIA, pw, 30.)
                .fill(c(MEDIA).alpha(0.5))
                .absolute(px, py + ph - 43.),
        );
    }
    let mut body = el()
        .size(w, h)
        .child(shots::heading(s, w, stage).absolute(0., 0.))
        .child(player)
        .child(controls(s, ww, cut).absolute(23., 52. + area));
    if cut {
        body = body.child(timeline(s, ww).absolute(23., h - bottom - 6.))
    } else {
        body = body
            .child(variants(s, ww).absolute(23., h - bottom - 7.))
            .child(strip(s, ww).absolute(23., h - 114.));
    }
    body
}
fn badge(v: String, x: f32, y: f32, w: f32) -> El {
    box_at(x, y, w, 25.)
        .radius(radius::SMALL)
        .center()
        .fill(c(MEDIA).alpha(0.71))
        .child(label(v, font::CAPTION, ON_MEDIA))
}
impl Desk {
    pub fn next_clip(&mut self, n: isize) {
        if self.sequence().shots.is_empty() {
            return;
        }
        let i = self
            .sequence()
            .active
            .saturating_add_signed(n)
            .min(self.sequence().shots.len() - 1);
        if self.stage() == Stage::Cut {
            self.stop_media();
            self.seq().active = i;
            self.active().cursor = 0.;
        } else {
            self.open_shot(i)
        }
    }
    pub fn locate_time(&mut self, sec: f64) {
        if self.sequence().shots.is_empty() {
            return;
        }
        let mut at = sec;
        if self.stage() == Stage::Cut {
            let list = &self.sequence().shots;
            let mut j = 0;
            while j + 1 < list.len() && at >= list[j].length() {
                at -= list[j].length();
                j += 1;
            }
            if j != self.sequence().active {
                self.stop_media();
                self.seq().active = j;
                self.active().cursor = 0.;
            }
        }
        if self.tv.place != Some(Source::Screen) {
            self.toggle_screen()
        }
        self.tv.pause();
        self.seek_to(at / self.tv.len.max(0.04));
    }
    pub fn time_display(&self) -> (f64, f64) {
        let shot = self.shot();
        let current = self.state().cursor;
        if self.stage() == Stage::Cut {
            return (
                self.sequence().offset() + current,
                self.sequence().duration(),
            );
        }
        let len = if shot.preview != shot.chosen {
            duration(shot.sample())
        } else {
            shot.length()
        };
        (current, len)
    }
}
fn controls(s: &Desk, w: f32, cut: bool) -> El {
    let (now, total) = s.time_display();
    let p = (now / total.max(0.04)).clamp(0., 1.) as f32 * w;
    let running = s.tv.running && s.tv.place == Some(Source::Screen);
    let k = s.sequence().active;
    let mut panel = el()
        .size(w, 60.)
        .child(rect(0., 10., w, 3., 2., PRESSED))
        .child(rect(0., 10., p, 3., 2., INK))
        .child(rect(p - 3.5, 8., 7., 7., 4., INK))
        .child(
            box_at(0., 3., w, 17.)
                .key("seek")
                .cursor(Cursor::Pointer)
                .on_drag(move |s: &mut Desk, d, tx| {
                    s.locate_time((d.x / w) as f64 * total);
                    tx.instant()
                }),
        )
        .child(txt(
            format!("{}   /   {}", code(now), code(total)),
            12.,
            LESS,
            0.,
            32.,
        ))
        .child(
            tool("go-back", "prev", "上一片段", 31., 30., |s| {
                s.next_clip(-1)
            })
            .absolute(w / 2. - 60., 24.),
        )
        .child(
            tool(
                "play-screen",
                if running { "pause" } else { "play" },
                "播放或暂停",
                34.,
                32.,
                |s| s.toggle_screen(),
            )
            .absolute(w / 2. - 17., 23.),
        )
        .child(
            tool("go-forward", "next", "下一片段", 31., 30., |s| {
                s.next_clip(1)
            })
            .absolute(w / 2. + 29., 24.),
        )
        .child(
            tool(
                "volume",
                if s.tv.audible { "volume" } else { "mute" },
                "播放声音",
                30.,
                30.,
                |s| s.tv.silence(),
            )
            .absolute(w - 76., 24.),
        )
        .child(
            tool("big-screen", "expand", "放大预览", 30., 30., |s| {
                s.dialog = Dialog::Zoom
            })
            .absolute(w - 34., 24.),
        );
    if cut {
        panel = panel.child(
            tool("cc", "sub", "显示或隐藏字幕", 30., 30., |s| {
                s.settings[0] = !s.settings[0]
            })
            .absolute(w - 116., 24.),
        );
    } else {
        panel = panel.child(
            tool(
                format!("cite-{k}"),
                "at",
                "添加到对话",
                30.,
                30.,
                |s| s.quote(s.shot().sample()),
            )
            .absolute(w - 116., 24.),
        );
    }
    panel
}
fn variants(s: &Desk, w: f32) -> El {
    let cur = s.shot();
    let on = cur.preview;
    let available = (w - 356.).max(178.);
    let n = (available / 72.).floor().max(2.) as usize;
    let base = (on + 1)
        .saturating_sub(n)
        .min(cur.choices.len().saturating_sub(n));
    let mut bar = el().size(w, 57.).child(title(
        format!("片段 {:02}", s.sequence().active + 1),
        13.,
        0.,
        19.,
    ));
    let mut x = 73.;
    for (i, &pic) in cur.choices.iter().enumerate().skip(base).take(n) {
        let cell = hit(
            format!("version-{i}"),
            format!("预览 V{}", i + 1),
            62.,
            39.,
            move |s| s.select_version(i),
        )
        .radius(7.)
        .border(if on == i { 1.5 } else { 0. }, c(INK))
        .child(s.img(pic, 3., 3., 56., 33., 4.))
        .child(
            rect(4., 19., 28., 16., 3., ON_PRIMARY)
                .fill(c(MEDIA).alpha(0.72))
                .center()
                .child(label(format!("V{}", i + 1), font::DETAIL, ON_MEDIA)),
        );
        bar = bar.child(cell.absolute(x, 8.));
        x += 69.;
    }
    if cur.choices.len() > n {
        bar = bar.child(
            tool("more-takes", "more", "查看更多版本", 26., 30., |s| {
                s.dialog = Dialog::Compare
            })
            .absolute(x, 14.),
        );
        x += 30.;
    }
    if cur.chosen == on {
        bar = bar.child(txt("已选用", font::CAPTION, SUCCESS, x + 9., 18.));
    } else {
        bar = bar.child(
            btn(
                "adopt",
                &format!("选用 V{}", on + 1),
                82.,
                32.,
                true,
                |s| s.adopt(),
            )
            .absolute(x + 4., 12.),
        );
    }
    bar.child(
        btn("shot-preferences", "调整要求", 86., 33., false, |s| {
            s.dialog = Dialog::Shot
        })
        .absolute(w - 167., 12.),
    )
    .child(
        btn("retake", "试拍", 71., 33., true, |s| {
            s.dialog = Dialog::Plan(s.sequence_id())
        })
        .absolute(w - 71., 12.),
    )
}
fn strip(s: &Desk, w: f32) -> El {
    let ep = s.sequence();
    let n = (w / 94.).floor().max(3.) as usize;
    let shown = ep.shots.len().min(n);
    let start = (ep.active)
        .saturating_sub(n / 2)
        .min(ep.shots.len() - shown);
    let step = (w / shown as f32).min(156.);
    let tw = step - 8.;
    let mut bar = el().size(w, 112.).child(border(0., 0., w, 1.));
    for (k, sh) in ep.shots.iter().enumerate().skip(start).take(shown) {
        let top = if ep.active == k { 2. } else { 0. };
        let cell = hit(
            format!("strip-{k}"),
            &sh.name,
            tw,
            tw * 0.56 + 27.,
            move |s| s.open_shot(k),
        )
        .child(s.img(sh.picture(), 3., 3., tw - 6., tw * 0.56 - 6., 6.))
        .child(
            box_at(0., 0., tw, tw * 0.56)
                .radius(radius::ELEMENT)
                .border(top, c(INK)),
        )
        .child(txt(
            format!("{:02}  {}", k + 1, trim(&sh.name, 5)),
            11.,
            if top > 0. { INK } else { MUTED },
            3.,
            tw * 0.56 + 4.,
        ));
        bar = bar.child(cell.absolute(step * (k - start) as f32, 9.))
    }
    bar
}
fn timeline(s: &Desk, w: f32) -> El {
    let ep = s.sequence();
    let (at, len) = s.time_display();
    let px = (w - 54.) / len as f32;
    let mut track = el()
        .size(w, 200.)
        .fill(c(PANEL_QUIET))
        .radius(radius::CONTROL)
        .child(title("整集时间线", font::BODY, 15., 13.))
        .child(txt(
            format!("{} 个片段", ep.shots.len()),
            11.,
            MUTED,
            98.,
            15.,
        ))
        .child(
            tool("earlier", "left", "前移一段", 27., 27., |s| {
                s.shift_clip(-1)
            })
            .absolute(w - 159., 8.),
        )
        .child(
            tool("later", "right", "后移一段", 27., 27., |s| {
                s.shift_clip(1)
            })
            .absolute(w - 123., 8.),
        )
        .child(
            btn("add-to-cut", "＋ 片段", 76., 28., false, |s| {
                s.dialog = Dialog::AddShot
            })
            .absolute(w - 87., 8.),
        );
    let x0 = 42.;
    for (j, name) in ["film", "sound", "sub"].into_iter().enumerate() {
        track = track.child(icon(name, 15., MUTED).absolute(14., [86., 134., 167.][j]));
    }
    let ticks = if len > 12. {
        (len / 10.).ceil() as usize
    } else {
        1
    };
    for t in (0..len.ceil() as usize).step_by(ticks) {
        let x = x0 + t as f32 * px;
        if x > w - 45. {
            break;
        }
        track = track.child(txt(
            format!("{:02}:{:02}", t / 60, t % 60),
            10.,
            MUTED,
            x,
            43.,
        ));
    }
    let mut x = x0;
    for (i, sh) in ep.shots.iter().enumerate() {
        let tw = (sh.length() as f32 * px - 2.).max(1.);
        let k = ep.active == i;
        let mut cut = hit(format!("clip-{i}"), &sh.name, tw, 61., move |s| {
            s.stop_media();
            s.seq().active = i;
            s.active().cursor = 0.;
        })
        .radius(radius::SMALL)
        .child(s.img(sh.picture(), 0., 0., tw, 61., 6.))
        .child(
            box_at(0., 0., tw, 61.)
                .radius(radius::SMALL)
                .gradient(Color::TRANSPARENT, c(MEDIA).alpha(0.86))
                .border(if k { 1.8 } else { 0. }, c(INK)),
        );
        if tw > 36. {
            cut = cut.child(txt(
                format!(
                    "{:02}  {}",
                    i + 1,
                    trim(&sh.name, ((tw - 27.) / 11.) as usize)
                ),
                11.,
                ON_MEDIA,
                7.,
                38.,
            ));
        }
        let mut sound = hit(format!("mute-{i}"), "片段原声", tw, 27., move |s| {
            let sh = &mut s.seq().shots[i];
            sh.sound = !sh.sound;
            if s.sequence().active == i
                && let Some(p) = &s.tv.media
            {
                p.set_muted(!s.tv.audible || !s.shot().sound)
            }
        })
        .fill(c(if sh.sound { SUCCESS_BG } else { HOVER_SOFT }))
        .radius(4.);
        let mut line = hit(format!("caption-{i}"), "编辑对白", tw, 25., move |s| {
            s.seq().active = i;
            s.stop_media();
            s.active().cursor = 0.;
            s.dialog = Dialog::Dialogue
        })
        .radius(4.)
        .fill(c(if sh.line.text.is_empty() {
            EDGE_SOFT
        } else {
            WARNING_BG
        }))
        .clip_rounded(4.);
        if sh.sound && sh.picture() == 18 {
            for j in 0..((tw - 8.) / 3.) as usize {
                let h = 3. + ((j as f32 * 1.34).cos() * (j as f32 * 0.25).sin()).abs() * 16.;
                sound = sound.child(rect(
                    4. + j as f32 * 3.,
                    (27. - h) / 2.,
                    1.5,
                    h,
                    1.,
                    SUCCESS,
                ));
            }
        } else if tw > 23. {
            sound = sound.center().child(icon("mute", font::BODY, TIMELINE[2]));
        }
        if tw > 22. {
            line = line.center().child(label(
                if sh.line.text.is_empty() {
                    "+".into()
                } else {
                    trim(&sh.line.text, ((tw - 4.) / 11.) as usize)
                },
                10.,
                LESS,
            ));
        }
        track = track
            .child(cut.absolute(x, 62.))
            .child(sound.absolute(x, 128.))
            .child(line.absolute(x, 161.));
        x += tw + 2.;
    }
    let marker = x0 + at as f32 * px;
    track
        .child(rect(marker - 0.7, 57., 1.4, 131., 0.5, INK))
        .child(rect(marker - 4., 53., 8., 6., 2., INK))
        .child(
            box_at(x0, 40., w - 54., 20.)
                .key("timeline-head")
                .cursor(Cursor::Pointer)
                .on_drag(move |s: &mut Desk, d, tx| {
                    if d.phase != Phase::Up || !d.cancelled() {
                        s.locate_time((d.x / px) as f64);
                        tx.instant()
                    }
                }),
        )
}
impl Desk {
    pub fn shift_clip(&mut self, step: isize) {
        self.stop_media();
        let ep = self.seq();
        let slot = ep
            .active
            .saturating_add_signed(step)
            .min(ep.shots.len() - 1);
        ep.shots.swap(slot, ep.active);
        ep.active = slot;
    }
}
