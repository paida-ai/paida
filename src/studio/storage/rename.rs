//! Every rename, including one started on an unopened library card, uses
//! the same checked project operation. A cold edit has its own short lock.
use super::*;
use paida_service::{
    Access, Operation,
    dispatch::{self, Request},
    operations::Rename,
};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver},
};

fn request(title: String, expected: Option<u64>) -> Result<Request, String> {
    Request::checked(
        Access {
            write: true,
            ..Default::default()
        },
        Operation::Rename(Rename { title }),
        expected,
    )
}
pub(in crate::studio) type PendingRename = Receiver<Result<(), String>>;

impl Studio {
    pub(in crate::studio) fn rename_document(
        &mut self,
        path: &Path,
        original: String,
        title: String,
        revision: Option<u64>,
    ) -> Result<Option<PendingRename>, String> {
        let cmd = request(title, revision)?;
        if self.session.root == path {
            self.commit_command(cmd)?;
            self.session.save_soon();
        } else if let Some(other) = self.shell.desk.get_mut(path) {
            dispatch::execute(other, cmd)?;
            other.save_soon();
        } else {
            let dir = path.to_owned();
            let (sender, receiver) = mpsc::channel();
            let wake = self.session.wake.clone();
            std::thread::Builder::new()
                .name("paida-rename".into())
                .spawn(move || {
                    let apply = || -> Result<(), String> {
                        if !Project::exists_at(&dir) {
                            return Err("找不到项目，请重新打开文件夹".into());
                        }
                        let mut project =
                            Session::open(dir).map_err(|e| format!("无法修改名称 · {e}"))?;
                        let before = project.board.project_title.as_deref().unwrap_or_else(|| {
                            project
                                .root
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or_default()
                        });
                        if before != original {
                            return Err("名称已变化，请关闭窗口后重试".into());
                        }
                        dispatch::execute(&mut project, cmd)?;
                        project
                            .flush()
                            .map_err(|_| "名称未保存，请检查文件夹写入权限".into())
                    };
                    let _ = sender.send(apply());
                    if let Some(wake) = wake {
                        wake()
                    }
                })
                .map_err(|e| format!("暂时无法修改名称 · {e}"))?;
            return Ok(Some(receiver));
        }
        Ok(None)
    }
}
