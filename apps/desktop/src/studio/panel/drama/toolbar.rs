use super::*;
use draw::{action, item_text, symbol, toggle};
use sharing::Share;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Command {
    Menu(Menu),
    Disabled(&'static str),
    More,
    Prompt,
    Preview,
    Import,
    Download,
    Attach,
    Takes,
    Dialogue,
    Retake(u64),
    Edit,
    Scene,
    CopyPath,
    Reveal,
    StopSound,
    StageExport,
    Share(Share),
}
struct Button {
    command: Command,
    key: &'static str,
    icon: &'static str,
    title: &'static str,
    width: f32,
}
impl Button {
    fn menu(which: Menu, icon: &'static str, title: &'static str) -> Self {
        Self {
            command: Command::Menu(which),
            key: which.key(),
            icon,
            title,
            width: 106.,
        }
    }
    fn direct(
        key: &'static str,
        command: Command,
        icon: &'static str,
        title: &'static str,
        width: f32,
    ) -> Self {
        Self {
            key,
            command,
            icon,
            title,
            width,
        }
    }
    fn muted(
        key: &'static str,
        icon: &'static str,
        title: &'static str,
        why: &'static str,
        width: f32,
    ) -> Self {
        Self::direct(key, Command::Disabled(why), icon, title, width)
    }
}

/// Use a stable width for each tool so an icon can be clicked again to close
/// its menu. The same entries collapse to icons as the assistant takes space.
pub(in crate::studio::panel) struct Toolbar {
    buttons: Vec<Button>,
    width: f32,
    compact: bool,
    scale: f32,
}
impl Toolbar {
    pub(in crate::studio::panel) fn new(n: &Node, open: bool, busy: bool, room: f32) -> Self {
        use super::Menu as M;
        use Command::*;
        let mut buttons = Vec::new();
        let ready = n.image.is_some() || n.roll.main().is_some() || n.audio.is_some();
        if !open {
            buttons.push(Button::direct(
                "edit-generation",
                Prompt,
                "pencil",
                "编辑提示词",
                106.,
            ));
        }
        match n.kind {
            Kind::Video => {
                buttons.extend([
                    Button::menu(M::Source, "breakdown", "素材拆解"),
                    Button::menu(M::Picture, "quality", "画面优化"),
                    Button::menu(M::Sound, "sound-bars", "音频编辑"),
                    Button::menu(M::Cut, "cut", "基础剪辑"),
                    Button::menu(M::Clip, "segment", "片段创作"),
                    Button::menu(M::Edit, "rewrite", "专业剪辑"),
                    Button::direct("shot-lines", Dialogue, "dialogue", "台词调整", 90.),
                    Button::direct("shot-stage", Menu(M::Stage), "shot-3d", "3D 预演", 85.),
                ]);
                if !busy && let Some(main) = n.roll.main() {
                    let (key, label) = if n.retake_plan.is_some() {
                        ("shot-retake-apply", "补回原片")
                    } else {
                        ("shot-retake", "局部重拍")
                    };
                    buttons.push(Button::direct(key, Retake(main.id), "repeat", label, 92.));
                }
                if ready || busy {
                    buttons.retain(|b| !matches!(b.command, Disabled(_)));
                    buttons.push(Button::direct(
                        "video-takes",
                        Takes,
                        "compare",
                        "候选对比",
                        92.,
                    ));
                }
            }
            Kind::Image if n.role() != crate::canvas::AssetRole::Plain => {
                let (icon, title) = match n.role() {
                    crate::canvas::AssetRole::Character => ("person", "角色设计"),
                    crate::canvas::AssetRole::Scene => ("image", "场景设计"),
                    _ => ("cube", "道具设计"),
                };
                buttons.extend([
                    Button::menu(M::Design, icon, title),
                    Button::direct(
                        M::Perspective.key(),
                        Menu(M::Perspective),
                        "camera-box",
                        "视角与构图",
                        119.,
                    ),
                    Button::menu(M::Paint, "brush", "画面编辑"),
                    Button::direct(
                        M::Extract.key(),
                        Menu(M::Extract),
                        "quality",
                        "超分与提取",
                        119.,
                    ),
                ]);
                if ready {
                    buttons.retain(|b| !matches!(b.command, Disabled(_)));
                }
            }
            Kind::Image => {
                buttons.push(Button::menu(M::Source, "breakdown", "参考素材"));
                if n.image.is_some() {
                    buttons.push(Button::direct("image-edit", Edit, "brush", "局部修改", 88.));
                    buttons.push(Button::direct(
                        "node-image-scene",
                        Scene,
                        "pano",
                        "3D 场景",
                        86.,
                    ));
                }
                buttons.extend([
                    Button::menu(M::Picture, "quality", "画面优化"),
                    Button::menu(M::Clip, "segment", "片段创作"),
                    Button::direct("shot-stage", Menu(M::Stage), "shot-3d", "3D 预演", 85.),
                ]);
            }
            Kind::Audio => {
                if ready || busy {
                    buttons.push(Button::menu(M::Sound, "sound-bars", "音频编辑"));
                } else {
                    for (key, icon, title, width) in [
                        ("shot-sound", "sound-bars", "音频编辑", 95.),
                        ("shot-translate", "dialogue", "音频翻译", 95.),
                        ("shot-lines", "caption-edit", "台词调整", 95.),
                        ("shot-stems", "segment", "音频分离", 95.),
                        ("shot-voice", "person", "复制音频到角色", 130.),
                        ("shot-trim", "cut", "截取音频", 95.),
                        ("shot-isolate", "wave", "分离人声与背景声", 145.),
                    ] {
                        buttons.push(Button::muted(
                            key,
                            icon,
                            title,
                            "需要已有音频，当前未接入此项处理",
                            width,
                        ));
                    }
                }
                if busy {
                    buttons.push(Button::direct(
                        "audio-generate",
                        StopSound,
                        "close",
                        "停止生成",
                        92.,
                    ));
                }
                if ready {
                    buttons.push(Button::direct(
                        "reveal-audio",
                        Reveal,
                        "folder",
                        "显示文件",
                        90.,
                    ));
                    buttons.push(Button::direct(
                        "copy-audio-path",
                        CopyPath,
                        "link",
                        "复制路径",
                        92.,
                    ));
                }
            }
            Kind::Stage3D => {
                buttons.push(Button::direct(
                    "shot-stage-export",
                    StageExport,
                    "download",
                    "素材导出",
                    100.,
                ));
            }
            _ => {}
        }
        if (n.kind == Kind::Image && n.role() == crate::canvas::AssetRole::Plain) || ready || busy {
            if matches!(n.kind, Kind::Video | Kind::Image | Kind::Audio) {
                buttons.push(Button::direct(
                    "replace",
                    Import,
                    "import",
                    if ready {
                        "导入素材"
                    } else {
                        "本地上传"
                    },
                    92.,
                ));
            }
            buttons.push(Button::direct(
                "media-mention",
                Attach,
                "at",
                "添加到对话",
                106.,
            ));
            if ready {
                if n.kind != Kind::Audio {
                    buttons.push(Button::direct(
                        "media-preview",
                        Preview,
                        "expand",
                        "放大预览",
                        92.,
                    ));
                }
                buttons.push(Button::direct(
                    "download",
                    Download,
                    "download",
                    "导出素材",
                    92.,
                ));
            }
        }
        for op in self::Share::ACTIONS {
            if (ready || busy) && op == self::Share::Sync {
                continue;
            }
            buttons.push(Button::direct(
                op.key(),
                Command::Share(op),
                "",
                "",
                op.width(),
            ));
        }
        buttons.push(Button::direct("media-more", More, "more", "更多操作", 35.));
        let natural = |b: &[Button]| b.iter().map(|v| v.width).sum::<f32>() + 2. * space::XXS;
        if room < natural(&buttons) && n.kind != Kind::Audio {
            buttons
                .retain(|b| !matches!(b.command, Disabled(_) | Command::Share(self::Share::Sync)));
        }
        let wanted = natural(&buttons);
        let compact = room < wanted * 0.9;
        let width = if compact {
            (buttons.len() as f32 * metrics::COMMAND + space::XS).min(room)
        } else {
            wanted.min(room)
        };
        let scale = if compact {
            (width - space::XS) / buttons.len() as f32
        } else {
            (width - space::XS) / (wanted - space::XS)
        };
        Self {
            buttons,
            width,
            compact,
            scale,
        }
    }
    pub(in crate::studio::panel) fn width(&self) -> f32 {
        self.width
    }
    pub(in crate::studio::panel) fn render(
        &self,
        s: &Studio,
        id: Id,
        x: f32,
        y: f32,
        height: f32,
    ) -> El {
        let hit = (height - space::XXS).min(metrics::HIT);
        let mut bar = row()
            .key("shot-tools")
            .role("toolbar")
            .label("节点工具")
            .instant_changes()
            .absolute(x, y)
            .size(self.width, height)
            .px(space::XXS)
            .items_center()
            .radius(radius::MENU)
            .fill(c(ink::BAR))
            .border(space::HAIR, c(ink::BAR_EDGE))
            .elevation(tone::BUTTON_SHADOW);
        for b in &self.buttons {
            let w = if self.compact {
                self.scale
            } else {
                b.width * self.scale
            };
            let command = b.command;
            if let Command::Share(op) = command {
                bar = bar.child(op.button(s, id, w, hit, self.compact));
                continue;
            }
            let key = if b.command == Command::Takes {
                format!("video-takes-{id}")
            } else {
                b.key.into()
            };
            let active = matches!(command, Command::Menu(m) if s.draft.popover == Some(NodePopover::Drama(m)))
                || (command == Command::Dialogue && s.draft.popover == Some(NodePopover::Dialogue));
            let disabled = if let Command::Disabled(reason) = command {
                Some(reason)
            } else {
                None
            };
            let color = if disabled.is_some() {
                ink::PLACEHOLDER
            } else {
                ink::INK
            };
            let anchor = [x + self.width - 36., y + height + space::XXS];
            let mut content = row().size(w, hit).gap(space::XXS).center();
            if !b.icon.is_empty() {
                content = content.child(symbol(b.icon, font::SECTION, color));
            }
            if !self.compact && command != Command::More {
                content = content.child(item_text(b.title, font::BODY, color));
                if let Command::Menu(which) = command
                    && which != Menu::Stage
                {
                    content = content.child(symbol("down-small", font::MICRO, color));
                }
            }
            bar = bar.child(
                action(&key, b.title, w, hit, active, disabled, move |s, tx| {
                    if s.current() != Some(id) {
                        return;
                    }
                    if let Command::Menu(m) = command {
                        toggle(s, NodePopover::Drama(m), tx);
                        return;
                    }
                    s.draft.close_popover();
                    match command {
                        Command::More => s.show_selection_actions(id, anchor),
                        Command::Prompt => s.inspect_prompt(id, tx),
                        Command::Import => s.pick(Some(id), tx),
                        Command::Attach => {
                            s.show_director(Some(id));
                            tx.focus("director-input", false);
                        }
                        Command::Preview => s.preview_media(id, tx),
                        Command::Download => s.download(id, tx),
                        Command::Retake(take) => s.open_retake(id, take, tx),
                        Command::Takes => {
                            s.sync_text();
                            s.start_comparison(id, 0);
                        }
                        Command::Dialogue => s.open_dialogue_editor(id, tx),
                        Command::Edit => s.open_sheet(id, lab::Entry::Edit, true),
                        Command::Scene => s.open_sheet(id, lab::Entry::Scene, true),
                        Command::Reveal => s.reveal_audio_file(id, tx),
                        Command::CopyPath => s.copy_audio_relative_path(id, tx),
                        Command::StopSound => s.stop_audio_generation(id),
                        Command::StageExport => s.show_stage_export(id, tx),
                        Command::Disabled(_) | Command::Menu(_) | Command::Share(_) => {}
                    }
                })
                .child(content),
            );
        }
        bar
    }
}
