//! Deterministic preview jobs. No providers or authorization endpoints are contacted.
use super::*;
use std::time::{Duration, Instant};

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
                Some((
                    format!("{}  /  {}", self.boards[b].title, trim(&n.name, 18)),
                    n.art,
                ))
            }
            Target::Chat => None,
        }
    }
    pub fn queue(&mut self, requests: &[Target]) {
        let now = Instant::now();
        let mut made = 0;
        for (j, &target) in requests.iter().enumerate() {
            let Some((label, pic)) = self.target_info(target) else {
                continue;
            };
            let pair = if let Target::Node(b, k) = target
                && !TAKES.contains(&pic)
                && !self.boards[b].nodes[k].name.starts_with("视频")
            {
                [4, 21]
            } else {
                [19, 20]
            };
            for (k, media) in pair.into_iter().enumerate() {
                self.jobs.push(Job {
                    source: self.tabs.active,
                    target,
                    title: format!("{} · 方案 {}", label, if k == 0 { "A" } else { "B" }),
                    result: media,
                    finished: false,
                    candidate: None,
                    due: now
                        + Duration::from_millis(
                            1650 + 300 * j as u64 + if k == 0 { 1570 } else { 0 },
                        ),
                });
                made += 1;
            }
        }
        self.dialog = Dialog::None;
        if made > 0 {
            self.alert(format!("正在准备 {made} 份示例候选，可继续编辑"))
        } else {
            self.alert("先选择要试拍的片段或节点")
        }
    }
    pub fn tick_jobs(&mut self) -> bool {
        let mut updated = 0;
        for job in &mut self.jobs {
            if job.finished || Instant::now() < job.due {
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
                    if n.art == graph::EMPTY {
                        n.versions.clear();
                        n.art = job.result;
                        n.main = 0;
                    }
                    job.candidate = Some(n.versions.len());
                    n.versions.push(job.result);
                }
                Target::Chat => {}
            }
            updated += 1;
        }
        if updated > 0 {
            self.alert("候选已返回原处，打开任务中心查看");
        }
        updated > 0
    }
    pub fn find_job(&mut self, index: usize) {
        let job = &self.jobs[index];
        let Some(candidate) = job.candidate else {
            return self.alert("示例尚未完成");
        };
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
                    self.projects[k].board = board;
                    self.change_stage(Stage::Graph);
                }
                self.active().selected = Some(id);
                self.fit();
                self.dialog = Dialog::Compare;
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
                .child(center("还没有试拍任务", 16., INK, w, 49.))
                .child(label("确认试拍后，可以从这里回到原片段。", 13., MUTED)),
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
        .fill(c(0x242427))
        .hover(c(0x2c2c30))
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
        return el().size(w, h).child(label("请先选择试拍目标", 14., INK));
    };
    let mut body = el()
        .size(w, h)
        .child(s.img(pic, 0., 0., 96., 55., 8.))
        .child(title(trim(&name, 22), 14., 110., 4.))
        .child(txt("保留已选画面，新增两份候选", 12., MUTED, 110., 31.));
    for (i, (a, b)) in [
        ("生成服务", panels::PROVIDERS[s.service].0),
        ("费用预估", "设计演示，不调用服务、不扣费"),
        ("提交范围", "当前目标和所引用的素材"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 80. + 44. * i as f32;
        body = body
            .child(border(0., y - 8., w, 1.))
            .child(txt(a, 13., MUTED, 0., y + 3.))
            .child(txt(b, 13., INK, 120., y + 3.));
    }
    body.child(
        btn("trial-service", "切换服务", 100., 36., false, |s| {
            s.dialog = Dialog::Settings(0)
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
