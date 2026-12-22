//! Shot inspector and the offline handoff checklist.
use super::*;
use Dialog as D;
use shots::{MOVE, SCALE};
use transport::code;
const TARGETS: [(&str, &str, &str); 3] = [
    ("film", "整集粗剪", "MP4，保留原声与字幕"),
    ("assets", "素材包", "按片序整理所选原片、声音和字幕"),
    (
        "cut",
        "剪映专业版工程",
        "可编辑草稿，交给另行配置的导出服务",
    ),
];
pub fn view(s: &Desk, w: f32, h: f32) -> El {
    match s.dialog {
        D::Trim => trim_clip(s, w, h),
        D::Batch => batch(s, w, h),
        D::Export => export(s, w, h),
        D::Delivery => confirm(s, w, h),
        D::Dialogue => dialogue(s, w, h),
        D::Shot => inspector(s, w, h),
        _ => unreachable!(),
    }
}
fn inspector(s: &Desk, w: f32, h: f32) -> El {
    let sh = s.shot();
    let mut pane = el()
        .size(w, h)
        .child(s.img(sh.picture(), 0., 0., 98., 55., 7.))
        .child(title(
            format!("片段 {:02}　{}", s.sequence().active + 1, sh.name),
            15.,
            110.,
            3.,
        ))
        .child(txt(
            format!("已选 V{}    ·   {:.1} s", sh.chosen + 1, sh.length()),
            12.,
            MUTED,
            110.,
            32.,
        ))
        .child(title("画面描述", font::BODY, 0., 77.))
        .child(
            rect(0., 105., w, 92., 10., BG).child(
                edit(
                    "edit-shot",
                    &sh.brief,
                    |s| &mut s.shot_mut().brief,
                    "描述人物、场景和镜头动作…",
                    w - 26.,
                    68.,
                    14.,
                )
                .return_inserts_newline(true)
                .absolute(13., 12.),
            ),
        );
    for (k, name) in ["景别", "运镜"].into_iter().enumerate() {
        let choices = if k == 0 { SCALE } else { MOVE };
        let active = if k == 0 { sh.framing } else { sh.motion };
        let y = 218. + 47. * k as f32;
        pane = pane.child(txt(name, font::BODY, MUTED, 0., y + 7.));
        let cw = (w - 53.) / 5. - 5.;
        for (i, t) in choices.into_iter().enumerate() {
            pane = pane.child(
                select(
                    format!("shot-choice-{k}-{i}"),
                    t,
                    cw,
                    34.,
                    i == active,
                    move |s| {
                        if k == 0 {
                            s.shot_mut().framing = i
                        } else {
                            s.shot_mut().motion = i
                        }
                    },
                )
                .absolute(53. + (cw + 5.) * i as f32, y),
            );
        }
    }
    pane.child(
        btn("inspect-speech", "对白与声音", 111., 36., false, |s| {
            s.dialog = D::Dialogue
        })
        .absolute(0., h - 41.),
    )
    .child(
        btn("inspect-confirm", "完成", 97., 36., true, |s| s.dismiss()).absolute(w - 97., h - 41.),
    )
}
fn dialogue(s: &Desk, w: f32, h: f32) -> El {
    let sh = s.shot();
    let mut pane = el()
        .size(w, h)
        .child(txt("发声角色", font::BODY, MUTED, 0., 11.));
    for (i, name) in ["林岚", "许川", "画外音"].into_iter().enumerate() {
        pane = pane.child(
            select(
                format!("voice-{i}"),
                name,
                73.,
                34.,
                i == sh.speaker,
                move |s| s.shot_mut().speaker = i,
            )
            .absolute(89. + i as f32 * 81., 3.),
        );
    }
    pane = pane
        .child(
            rect(0., 58., w, 100., 11., BG).child(
                edit(
                    "shot-speech",
                    &sh.line,
                    |s| &mut s.shot_mut().line,
                    "输入对白或画外音",
                    w - 24.,
                    76.,
                    15.,
                )
                .return_inserts_newline(true)
                .absolute(12., 13.),
            ),
        )
        .child(txt(
            "此处可核对字幕与说话人。配音和口型生成仅在正式版接入。",
            12.,
            MUTED,
            0.,
            182.,
        ));
    pane.child(
        btn("speech-ok", "完成", 101., 35., true, |s| s.dismiss()).absolute(w - 101., h - 41.),
    )
}
fn trim_clip(s: &Desk, w: f32, h: f32) -> El {
    let sh = s.shot();
    let mut pane = el()
        .size(w, h)
        .child(s.img(sh.picture(), 0., 0., 154., 86., 9.))
        .child(title(&sh.name, font::SECTION, 173., 11.))
        .child(txt(
            format!("保留 {}   ·   原长 {:.1} s", code(sh.length()), sh.seconds),
            12.,
            LESS,
            173.,
            44.,
        ));
    for (i, val) in [sh.start, sh.end].into_iter().enumerate() {
        let tw = w - 154.;
        let p = (val / sh.seconds) as f32 * tw;
        let y = 116. + 51. * i as f32;
        pane = pane
            .child(txt(
                if i == 0 { "入点" } else { "出点" },
                13.,
                INK,
                0.,
                y + 3.,
            ))
            .child(rect(54., y + 11., tw, 4., 2., PRESSED))
            .child(rect(54., y + 11., p, 4., 2., BLUE))
            .child(rect(48. + p, y + 7., 12., 12., 6., INK))
            .child(txt(code(val), font::BODY, LESS, w - 83., y + 3.))
            .child(
                box_at(54., y, tw, 26.)
                    .key(format!("trim-{i}"))
                    .cursor(Cursor::Pointer)
                    .on_drag(move |s: &mut Desk, d, tx| {
                        let fraction = (d.x / tw).clamp(0., 1.);
                        s.trim_frame(i, fraction as f64);
                        tx.instant();
                    }),
            );
    }
    pane.child(
        btn("reset-range", "恢复整段", 98., 36., false, |s| {
            s.trim_frame(0, 0.);
            s.trim_frame(1, 1.);
        })
        .absolute(0., h - 42.),
    )
    .child(
        btn(
            "toggle-voice",
            if sh.sound {
                "保留原声"
            } else {
                "片段静音"
            },
            104.,
            36.,
            false,
            |s| s.shot_mut().sound = !s.shot().sound,
        )
        .absolute(112., h - 42.),
    )
    .child(btn("trim-ok", "完成", 97., 36., true, |s| s.dismiss()).absolute(w - 97., h - 42.))
}
fn batch(s: &Desk, w: f32, h: f32) -> El {
    let mut area = el().size(w, h);
    let picks = s.batch.len();
    let list = &s.sequence().shots;
    let visible = h - 142.;
    let limit = (list.len() as f32 * 44. - visible).max(0.);
    let top = s.job_scroll.min(limit);
    let mut rows = box_at(0., 44., w, visible)
        .clip_rounded(0.)
        .key("batch-scroll")
        .on_wheel(move |s: &mut Desk, e, tx| {
            s.job_scroll = (top - e.dy).clamp(0., limit);
            tx.instant();
            true
        });
    for (i, sh) in list.iter().enumerate() {
        let on = s.batch.contains(&i);
        rows = rows.child(
            hit(format!("batch-{i}"), &sh.name, w, 40., move |s| {
                if on {
                    s.batch.retain(|v| *v != i)
                } else {
                    s.batch.push(i)
                }
            })
            .radius(radius::ELEMENT)
            .fill(c(EDGE_SOFT))
            .hover(c(HOVER))
            .child(s.img(sh.picture(), 5., 4., 56., 32., 6.))
            .child(txt(
                format!("{:02}　{}", i + 1, sh.name),
                13.,
                INK,
                76.,
                10.,
            ))
            .child(
                icon(
                    if on { "done" } else { "circle" },
                    18.,
                    if on { BLUE } else { MUTED },
                )
                .absolute(w - 34., 11.),
            )
            .absolute(0., i as f32 * 44. - top),
        );
    }
    area = area
        .child(title(
            format!("已选 {picks} 段，试拍 {} 个候选", picks * 2),
            13.,
            0.,
            4.,
        ))
        .child(
            btn(
                "batch-select-all",
                if picks == list.len() {
                    "清空"
                } else {
                    "全选"
                },
                76.,
                29.,
                false,
                |s| {
                    if s.batch.len() == s.sequence().shots.len() {
                        s.batch.clear()
                    } else {
                        s.batch = (0..s.sequence().shots.len()).collect()
                    }
                },
            )
            .absolute(w - 76., 0.),
        )
        .child(rows)
        .child(
            label("只使用本机样片演示，不调用外部服务。", font::CAPTION, MUTED)
                .absolute(0., h - 82.),
        );
    area.child(
        btn("run-batch", "确认演示试拍", 139., 36., true, |s| {
            let requests = s
                .batch
                .iter()
                .map(|&i| Target::Shot(s.book_id(), s.book().episode, s.sequence().shots[i].id))
                .collect::<Vec<_>>();
            s.queue(&requests);
        })
        .absolute(w - 139., h - 42.),
    )
}
fn export(s: &Desk, w: f32, h: f32) -> El {
    let ep = s.sequence();
    let mut body = el()
        .size(w, h)
        .child(s.img(ep.shots[0].picture(), 0., 0., 119., 67., 8.))
        .child(title(
            format!(
                "{}  ·  第 {:02} 集",
                trim(&s.book().title, 13),
                s.book().episode + 1
            ),
            15.,
            135.,
            6.,
        ))
        .child(txt(
            format!("{} 个片段　{}　24 fps", ep.shots.len(), code(ep.duration())),
            13.,
            LESS,
            135.,
            39.,
        ));
    for (i, (ic, name, note)) in TARGETS.into_iter().enumerate() {
        let on = s.delivery[i];
        body = body.child(
            hit(format!("deliver-{i}"), name, w, 62., move |s| {
                s.delivery[i] = !s.delivery[i]
            })
            .radius(9.)
            .fill(c(LAYER))
            .hover(c(PAPER))
            .child(icon(ic, 19., LESS).absolute(14., 21.))
            .child(title(name, 13.5, 48., 9.))
            .child(txt(note, font::CAPTION, MUTED, 48., 34.))
            .child(
                icon(
                    if on { "done" } else { "circle" },
                    18.,
                    if on { BLUE } else { MUTED },
                )
                .absolute(w - 34., 21.),
            )
            .absolute(0., 90. + 70. * i as f32),
        );
    }
    body.child(txt(
        "仅检查已选用的版本。此预览不会上传文件或导出正式工程。",
        12.,
        MUTED,
        0.,
        314.,
    ))
    .child(
        btn("check-export", "检查交付内容", 138., 36., true, |s| {
            if !s.delivery.iter().any(|x| *x) {
                return s.alert("请选择交付内容");
            }
            s.dialog = D::Delivery
        })
        .absolute(w - 138., h - 40.),
    )
}
fn confirm(s: &Desk, w: f32, h: f32) -> El {
    let ep = s.sequence();
    let selected = TARGETS
        .iter()
        .enumerate()
        .filter(|(i, _)| s.delivery[*i])
        .map(|(_, v)| v.1)
        .collect::<Vec<_>>()
        .join("、");
    let mut body = el()
        .size(w, h)
        .child(title(selected, 15., 0., 0.))
        .child(txt(
            format!(
                "{} 个片段　·　{} 处对白　·　{}",
                ep.shots.len(),
                ep.shots
                    .iter()
                    .filter(|sh| !sh.line.text.is_empty())
                    .count(),
                code(ep.duration())
            ),
            13.,
            LESS,
            0.,
            36.,
        ));
    for (i, sh) in ep.shots.iter().take(7).enumerate() {
        body = body
            .child(s.img(sh.picture(), i as f32 * 72., 71., 66., 38., 5.))
            .child(txt(
                format!("{:02} · V{}", i + 1, sh.chosen + 1),
                11.,
                LESS,
                4. + i as f32 * 72.,
                116.,
            ));
    }
    let info = if s.delivery[2] {
        "剪映工程需要第三方导出服务。正式提交前会列出需要外发的媒体、音频、字幕和时间线，待本人确认后再发送。"
    } else {
        "只使用纳入时间线的素材、入出点和对白。未选候选、对话和接入凭据不会进入交付内容。"
    };
    let save = action("save-list", "另存片序清单", 134., 36., |s, tx| {
        s.save_list(tx)
    })
    .center()
    .fill(c(INK))
    .hover(c(LESS))
    .radius(radius::ELEMENT)
    .child(label("另存片序清单", font::BODY, ON_PRIMARY));
    body.child(label(info, 13.5, LESS).w(w - 10.).wrap().absolute(0., 164.))
        .child(txt(
            "可将本次片序和时码保存为本机 JSON 文件。",
            12.,
            MUTED,
            0.,
            244.,
        ))
        .child(
            btn("back-export", "上一步", 86., 36., false, |s| {
                s.dialog = D::Export
            })
            .absolute(0., h - 40.),
        )
        .child(save.absolute(w - 134., h - 40.))
}
impl Desk {
    pub fn trim_frame(&mut self, i: usize, ratio: f64) {
        self.stop_media();
        let sh = self.shot_mut();
        let ts = (ratio * sh.seconds * 24.).round() / 24.;
        if i == 0 {
            sh.start = ts.clamp(0., sh.end - 1. / 24.)
        } else {
            sh.end = ts.clamp((sh.start + 1. / 24.).min(sh.seconds), sh.seconds)
        }
        self.active().cursor = 0.;
    }
    pub fn manifest(&self) -> serde_json::Value {
        let ep = self.sequence();
        let mut cursor = 0_i64;
        let parts=ep.shots.iter().enumerate().map(|(n,sh)|{
            let pos=cursor;cursor+=(sh.length()*24.).round() as i64;
            serde_json::json!({"shot":n+1,"name":sh.name,"version":sh.chosen+1,"media":scene_name(sh.picture()),
                "timeline_start_frame":pos,"in_frame":(sh.start*24.).round()as i64,"out_frame_exclusive":(sh.end*24.).round()as i64,
                "include_original_audio":sh.sound,"subtitle":sh.line.text,"speaker":if sh.line.text.is_empty(){""}else{["林岚","许川","画外音"][sh.speaker]}})
        }).collect::<Vec<_>>();
        serde_json::json!({"design_preview":true,"project":self.book().title,"episode":ep.title,"fps":24,"duration_frames":cursor,"shots":parts})
    }
    fn save_list(&self, tx: &mut Tx) {
        use std::io::Write;
        let bytes = serde_json::to_vec_pretty(&self.manifest()).expect("serializable timeline");
        tx.save_file(
            rune::FileDialogOptions {
                title: "另存片序清单为 JSON".into(),
                ..Default::default()
            },
            move |s: &mut Desk, answer, _| {
                if let Ok(Some(mut path)) = answer {
                    if path.extension().is_none() {
                        path.set_extension("json");
                    }
                    let result =
                        std::fs::File::create_new(path).and_then(|mut f| f.write_all(&bytes));
                    if result.is_ok() {
                        s.alert("片序清单已保存")
                    } else {
                        s.alert("请用新文件名保存，或选择可写目录")
                    }
                }
            },
        )
    }
}
