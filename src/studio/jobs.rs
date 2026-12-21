use super::*;
use crate::{
    canvas::Id,
    media::inspect_video,
    project::{MEDIA, import_file, uid},
};
use std::{
    path::PathBuf,
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

enum ResultMedia {
    Video(Clip),
    Still(PathBuf),
}
struct Done {
    target: Option<Id>,
    response: Result<ResultMedia, String>,
}
pub(super) struct Jobs {
    sender: Sender<Done>,
    receiver: Receiver<Done>,
    waiting: Vec<Option<Id>>,
    pub message: String,
    pub changed: Instant,
}
impl Jobs {
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            sender,
            receiver,
            waiting: Vec::new(),
            message: String::new(),
            changed: Instant::now(),
        }
    }
    pub fn waiting(&self, id: Id) -> bool {
        self.waiting.contains(&Some(id))
    }
    pub fn note(&mut self, msg: impl Into<String>) {
        self.message = msg.into();
        self.changed = Instant::now();
    }
    fn start(
        &mut self,
        target: Option<Id>,
        wake: Option<Waker>,
        f: impl FnOnce() -> Result<ResultMedia, String> + Send + 'static,
    ) {
        let send = self.sender.clone();
        self.waiting.push(target);
        thread::spawn(move || {
            let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
                .unwrap_or_else(|_| Err("本地任务意外中止，原片已保留".into()));
            let _ = send.send(Done { target, response });
            if let Some(w) = wake {
                w();
            }
        });
    }
}
impl Studio {
    pub fn busy(&self) -> bool {
        !self.jobs.waiting.is_empty()
    }
    pub fn media_message(&self) -> &str {
        &self.jobs.message
    }
    pub fn import_media(&mut self, target: Option<Id>, file: PathBuf) -> Result<(), String> {
        if self.storage.project.is_none() {
            return Err("示例项目只读".into());
        }
        if self.jobs.waiting.len() >= 8 {
            return Err("请等本批素材导入完成".into());
        }
        let root = self.root.clone();
        let ty = target.and_then(|id| self.board.get(id)).map(|n| n.kind);
        let img = file
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| matches!(x.to_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp"));
        if let Some(ty) = ty
            && (ty == Kind::Image) != img
        {
            return Err("素材类型不匹配".into());
        }
        self.jobs.note("正在导入素材");
        self.jobs.start(target, self.waker.clone(), move || {
            let rel = import_file(&root, &file).map_err(|e| e.to_string())?;
            if img {
                Ok(ResultMedia::Still(rel))
            } else {
                inspect_video(&root, rel, uid()).map(ResultMedia::Video)
            }
        });
        Ok(())
    }
    pub fn generate(&mut self, id: Id, prompt: &str) -> Result<Id, String> {
        if self.storage.project.is_none() {
            return Err("示例项目只读".into());
        }
        if !self.board.get(id).is_some_and(|n| n.kind == Kind::Video) {
            return Err("先选择视频节点".into());
        }
        if self.busy() {
            return Err("本地任务正在执行".into());
        }
        if prompt.trim().is_empty() {
            return Err("请先描述想拍的画面".into());
        }
        let python =
            std::env::var_os("PAIDA_VIDEO_PYTHON").ok_or("尚未配置本地模型 · 可先导入视频")?;
        let models = std::env::var_os("PAIDA_VIDEO_MODELS").ok_or("请指定离线模型目录")?;
        let prompt = prompt.to_owned();
        let take = uid();
        let root = self.root.clone();
        self.jobs.note("本机生成中 · 完成后自动加入该节点");
        self.jobs.start(Some(id), self.waker.clone(), move || {
            let rel = std::path::Path::new(MEDIA).join(format!("render-{take}.mp4"));
            let mut cmd = Command::new(python);
            cmd.arg("-I")
                .arg("-c")
                .arg(include_str!("../../tools/animate.py"))
                .arg("--models")
                .arg(models)
                .arg("--prompt")
                .arg(&prompt)
                .arg("--seed")
                .arg((take % 2_147_483_647).to_string())
                .arg("--out")
                .arg(root.join(&rel));
            if std::env::var_os("PAIDA_SMALL_SAMPLE").is_some() {
                cmd.args(["--frames", "8", "--width", "256", "--height", "144"]);
            }
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            let output = cmd.output().map_err(|e| format!("本地模型无法启动：{e}"))?;
            if !output.status.success() {
                let data = String::from_utf8_lossy(&output.stderr);
                return Err(format!(
                    "视频生成失败 · {}",
                    data.lines()
                        .last()
                        .unwrap_or("请检查模型环境")
                        .chars()
                        .take(118)
                        .collect::<String>()
                ));
            }
            let mut clip = inspect_video(&root, rel, take)?;
            clip.prompt = Some(prompt);
            Ok(ResultMedia::Video(clip))
        });
        Ok(take)
    }
    pub fn collect_media(&mut self) -> bool {
        let mut changed = false;
        while let Ok(done) = self.jobs.receiver.try_recv() {
            changed = true;
            if let Some(i) = self
                .jobs
                .waiting
                .iter()
                .position(|item| *item == done.target)
            {
                self.jobs.waiting.swap_remove(i);
            }
            match done.response {
                Err(e) => self.jobs.note(e),
                Ok(media) => {
                    let kind = match &media {
                        ResultMedia::Still(_) => Kind::Image,
                        ResultMedia::Video(_) => Kind::Video,
                    };
                    let id = if let Some(id) = done.target {
                        if self.board.get(id).is_none() {
                            self.jobs.note("目标已移除，素材已保存在项目目录");
                            continue;
                        }
                        id
                    } else {
                        self.add_node(kind);
                        *self.editor.selected.last().unwrap()
                    };
                    match media {
                        ResultMedia::Still(path) => {
                            self.board.nodes.get_mut(&id).unwrap().image = Some(path);
                            self.jobs.note("图片已导入");
                        }
                        ResultMedia::Video(clip) => {
                            let count = self.board.get(id).unwrap().roll.len();
                            if count == 0 {
                                let mut n = self.board.get(id).unwrap().clone();
                                let aspect = clip.width as f32 / clip.height as f32;
                                let w = 426_f32.min(430. * aspect);
                                n.size = [w, w / aspect];
                                self.board.put(n);
                            }
                            self.board.receive(id, clip);
                            self.jobs.note(if count == 0 {
                                "回片已就绪"
                            } else {
                                "新候选已加入 · 点击右上角比较"
                            });
                        }
                    }
                    self.editor.dirty = true;
                }
            }
        }
        changed
    }
}
