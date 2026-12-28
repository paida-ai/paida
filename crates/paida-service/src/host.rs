//! The project owner executes one authorized request at a time. Session already
//! owns the lock, history, workers and durable state. Borrow it for this commit
//! so adding a new renderer never requires copying the board or its media.
use crate::{
    AudioPlayer, Operation, Player, StageViewport,
    dispatch::{self, Request},
};
use paida_core::Session;
use serde_json::Value;

/// Only effects that cannot be inferred cheaply from the visible graph.
/// There is no renderer, window handle or UI callback in this contract.
#[derive(Debug)]
pub struct Changes {
    /// Task queued by this command. Queries and existing task receipts leave this empty.
    pub queued: Option<paida_core::canvas::Id>,
    pub revised: bool,
    pub rebind_selection: bool,
    pub reset_playback: bool,
}

#[derive(Debug)]
pub enum Reply {
    Applied { value: Value, changes: Changes },
    Playback(Player),
    AudioPlayback(AudioPlayer),
    StageViewport(StageViewport),
}

pub fn commit(session: &mut Session, request: Request) -> Result<Reply, String> {
    use Operation::*;
    let before = session.revision;
    let active = session.board.active_canvas_id();
    if request.expected.is_some_and(|expected| expected != before) {
        return Err("画布已变化，请重新读取 canvas_state".into());
    }
    let (rebind_selection, reset_playback) = match request.operation {
        Player(action) => return Ok(Reply::Playback(action)),
        AudioPlayer(action) => return Ok(Reply::AudioPlayback(action)),
        CanvasSwitch(_) | CanvasCreate(_) => (true, true),
        StageViewport(action) => return Ok(Reply::StageViewport(action)),
        Undo(_) | Redo(_) | Choose(_) => (true, true),
        Select(_)
        | Delete(_)
        | Text(_)
        | Batch(_)
        | Create(_)
        | Duplicate(_)
        | GroupNodes(_)
        | GroupUpdate(_)
        | Ungroup(_)
        | CloneNodes(_)
        | ArrangeNodes(_)
        | ApplyTemplate(_)
        | Reconnect(_)
        | DirectorDecide(_)
        | DirectorGenerationSubmit(_)
        | StageCreate(_)
        | StageApply(_)
        | StageSnapshotRestore(_)
        | StageCapture(_)
        | ContinuityPackCreate(_)
        | ContinuityPackUpdate(_)
        | ContinuityPackDelete(_)
        | AssetVariantCreate(_)
        | DialogueTrackUpdate(_)
        | DialoguePrepareAudio(_)
        | VideoDialogueMix(_) => (true, false),
        _ => (false, false),
    };
    let (value, queued) = dispatch::apply(session, request)?;
    let revised = before != session.revision;
    let switched = active != session.board.active_canvas_id();
    Ok(Reply::Applied {
        value,
        changes: Changes {
            queued,
            revised,
            rebind_selection: rebind_selection || switched,
            reset_playback: switched || (reset_playback && revised),
        },
    })
}
