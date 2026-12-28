//! Strict handoff from standalone Creation page into the active canvas.
//! Always goes through `Studio::commit_command`:
//!   1. `Operation::Create` -> obtains `node_id`
//!   2. `<= 16 MiB`: `Operation::Import`
//!      `>  16 MiB`: `Operation::Upload(Begin -> Part* -> Finish)`
use super::super::CreateMode;
use super::HistoryEntry;
use crate::studio::Studio;
use paida_service::{
    Access, Operation,
    dispatch::Request,
    operations::{Create, Import, Transfer, TransferStep, Type},
};
use std::fs;

const IMPORT_LIMIT: usize = 16 * 1024 * 1024;
const PART_BYTES: usize = 512 * 1024;

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub(super) fn send_to_canvas(s: &mut Studio, entry: &HistoryEntry) -> Result<u64, String> {
    if s.session.storage.project.is_none() {
        return Err("请先打开或新建项目后再添加到画布".into());
    }
    let path = entry.temp_path.as_ref().ok_or("该记录没有可用的临时素材")?;
    let bytes = fs::read(path).map_err(|_| "无法读取临时生成素材")?;
    let kind = match entry.mode {
        CreateMode::Image => Type::Image,
        CreateMode::Video => Type::Video,
    };
    let pos = [
        -s.board.view.offset[0] / s.board.view.zoom.max(0.1) + 160.,
        -s.board.view.offset[1] / s.board.view.zoom.max(0.1) + 140.,
    ];
    let prompt = entry.canvas_prompt();
    let title = if prompt.chars().count() > 16 {
        format!("{}…", prompt.chars().take(15).collect::<String>())
    } else if !prompt.trim().is_empty() {
        prompt.trim().to_owned()
    } else {
        match entry.mode {
            CreateMode::Image => "生成图片".into(),
            CreateMode::Video => "生成视频".into(),
        }
    };
    let access = Access {
        write: true,
        ..Access::default()
    };
    let create_req = Request::checked(
        access,
        Operation::Create(Create {
            square_text: false,
            asset_role: None,
            kind,
            position: pos,
            title: Some(title),
            prompt: Some(prompt),
            inputs: vec![],
        }),
        None,
    )?;
    let created = s.commit_command(create_req)?;
    let node_id = created["node_id"]
        .as_u64()
        .ok_or("创建画布节点后未返回 node_id")?;

    if bytes.len() <= IMPORT_LIMIT {
        let import_req = Request::checked(
            access,
            Operation::Import(Import {
                node_id: Some(node_id),
                reference_for: None,
                frame_role: None,
                extension: entry.extension.to_owned(),
                data_base64: encode_base64(&bytes),
                position: None,
            }),
            None,
        )?;
        s.commit_command(import_req)?;
    } else {
        let begin_req = Request::checked(
            access,
            Operation::Upload(Transfer {
                transfer: TransferStep::Begin {
                    extension: entry.extension.to_owned(),
                    total_bytes: bytes.len() as u64,
                    node_id: Some(node_id),
                    position: None,
                },
            }),
            None,
        )?;
        let begun = s.commit_command(begin_req)?;
        let upload_id = begun["upload_id"]
            .as_u64()
            .ok_or("分块上传未返回 upload_id")?;
        let chunk_size = begun["max_part_bytes"]
            .as_u64()
            .map(|n| n as usize)
            .unwrap_or(PART_BYTES)
            .clamp(1, PART_BYTES);
        let mut offset = 0usize;
        while offset < bytes.len() {
            let end = (offset + chunk_size).min(bytes.len());
            let part_req = Request::checked(
                access,
                Operation::Upload(Transfer {
                    transfer: TransferStep::Part {
                        upload_id,
                        offset: offset as u64,
                        data_base64: encode_base64(&bytes[offset..end]),
                    },
                }),
                None,
            );
            let res = part_req.and_then(|r| s.commit_command(r));
            if let Err(err) = res {
                if let Ok(abort) = Request::checked(
                    access,
                    Operation::Upload(Transfer {
                        transfer: TransferStep::Abort { upload_id },
                    }),
                    None,
                ) {
                    let _ = s.commit_command(abort);
                }
                return Err(err);
            }
            offset = end;
        }
        let finish_req = Request::checked(
            access,
            Operation::Upload(Transfer {
                transfer: TransferStep::Finish { upload_id },
            }),
            None,
        )?;
        s.commit_command(finish_req)?;
    }
    Ok(node_id)
}
