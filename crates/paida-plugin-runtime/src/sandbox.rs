//! Isolated per-invocation QuickJS execution runtime for Paida native provider v1.
//!
//! No module loader, eval intrinsic, timers, promises, clocks, binary buffers,
//! proxies, OS handles, credentials, or host functions are exposed to scripts.
use paida_plugin_spec::{
    ALLOWED_HOOKS, API_VERSION, KNOWN_MANIFEST_KEYS, MAX_EXECUTION_TIME, MAX_OUTPUT_BYTES,
    MAX_RUNTIME_MEMORY_BYTES, MAX_STACK_BYTES, Manifest, Result, parse_bounded_json,
    parse_models_list, serialize_input, validate_hook_name, validate_optional_text,
    validate_provider_id, validate_provider_name, validate_source,
};
use rquickjs::{
    Context, Ctx, Error, Exception, Function, Object, Runtime, Type, Value,
    context::{EvalOptions, intrinsic},
    function::This,
    object::Filter,
};
use serde_json::Value as JsonValue;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU8, Ordering},
};
use std::time::Instant;

const INTERRUPT_NONE: u8 = 0;
const INTERRUPT_CANCELLED: u8 = 1;
const INTERRUPT_TIMEOUT: u8 = 2;

const REJECT_NONE: u8 = 0;
const REJECT_NON_FINITE: u8 = 1;
const REJECT_UNSUPPORTED_TYPE: u8 = 2;

const HARDEN_BOOTSTRAP: &str = r#""use strict";
(function () {
  function blocked() {
    throw new EvalError("dynamic code evaluation is disabled");
  }
  var disabled = ["eval", "Promise", "AsyncDisposableStack", "queueMicrotask", "Reflect"];
  for (var d = 0; d < disabled.length; d++) {
    Object.defineProperty(globalThis, disabled[d], {
      value: undefined,
      writable: false,
      enumerable: false,
      configurable: false
    });
  }
  Object.defineProperty(globalThis, "Function", {
    value: blocked,
    writable: false,
    enumerable: false,
    configurable: false
  });
  var ctors = [
    function () {},
    function* () {},
    async function () {},
    async function* () {}
  ];
  for (var i = 0; i < ctors.length; i++) {
    var proto = Object.getPrototypeOf(ctors[i]);
    if (proto && Object.prototype.hasOwnProperty.call(proto, "constructor")) {
      Object.defineProperty(proto, "constructor", {
        value: blocked,
        writable: false,
        enumerable: false,
        configurable: false
      });
    }
  }
})();
"#;

struct StopPtr(*const AtomicBool);

// Safety: `Sandbox` is private to this module, never returned or leaked,
// and its `Drop` clears the interrupt handler before returning to the
// caller whose `&AtomicBool` therefore outlives every callback invocation.
unsafe impl Send for StopPtr {}

impl StopPtr {
    fn is_stopped(&self) -> bool {
        // Safety: see `unsafe impl Send for StopPtr` above.
        unsafe { (*self.0).load(Ordering::Acquire) }
    }
}

struct Sandbox {
    ctx: Context,
    rt: Runtime,
    interrupt_reason: Arc<AtomicU8>,
}

impl Sandbox {
    fn new(stop: &AtomicBool) -> Result<Self> {
        if stop.load(Ordering::Acquire) {
            return Err("脚本执行已取消".into());
        }
        let rt = Runtime::new().map_err(|_| "无法初始化脚本沙箱")?;
        rt.set_memory_limit(MAX_RUNTIME_MEMORY_BYTES);
        rt.set_gc_threshold(MAX_RUNTIME_MEMORY_BYTES / 4);
        rt.set_max_stack_size(MAX_STACK_BYTES);

        let interrupt_reason = Arc::new(AtomicU8::new(INTERRUPT_NONE));
        let stop_ptr = StopPtr(stop);
        let reason = Arc::clone(&interrupt_reason);
        let deadline = Instant::now() + MAX_EXECUTION_TIME;
        rt.set_interrupt_handler(Some(Box::new(move || {
            if stop_ptr.is_stopped() {
                reason.store(INTERRUPT_CANCELLED, Ordering::Release);
                return true;
            }
            if Instant::now() >= deadline {
                reason.store(INTERRUPT_TIMEOUT, Ordering::Release);
                return true;
            }
            false
        })));

        // Pure ECMAScript data intrinsics plus Eval (for host-side script loading)
        // and Promise (required by QuickJS so `async function` syntax does not
        // trigger a `gc_obj_list` assertion abort on runtime teardown).
        // HARDEN_BOOTSTRAP immediately disables `eval`, `Promise`, `queueMicrotask`,
        // `AsyncDisposableStack`, and dynamic `Function`/`GeneratorFunction`/
        // `AsyncFunction`/`AsyncGeneratorFunction` constructors before any untrusted
        // script executes, and jobs are never drained.
        // Exclude Date, Performance, Proxy, WeakRef, TypedArrays, and DOMException.
        let ctx = Context::builder()
            .with::<(
                intrinsic::Eval,
                intrinsic::Promise,
                intrinsic::Json,
                intrinsic::MapSet,
                intrinsic::RegExp,
            )>()
            .build(&rt)
            .map_err(|_| "无法创建隔离脚本上下文")?;

        ctx.with(|ctx| {
            let mut opts = EvalOptions::default();
            opts.global = true;
            opts.strict = true;
            opts.filename = Some("bootstrap.js".into());
            ctx.eval_with_options::<Value<'_>, _>(HARDEN_BOOTSTRAP, opts)
                .map(|_| ())
                .map_err(|_| "无法锁定脚本沙箱".to_owned())
        })?;

        Ok(Self {
            rt,
            ctx,
            interrupt_reason,
        })
    }

    fn finish<T>(&self, res: std::result::Result<T, Option<String>>) -> Result<T> {
        res.map_err(|maybe_msg| match maybe_msg {
            Some(msg) => msg,
            None => {
                if self.rt.memory_usage().memory_used_size as usize
                    >= MAX_RUNTIME_MEMORY_BYTES.saturating_sub(256 * 1024)
                {
                    "脚本内存超出限制".into()
                } else {
                    "脚本执行异常".into()
                }
            }
        })
    }

    fn eval_provider<'js>(
        &self,
        ctx: &Ctx<'js>,
        source: &str,
    ) -> std::result::Result<Object<'js>, Option<String>> {
        let mut opts = EvalOptions::default();
        opts.global = true;
        opts.strict = true;
        opts.backtrace_barrier = true;
        opts.promise = false;
        opts.filename = Some("provider.js".into());
        let eval_res: rquickjs::Result<Value<'js>> = ctx.eval_with_options(source, opts);
        if let Err(err) = eval_res {
            return Err(self.classify_error(ctx, err, REJECT_NONE));
        }
        let paida_val: Value<'js> = ctx
            .globals()
            .get("paida")
            .map_err(|e| self.classify_error(ctx, e, REJECT_NONE))?;
        let Some(paida) = paida_val.into_object() else {
            return Err(Some("脚本未定义 globalThis.paida 对象".into()));
        };
        if paida.is_array() || paida.is_function() {
            return Err(Some("globalThis.paida 必须是普通对象".into()));
        }
        Ok(paida)
    }

    fn stringify_checked<'js>(
        &self,
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> std::result::Result<JsonValue, Option<String>> {
        let reject_reason = Arc::new(AtomicU8::new(REJECT_NONE));
        let reject_clone = Arc::clone(&reject_reason);
        let replacer = Function::new(
            ctx.clone(),
            move |_key: Value<'js>, val: Value<'js>| -> rquickjs::Result<Value<'js>> {
                if val.is_promise() {
                    reject_clone.store(REJECT_UNSUPPORTED_TYPE, Ordering::Release);
                    return Err(Error::Exception);
                }
                match val.type_of() {
                    Type::Float => {
                        if val.as_float().is_some_and(|f| !f.is_finite()) {
                            reject_clone.store(REJECT_NON_FINITE, Ordering::Release);
                            return Err(Error::Exception);
                        }
                    }
                    Type::BigInt | Type::Function | Type::Symbol | Type::Promise => {
                        reject_clone.store(REJECT_UNSUPPORTED_TYPE, Ordering::Release);
                        return Err(Error::Exception);
                    }
                    _ => {}
                }
                Ok(val)
            },
        )
        .map_err(|e| self.classify_error(ctx, e, REJECT_NONE))?;

        let serialized = match ctx.json_stringify_replacer(value, replacer) {
            Ok(Some(js_str)) => js_str,
            Ok(None) => return Err(Some("脚本返回值必须是有效的 JSON 数据".into())),
            Err(err) => {
                let rej = reject_reason.load(Ordering::Acquire);
                return Err(self.classify_error(ctx, err, rej));
            }
        };
        let cs = serialized
            .to_cstring()
            .map_err(|e| self.classify_error(ctx, e, REJECT_NONE))?;
        if cs.len() > MAX_OUTPUT_BYTES {
            return Err(Some("插件输出超出大小限制".into()));
        }
        let text = std::str::from_utf8(cs.as_bytes())
            .map_err(|_| Some("插件输出不是有效 UTF-8".into()))?;
        parse_bounded_json(text).map_err(Some)
    }

    fn classify_error<'js>(&self, ctx: &Ctx<'js>, err: Error, reject: u8) -> Option<String> {
        // Always drain any pending QuickJS exception before returning so nothing
        // remains pinned on the runtime when freeing it.
        let caught = if matches!(err, Error::Exception) || ctx.has_exception() {
            Some(ctx.catch())
        } else {
            None
        };
        match self.interrupt_reason.load(Ordering::Acquire) {
            INTERRUPT_CANCELLED => return Some("脚本执行已取消".into()),
            INTERRUPT_TIMEOUT => return Some("脚本执行超时".into()),
            _ => {}
        }
        match reject {
            REJECT_NON_FINITE => return Some("脚本返回值包含非有限数值".into()),
            REJECT_UNSUPPORTED_TYPE => return Some("脚本返回值包含不支持的非 JSON 类型".into()),
            _ => {}
        }
        match err {
            Error::Allocation => Some("脚本内存超出限制".into()),
            Error::Utf8(_) => Some("脚本包含无效的 UTF-8 字符".into()),
            Error::Exception => {
                // Consume the pending exception without ever echoing script text.
                if let Some(caught) = caught
                    && let Some(obj) = caught.into_object()
                    && let Some(exc) = Exception::from_object(obj)
                {
                    let name = exc
                        .as_object()
                        .get::<_, rquickjs::String<'_>>("name")
                        .ok()
                        .and_then(|s| s.to_string().ok());
                    if matches!(name.as_deref(), Some("InternalError" | "RangeError")) {
                        let msg = exc.message();
                        if msg.as_deref() == Some("out of memory") {
                            return Some("脚本内存超出限制".into());
                        }
                        if matches!(
                            msg.as_deref(),
                            Some("stack overflow" | "Maximum call stack size exceeded")
                        ) {
                            return Some("脚本调用栈超出限制".into());
                        }
                    }
                    if let Some(kind) = name.as_deref()
                        && matches!(
                            kind,
                            "SyntaxError"
                                | "TypeError"
                                | "ReferenceError"
                                | "RangeError"
                                | "URIError"
                                | "EvalError"
                                | "InternalError"
                        )
                    {
                        return Some(format!("脚本执行异常（{kind}）"));
                    }
                }
                match self.interrupt_reason.load(Ordering::Acquire) {
                    INTERRUPT_CANCELLED => Some("脚本执行已取消".into()),
                    INTERRUPT_TIMEOUT => Some("脚本执行超时".into()),
                    // Checked outside `ctx.with(...)` in `finish()` so we never
                    // re-borrow the runtime `RefCell`.
                    _ => None,
                }
            }
            _ => Some("脚本执行失败".into()),
        }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        // Clear the interrupt handler before returning so it can never outlive
        // the caller's `&AtomicBool`.
        self.rt.set_interrupt_handler(None);
    }
}

fn read_hooks<'js>(
    sandbox: &Sandbox,
    ctx: &Ctx<'js>,
    paida: &Object<'js>,
) -> std::result::Result<Vec<String>, Option<String>> {
    let filter = Filter::new().string();
    let mut keys = Vec::new();
    for entry in paida.own_keys::<String>(filter) {
        let key = entry.map_err(|e| sandbox.classify_error(ctx, e, REJECT_NONE))?;
        keys.push(key);
    }

    let mut hooks = Vec::new();
    for key in &keys {
        if KNOWN_MANIFEST_KEYS.contains(&key.as_str()) {
            continue;
        }
        let val: Value<'js> = paida
            .get(key.as_str())
            .map_err(|e| sandbox.classify_error(ctx, e, REJECT_NONE))?;
        if val.is_function() {
            if !ALLOWED_HOOKS.contains(&key.as_str()) {
                return Err(Some("globalThis.paida 包含不支持的钩子方法".into()));
            }
            hooks.push(key.clone());
        }
    }
    hooks.sort_by_key(|h| {
        ALLOWED_HOOKS
            .iter()
            .position(|a| a == h)
            .unwrap_or(usize::MAX)
    });
    Ok(hooks)
}

fn read_required_string<'js>(
    sandbox: &Sandbox,
    ctx: &Ctx<'js>,
    obj: &Object<'js>,
    key: &str,
    label: &str,
) -> std::result::Result<String, Option<String>> {
    let val: Value<'js> = obj
        .get(key)
        .map_err(|e| sandbox.classify_error(ctx, e, REJECT_NONE))?;
    let Some(s) = val.into_string() else {
        return Err(Some(format!("globalThis.paida.{label} 必须是字符串")));
    };
    s.to_string()
        .map_err(|e| sandbox.classify_error(ctx, e, REJECT_NONE))
}

fn read_optional_string<'js>(
    sandbox: &Sandbox,
    ctx: &Ctx<'js>,
    obj: &Object<'js>,
    key: &str,
    label: &str,
) -> std::result::Result<Option<String>, Option<String>> {
    let val: Value<'js> = obj
        .get(key)
        .map_err(|e| sandbox.classify_error(ctx, e, REJECT_NONE))?;
    if val.is_undefined() || val.is_null() {
        return Ok(None);
    }
    let Some(s) = val.into_string() else {
        return Err(Some(format!("globalThis.paida.{label} 必须是字符串")));
    };
    s.to_string()
        .map(Some)
        .map_err(|e| sandbox.classify_error(ctx, e, REJECT_NONE))
}

pub(crate) fn run_inspect(source: &str, stop: &AtomicBool) -> Result<Manifest> {
    validate_source(source)?;
    let sha256 = crate::compute_sha256(source);
    let sandbox = Sandbox::new(stop)?;
    let out = sandbox.ctx.with(|ctx| {
        let paida = sandbox.eval_provider(&ctx, source)?;

        let version_val: Value<'_> = paida
            .get("apiVersion")
            .map_err(|e| sandbox.classify_error(&ctx, e, REJECT_NONE))?;
        if version_val.as_int() != Some(API_VERSION as i32) {
            return Err(Some("globalThis.paida.apiVersion 必须为整数 1".into()));
        }

        let id = read_required_string(&sandbox, &ctx, &paida, "id", "id")?;
        validate_provider_id(&id).map_err(Some)?;

        let name = read_required_string(&sandbox, &ctx, &paida, "name", "name")?;
        validate_provider_name(&name).map_err(Some)?;

        let version = read_optional_string(&sandbox, &ctx, &paida, "version", "version")?;
        if let Some(ref v) = version {
            validate_optional_text(v, 32, "插件版本").map_err(Some)?;
        }
        let description =
            read_optional_string(&sandbox, &ctx, &paida, "description", "description")?;
        if let Some(ref d) = description {
            validate_optional_text(d, 256, "插件说明").map_err(Some)?;
        }

        let models_val: Value<'_> = paida
            .get("models")
            .map_err(|e| sandbox.classify_error(&ctx, e, REJECT_NONE))?;
        let models_json = sandbox.stringify_checked(&ctx, models_val)?;
        let models = parse_models_list(&models_json).map_err(Some)?;

        let hooks = read_hooks(&sandbox, &ctx, &paida)?;

        Ok(Manifest {
            api_version: API_VERSION,
            id,
            name,
            version,
            description,
            models,
            hooks,
            sha256,
        })
    });
    sandbox.finish(out)
}

pub(crate) fn run_invoke(
    source: &str,
    hook: &str,
    input: &JsonValue,
    stop: &AtomicBool,
) -> Result<JsonValue> {
    validate_source(source)?;
    validate_hook_name(hook)?;
    let input_json = serialize_input(input)?;
    let sandbox = Sandbox::new(stop)?;
    let out = sandbox.ctx.with(|ctx| {
        let paida = sandbox.eval_provider(&ctx, source)?;
        let hook_val: Value<'_> = paida
            .get(hook)
            .map_err(|e| sandbox.classify_error(&ctx, e, REJECT_NONE))?;
        let Some(func) = hook_val.into_function() else {
            return Err(Some("插件未实现所请求的钩子".into()));
        };
        let js_input = ctx
            .json_parse(input_json)
            .map_err(|e| sandbox.classify_error(&ctx, e, REJECT_NONE))?;
        let result: Value<'_> = func
            .call((This(paida), js_input))
            .map_err(|e| sandbox.classify_error(&ctx, e, REJECT_NONE))?;
        sandbox.stringify_checked(&ctx, result)
    });
    sandbox.finish(out)
}
