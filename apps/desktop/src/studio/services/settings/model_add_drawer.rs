//! Docked Add Model sheet visible immediately inside `provider-editor-card`.
//! Keeps Cancel/Add actions pinned above the fold and preserves unsaved drafts.
use super::super::{Field, Form, widgets};
use super::model_drawer::{change, drawer_input, error_banner, icon_close, toggle_pill};
use paida_generation::ModelModality;
use paida_ui::{paint::*, tokens::*};
use rune::{El, col, el, row};

pub(super) fn render_add_drawer(f: &Form, w: f32, h: f32, pad: f32) -> El {
    let inner = (w - pad * 2.).max(120.);
    let header_h = 34.;
    let err_h = if f.drawer_error.is_some() { 32. } else { 0. };
    let footer_h = 44. + err_h;
    let body_h = (h - header_h - footer_h - 14.).max(80.);
    let has_draft =
        !f.value(Field::NewModel).is_empty() || !f.value(Field::NewModelLabel).is_empty();

    let mut header = row()
        .key("cfg-add-drawer-header")
        .w(inner)
        .h(header_h)
        .shrink_by(0.)
        .gap(8.)
        .items_center()
        .child(caption("添加模型", font::BODY, font::MEDIUM, INK));
    if has_draft {
        header = header.child(widgets::muted_tag("草稿已保留", LESS, CARD));
    }
    header = header.child(el().grow(1.)).child(icon_close(
        "cfg-add-close-x",
        "关闭（保留未提交草稿）",
        |s, _| {
            let edit = change(s);
            edit.adding_model = false;
            edit.drawer_error = None;
        },
    ));

    let mod_tip = match f.new_model_modality {
        ModelModality::Text => "仅声明对话能力，不会自动开启画面或音频",
        ModelModality::Audio => "独立音频模型（语音合成 / 音乐 / 音效）",
        ModelModality::Image => "文生图与图像编辑模型",
        ModelModality::Video => "视频生成模型，支持配置规格组合",
    };
    let mw = ((inner - 18.) / 4.).clamp(44., 64.);
    let mut mod_pick = row().w(inner).shrink_by(0.).gap(6.).items_center();
    for (mi, mod_v) in [
        ModelModality::Image,
        ModelModality::Video,
        ModelModality::Text,
        ModelModality::Audio,
    ]
    .into_iter()
    .enumerate()
    {
        mod_pick = mod_pick.child(toggle_pill(
            format!("cfg-new-mod-{mi}"),
            mod_v.label(),
            f.new_model_modality == mod_v,
            mw,
            false,
            false,
            mod_v.label(),
            move |s, _| change(s).new_model_modality = mod_v,
        ));
    }

    let body = col()
        .key("cfg-add-drawer-scroll")
        .size(inner, body_h)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.)
        .gap(10.)
        .child(
            col()
                .w(inner)
                .shrink_by(0.)
                .gap(5.)
                .child(label("模型类型", font::DETAIL, LESS))
                .child(mod_pick)
                .child(label(mod_tip, font::DETAIL, MUTED)),
        )
        .child(drawer_input(
            false,
            f,
            Field::NewModel,
            "cfg-add-model".into(),
            "模型 ID",
            "输入模型 ID，如 demo-chat-v1",
            inner,
            32.,
        ))
        .child(drawer_input(
            false,
            f,
            Field::NewModelLabel,
            "cfg-add-model-label".into(),
            "显示名称（可选）",
            "留空则沿用模型 ID",
            inner,
            32.,
        ));

    let mut footer = col().w(inner).h(footer_h).shrink_by(0.).gap(6.);
    if let Some(ref err) = f.drawer_error {
        footer = footer.child(error_banner("cfg-add-model-error", err, inner));
    }
    footer = footer.child(
        row()
            .w(inner)
            .h(34.)
            .shrink_by(0.)
            .gap(8.)
            .items_center()
            .child(label("关闭后草稿自动保留", font::DETAIL, MUTED).truncate())
            .child(el().grow(1.))
            .child(widgets::soft_btn(
                "cfg-add-model-close",
                "取消",
                None,
                64.,
                30.,
                |s, _| {
                    let edit = change(s);
                    edit.adding_model = false;
                    edit.drawer_error = None;
                },
            ))
            .child(widgets::solid_action(
                "cfg-add-model-btn",
                "添加",
                Some("add"),
                72.,
                30.,
                |s, _| {
                    let edit = change(s);
                    if let Err(err) = edit.try_add_new_model() {
                        edit.drawer_error = Some(err);
                    }
                },
            )),
    );

    el().key("cfg-add-model-bar")
        .role("dialog")
        .label("添加模型")
        .hit()
        .size(w, h)
        .fill(c(PANEL))
        .child(
            col()
                .size(inner, h - 10.)
                .absolute(pad, 0.)
                .gap(6.)
                .child(header)
                .child(widgets::hairline(inner, HAIRLINE))
                .child(body)
                .child(widgets::hairline(inner, HAIRLINE))
                .child(footer),
        )
}
