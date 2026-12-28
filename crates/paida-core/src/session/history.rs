//! Apply the file-backed part of an edit before changing any visible node.
//! The history entry owns the inverse scene after a successful exchange.
use super::{Change, Result, Session};
use crate::stage::{load_stage_scene_file, save_stage_scene_file};
use paida_stage3d::StageScene;
use std::path::Path;

fn swap_scene(root: &Path, scene: &mut StageScene) -> Result<()> {
    let previous = load_stage_scene_file(root, &scene.id)?;
    if previous.id != scene.id {
        return Err("片场与历史版本不匹配".into());
    }
    save_stage_scene_file(root, &scene.id, scene)?;
    *scene = previous;
    Ok(())
}

impl Change {
    fn scenes<'a>(&'a mut self, pending: &mut Vec<&'a mut StageScene>) {
        match self {
            Self::StageScene(_, scene, _) => pending.push(scene),
            Self::Group(group) => {
                for item in group.iter_mut().rev() {
                    item.scenes(pending);
                }
            }
            _ => {}
        }
    }

    // Nested transactions can involve multiple scenes or several edits to
    // the same scene. Roll back successful writes in the opposite order.
    pub(super) fn exchange_scenes(&mut self, root: &Path) -> Result<()> {
        let mut scenes = Vec::new();
        self.scenes(&mut scenes);
        for i in 0..scenes.len() {
            if let Err(error) = swap_scene(root, scenes[i]) {
                for prior in scenes[..i].iter_mut().rev() {
                    swap_scene(root, prior)
                        .map_err(|_| "恢复片场文件失败，请检查项目目录的读写权限")?;
                }
                return Err(format!("无法切换片场版本，{error}"));
            }
        }
        Ok(())
    }
}

impl Session {
    fn replay(&mut self, redo: bool) -> Result<bool> {
        let stack = if redo { &mut self.redo } else { &mut self.undo };
        let Some(next) = stack.last_mut() else {
            return Ok(false);
        };
        next.exchange_scenes(&self.root)?;
        let change = stack.pop().expect("history was non-empty");
        let inverse = self.apply(change);
        // Announce the resulting take, never a remembered UI selection.
        // A grouped edit may also change unrelated nodes, so only a direct
        // and successful main-take change owns this shared notice.
        if let Change::Main(id, previous) = &inverse
            && let Some(node) = self.board.get(*id)
            && let Some(main) = node.roll.main()
            && main.id != *previous
            && let Some(index) = node.roll.iter().position(|clip| clip.id == main.id)
        {
            let action = if redo { "重做" } else { "撤销" };
            self.jobs
                .note(format!("已{action}选片，主视频为 V{}", index + 1));
        }
        if redo {
            self.undo.push(inverse);
        } else {
            self.redo.push(inverse);
        }
        self.changed();
        Ok(true)
    }

    pub fn try_undo(&mut self) -> Result<bool> {
        self.replay(false)
    }

    pub fn try_redo(&mut self) -> Result<bool> {
        self.replay(true)
    }

    pub fn undo(&mut self) -> bool {
        self.try_undo().unwrap_or_else(|error| {
            self.jobs.note(error);
            false
        })
    }

    pub fn redo(&mut self) -> bool {
        self.try_redo().unwrap_or_else(|error| {
            self.jobs.note(error);
            false
        })
    }
}
