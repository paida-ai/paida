//! SQLite connection setup, schema migrations, and atomic CAS operations.
use super::{
    Delivery, Message, Proposal, Reference, Role, Summary, Thread,
    path::protect_side_files,
    validate::{MAX_THREADS_PER_PROJECT, PreparedMessage},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::{path::Path, time::Duration};

const SCHEMA_VERSION: i32 = 1;
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS threads (
    project_key TEXT NOT NULL,
    id          INTEGER NOT NULL,
    title       TEXT NOT NULL,
    service     TEXT NOT NULL,
    model       TEXT NOT NULL,
    version     INTEGER NOT NULL CHECK (version >= 1),
    updated_ms  INTEGER NOT NULL CHECK (updated_ms >= 0),
    PRIMARY KEY (project_key, id)
);

CREATE INDEX IF NOT EXISTS idx_threads_project_updated
    ON threads (project_key, updated_ms DESC, id DESC);

CREATE TABLE IF NOT EXISTS messages (
    project_key    TEXT NOT NULL,
    thread_id      INTEGER NOT NULL,
    seq            INTEGER NOT NULL CHECK (seq >= 0),
    id             INTEGER NOT NULL,
    role           TEXT NOT NULL CHECK (role IN ('user', 'assistant', 'tool')),
    text           TEXT NOT NULL,
    refs_json      TEXT NOT NULL,
    state          TEXT NOT NULL CHECK (state IN ('streaming', 'complete', 'stopped', 'failed', 'interrupted')),
    proposals_json TEXT NOT NULL,
    created_ms     INTEGER NOT NULL CHECK (created_ms >= 0),
    PRIMARY KEY (project_key, thread_id, id),
    UNIQUE (project_key, thread_id, seq),
    FOREIGN KEY (project_key, thread_id) REFERENCES threads (project_key, id) ON DELETE CASCADE
);
"#;

pub(super) fn init_schema(path: &Path) -> Result<(), String> {
    let conn = open_conn(path)?;
    let result = (|| -> Result<(), String> {
        let ver: i32 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(|_| "无法读取对话数据库版本")?;
        if ver > SCHEMA_VERSION {
            return Err("对话数据库版本高于当前程序支持版本".into());
        }
        if ver < SCHEMA_VERSION {
            let tx = conn
                .unchecked_transaction()
                .map_err(|_| "无法初始化对话数据库事务")?;
            tx.execute_batch(SCHEMA_SQL)
                .map_err(|_| "无法创建对话数据库表结构")?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)
                .map_err(|_| "无法写入对话数据库版本")?;
            tx.commit().map_err(|_| "无法提交对话数据库初始化")?;
        }
        Ok(())
    })();
    drop(conn);
    protect_side_files(path)?;
    result
}

pub(super) fn list_threads(path: &Path, project_key: &str) -> Result<Vec<Summary>, String> {
    let conn = open_conn(path)?;
    let result = (|| -> Result<Vec<Summary>, String> {
        let mut stmt = conn
            .prepare(
                "SELECT id, title, service, model, updated_ms, version
                 FROM threads
                 WHERE project_key = ?1
                 ORDER BY updated_ms DESC, id DESC
                 LIMIT ?2",
            )
            .map_err(|_| "无法准备对话列表查询")?;
        let rows = stmt
            .query_map(
                params![project_key, MAX_THREADS_PER_PROJECT as i64],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, i64>(5)?,
                    ))
                },
            )
            .map_err(|_| "无法读取对话列表")?;
        let mut out = Vec::new();
        for row in rows {
            let (id, title, service, model, updated_ms, version) =
                row.map_err(|_| "对话列表记录损坏")?;
            out.push(Summary {
                id: u64::try_from(id).map_err(|_| "对话编号损坏")?,
                title,
                service,
                model,
                updated_ms: u64::try_from(updated_ms).map_err(|_| "对话时间戳损坏")?,
                version: u64::try_from(version).map_err(|_| "对话版本号损坏")?,
            });
        }
        Ok(out)
    })();
    drop(conn);
    protect_side_files(path)?;
    result
}

pub(super) fn get_thread(
    path: &Path,
    project_key: &str,
    id: u64,
) -> Result<Option<Thread>, String> {
    if id == 0 {
        return Ok(None);
    }
    let Ok(id_i64) = i64::try_from(id) else {
        return Ok(None);
    };
    let mut conn = open_conn(path)?;
    let result = (|| -> Result<Option<Thread>, String> {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Deferred)
            .map_err(|_| "无法开启对话读取事务")?;
        let header = tx
            .query_row(
                "SELECT id, title, service, model, version, updated_ms
                 FROM threads
                 WHERE project_key = ?1 AND id = ?2",
                params![project_key, id_i64],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, i64>(5)?,
                    ))
                },
            )
            .optional()
            .map_err(|_| "无法读取对话元数据")?;
        let Some((tid, title, service, model, version, updated_ms)) = header else {
            return Ok(None);
        };
        let mut stmt = tx
            .prepare(
                "SELECT id, role, text, refs_json, state, proposals_json, created_ms
                 FROM messages
                 WHERE project_key = ?1 AND thread_id = ?2
                 ORDER BY seq ASC",
            )
            .map_err(|_| "无法准备对话消息查询")?;
        let rows = stmt
            .query_map(params![project_key, id_i64], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, i64>(6)?,
                ))
            })
            .map_err(|_| "无法读取对话消息")?;
        let mut messages = Vec::new();
        for row in rows {
            let (mid, role_s, text, refs_json, state_s, proposals_json, created_ms) =
                row.map_err(|_| "对话消息记录损坏")?;
            let role = Role::from_db(&role_s).ok_or("对话消息角色损坏")?;
            let raw_state = Delivery::from_db(&state_s).ok_or("对话消息状态损坏")?;
            // Reading back persisted streaming rows surfaces Interrupted without
            // mutating version so a live in-memory turn can still commit via CAS.
            let state = match raw_state {
                Delivery::Streaming => Delivery::Interrupted,
                other => other,
            };
            let refs: Vec<Reference> =
                serde_json::from_str(&refs_json).map_err(|_| "对话引用记录损坏")?;
            let actions: super::StoredActions<Vec<Proposal>> =
                serde_json::from_str(&proposals_json).map_err(|_| "对话操作记录损坏")?;
            let (canvas_id, proposals) = match actions {
                super::StoredActions::Main(items) => (None, items),
                super::StoredActions::Canvas {
                    canvas_id,
                    proposals,
                } if canvas_id > 0 && role == Role::Assistant => (Some(canvas_id), proposals),
                _ => return Err("对话画布编号无效".into()),
            };
            messages.push(Message {
                canvas_id,
                id: u64::try_from(mid).map_err(|_| "消息编号损坏")?,
                role,
                text,
                refs,
                state,
                proposals,
                created_ms: u64::try_from(created_ms).map_err(|_| "消息时间戳损坏")?,
            });
        }
        drop(stmt);
        tx.commit().map_err(|_| "无法结束对话读取事务")?;
        Ok(Some(Thread {
            id: u64::try_from(tid).map_err(|_| "对话编号损坏")?,
            title,
            service,
            model,
            messages,
            version: u64::try_from(version).map_err(|_| "对话版本号损坏")?,
            updated_ms: u64::try_from(updated_ms).map_err(|_| "对话时间戳损坏")?,
        }))
    })();
    drop(conn);
    protect_side_files(path)?;
    result
}

pub(super) fn save_thread(
    path: &Path,
    project_key: &str,
    thread: &Thread,
    prepared: &[PreparedMessage],
    now_ms: u64,
) -> Result<(u64, u64), String> {
    let tid = i64::try_from(thread.id).map_err(|_| "对话编号无效")?;
    let expected_ver = i64::try_from(thread.version).map_err(|_| "对话版本号无效")?;
    let next_ver_u64 = thread.version.checked_add(1).ok_or("对话版本号溢出")?;
    let next_ver = i64::try_from(next_ver_u64).map_err(|_| "对话版本号溢出")?;
    let now_i64 = i64::try_from(now_ms).map_err(|_| "对话时间戳无效")?;

    let mut conn = open_conn(path)?;
    let result = (|| -> Result<u64, String> {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| "无法开启对话保存事务")?;
        let next_updated_i64 = if thread.version == 0 {
            let exists: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM threads WHERE project_key = ?1 AND id = ?2",
                    params![project_key, tid],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|_| "无法检查对话唯一性")?;
            if exists.is_some() {
                return Err("对话已存在或版本冲突".into());
            }
            let count: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM threads WHERE project_key = ?1",
                    params![project_key],
                    |row| row.get(0),
                )
                .map_err(|_| "无法统计项目对话数量")?;
            if count >= MAX_THREADS_PER_PROJECT as i64 {
                return Err(format!("每个项目最多保留 {MAX_THREADS_PER_PROJECT} 个对话"));
            }
            tx.execute(
                "INSERT INTO threads (project_key, id, title, service, model, version, updated_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    project_key,
                    tid,
                    thread.title,
                    thread.service,
                    thread.model,
                    next_ver,
                    now_i64
                ],
            )
            .map_err(|_| "无法写入新对话")?;
            now_i64
        } else {
            let prev_updated: Option<i64> = tx
                .query_row(
                    "SELECT updated_ms FROM threads
                     WHERE project_key = ?1 AND id = ?2 AND version = ?3",
                    params![project_key, tid, expected_ver],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|_| "无法核对对话版本")?;
            let Some(prev_ms) = prev_updated else {
                return Err("对话不存在或版本已过期".into());
            };
            let updated_ms = now_i64.max(prev_ms);
            let affected = tx
                .execute(
                    "UPDATE threads
                     SET title = ?1, service = ?2, model = ?3, version = ?4, updated_ms = ?5
                     WHERE project_key = ?6 AND id = ?7 AND version = ?8",
                    params![
                        thread.title,
                        thread.service,
                        thread.model,
                        next_ver,
                        updated_ms,
                        project_key,
                        tid,
                        expected_ver
                    ],
                )
                .map_err(|_| "无法更新对话元数据")?;
            if affected != 1 {
                return Err("对话版本冲突，未写入".into());
            }
            tx.execute(
                "DELETE FROM messages WHERE project_key = ?1 AND thread_id = ?2",
                params![project_key, tid],
            )
            .map_err(|_| "无法清理旧消息快照")?;
            updated_ms
        };

        let mut insert = tx
            .prepare(
                "INSERT INTO messages
                 (project_key, thread_id, seq, id, role, text, refs_json, state, proposals_json, created_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            )
            .map_err(|_| "无法准备消息写入语句")?;
        for (seq, (msg, prep)) in thread.messages.iter().zip(prepared.iter()).enumerate() {
            insert
                .execute(params![
                    project_key,
                    tid,
                    seq as i64,
                    prep.id,
                    prep.role,
                    msg.text,
                    prep.refs_json,
                    prep.state,
                    prep.proposals_json,
                    prep.created_ms
                ])
                .map_err(|_| "无法写入对话消息")?;
        }
        drop(insert);
        tx.commit().map_err(|_| "无法提交对话保存事务")?;
        u64::try_from(next_updated_i64).map_err(|_| "对话时间戳无效".into())
    })();
    drop(conn);
    protect_side_files(path)?;
    result.map(|updated_ms| (next_ver_u64, updated_ms))
}

pub(super) fn delete_thread(
    path: &Path,
    project_key: &str,
    id: u64,
    version: u64,
) -> Result<(), String> {
    if id == 0 || version == 0 {
        return Err("对话编号或版本号无效".into());
    }
    let tid = i64::try_from(id).map_err(|_| "对话编号无效")?;
    let ver = i64::try_from(version).map_err(|_| "对话版本号无效")?;
    let mut conn = open_conn(path)?;
    let result = (|| -> Result<(), String> {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| "无法开启对话删除事务")?;
        let affected = tx
            .execute(
                "DELETE FROM threads WHERE project_key = ?1 AND id = ?2 AND version = ?3",
                params![project_key, tid, ver],
            )
            .map_err(|_| "无法删除对话")?;
        if affected != 1 {
            return Err("对话不存在或版本已过期".into());
        }
        tx.commit().map_err(|_| "无法提交对话删除事务")?;
        Ok(())
    })();
    drop(conn);
    protect_side_files(path)?;
    result
}

fn open_conn(path: &Path) -> Result<Connection, String> {
    let conn = Connection::open(path).map_err(|_| "无法打开对话数据库")?;
    conn.busy_timeout(BUSY_TIMEOUT)
        .map_err(|_| "无法设置对话数据库超时")?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA trusted_schema = OFF;
         PRAGMA temp_store = MEMORY;
         PRAGMA secure_delete = ON;
         PRAGMA synchronous = FULL;
         PRAGMA journal_mode = DELETE;",
    )
    .map_err(|_| "无法配置对话数据库安全选项")?;
    Ok(conn)
}
