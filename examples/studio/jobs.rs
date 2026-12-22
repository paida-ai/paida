//! Deterministic preview jobs. No providers or authorization endpoints are contacted.
use super::*;

impl Desk {
    fn shot_at(&self, p: usize, e: usize, id: usize) -> Option<(usize, &Shot)> {
        self.projects
            .get(p)?
            .episodes
            .get(e)?
            .shots
            .iter()
            .enumerate()
            .find(|(_, sh)| sh.id == id)
    }
    pub fn target_info(&self, target: Target) -> Option<(String, usize)> {
        match target {
            Target::Shot(p, e, id) => {
                let (i, sh) = self.shot_at(p, e, id)?;
                Some((
                    format!("第 {:02} 集 · 片段 {:02}　{}", e + 1, i + 1, sh.name),
                    sh.picture(),
                ))
            }
            Target::Node(b, i) => {
                let n = self.boards.get(b)?.nodes.get(i)?;
                if n.hidden {
                    return None;
                }
                Some((
                    format!("{}  /  {}", self.boards[b].title, trim(&n.name, 18)),
                    n.art,
                ))
            }
            Target::Generation(mode, index) => {
                let request = &self.generator(mode).history.get(index)?.request;
                Some((
                    format!("{} · {}", mode.title(), trim(&request.prompt, 14)),
                    request.reference.first().copied().unwrap_or(graph::EMPTY),
                ))
            }
            Target::Chat => None,
        }
    }
    pub fn queue(&mut self, requests: &[Target]) {
        let mut made = 0;
        for (j, &target) in requests.iter().enumerate() {
            let Some((label, _)) = self.target_info(target) else {
                continue;
            };
            let (pair, amount) = if let Target::Node(b, k) = target {
                let n = &self.boards[b].nodes[k];
                let pair = match n.kind {
                    graph::Kind::Video => vec![18, 19, 20],
                    graph::Kind::Place => vec![0, 8, 3, 6],
                    graph::Kind::Actor => vec![13, 4, 21, 2],
                    graph::Kind::Image => vec![4, 21, 13, 0],
                    _ => continue,
                };
                (pair, n.amount)
            } else if let Target::Generation(mode, i) = target {
                let draft = &self.generator(mode).history[i].request;
                let takes = if mode.video() {
                    vec![18, 19, 20]
                } else if draft.preset.style == 4 {
                    vec![12, 17, 16, 15]
                } else {
                    vec![4, 13, 21, 0]
                };
                (takes, draft.preset.count)
            } else {
                (vec![19, 20], 2)
            };
            for (k, media) in pair.into_iter().take(amount).enumerate() {
                self.jobs.push(Job {
                    source: self.tabs.active,
                    target,
                    title: format!("{} · 方案 {}", label, ["A", "B", "C", "D"][k]),
                    result: media,
                    finished: false,
                    candidate: None,
                    timer: Timer::default(),
                    delay: 1.65
                        + 0.3 * j as f64
                        + if k == 0 && amount > 1 {
                            1.57
                        } else {
                            (k.saturating_sub(1) as f64) * 0.38
                        },
                });
                made += 1;
            }
        }
        self.dialog = Dialog::None;
        self.job_scroll = 0.;
        if made > 0 {
            self.alert(format!("正在准备 {made} 份示例候选，可继续编辑"))
        } else {
            self.alert("先选择要试拍的片段或节点")
        }
    }
    pub fn tick_jobs(&mut self, clock: f64) -> bool {
        let mut updated = 0;
        let mut touched = vec![];
        for job in &mut self.jobs {
            if job.finished || job.timer.elapsed(clock) < job.delay {
                continue;
            }
            job.finished = true;
            match job.target {
                Target::Shot(p, e, id) => {
                    if let Some(shot) = self.projects[p].episodes[e]
                        .shots
                        .iter_mut()
                        .find(|sh| sh.id == id)
                    {
                        job.candidate = Some(shot.choices.len());
                        shot.choices.push(job.result);
                    }
                }
                Target::Node(b, k) => {
                    let Some(n) = self.boards[b].nodes.get_mut(k) else {
                        continue;
                    };
                    // Soft deletion only affects visibility. Keep results on the same
                    // stable slot, without putting the node back or changing focus.
                    if !n.hidden {
                        touched.push(b);
                    }
                    if n.art == graph::EMPTY {
                        n.art = job.result;
                        n.main = 0;
                    }
                    job.candidate = Some(n.versions.len());
                    n.versions.push(job.result);
                }
                Target::Generation(mode, index) => {
                    if let Some(item) = self.generators[mode.id()].history.get_mut(index) {
                        job.candidate = Some(item.results.len());
                        item.results.push(job.result);
                        for &(board, id) in &item.destinations {
                            if let Some(node) =
                                self.boards.get_mut(board).and_then(|b| b.nodes.get_mut(id))
                            {
                                // Append to live and undoable nodes, never replace a chosen take.
                                node.versions.push(job.result);
                                if !node.hidden {
                                    touched.push(board);
                                }
                            }
                        }
                        if item.results.len() >= item.request.preset.count {
                            item.destinations.clear();
                        }
                    }
                }
                Target::Chat => {}
            }
            updated += 1;
        }
        for b in touched {
            self.sync_assets(b);
        }
        if updated > 0 {
            self.alert("候选已返回原处，打开任务中心查看");
        }
        updated > 0
    }
    pub fn find_job(&mut self, index: usize) {
        let job = &self.jobs[index];
        let Some(candidate) = job.candidate else {
            return self.alert(if job.finished {
                "来源已移除，原有项目未改动"
            } else {
                "示例尚未完成"
            });
        };
        if let Target::Node(board, id) = job.target
            && !self.boards[board].alive(id)
        {
            return self.alert("原节点已移除，撤销移除后可继续查看");
        }
        let source = job.source;
        let target = job.target;
        self.visit(source);
        match target {
            Target::Shot(p, e, id) => {
                let Some((i, _)) = self.shot_at(p, e, id) else {
                    return self.alert("原片段已移除");
                };
                self.projects[p].episode = e;
                self.open_shot(i);
                self.select_version(candidate);
            }
            Target::Node(board, id) => {
                if let Page::Drama(k) = source {
                    self.show_board(k, board);
                }
                self.focus_node(id);
                self.compare_offset = candidate.saturating_sub(2);
                self.reveal(id);
                self.dialog = Dialog::Compare;
            }
            Target::Generation(mode, index) => {
                let g = self.generator_mut(mode);
                g.current = Some(index);
                if let Some(e) = g.history.get_mut(index) {
                    e.selected = candidate;
                }
            }
            Target::Chat => {}
        }
    }
}
pub fn tasks(s: &Desk, w: f32, h: f32) -> El {
    let mut body = el().size(w, h).clip_rounded(0.);
    if s.jobs.is_empty() {
        return body.child(
            rune::col()
                .size(w, h)
                .absolute(0., 0.)
                .center()
                .child(icon("task", 30., MUTED))
                .child(center("还没有试拍任务", font::SECTION, INK, w, 49.))
                .child(label(
                    "确认试拍后，可以从这里回到原片段。",
                    font::BODY,
                    MUTED,
                )),
        );
    }
    let limit = (s.jobs.len() as f32 * 71. - h).max(0.);
    let at = s.job_scroll.clamp(0., limit);
    body = body
        .key("pending-jobs")
        .on_wheel(move |s: &mut Desk, e, tx| {
            s.job_scroll = (at - e.dy).clamp(0., limit);
            tx.instant();
            true
        });
    for (i, job) in s.jobs.iter().enumerate().rev() {
        let status = if job.finished {
            "已完成   ·   前往查看"
        } else {
            "正在演示…"
        };
        let y = (s.jobs.len() - i - 1) as f32 * 71. - at;
        let row = hit(format!("job-{i}"), &job.title, w, 64., move |s| {
            s.find_job(i)
        })
        .fill(c(LAYER))
        .hover(c(HOVER_SOFT))
        .radius(9.)
        .child(s.img(job.result, 8., 8., 80., 48., 5.))
        .child(txt(trim(&job.title, 29), 13., INK, 105., 10.))
        .child(txt(
            status,
            11.5,
            if job.finished { BLUE } else { MUTED },
            105.,
            35.,
        ))
        .child(icon("right", 15., MUTED).absolute(w - 29., 23.));
        body = body.child(row.absolute(0., y))
    }
    body
}
pub fn controls(s: &Desk, target: Target, w: f32, h: f32) -> El {
    let Some((name, pic)) = s.target_info(target) else {
        return el()
            .size(w, h)
            .child(label("请先选择试拍目标", font::CONTROL, INK));
    };
    let (provider, brief, scope) = if let Target::Node(b, k) = target {
        let n = &s.boards[b].nodes[k];
        let refs = s.boards[b].input_ids(k).len() + n.refs.len();
        let spec = if n.kind == graph::Kind::Video {
            format!(" · {}", shots::MOVE[n.motion])
        } else {
            String::new()
        };
        (
            n.provider,
            format!(
                "{} · {} · {} 个候选{}",
                composer::RATIO[n.ratio],
                composer::resolution(n),
                n.amount,
                spec
            ),
            format!(
                "当前节点  ·  {refs} 份参考{}  ·  {}",
                if n.kind == graph::Kind::Video {
                    format!("  ·  {} 秒", creation::LENGTHS[n.length])
                } else {
                    String::new()
                },
                creation::STYLES[n.style]
            ),
        )
    } else {
        (
            s.providers.defaults[1],
            "保留已选画面，新增两份候选".into(),
            "原片段和所引用的素材".into(),
        )
    };
    let mut body = el()
        .size(w, h)
        .child(s.img(pic, 0., 0., 96., 55., 8.))
        .child(title(trim(&name, 22), 14., 110., 4.))
        .child(txt(brief, font::CAPTION, MUTED, 110., 31.));
    for (i, (a, b)) in [
        ("生成服务", s.providers.name(provider)),
        ("费用预估", "设计演示，不调用服务、不扣费"),
        ("提交范围", scope.as_str()),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 80. + 44. * i as f32;
        body = body
            .child(border(0., y - 8., w, 1.))
            .child(txt(a, font::BODY, MUTED, 0., y + 3.))
            .child(
                label(b, font::BODY, INK)
                    .single_line()
                    .max_w(w - 120.)
                    .truncate_fade()
                    .absolute(120., y + 3.),
            );
    }
    body.child(
        btn("trial-service", "返回调整", 100., 36., false, |s| {
            s.dismiss()
        })
        .absolute(0., h - 40.),
    )
    .child(
        btn(
            "trial-confirm",
            "确认演示试拍",
            143.,
            36.,
            true,
            move |s| s.queue(&[target]),
        )
        .absolute(w - 143., h - 40.),
    )
}
