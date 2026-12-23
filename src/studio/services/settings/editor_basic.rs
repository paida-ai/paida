//! Provider settings tab 0: Connection, endpoint_hint, auth, credential status, capabilities.
use super::super::{Auth, Field, Form, Studio, widgets};
use super::hints;
use paida_generation::{Capability, Credential, Driver};
use paida_ui::{paint::*, tokens::*};
use rune::{El, TextEdit};

fn change(s: &mut Studio) -> &mut Form {
    s.gen_ui.editor.as_mut().expect("service editor open")
}

pub(super) fn render(f: &Form, w: f32, room: f32, mut panel: El) -> El {
    let left = 18.;
    let inner = w;
    let gap = ((room - 445.) * 0.12).clamp(0., 16.);
    let dw = (inner - 18.) / 4.;
    for (i, driver) in [
        Driver::Openai,
        Driver::Custom,
        Driver::Comfyui,
        Driver::Tela,
    ]
    .into_iter()
    .enumerate()
    {
        panel = panel.child(
            widgets::chip(
                &format!("driver-{i}"),
                driver.label(),
                dw,
                f.profile.driver == driver,
                move |s| change(s).switch(driver),
            )
            .absolute(left + i as f32 * (dw + 6.), 52.),
        );
    }

    let unit = (inner - 10.) * 0.5;
    let y = 92. + gap;
    panel = panel
        .child(
            widgets::input_field(
                "cfg-name".into(),
                &f.fields[Field::Name as usize],
                "服务名称",
                "例如，工作室生图",
                unit,
                |s| s.gen_ui.editor.as_mut().map(|v| &mut v.fields[Field::Name as usize]),
            )
            .absolute(left, y),
        )
        .child(
            widgets::input_field(
                "cfg-model".into(),
                &f.fields[Field::Model as usize],
                "默认模型 ID",
                match f.profile.driver {
                    Driver::Tela => "可留空，沿用 Tela 当前模型",
                    Driver::Comfyui => "可留空，在工作流中选定",
                    _ => "服务提供的模型标识",
                },
                unit,
                |s| s.gen_ui.editor.as_mut().map(|v| &mut v.fields[Field::Model as usize]),
            )
            .absolute(left + unit + 10., y),
        );

    let y = y + 60. + gap;
    panel = panel.child(
        widgets::input_field(
            "cfg-address".into(),
            &f.fields[Field::Address as usize],
            "基础地址",
            "https://api.example.com/v1",
            inner,
            |s| s.gen_ui.editor.as_mut().map(|v| &mut v.fields[Field::Address as usize]),
        )
        .absolute(left, y),
    );
    let mut y = y + 58.;
    if let Some(banner) =
        hints::endpoint_banner(f.profile.driver, f.value(Field::Address), inner)
    {
        panel = panel.child(banner.absolute(left, y));
        y += 28.;
    }
    y += 6. + gap;

    let cred_w = (inner * 0.42).min(248.);
    for (i, (mode, name)) in [
        (Auth::Password, "密钥"),
        (Auth::Environment, "变量"),
        (Auth::File, "文件"),
        (Auth::None, "无"),
    ]
    .into_iter()
    .enumerate()
    {
        panel = panel.child(
            widgets::chip(
                &format!("auth-{i}"),
                name,
                cred_w / 4. - 4.,
                f.auth == mode,
                move |s| {
                    let edit = change(s);
                    edit.auth = mode;
                    edit.password.clear_and_hide();
                    edit.fields[Field::Key as usize] = TextEdit::new("");
                },
            )
            .absolute(left + i as f32 * (cred_w / 4.), y + 20.),
        );
    }
    panel = panel.child(label("鉴权方式", font::CAPTION, LESS).absolute(left, y));
    if f.existing && !matches!(f.auth, Auth::None) {
        panel = panel.child(
            hints::credential_badge(f.cred_status).absolute(left + 58., y - 2.),
        );
    }
    let (cap, hint) = match f.auth {
        Auth::Password if matches!(f.profile.credential, Some(Credential::Keychain(_))) => {
            ("系统凭据管理器", "留空则保留原密钥")
        }
        Auth::Password => ("API Key · 保存到系统凭据管理器", "输入服务密钥"),
        Auth::Environment => ("密钥环境变量名", "PAIDA_STUDIO_KEY"),
        Auth::File => ("密钥文件绝对路径", "仅在当前设备读取"),
        Auth::None => ("", ""),
    };
    if f.auth == Auth::None {
        panel = panel.child(
            label("不发送身份凭据", font::BODY, LESS).absolute(left + cred_w + 14., y + 27.),
        );
    } else if f.auth == Auth::Password {
        panel = panel.child(
            widgets::secret_field(
                "cfg-secret".into(),
                &f.password,
                cap,
                hint,
                inner - cred_w - 10.,
                |s| s.gen_ui.editor.as_mut().map(|v| &mut v.password),
            )
            .absolute(left + cred_w + 10., y),
        );
    } else {
        panel = panel.child(
            widgets::input_field(
                "cfg-secret".into(),
                &f.fields[Field::Key as usize],
                cap,
                hint,
                inner - cred_w - 10.,
                |s| s.gen_ui.editor.as_mut().map(|v| &mut v.fields[Field::Key as usize]),
            )
            .absolute(left + cred_w + 10., y),
        );
    }

    let y = y + 63. + gap;
    panel = panel.child(
        label("开放能力  ·  仅选明确声明支持的模式，不靠模型名猜测", font::CAPTION, LESS)
            .absolute(left, y),
    );
    let cols = 4;
    let cw = (inner + 6.) / cols as f32;
    for (i, capa) in Capability::ALL.into_iter().enumerate() {
        let on = f.profile.capabilities.contains(&capa);
        panel = panel.child(
            widgets::chip(
                &format!("cap-{i}"),
                capa.label(),
                cw - 6.,
                on,
                move |s| {
                    let list = &mut change(s).profile.capabilities;
                    if list.contains(&capa) {
                        list.retain(|c| *c != capa);
                    } else {
                        list.push(capa);
                    }
                },
            )
            .absolute(
                left + (i % cols) as f32 * cw,
                y + 18. + (i / cols) as f32 * 38.,
            ),
        );
    }

    let y = y + 98. + gap;
    panel
        .child(
            widgets::chip(
                "cfg-enabled",
                if f.profile.enabled {
                    "已启用"
                } else {
                    "未启用"
                },
                86.,
                f.profile.enabled,
                |s| {
                    let p = &mut change(s).profile;
                    p.enabled = !p.enabled;
                },
            )
            .absolute(left, y),
        )
        .child(
            widgets::chip(
                "cfg-default",
                if f.default_for {
                    "默认服务  ✓"
                } else {
                    "设为默认服务"
                },
                132.,
                f.default_for,
                |s| {
                    let f = change(s);
                    f.default_for = !f.default_for;
                    f.changed_default = true;
                },
            )
            .absolute(left + 94., y),
        )
}
