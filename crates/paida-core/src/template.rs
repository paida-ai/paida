//! Structured canvas templates. Templates never reference sample media files
//! or external assets; every node, link and group is created in one transaction.
use crate::canvas::{Id, Kind, Point};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplateKind {
    ShotPipeline,
    StoryboardStrip,
    CharacterSheet,
    SceneLighting,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TemplateResult {
    pub node_ids: Vec<Id>,
    pub group_ids: Vec<Id>,
}

pub struct NodeSpec {
    pub kind: Kind,
    pub offset: Point,
    pub title: &'static str,
    pub prompt: &'static str,
}

pub struct GroupSpec {
    pub title: &'static str,
    pub color: Option<u8>,
    pub members: &'static [usize],
}

pub struct Blueprint {
    pub nodes: &'static [NodeSpec],
    pub links: &'static [(usize, usize)],
    pub groups: &'static [GroupSpec],
}

impl TemplateKind {
    pub const ALL: [Self; 4] = [
        Self::ShotPipeline,
        Self::StoryboardStrip,
        Self::CharacterSheet,
        Self::SceneLighting,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::ShotPipeline => "镜头流程",
            Self::StoryboardStrip => "分镜长条",
            Self::CharacterSheet => "角色设定表",
            Self::SceneLighting => "场景光影",
        }
    }

    pub const fn summary(self) -> &'static str {
        match self {
            Self::ShotPipeline => "脚本、角色与场景汇入一条成片视频节点",
            Self::StoryboardStrip => "脚本串联四段连续镜头的叙事推进结构",
            Self::CharacterSheet => "角色小传驱动正面、侧面、表情与服装参考",
            Self::SceneLighting => "同一场景拆解日间、黄昏、雨夜光影并汇入动态镜头",
        }
    }

    pub fn blueprint(self) -> Blueprint {
        match self {
            Self::ShotPipeline => Blueprint {
                nodes: &[
                    NodeSpec {
                        kind: Kind::Text,
                        offset: [0., 0.],
                        title: "灵感 · 剧本",
                        prompt: "写下本场戏的对白、情绪节奏与镜头重点。",
                    },
                    NodeSpec {
                        kind: Kind::Image,
                        offset: [0., 184.],
                        title: "角色 · 造型",
                        prompt: "主角造型、发型、服装与神态参考。",
                    },
                    NodeSpec {
                        kind: Kind::Image,
                        offset: [0., 392.],
                        title: "场景 · 环境",
                        prompt: "空间布局、天气与环境氛围参考。",
                    },
                    NodeSpec {
                        kind: Kind::Video,
                        offset: [368., 158.],
                        title: "视频 · 成片",
                        prompt: "综合剧本与参考图生成目标镜头。",
                    },
                ],
                links: &[(0, 3), (1, 3), (2, 3)],
                groups: &[GroupSpec {
                    title: "镜头流程",
                    color: Some(1),
                    members: &[0, 1, 2, 3],
                }],
            },
            Self::StoryboardStrip => Blueprint {
                nodes: &[
                    NodeSpec {
                        kind: Kind::Text,
                        offset: [0., 50.],
                        title: "分镜脚本",
                        prompt: "概括整场戏的起承转合与景别切换。",
                    },
                    NodeSpec {
                        kind: Kind::Video,
                        offset: [332., 0.],
                        title: "镜 01 · 开场",
                        prompt: "建立空间与环境氛围的远景镜头。",
                    },
                    NodeSpec {
                        kind: Kind::Video,
                        offset: [816., 0.],
                        title: "镜 02 · 推进",
                        prompt: "人物入画并引出核心动作。",
                    },
                    NodeSpec {
                        kind: Kind::Video,
                        offset: [332., 304.],
                        title: "镜 03 · 转折",
                        prompt: "近景或特写捕捉关键情绪变化。",
                    },
                    NodeSpec {
                        kind: Kind::Video,
                        offset: [816., 304.],
                        title: "镜 04 · 收束",
                        prompt: "定格留白或衔接下一场。",
                    },
                ],
                links: &[(0, 1), (1, 2), (2, 3), (3, 4)],
                groups: &[GroupSpec {
                    title: "分镜长条",
                    color: Some(0),
                    members: &[0, 1, 2, 3, 4],
                }],
            },
            Self::CharacterSheet => Blueprint {
                nodes: &[
                    NodeSpec {
                        kind: Kind::Text,
                        offset: [0., 118.],
                        title: "角色小传",
                        prompt: "年龄、性格、职业、标志性服装与色彩。",
                    },
                    NodeSpec {
                        kind: Kind::Image,
                        offset: [344., 0.],
                        title: "正面定妆",
                        prompt: "正面全身或半身站姿，中性布光。",
                    },
                    NodeSpec {
                        kind: Kind::Image,
                        offset: [648., 0.],
                        title: "侧面参考",
                        prompt: "四分之三侧与轮廓比例参考。",
                    },
                    NodeSpec {
                        kind: Kind::Image,
                        offset: [344., 224.],
                        title: "表情拆解",
                        prompt: "平静、惊讶、沉思等核心情绪。",
                    },
                    NodeSpec {
                        kind: Kind::Image,
                        offset: [648., 224.],
                        title: "服装细节",
                        prompt: "领口、袖口、随身道具与材质特写。",
                    },
                ],
                links: &[(0, 1), (0, 2), (0, 3), (0, 4)],
                groups: &[GroupSpec {
                    title: "角色设定",
                    color: Some(2),
                    members: &[0, 1, 2, 3, 4],
                }],
            },
            Self::SceneLighting => Blueprint {
                nodes: &[
                    NodeSpec {
                        kind: Kind::Text,
                        offset: [0., 224.],
                        title: "场景设定",
                        prompt: "建筑结构、主材质、景深与机位角度。",
                    },
                    NodeSpec {
                        kind: Kind::Image,
                        offset: [332., 0.],
                        title: "日间基准",
                        prompt: "自然日光下的干净参考图。",
                    },
                    NodeSpec {
                        kind: Kind::Image,
                        offset: [332., 212.],
                        title: "黄昏暖调",
                        prompt: "低角度逆光与暖色长阴影。",
                    },
                    NodeSpec {
                        kind: Kind::Image,
                        offset: [332., 424.],
                        title: "雨夜霓虹",
                        prompt: "冷暖对比反光与湿润地面。",
                    },
                    NodeSpec {
                        kind: Kind::Video,
                        offset: [664., 174.],
                        title: "光影转换",
                        prompt: "保持机位稳定，过渡昼夜光线与氛围。",
                    },
                ],
                links: &[(0, 1), (0, 2), (0, 3), (1, 4), (2, 4), (3, 4)],
                groups: &[GroupSpec {
                    title: "场景光影",
                    color: Some(3),
                    members: &[0, 1, 2, 3, 4],
                }],
            },
        }
    }

    pub fn bounds(self) -> [f32; 2] {
        let bp = self.blueprint();
        let mut r = 0f32;
        let mut b = 0f32;
        for spec in bp.nodes {
            let [w, h] = spec.kind.default_size();
            r = r.max(spec.offset[0] + w);
            b = b.max(spec.offset[1] + h);
        }
        [r, b]
    }
}
