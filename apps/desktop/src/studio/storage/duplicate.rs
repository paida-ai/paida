//! A cold library card gets a temporary project owner. It never becomes the
//! selected tab or uses the currently connected project's MCP grants.
use super::*;
use paida_service::{
    Access, Operation,
    dispatch::{self, Request},
    operations::DuplicateProject,
};
use std::thread::{self, JoinHandle};

#[derive(Default)]
pub(in crate::studio) struct Copies {
    cold: Option<JoinHandle<Result<PathBuf, String>>>,
    pub ready: Vec<PathBuf>,
}
impl Copies {
    pub fn pending(&self) -> bool {
        self.cold.is_some() || !self.ready.is_empty()
    }
}
impl Drop for Copies {
    fn drop(&mut self) {
        if let Some(thread) = self.cold.take() {
            let _ = thread.join();
        }
    }
}
fn copy_request() -> Result<Request, String> {
    let local = Access {
        write: true,
        read_media: true,
        allow_copy: true,
        ..Default::default()
    };
    Request::checked(
        local,
        Operation::DuplicateProject(DuplicateProject { title: None }),
        None,
    )
}
fn copy_closed(path: PathBuf, destination: PathBuf) -> Result<PathBuf, String> {
    if !Project::exists_at(&path) {
        return Err("找不到项目，未创建副本".into());
    }
    let mut session = Session::open(path).map_err(|e| format!("无法复制项目 · {e}"))?;
    session.copy_library = Some(destination);
    let here = thread::current();
    session.wake = Some(Arc::new(move || here.unpark()));
    dispatch::execute(&mut session, copy_request()?)?;
    while session.busy() {
        thread::park();
        session.collect_media();
    }
    session
        .jobs
        .ready_projects
        .pop()
        .ok_or_else(|| session.jobs.message.clone())
}
impl Studio {
    pub(in crate::studio) fn duplicate_card(&mut self, path: PathBuf) -> Result<(), String> {
        if self.session.root == path {
            self.commit_command(copy_request()?)?;
        } else if let Some(s) = self.shell.desk.get_mut(&path) {
            dispatch::execute(s, copy_request()?)?;
        } else {
            if self.shell.copies.cold.is_some() {
                return Err("项目正在复制，请稍候".into());
            }
            let folder = self.shell.library.clone();
            let waker = self.session.wake.clone();
            let work = thread::Builder::new()
                .name("paida-copy".into())
                .spawn(move || {
                    let result = copy_closed(path, folder);
                    if let Some(wake) = waker {
                        wake();
                    }
                    result
                })
                .map_err(|_| "暂时无法开始复制")?;
            self.shell.copies.cold = Some(work);
        }
        self.session.jobs.note("正在复制项目…");
        Ok(())
    }
    pub(in crate::studio) fn copies_tick(&mut self, tx: &mut Tx) -> bool {
        let state = &mut self.shell.copies;
        let mut changed = false;
        if state.cold.as_ref().is_some_and(|h| h.is_finished()) {
            match state.cold.take().unwrap().join() {
                Ok(Ok(path)) => state.ready.push(path),
                Ok(Err(error)) => self.session.jobs.note(error),
                Err(_) => self.session.jobs.note("复制中断，请重新检查项目"),
            }
            changed = true;
        } else if state.cold.is_some() {
            tx.wake_after(Duration::from_millis(100));
        }
        state.ready.append(&mut self.session.jobs.ready_projects);
        if !state.ready.is_empty() {
            for path in std::mem::take(&mut state.ready) {
                self.shell.remember_project(path);
            }
            self.shell.save_device();
            self.session.jobs.note("副本已保存到本机项目库");
            tx.wake_after(Duration::ZERO);
            changed = true;
        }
        changed
    }
}
