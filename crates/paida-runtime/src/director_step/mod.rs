//! Synchronous per-turn director reducer powered by a slimmed pure-ES
//! extraction of OpenCode Core running inside pinned QuickJS (`rquickjs`).
//!
//! No filesystem, network, shell, credential, or dynamic code execution access
//! is exposed to the script or model output. Each `Step` owns one isolated
//! runtime and is intended to live on a single worker thread for one turn.

mod schema;

pub use schema::{tools, validate_generation_args};

use rquickjs::context::intrinsic;
use rquickjs::{CatchResultExt, CaughtError, Context, Function, Persistent, Runtime};
use schema::{
    MAX_CALL_JSON_BYTES, MAX_CALLS_PER_TURN, validate_call_args, validate_call_id,
    validate_finish_reason, validate_text_delta, validate_tool_name,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const REDUCER_JS: &str = include_str!("reducer.js");
const GENERATION_JS: &str = include_str!("generation.js");
const MEMORY_LIMIT_BYTES: usize = 4 * 1024 * 1024;
const MAX_STACK_SIZE_BYTES: usize = 256 * 1024;
const GC_THRESHOLD_BYTES: usize = 1024 * 1024;
const EVAL_DEADLINE: Duration = Duration::from_millis(250);

/// Validated director tool proposal emitted in stream order on a `tool_calls` turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// Terminal result of one director turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub text: String,
    pub calls: Vec<Call>,
    pub needs_continuation: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TurnState {
    Open,
    Finished,
    Interrupted,
}

struct Deadline {
    origin: Instant,
    limit_nanos: AtomicU64,
}

impl Deadline {
    fn new() -> Self {
        Self {
            origin: Instant::now(),
            limit_nanos: AtomicU64::new(0),
        }
    }

    fn arm(&self, budget: Duration) {
        let elapsed = Instant::now().saturating_duration_since(self.origin);
        let target = elapsed.saturating_add(budget);
        let nanos = target.as_nanos().clamp(1, u64::MAX as u128) as u64;
        self.limit_nanos.store(nanos, Ordering::Release);
    }

    fn clear(&self) {
        self.limit_nanos.store(0, Ordering::Release);
    }

    fn expired(&self) -> bool {
        let limit = self.limit_nanos.load(Ordering::Acquire);
        if limit == 0 {
            return false;
        }
        let elapsed = Instant::now()
            .saturating_duration_since(self.origin)
            .as_nanos();
        elapsed >= limit as u128
    }
}

struct DeadlineGuard<'a>(&'a Deadline);

impl Drop for DeadlineGuard<'_> {
    fn drop(&mut self) {
        self.0.clear();
    }
}

/// Single-turn synchronous state engine. Not `Send`; run per turn on one worker.
pub struct Step {
    // Persistent JS handles must drop before `ctx` and `rt`.
    push_text_fn: Persistent<Function<'static>>,
    call_fn: Persistent<Function<'static>>,
    finish_fn: Persistent<Function<'static>>,
    interrupt_fn: Persistent<Function<'static>>,
    ctx: Context,
    rt: Runtime,
    deadline: Arc<Deadline>,
    state: TurnState,
    text_bytes: usize,
    chunk_count: usize,
    call_count: usize,
}

impl Step {
    /// Initializes an isolated QuickJS runtime loaded with the embedded reducer.
    pub fn new() -> Result<Self, String> {
        let rt = Runtime::new().map_err(|_| "failed to initialize QuickJS runtime".to_owned())?;
        rt.set_memory_limit(MEMORY_LIMIT_BYTES);
        rt.set_max_stack_size(MAX_STACK_SIZE_BYTES);
        rt.set_gc_threshold(GC_THRESHOLD_BYTES);

        let deadline = Arc::new(Deadline::new());
        let interrupt_deadline = Arc::clone(&deadline);
        rt.set_interrupt_handler(Some(Box::new(move || interrupt_deadline.expired())));

        let ctx = Context::custom::<(intrinsic::Eval, intrinsic::Json, intrinsic::MapSet)>(&rt)
            .map_err(|_| "failed to create restricted QuickJS context".to_owned())?;

        let (push_text_fn, call_fn, finish_fn, interrupt_fn) = {
            let _guard = arm_deadline(&deadline);
            ctx.with(|ctx| {
                let factory: Function = ctx
                    .eval(REDUCER_JS)
                    .catch(&ctx)
                    .map_err(format_caught_error)?;
                let generation: Function = ctx
                    .eval(GENERATION_JS)
                    .catch(&ctx)
                    .map_err(format_caught_error)?;
                let _ = ctx.globals().remove("eval");
                let turn: rquickjs::Object = factory
                    .call((generation,))
                    .catch(&ctx)
                    .map_err(format_caught_error)?;

                let push_text_fn: Function = turn
                    .get("pushText")
                    .catch(&ctx)
                    .map_err(format_caught_error)?;
                let call_fn: Function =
                    turn.get("call").catch(&ctx).map_err(format_caught_error)?;
                let finish_fn: Function = turn
                    .get("finish")
                    .catch(&ctx)
                    .map_err(format_caught_error)?;
                let interrupt_fn: Function = turn
                    .get("interrupt")
                    .catch(&ctx)
                    .map_err(format_caught_error)?;

                Ok::<_, String>((
                    Persistent::save(&ctx, push_text_fn),
                    Persistent::save(&ctx, call_fn),
                    Persistent::save(&ctx, finish_fn),
                    Persistent::save(&ctx, interrupt_fn),
                ))
            })?
        };

        Ok(Self {
            push_text_fn,
            call_fn,
            finish_fn,
            interrupt_fn,
            ctx,
            rt,
            deadline,
            state: TurnState::Open,
            text_bytes: 0,
            chunk_count: 0,
            call_count: 0,
        })
    }

    /// Appends one incremental assistant text delta for this turn.
    pub fn push_text(&mut self, delta: &str) -> Result<(), String> {
        self.ensure_open()?;
        let next_bytes = validate_text_delta(delta, self.text_bytes, self.chunk_count)?;
        let _guard = arm_deadline(&self.deadline);
        self.ctx.with(|ctx| {
            let func = self
                .push_text_fn
                .clone()
                .restore(&ctx)
                .map_err(|_| "failed to restore reducer pushText".to_owned())?;
            let _: () = func
                .call((delta,))
                .catch(&ctx)
                .map_err(format_caught_error)?;
            Ok::<_, String>(())
        })?;
        self.text_bytes = next_bytes;
        self.chunk_count += 1;
        Ok(())
    }

    /// Validates and records one director tool proposal in emission order.
    pub fn call(&mut self, id: &str, name: &str, arguments: &Value) -> Result<(), String> {
        self.ensure_open()?;
        validate_call_id(id)?;
        let tool_name = validate_tool_name(name)?;
        if self.call_count >= MAX_CALLS_PER_TURN {
            return Err("tool call count limit exceeded".into());
        }
        let normalized = validate_call_args(tool_name, arguments)?;
        let raw_args_json = serde_json::to_string(&normalized)
            .map_err(|_| "failed to serialize validated tool arguments".to_owned())?;
        if raw_args_json.len() > MAX_CALL_JSON_BYTES {
            return Err("tool arguments payload exceeds maximum size".into());
        }

        let _guard = arm_deadline(&self.deadline);
        self.ctx.with(|ctx| {
            let func = self
                .call_fn
                .clone()
                .restore(&ctx)
                .map_err(|_| "failed to restore reducer call".to_owned())?;
            let _: () = func
                .call((id, tool_name.as_str(), raw_args_json.as_str()))
                .catch(&ctx)
                .map_err(format_caught_error)?;
            Ok::<_, String>(())
        })?;
        self.call_count += 1;
        Ok(())
    }

    /// Finalizes the turn for `"stop"`, `"tool_calls"`, `"length"`, or `"error"`.
    pub fn finish(&mut self, reason: &str) -> Result<Outcome, String> {
        self.ensure_open()?;
        let reason = validate_finish_reason(reason)?;
        let result = {
            let _guard = arm_deadline(&self.deadline);
            self.ctx.with(|ctx| {
                let func = self
                    .finish_fn
                    .clone()
                    .restore(&ctx)
                    .map_err(|_| "failed to restore reducer finish".to_owned())?;
                let encoded: String = func
                    .call((reason,))
                    .catch(&ctx)
                    .map_err(format_caught_error)?;
                Ok::<_, String>(encoded)
            })
        };
        self.state = TurnState::Finished;
        self.text_bytes = 0;
        self.chunk_count = 0;
        self.call_count = 0;
        self.rt.run_gc();
        let encoded = result?;
        serde_json::from_str(&encoded)
            .map_err(|_| "failed to decode reducer turn outcome".to_owned())
    }

    /// Interrupts the turn, clears all buffered text/tool state, and closes it.
    pub fn interrupt(&mut self) -> Result<(), String> {
        self.ensure_open()?;
        let result = {
            let _guard = arm_deadline(&self.deadline);
            self.ctx.with(|ctx| {
                let func = self
                    .interrupt_fn
                    .clone()
                    .restore(&ctx)
                    .map_err(|_| "failed to restore reducer interrupt".to_owned())?;
                let _: () = func.call(()).catch(&ctx).map_err(format_caught_error)?;
                Ok::<_, String>(())
            })
        };
        self.state = TurnState::Interrupted;
        self.text_bytes = 0;
        self.chunk_count = 0;
        self.call_count = 0;
        self.rt.run_gc();
        result
    }

    fn ensure_open(&self) -> Result<(), String> {
        match self.state {
            TurnState::Open => Ok(()),
            TurnState::Finished => Err("step already finished".into()),
            TurnState::Interrupted => Err("step already interrupted".into()),
        }
    }
}

fn arm_deadline(deadline: &Deadline) -> DeadlineGuard<'_> {
    deadline.arm(EVAL_DEADLINE);
    DeadlineGuard(deadline)
}

fn format_caught_error(error: CaughtError<'_>) -> String {
    match error {
        CaughtError::Exception(value) => value
            .as_exception()
            .and_then(|exc| exc.message())
            .filter(|msg| !msg.is_empty())
            .unwrap_or_else(|| "JavaScript reducer rejected operation".to_owned()),
        CaughtError::Value(_) => "JavaScript reducer rejected operation".to_owned(),
        CaughtError::Error(_) => "JavaScript runtime error".to_owned(),
    }
}

#[cfg(test)]
mod generation_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restricted_context_omits_dangerous_globals_and_js_gate_validates() {
        let step = Step::new().expect("step init");
        let leaked: Vec<&str> = step.ctx.with(|ctx| {
            let check = [
                "eval",
                "Date",
                "Promise",
                "Proxy",
                "RegExp",
                "ArrayBuffer",
                "console",
                "print",
                "fetch",
                "require",
                "process",
                "os",
                "std",
            ];
            let globals = ctx.globals();
            check
                .into_iter()
                .filter(|name| {
                    !globals
                        .get::<_, rquickjs::Value>(*name)
                        .map(|v| v.is_undefined())
                        .unwrap_or(false)
                })
                .collect()
        });
        assert!(
            leaked.is_empty(),
            "restricted QuickJS context leaked globals: {leaked:?}"
        );

        // Exercise the JS validation gate directly without Rust pre-validation.
        for (id, name, raw) in [
            ("x1", "shell", r#"{"command":"ls"}"#),
            ("x2", "revise_prompt", r#"{"node_id":0,"prompt":"hi"}"#),
            (
                "x3",
                "revise_prompt",
                r#"{"node_id":9007199254740992,"prompt":"hi"}"#,
            ),
            (
                "x4",
                "revise_prompt",
                r#"{"node_id":1,"prompt":"hi","__proto__":{}}"#,
            ),
            (
                "x5",
                "draft_nodes",
                r#"{"nodes":[{"kind":"video","title":"t","prompt":"p","inputs":[],"role":"character"}]}"#,
            ),
            (
                "x6",
                "draft_nodes",
                r#"{"nodes":[{"kind":"text","title":"t","prompt":"p","inputs":[],"approved":true}]}"#,
            ),
            ("x7", "draft_nodes", r#"{"nodes":["#),
        ] {
            let res = step.ctx.with(|ctx| {
                let func = step.call_fn.clone().restore(&ctx).unwrap();
                let _: () = func
                    .call((id, name, raw))
                    .catch(&ctx)
                    .map_err(format_caught_error)?;
                Ok::<_, String>(())
            });
            assert!(
                res.is_err(),
                "JS gate failed to reject ({id}, {name}, {raw})"
            );
        }
    }

    #[test]
    fn deadline_interrupts_runaway_eval() {
        let rt = Runtime::new().expect("rt");
        let deadline = Arc::new(Deadline::new());
        let handle = Arc::clone(&deadline);
        rt.set_interrupt_handler(Some(Box::new(move || handle.expired())));
        let ctx = Context::custom::<(intrinsic::Eval, intrinsic::Json, intrinsic::MapSet)>(&rt)
            .expect("ctx");
        deadline.arm(Duration::from_millis(20));
        let res: Result<(), String> = ctx.with(|ctx| {
            ctx.eval::<(), _>("while (true) {}")
                .catch(&ctx)
                .map_err(format_caught_error)
        });
        deadline.clear();
        assert!(res.is_err(), "deadline should interrupt infinite loop");
    }
}
