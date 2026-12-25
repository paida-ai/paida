//! Operator-owned CEL mappings. The only input is one of the configured levels.
//! Neither a conversation nor a tool call supplies an expression or free-form body.
use super::ChatProtocol;
use cel::{
    Context,
    common::ast::{EntryExpr, Expr, IdedExpr},
    parser::PrattParser,
};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

pub const MAX_LEVELS: usize = 12;
pub const MAX_MAPPING_BYTES: usize = 4096;

#[derive(Clone, PartialEq)]
pub struct ReasoningParams(Map<String, Value>);

impl std::fmt::Debug for ReasoningParams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReasoningParams")
            .field("field_count", &self.0.len())
            .finish()
    }
}

impl ReasoningParams {
    /// Merge only a checked, finite set of inference parameters after the
    /// protocol encoder has built the real body. Do not replace protocol fields.
    pub(super) fn apply(&self, body: &mut Value) -> Result<(), String> {
        let fields = body.as_object_mut().ok_or("请求格式无效")?;
        if self.0.keys().any(|name| fields.contains_key(name)) {
            return Err("推理参数与协议已有参数冲突".into());
        }
        fields.extend(self.0.clone());
        Ok(())
    }
}

pub fn validate_levels(levels: &[String]) -> Result<(), String> {
    if levels.len() > MAX_LEVELS {
        return Err(format!("推理等级最多 {MAX_LEVELS} 项"));
    }
    let mut seen = BTreeSet::new();
    for label in levels {
        if label.is_empty()
            || label.trim() != label
            || label.chars().count() > 32
            || label
                .chars()
                .any(|c| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.')))
        {
            return Err(
                "推理等级需为 1 至 32 个字，可用字母、汉字、数字、点、短横线和下划线".into(),
            );
        }
        if !seen.insert(label.to_lowercase()) {
            return Err("推理等级不能重复".into());
        }
    }
    Ok(())
}

// Mappings are projections, not programs over arbitrary collections. Bound both
// parsing and evaluation, disallow macros, object constructors and free names.
fn check_expr(node: &IdedExpr, depth: u8) -> Result<(), String> {
    if depth > 20 {
        return Err("推理参数映射嵌套过深".into());
    }
    let check = |e| check_expr(e, depth + 1);
    match &node.expr {
        Expr::Literal(_) => Ok(()),
        Expr::Ident(key) if key == "reasoningLevel" => Ok(()),
        Expr::Ident(_) => Err("推理参数映射仅可引用 reasoningLevel".into()),
        Expr::Map(map) => {
            for pair in &map.entries {
                let EntryExpr::MapEntry(entry) = &pair.expr else {
                    return Err("推理参数映射必须是对象".into());
                };
                check(&entry.key)?;
                check(&entry.value)?;
            }
            Ok(())
        }
        Expr::List(list) => list.elements.iter().try_for_each(check),
        Expr::Select(field) => check(&field.operand),
        Expr::Call(f)
            if matches!(
                f.func_name.as_str(),
                "_?_:_"
                    | "_==_"
                    | "_!=_"
                    | "_&&_"
                    | "_||_"
                    | "!_"
                    | "_[_]"
                    | "@in"
                    | "_<_"
                    | "_>_"
                    | "_<=_"
                    | "_>=_"
                    | "int"
                    | "string"
                    | "bool"
                    | "_+_"
                    | "startsWith"
                    | "endsWith"
                    | "contains"
                    | "size"
            ) =>
        {
            if let Some(target) = &f.target {
                check(target)?;
            }
            f.args.iter().try_for_each(check)
        }
        _ => Err("推理映射仅支持取值、比较、条件和简单类型转换，不能执行循环或自定义函数".into()),
    }
}

fn word(v: &Value) -> bool {
    v.as_str()
        .is_some_and(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
}

fn budget(v: &Value) -> bool {
    v.as_u64().is_some_and(|n| n <= u64::from(u32::MAX))
}

fn valid(name: &str, value: &Value) -> bool {
    match name {
        "reasoning_effort" | "thinking_level" => word(value),
        "enable_thinking" | "include_reasoning" | "enable_reasoning" => value.is_boolean(),
        "thinking_budget" | "reasoning_budget" | "reasoning_tokens" => budget(value),
        "thinking" | "reasoning" | "output_config" => value.as_object().is_some_and(|obj| {
            !obj.is_empty()
                && obj.iter().all(|(key, field)| match (name, key.as_str()) {
                    ("thinking", "type")
                    | ("reasoning", "effort" | "summary")
                    | ("output_config", "effort") => word(field),
                    ("thinking", "budget_tokens") | ("reasoning", "max_tokens") => budget(field),
                    ("reasoning", "enabled" | "exclude") => field.is_boolean(),
                    _ => false,
                })
        }),
        _ => false,
    }
}

fn evaluate(
    expr: Option<&IdedExpr>,
    protocol: ChatProtocol,
    level: &str,
) -> Result<ReasoningParams, String> {
    let mapped = if let Some(expr) = expr {
        let mut ctx = Context::default();
        ctx.add_variable_from_value("reasoningLevel", level.to_owned());
        ctx.resolve(expr)
            .map_err(|_| format!("无法为「{level}」计算推理参数，请检查 CEL 表达式"))?
            .json()
            .map_err(|_| "推理映射需要返回可序列化的 JSON 对象")?
    } else {
        match protocol {
            ChatProtocol::ChatCompletions => json!({"reasoning_effort":level}),
            ChatProtocol::Responses => json!({"reasoning":{"effort":level}}),
            ChatProtocol::AnthropicMessages => json!({"output_config":{"effort":level}}),
        }
    };
    let Value::Object(fields) = mapped else {
        return Err("推理参数映射需要返回 JSON 对象".into());
    };
    if fields.iter().any(|(key, value)| !valid(key, value)) {
        return Err(format!(
            "「{level}」的映射含无效或非推理字段，请检查字段名和类型"
        ));
    }
    Ok(ReasoningParams(fields))
}

/// Validate the *whole* mapping at save time. No level selected means no change
/// to the transport, even when recommended levels are available.
pub fn resolve_reasoning(
    protocol: ChatProtocol,
    levels: &[String],
    mapping: &str,
    selected: Option<&str>,
) -> Result<Option<ReasoningParams>, String> {
    validate_levels(levels)?;
    if selected.is_some_and(|value| !levels.iter().any(|item| item == value)) {
        return Err("请选择当前模型支持的推理等级".into());
    }
    if mapping.len() > MAX_MAPPING_BYTES {
        return Err("推理参数映射不可超过 4096 字节".into());
    }
    let expr = if mapping.trim().is_empty() {
        None
    } else {
        if levels.is_empty() {
            return Err("请先添加推理等级，再填写推理参数映射".into());
        }
        let expr = PrattParser::new()
            .max_recursion_depth(24)
            .max_expression_node_count(256)
            .error_recovery_limit(1)
            .parse(mapping.trim())
            .map_err(|_| "推理参数映射不是有效的 CEL 表达式")?;
        check_expr(&expr, 0)?;
        Some(expr)
    };
    let mut result = None;
    for level in levels {
        let value = evaluate(expr.as_ref(), protocol, level)?;
        if selected == Some(level.as_str()) {
            result = Some(value);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(source: &str, selected: Option<&str>) -> Result<Value, String> {
        let levels = ["low".into(), "high".into(), "max".into()];
        let mut body = json!({"model":"keep","stream":true});
        if let Some(extra) =
            resolve_reasoning(ChatProtocol::ChatCompletions, &levels, source, selected)?
        {
            extra.apply(&mut body)?;
        }
        Ok(body)
    }

    #[test]
    fn mapping_is_optional_and_uses_the_selected_level() {
        let mapping = r#"{"reasoning_effort": reasoningLevel}"#;
        assert_eq!(
            render(mapping, None).unwrap(),
            json!({"model":"keep","stream":true})
        );
        assert_eq!(
            render(mapping, Some("max")).unwrap()["reasoning_effort"],
            "max"
        );
        let expr = r#"reasoningLevel == "low" ? {"thinking":{"type":"disabled"}} :
            {"thinking":{"type":"enabled","budget_tokens": {"high": 4000, "max": 8000}[reasoningLevel]}}"#;
        assert_eq!(
            render(expr, Some("low")).unwrap()["thinking"]["type"],
            "disabled"
        );
        assert_eq!(
            render(expr, Some("high")).unwrap()["thinking"]["budget_tokens"],
            4000
        );
        assert!(render(mapping, Some("unknown")).is_err());
        assert_eq!(render("", Some("low")).unwrap()["reasoning_effort"], "low");
    }

    #[test]
    fn validate_every_level_and_refuse_unrelated_fields() {
        for expr in [
            r#"{"model":"wrong"}"#,
            r#"{"reasoning_effort": secret}"#,
            r#"{"thinking":{"type":"enabled","prompt":"wrong"}}"#,
            r#"{"tools":[]}"#,
            r#"{"stream":false}"#,
            r#"{"api_key":"x"}"#,
            "42",
            "{",
            r#"{"reasoning_effort": {"low":"low","high":"high"}[reasoningLevel]}"#,
            r#"reasoningLevel == "max" ? {"messages":[]} : {}"#,
            "[1,2,3].map(x,x)",
        ] {
            assert!(render(expr, None).is_err(), "{expr}");
        }
        assert!(validate_levels(&["Low".into(), "low".into()]).is_err());
        assert!(render(&"(".repeat(4096), None).is_err());
    }
}
