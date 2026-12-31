//! MCP stdio JSON-RPC 2.0：`handle_message`（协议核心，宿主无关）。
//!
//! **本地优先设计**（D 决策）：只做行式传输（stdio / 本地 TCP 代理桥），
//! 不做 HTTP/SSE；保持隐式进程状态（单文档服务器），所有工具直接转投
//! [`crate::rpc::dispatch`]，与 JSONL REPL 共享同一条 undo 通道。
//!
//! **双栈协议**（按请求特征分流，无共享握手状态）：
//! - 新栈（2026-07-28 无状态 spec）：无 initialize 握手；`server/discover` 声明
//!   能力；每个请求的 `params._meta` 必须带
//!   `io.modelcontextprotocol/protocolVersion` 与
//!   `io.modelcontextprotocol/clientCapabilities`；版本不认识回 -32022
//!   （`error.data = {supported, requested}`），缺必填元数据回 -32602；`ping` 已移除
//!   （回 -32601）；所有成功结果带 `resultType: "complete"` 与
//!   `_meta["io.modelcontextprotocol/serverInfo"]`。
//! - 旧栈（≤2025-11-25 兜底）：`initialize` + `notifications/initialized` 握手、
//!   `ping` 回空对象、不校验 `_meta`（完全不带 `_meta` 的请求按旧栈兼容）。
//!
//! 契约见 `.agents/specs/mcp-protocol.md`。
//!
//! 传输循环（stdin→stdout 或 TCP→TCP）在宿主侧（`preferz-cli` 的 stdio 循环、
//! GUI 的 TCP 连接线程）；本模块只做"一行进、一行出（可空）"的纯协议处理。

use serde_json::{json, Value};

use crate::rpc::doc::RpcDoc;
use crate::rpc::tools;

/// 本服务器实现的新栈协议版本。
pub const PROTOCOL_VERSION: &str = "2026-07-28";
/// 旧栈握手兜底版本（客户端报未知版本时协商到此）。
pub(crate) const LEGACY_FALLBACK_VERSION: &str = "2025-11-25";
/// 旧栈认识的版本集合（`initialize` 时可原样回显）。
/// 不含 2026-07-28：现代栈无握手，旧客户端声明该版本应协商回落。
const LEGACY_KNOWN_VERSIONS: &[&str] = &["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];

const META_VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const META_CLIENT_CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const META_RESERVED_PREFIX: &str = "io.modelcontextprotocol/";
/// 结果 `_meta` 上的服务端身份键（2026-07-28 `ResultMetaObject` SHOULD 项）。
pub const META_SERVER_INFO_KEY: &str = "io.modelcontextprotocol/serverInfo";

// JSON-RPC 2.0 保留错误码 + 2026-07-28 spec 保留段（-32020..-32099）。
pub(crate) const PARSE_ERROR: i64 = -32700;
pub(crate) const INVALID_REQUEST: i64 = -32600;
pub(crate) const METHOD_NOT_FOUND: i64 = -32601;
pub(crate) const INVALID_PARAMS: i64 = -32602;
pub(crate) const UNSUPPORTED_PROTOCOL_VERSION: i64 = -32022;

/// 请求级协议预检结果（解析 JSON 后、方法分发前）。
/// GUI 的旁路拦截（如 screenshot，见 `preferz_app/mcp_serve.rs`）必须先调用
/// [`precheck`]：与主路径共享同一套批处理拒绝 / 通知判定 / 现代 `_meta` 校验，
/// 避免旁路绕过协议规则。
#[derive(Debug)]
pub enum Precheck {
    /// 预检通过：按 method 分发（`new_style` 表示请求带合法现代 `_meta`）。
    Proceed { new_style: bool },
    /// 通知（`notifications/*` 方法或无 `id` 字段）：静默丢弃，不回包。
    Drop,
    /// 协议错误：直接把该错误帧写回（已含 `id`）。
    Error(Value),
}

/// 请求级协议预检（纯函数，`req` 为已解析的 JSON 值）。
pub fn precheck(req: &Value) -> Precheck {
    // 2026-07-28 spec 移除 JSON-RPC 批处理；旧栈客户端也几乎不用 → 一律拒绝。
    if req.is_array() {
        return Precheck::Error(error_response(
            Value::Null,
            INVALID_REQUEST,
            "batch requests are not supported",
        ));
    }
    if !req.is_object() {
        return Precheck::Error(error_response(
            Value::Null,
            INVALID_REQUEST,
            "request must be a JSON object",
        ));
    }
    let raw_id = req.get("id");
    let id = raw_id.cloned().unwrap_or(Value::Null);
    let Some(method) = req.get("method").and_then(Value::as_str) else {
        return Precheck::Error(error_response(id, INVALID_REQUEST, "missing 'method'"));
    };
    // 通知（无 id 字段）与通知方法一律不回包——协议版本不匹配的通知同样静默
    // 丢弃（服务器无从向通知方协商）。JSON-RPC 2.0 无 id 请求按通知处理。
    if method.starts_with("notifications/") || raw_id.is_none() {
        return Precheck::Drop;
    }
    // MCP 要求请求 id 为 string 或 integer，MUST NOT 为 null。
    if !id.is_string() && !id.is_number() {
        return Precheck::Error(error_response(
            Value::Null,
            INVALID_REQUEST,
            "request 'id' must be a string or a number",
        ));
    }
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    // 双栈判定（顺序固定）：版本值校验 → 现代必填字段 → 半现代 _meta 拒绝 → 旧栈兼容。
    // 带了 protocolVersion 即视为新栈客户端。
    let meta = params.get("_meta");
    let meta_version = meta
        .and_then(|m| m.get(META_VERSION_KEY))
        .and_then(Value::as_str);
    let new_style = if let Some(v) = meta_version {
        if v != PROTOCOL_VERSION {
            return Precheck::Error(error_response_with_data(
                id,
                UNSUPPORTED_PROTOCOL_VERSION,
                &format!("unsupported protocol version '{v}' (server speaks '{PROTOCOL_VERSION}')"),
                json!({ "supported": [PROTOCOL_VERSION], "requested": v }),
            ));
        }
        let caps_ok = meta
            .and_then(|m| m.get(META_CLIENT_CAPABILITIES_KEY))
            .is_some_and(Value::is_object);
        if !caps_ok {
            return Precheck::Error(error_response(
                id,
                INVALID_PARAMS,
                "missing or invalid 'params._meta[\"io.modelcontextprotocol/clientCapabilities\"]'",
            ));
        }
        true
    } else {
        // 没有 protocolVersion：若 _meta 仍出现 io.modelcontextprotocol/* 键，是畸形现代请求
        // （缺必填协议版本）→ -32602；否则（无 _meta 或仅 progressToken 等旧栈键）走旧栈兼容。
        let partial_modern = meta
            .and_then(Value::as_object)
            .is_some_and(|m| m.keys().any(|k| k.starts_with(META_RESERVED_PREFIX)));
        if partial_modern {
            return Precheck::Error(error_response(
                id,
                INVALID_PARAMS,
                "missing 'params._meta[\"io.modelcontextprotocol/protocolVersion\"]'",
            ));
        }
        false
    };
    Precheck::Proceed { new_style }
}

/// 处理一行输入，返回需要写回的响应帧；通知 / 空行返回 `None`（不回包）。
/// 纯函数（相对传输层），宿主的 IO 循环与单测都直接驱动它。
pub fn handle_message(doc: &mut impl RpcDoc, line: &str) -> Option<Value> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let req: Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(e) => {
            return Some(error_response(
                Value::Null,
                PARSE_ERROR,
                &format!("parse error: {e}"),
            ))
        }
    };
    let new_style = match precheck(&req) {
        Precheck::Proceed { new_style } => new_style,
        Precheck::Drop => return None,
        Precheck::Error(frame) => return Some(frame),
    };
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let method = req
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    let result = match method {
        // 旧栈握手。现代栈无 initialize：带现代 _meta 调用按未知方法处理（-32601）。
        "initialize" => {
            if new_style {
                Err((
                    METHOD_NOT_FOUND,
                    "initialize was removed in the 2026-07-28 protocol".to_string(),
                ))
            } else {
                let client_version = params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or(LEGACY_FALLBACK_VERSION);
                let negotiated = if LEGACY_KNOWN_VERSIONS.contains(&client_version) {
                    client_version
                } else {
                    LEGACY_FALLBACK_VERSION
                };
                Ok(json!({
                    "protocolVersion": negotiated,
                    "capabilities": { "tools": {} },
                    "serverInfo": server_info(),
                    "instructions": "Single-document PReferZ canvas. Tools act on the \
                current document directly (new/open/save manage files; list reads state; \
                add_* / delete / move / undo / redo mutate through the undo stack).",
                }))
            }
        }
        "ping" => {
            if new_style {
                Err((
                    METHOD_NOT_FOUND,
                    "ping was removed in the 2026-07-28 protocol".to_string(),
                ))
            } else {
                Ok(json!({}))
            }
        }
        // server/discover 是现代专属方法，必须带现代 _meta（缺失/半现代已在前置判定拒绝）。
        "server/discover" => {
            if !new_style {
                Err((
                    INVALID_PARAMS,
                    "server/discover requires 2026-07-28 request metadata \
                     (params._meta protocolVersion + clientCapabilities)"
                        .to_string(),
                ))
            } else {
                Ok(json!({
                    "supportedVersions": [PROTOCOL_VERSION],
                    "capabilities": { "tools": {} },
                    "instructions": "Single-document PReferZ canvas. Tools act on the \
                current document directly (new/open/save manage files; list reads state; \
                add_* / delete / move / undo / redo mutate through the undo stack).",
                    "ttlMs": 60000,
                    "cacheScope": "private",
                    "resultType": "complete",
                }))
            }
        }
        "tools/list" => {
            let mut result = tools::tools_list_result();
            if let Value::Object(map) = &mut result {
                map.insert("resultType".to_string(), json!("complete"));
            }
            Ok(result)
        }
        "tools/call" => tools_call(doc, &params),
        other => Err((METHOD_NOT_FOUND, format!("unknown method '{other}'"))),
    };

    Some(match result {
        Ok(mut v) => {
            // 2026-07-28 要求每个成功结果 SHOULD 在 `_meta` 里带 serverInfo；
            // discover 不再放顶层字段（rmcp 3.2.0 也只从 `_meta` 读取身份）。
            attach_server_info(&mut v);
            json!({ "jsonrpc": "2.0", "id": id, "result": v })
        }
        Err((code, message)) => error_response(id, code, &message),
    })
}

/// `tools/call`：`name` 当 `cmd`、`arguments` 当请求体直接转投 dispatch。
/// 未知工具（未在 `tools/list` 声明）与畸形请求回 JSON-RPC `-32602`（协议错误）；
/// 已声明工具的参数错误 / 领域错误回 `isError: true` 的 result（工具执行错误，
/// 会话不死，模型可自纠）。
fn tools_call(doc: &mut impl RpcDoc, params: &Value) -> Result<Value, (i64, String)> {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return Err((INVALID_PARAMS, "missing 'name'".to_string()));
    };
    if !tools::tools().iter().any(|t| t.name == name) {
        return Err((INVALID_PARAMS, format!("Unknown tool: {name}")));
    }
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    if !args.is_object() {
        return Err((INVALID_PARAMS, "'arguments' must be an object".to_string()));
    }
    let mut request = args;
    if let Value::Object(map) = &mut request {
        map.insert("cmd".to_string(), json!(name));
    }
    let resp = crate::rpc::dispatch::dispatch(doc, &request);
    let ok = resp.get("ok").and_then(Value::as_bool).unwrap_or(false);
    let text =
        serde_json::to_string(&resp).unwrap_or_else(|e| format!("\"serialize failed: {e}\""));
    Ok(json!({
        "content": [ { "type": "text", "text": text } ],
        "isError": !ok,
        "resultType": "complete",
    }))
}

fn server_info() -> Value {
    json!({
        "name": "preferz",
        "title": "PReferZ",
        "version": env!("CARGO_PKG_VERSION"),
    })
}

/// 给成功结果对象附上 `_meta["io.modelcontextprotocol/serverInfo"]`（保留已有
/// `_meta` 键）。`handle_message` 统一调用；GUI 截图帧（`mcp_serve.rs`）同样复用，
/// 保证每个结果都带服务端身份（2026-07-28 `ResultMetaObject` SHOULD 项）。
pub fn attach_server_info(result: &mut Value) {
    let Value::Object(map) = result else {
        return;
    };
    let meta = map.entry("_meta".to_string()).or_insert_with(|| json!({}));
    if !meta.is_object() {
        *meta = json!({});
    }
    if let Value::Object(meta_map) = meta {
        meta_map.insert(META_SERVER_INFO_KEY.to_string(), server_info());
    }
}

fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    })
}

/// 带 `error.data` 的错误响应（`-32022 UnsupportedProtocolVersionError` 的
/// `data: {supported, requested}` 为 schema 必填）。
fn error_response_with_data(id: Value, code: i64, message: &str, data: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message, "data": data },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rpc::test_support::TestDoc;
    use serde_json::from_str;

    fn result_of(resp: &Value) -> &Value {
        resp.get("result").expect("result frame")
    }

    fn error_code_of(resp: &Value) -> i64 {
        resp["error"]["code"].as_i64().expect("error frame")
    }

    #[test]
    fn legacy_initialize_negotiates_version() {
        let mut doc = TestDoc::new();
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
        )
        .unwrap();
        assert_eq!(result_of(&resp)["protocolVersion"], "2025-06-18");
        assert_eq!(result_of(&resp)["serverInfo"]["name"], "preferz");
        // 未知版本 → 协商到兜底版本
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#,
        )
        .unwrap();
        assert_eq!(result_of(&resp)["protocolVersion"], LEGACY_FALLBACK_VERSION);
        // 现代版本不能经旧握手协商（旧栈无 2026-07-28）→ 同样回落兜底版本
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":3,"method":"initialize","params":{"protocolVersion":"2026-07-28"}}"#,
        )
        .unwrap();
        assert_eq!(result_of(&resp)["protocolVersion"], LEGACY_FALLBACK_VERSION);
    }

    #[test]
    fn notifications_produce_no_response() {
        let mut doc = TestDoc::new();
        assert!(handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
        )
        .is_none());
        // 无 id 的任何请求按通知处理，不回包
        assert!(handle_message(&mut doc, r#"{"jsonrpc":"2.0","method":"tools/list"}"#).is_none());
    }

    #[test]
    fn ping_split_by_stack() {
        let mut doc = TestDoc::new();
        // 旧栈：无业务字段（仅统一附加的结果 _meta）
        let resp = handle_message(&mut doc, r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#).unwrap();
        let result = result_of(&resp);
        assert!(result.get("resultType").is_none(), "{result}");
        assert_eq!(
            result["_meta"][META_SERVER_INFO_KEY]["name"], "preferz",
            "{result}"
        );
        // 新栈（带完整 _meta）：ping 已移除 → -32601
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":2,"method":"ping","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#,
        )
        .unwrap();
        assert_eq!(error_code_of(&resp), METHOD_NOT_FOUND);
    }

    #[test]
    fn discover_declares_protocol_versions() {
        let mut doc = TestDoc::new();
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#,
        )
        .unwrap();
        let result = result_of(&resp);
        assert_eq!(
            result["supportedVersions"],
            json!([PROTOCOL_VERSION]),
            "{result}"
        );
        // 身份只在 result._meta（2026-07-28 DiscoverResult 无顶层 serverInfo）
        assert!(result.get("serverInfo").is_none(), "{result}");
        let info = &result["_meta"][META_SERVER_INFO_KEY];
        assert_eq!(info["name"], "preferz");
        assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(result["resultType"], "complete");
    }

    /// 2026-07-28 `ResultMetaObject`：所有成功结果的 `_meta` 都带 serverInfo
    /// （含旧栈兼容结果与 discover/tools，截图帧由 GUI 侧单测覆盖）。
    #[test]
    fn every_success_result_carries_server_info_meta() {
        let mut doc = TestDoc::new();
        let modern = r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}"#;
        let cases = [
            format!(r#"{{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{{{modern}}}}}"#),
            format!(r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{{{modern}}}}}"#),
            format!(
                r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{{modern},"name":"stats","arguments":{{}}}}}}"#
            ),
            r#"{"jsonrpc":"2.0","id":4,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#
                .to_string(),
            r#"{"jsonrpc":"2.0","id":5,"method":"ping"}"#.to_string(),
        ];
        for line in cases {
            let resp = handle_message(&mut doc, &line).unwrap_or_else(|| panic!("no resp: {line}"));
            let result = result_of(&resp);
            assert_eq!(
                result["_meta"][META_SERVER_INFO_KEY]["name"], "preferz",
                "missing serverInfo _meta for: {line} -> {result}"
            );
            assert_eq!(
                result["_meta"][META_SERVER_INFO_KEY]["version"],
                env!("CARGO_PKG_VERSION")
            );
        }
        // 错误响应不带 result/`_meta.serverInfo`
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"nope","arguments":{}}}"#,
        )
        .unwrap();
        assert!(resp.get("result").is_none());
        assert!(resp["error"].get("data").is_none());
    }

    #[test]
    fn meta_version_mismatch_is_rejected_with_data() {
        let mut doc = TestDoc::new();
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2025-11-25"}}}"#,
        )
        .unwrap();
        assert_eq!(error_code_of(&resp), UNSUPPORTED_PROTOCOL_VERSION);
        // -32022 的 error.data {supported, requested} 是 schema 必填
        assert_eq!(
            resp["error"]["data"],
            json!({ "supported": [PROTOCOL_VERSION], "requested": "2025-11-25" })
        );
    }

    #[test]
    fn modern_meta_validation_rejects_malformed_requests() {
        let mut doc = TestDoc::new();
        // 带现代版本但缺 clientCapabilities → -32602
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#,
        )
        .unwrap();
        assert_eq!(error_code_of(&resp), INVALID_PARAMS);
        // clientCapabilities 非对象 → -32602
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":[]}}}"#,
        )
        .unwrap();
        assert_eq!(error_code_of(&resp), INVALID_PARAMS);
        // 半现代 _meta（只带 clientInfo，缺 protocolVersion）→ -32602
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/clientInfo":{"name":"x","version":"1"}}}}"#,
        )
        .unwrap();
        assert_eq!(error_code_of(&resp), INVALID_PARAMS);
        // 合法现代请求 → 正常
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#,
        )
        .unwrap();
        assert_eq!(result_of(&resp)["tools"].as_array().unwrap().len(), 26);
        // 旧栈 _meta（仅 progressToken）不触发现代校验
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/list","params":{"_meta":{"progressToken":"t1"}}}"#,
        )
        .unwrap();
        assert_eq!(result_of(&resp)["tools"].as_array().unwrap().len(), 26);
        // server/discover 缺现代 _meta → -32602（现代专属方法）
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":6,"method":"server/discover","params":{}}"#,
        )
        .unwrap();
        assert_eq!(error_code_of(&resp), INVALID_PARAMS);
        // 现代 _meta 的 initialize → -32601（现代栈无握手）
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":7,"method":"initialize","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#,
        )
        .unwrap();
        assert_eq!(error_code_of(&resp), METHOD_NOT_FOUND);
        // id: null 违反 MCP（id 必须为 string/number）→ -32600
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":null,"method":"tools/list"}"#,
        )
        .unwrap();
        assert_eq!(error_code_of(&resp), INVALID_REQUEST);
    }

    #[test]
    fn tools_list_is_complete_and_sorted() {
        let mut doc = TestDoc::new();
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
        )
        .unwrap();
        let result = result_of(&resp);
        let tools = result["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 26);
        let mut names: Vec<&str> = tools
            .iter()
            .map(|t| t["name"].as_str().expect("tool name"))
            .collect();
        let sorted = names.clone();
        names.sort_unstable();
        assert_eq!(names, sorted);
        assert_eq!(result["resultType"], "complete");
        assert_eq!(result["cacheScope"], "private");
    }

    #[test]
    fn tools_call_roundtrip_and_is_error() {
        let mut doc = TestDoc::new();
        // 成功：add_shape → content 文本里带 JSONL 响应（ok: true + id）
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"add","arguments":{"kind":"shape","shape":"rectangle","w":100,"h":50}}}"#,
        )
        .unwrap();
        let result = result_of(&resp);
        assert_eq!(result["isError"], false);
        assert_eq!(result["resultType"], "complete");
        let inner: Value =
            from_str(result["content"][0]["text"].as_str().unwrap()).expect("inner JSONL resp");
        assert_eq!(inner["ok"], true);
        assert!(inner["id"].as_str().is_some());

        // 工具级失败：isError result 而非 JSON-RPC error
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"add","arguments":{"kind":"shape","shape":"hexagon","w":1,"h":1}}}"#,
        )
        .unwrap();
        assert_eq!(result_of(&resp)["isError"], true);

        // 未知工具：协议级错误 -32602（不伪装成 isError result）
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"nope","arguments":{}}}"#,
        )
        .unwrap();
        assert_eq!(error_code_of(&resp), INVALID_PARAMS);
        assert!(resp["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Unknown tool: nope"));
        // 未在工具表暴露的内部命令（如 version）同样按未知工具拒绝
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"version","arguments":{}}}"#,
        )
        .unwrap();
        assert_eq!(error_code_of(&resp), INVALID_PARAMS);

        // 缺 name → JSON-RPC -32602
        let resp = handle_message(
            &mut doc,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{}}"#,
        )
        .unwrap();
        assert_eq!(error_code_of(&resp), INVALID_PARAMS);
    }

    #[test]
    fn unknown_method_and_parse_error() {
        let mut doc = TestDoc::new();
        let resp =
            handle_message(&mut doc, r#"{"jsonrpc":"2.0","id":1,"method":"bogus/x"}"#).unwrap();
        assert_eq!(error_code_of(&resp), METHOD_NOT_FOUND);
        let resp = handle_message(&mut doc, "not json").unwrap();
        assert_eq!(error_code_of(&resp), PARSE_ERROR);
        // 批处理拒绝
        let resp =
            handle_message(&mut doc, r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#).unwrap();
        assert_eq!(error_code_of(&resp), INVALID_REQUEST);
        // 空行不回包
        assert!(handle_message(&mut doc, "   ").is_none());
    }

    /// `precheck` 是主路径与 GUI 旁路拦截共用的协议预检：分类与错误帧必须一致。
    #[test]
    fn precheck_classifies_requests() {
        let parse = |s: &str| serde_json::from_str::<Value>(s).unwrap();
        assert!(matches!(
            precheck(&parse(r#"{"jsonrpc":"2.0","method":"tools/call"}"#)),
            Precheck::Drop
        ));
        assert!(matches!(
            precheck(&parse(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)),
            Precheck::Proceed { new_style: false }
        ));
        assert!(matches!(
            precheck(&parse(
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#
            )),
            Precheck::Proceed { new_style: true }
        ));
        match precheck(&parse(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2025-11-25"}}}"#,
        )) {
            Precheck::Error(frame) => {
                assert_eq!(error_code_of(&frame), UNSUPPORTED_PROTOCOL_VERSION);
                assert_eq!(frame["error"]["data"]["requested"], "2025-11-25");
            }
            other => panic!("expected Error, got {other:?}"),
        }
        assert!(matches!(precheck(&parse("[]")), Precheck::Error(_)));
    }
}
