//! Story actions always use the selected clip, never a copied provider payload.
use super::*;
use rune::FileDialogOptions;
use std::io::Write;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::studio::shell::production) enum Action {
    Edit,
    Video,
    Options,
    Model,
    Motion,
    Reference,
    Style,
    Play,
    Review,
    Modes,
    Sound,
    Add,
    Screen,
    Batch,
    Tile(bool),
    Download,
    SaveList,
    Notes,
    Frame(bool),
}

impl Studio {
    pub(in crate::studio::shell::production) fn run_story(
        &mut self,
        story: Id,
        video: Id,
        action: Action,
        tx: &mut Tx,
    ) {
        use Action::*;
        if !self.valid_story(story)
            || self.project_transition_pending()
            || self.prompt_composing()
            || self.shell.work.production.stories.input.is_composing()
        {
            return;
        }
        let linked = self.has_clip(story, video);
        self.finish_story_edit(tx);
        match action {
            Screen | Batch => {
                if linked {
                    self.pick_clip(story, video, false, tx);
                }
                let state = &mut self.shell.work.production.stories;
                if action == Batch {
                    state.tiled.insert(story);
                    state.screen = Some(story);
                } else if state.screen == Some(story) {
                    state.screen = None;
                } else {
                    state.screen = Some(story);
                }
                return;
            }
            Tile(tiled) => {
                let tiles = &mut self.shell.work.production.stories.tiled;
                if tiled {
                    tiles.insert(story);
                } else {
                    tiles.remove(&story);
                }
                return;
            }
            Add => return self.add_story_clip(story, tx),
            SaveList => return self.write_story_list(story, tx),
            Notes => {
                self.shell.work.production.stories.screen = None;
                if self.session.selected.as_slice() == [story]
                    || self.edit(Operation::Select(paida_service::operations::Many {
                        node_ids: vec![story],
                    }))
                {
                    self.edit_text_card(story, true, tx);
                }
                return;
            }
            _ if !linked => {
                self.session.jobs.note("请先在分镜故事板里添加一个片段");
                return;
            }
            Edit => return self.pick_clip(story, video, true, tx),
            _ => {}
        }
        // Switch to the real video card for each model-dependent control.
        // This keeps approval, reference order and the cost preview identical.
        self.shell.work.production.stories.screen = None;
        match action {
            Video => self.focus_story_video(video, tx),
            Options => self.story_video_options(video, tx),
            Style => self.story_video_style(video, tx),
            Model => self.story_video_model(video, tx),
            Motion => self.story_video_motion(video, tx),
            Reference => self.story_video_references(video, tx),
            Frame(start) => self.story_video_frame(video, start, tx),
            Review => self.story_video_review(video, tx),
            Modes => self.story_video_mode(video, tx),
            Sound => self.story_video_audio(video, tx),
            Play | Download => {
                let Some(take) = self.board.nodes[&video].roll.main().map(|clip| clip.id) else {
                    if action == Play {
                        self.focus_story_video(video, tx);
                    } else {
                        self.session.jobs.note("当前片段没有可导出的视频");
                    }
                    return;
                };
                // The ordinary player may be auditioning an unadopted
                // candidate. The storyboard always shows the main take.
                if action == Download {
                    self.download_main_take(video, tx);
                    return;
                }
                self.focus_story_video(video, tx);
                if self.session.selected.as_slice() == [video] {
                    tx.blur();
                    self.deck
                        .enlarge(crate::video::Target { node: video, take });
                    self.reconcile();
                    tx.instant();
                }
            }
            _ => {}
        }
    }

    fn story_list(&self, id: Id) -> String {
        let story = &self.board.nodes[&id];
        let mut lines = vec![story.title.clone(), story.prompt.clone()];
        for (i, n) in clips(self, id).iter().enumerate() {
            lines.push(String::new());
            lines.push(format!(
                "片段 {:02}  ·  {}  ·  {}",
                i + 1,
                n.title,
                self.story_video_spec(n)
            ));
            lines.push(n.roll.main().map_or_else(
                || "待生成".into(),
                |take| format!("主选版本 {}  ·  {:.2} 秒", take.id, take.duration),
            ));
            lines.push(n.prompt.clone());
        }
        lines.join("\n")
    }

    fn write_story_list(&mut self, id: Id, tx: &mut Tx) {
        let text = self.story_list(id);
        let options = FileDialogOptions {
            title: "导出分镜清单".into(),
            ..Default::default()
        };
        tx.save_file(options, move |s: &mut Studio, path, tx| {
            let message = match path {
                Ok(Some(mut path)) => {
                    if path.extension().is_none() {
                        path.set_extension("txt");
                    }
                    match std::fs::File::create_new(path)
                        .and_then(|mut file| file.write_all(text.as_bytes()))
                    {
                        Ok(()) => "已导出分镜清单".into(),
                        Err(e) => format!("未能导出清单，请尝试新文件名。{e}"),
                    }
                }
                Ok(None) => return,
                Err(e) => format!("未能选择保存位置。{e}"),
            };
            s.session.jobs.note(message);
            tx.instant();
        });
    }
}
