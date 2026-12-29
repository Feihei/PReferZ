//! 文档操作注册表（L1，egui-free）：可序列化的文档操作的单一事实源。
//!
//! 每个 [`OpSpec`] 携带名称、面向 LLM 的描述、参数 JSON Schema 与执行函数：
//! - `rpc::dispatch` 在 `run` 开头查表执行（命中 op 不落到手写 match）；
//! - MCP `tools/list` 从同一张表生成工具定义（`description` / `inputSchema` /
//!   annotations 与执行同源，schema 与实现不再双写）；
//! - 所有 op 以 [`OpsHost`] 为宿主、只经 `host.session().push(Command)` 改文档，
//!   与 GUI 共享同一 undo 通道；每次调用至多一条命令（多命令装入 `MultiCommand`）。
//!   `rpc` 为所有 `RpcDoc` 提供 [`OpsHost`] 的 blanket impl，CLI / GUI / 测试文档
//!   自动成为宿主；需要宿主环境的能力：`load_image`（`add_image`）与
//!   `export_image`（X1 `export`，GUI 离屏渲染、headless 默认报错）。
//!
//! 注册表收「无交互状态、参数平铺、至多对应一条 undo」的操作。创建类 `add_*`
//! 自 S3/C1 起在表内（见 [`create`]），会话/文件与选择类 `open`/`save`/`list`/`select`
//! 自 S4（X3）起入表（见 [`session`]）；不迁移协议控制（`undo`/`redo`/`ping`/`screenshot`）
//! 与交互式 GUI 态。表内 app-op 不改文档内容：X1 的 `export`（见 [`export`]）、X2 的
//! `viewport` / `present`（见 [`app`]）与 X3 的 `copy`（见 [`clipboard`]）均不入 undo；
//! `paste` 一条 `AddItems` undo（见 [`clipboard`]）。
//! 契约见 `.agents/specs/mcp-protocol.md` §7。

mod app;
mod clipboard;
mod create;
mod export;
mod frame;
mod layout;
mod organize;
mod pixmap;
mod session;
mod transform;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde_json::{json, Value};

use crate::item::{Item, ItemId};
use crate::rpc::{ExportReply, ExportRequest, PresentReply, RpcError, RpcImage};
use crate::session::Session;

/// 操作执行宿主：文档会话 + 少量需要宿主环境的能力（解码图片、导出图像等）。
///
/// `rpc` 为所有 [`crate::rpc::RpcDoc`] 提供 blanket impl，因此 CLI / GUI / 测试
/// 文档自动满足本 trait；后续需要新宿主能力时给 trait 加带默认实现的方法，
/// 现有宿主无需立即跟进。
pub trait OpsHost {
    /// 领域会话（Scene + ViewportState + UndoStack）。所有变更走 `push(Command)`。
    fn session(&mut self) -> &mut Session;

    /// 读取并解码一张图片资产（`add_image` 用；失败返回人类可读错误）。
    fn load_image(&mut self, path: &Path) -> Result<RpcImage, String>;

    /// 导出选区/整画布为 PNG/SVG 文件（`export` 用；X1）。默认不支持（通用兜底）；
    /// `RpcDoc` blanket impl 转投 `RpcDoc::export_image`（headless 默认返回结构化错误）。
    fn export_image(&mut self, _req: &ExportRequest) -> Result<ExportReply, String> {
        Err("export is not supported by this host".to_string())
    }

    /// 演示模式控制（`present` 用；X2）。默认不支持（headless 无窗口）；
    /// `RpcDoc` blanket impl 转投 `RpcDoc::present_control`。
    fn present_control(
        &mut self,
        _action: crate::rpc::PresentAction,
    ) -> Result<PresentReply, String> {
        Err(
            "presentation requires a running GUI instance (headless mode has no window); \
             open the PReferZ GUI first and call again through the proxy bridge"
                .to_string(),
        )
    }

    /// 打开 `.prz` 文件并替换当前会话（`open` 用；S4）。默认宿主不支持；
    /// `RpcDoc` blanket impl 直接转发 `RpcDoc::open_path`（保留结构化错误码）。
    fn open_path(&mut self, _path: &Path) -> Result<usize, RpcError> {
        Err(RpcError::new("open is not supported by this host"))
    }

    /// 保存文档（`save` 用；S4）。默认宿主不支持；`RpcDoc` blanket impl 直接转发
    /// `RpcDoc::save_path`（保留 `document_busy` / `document_changed` 错误码）。
    fn save_path(&mut self, _target: Option<&Path>) -> Result<PathBuf, RpcError> {
        Err(RpcError::new("save is not supported by this host"))
    }

    /// 读取宿主内部画布元素剪贴板缓冲（`paste` 用；X3）。默认不支持；
    /// `RpcDoc` blanket impl 转投 `RpcDoc::clipboard_items`。
    fn clipboard_items(&mut self) -> Result<Vec<Item>, RpcError> {
        Err(RpcError::new("clipboard is not supported by this host"))
    }

    /// 覆盖宿主内部画布元素剪贴板缓冲（`copy` 用；X3）。默认不支持；
    /// `RpcDoc` blanket impl 转投 `RpcDoc::set_clipboard_items`。
    fn set_clipboard_items(&mut self, _items: Vec<Item>) -> Result<(), RpcError> {
        Err(RpcError::new("clipboard is not supported by this host"))
    }
}

/// 一个已注册的文档操作（名字 + 参数 schema + 执行函数）。
pub struct OpSpec {
    pub name: &'static str,
    /// 面向 LLM 的英文说明（与 CLI 协议文档一致）。
    pub description: &'static str,
    /// 参数 JSON Schema（`type: "object"`；属性与 `execute` 接受的参数一致）。
    pub input_schema: Value,
    /// 只读操作（不改变文档状态）。
    pub read_only: bool,
    /// 破坏性操作（当前注册表内均为 `false`；`delete` 未迁移）。
    pub destructive: bool,
    /// 执行函数：校验参数后执行（文档写操作经 `session.push` 提交），永不 panic。
    /// 返回 `RpcError` 以保留 `document_busy` / `document_changed` 等结构化错误码。
    pub execute: fn(&mut dyn OpsHost, &Value) -> Result<Value, RpcError>,
}

static OPS: LazyLock<Vec<OpSpec>> = LazyLock::new(|| {
    let mut ops: Vec<OpSpec> = Vec::new();
    ops.extend(transform::specs());
    ops.extend(layout::specs());
    ops.extend(pixmap::specs());
    ops.extend(frame::specs());
    ops.extend(organize::specs());
    ops.extend(create::specs());
    ops.extend(export::specs());
    ops.extend(app::specs());
    ops.extend(session::specs());
    ops.extend(clipboard::specs());
    ops.sort_by_key(|op| op.name);
    ops
});

/// 全部注册操作（按名称字典序）。
pub fn all() -> &'static [OpSpec] {
    &OPS
}

/// 按名称查找注册操作。
pub fn find(name: &str) -> Option<&'static OpSpec> {
    all().iter().find(|op| op.name == name)
}

// ─────────────────────────── 共享参数解析 ───────────────────────────

/// 工具 schema 里通用的 `ids` 字段片段。
pub(super) fn ids_property() -> Value {
    json!({
        "type": "array",
        "items": {"type": "string"},
        "description": "Target item UUIDs; omit to use the current selection"
    })
}

/// 解析 `ids`：字符串数组 → UUID 列表；缺失/null → `None`。
pub(super) fn opt_ids(req: &Value) -> Result<Option<Vec<ItemId>>, String> {
    match req.get("ids") {
        Some(Value::Array(arr)) => {
            let mut ids = Vec::with_capacity(arr.len());
            for v in arr {
                let s = v
                    .as_str()
                    .ok_or_else(|| "every entry of 'ids' must be a string".to_string())?;
                let id = ItemId::parse_str(s).map_err(|e| format!("invalid item id '{s}': {e}"))?;
                ids.push(id);
            }
            Ok(Some(ids))
        }
        Some(Value::Null) | None => Ok(None),
        Some(_) => Err("field 'ids' must be an array of UUID strings".to_string()),
    }
}

/// 解析操作目标 id 列表：显式 `ids` 优先，缺省/null 回退当前选区。
///
/// - 去重保序（选区来源按 z 升序排序，保证无头调用确定性）；
/// - 显式 id 中任一不存在 → 错误 `no item with id <uuid>`；
/// - 结果为空（显式 `[]` 或空选区）→ 错误。
pub(super) fn targets(session: &Session, req: &Value) -> Result<Vec<ItemId>, String> {
    let mut ids = match opt_ids(req)? {
        Some(ids) => ids,
        None => {
            let mut selected: Vec<ItemId> = session.scene.selection.iter().copied().collect();
            selected.sort_by_key(|id| session.scene.get_item(id).map_or(i32::MAX, |it| it.z));
            selected
        }
    };
    if ids.is_empty() {
        return Err("no ids given and selection is empty".to_string());
    }
    let mut seen = HashSet::with_capacity(ids.len());
    let mut out = Vec::with_capacity(ids.len());
    for id in ids.drain(..) {
        if !seen.insert(id) {
            continue;
        }
        if session.scene.get_item(&id).is_none() {
            return Err(format!("no item with id {id}"));
        }
        out.push(id);
    }
    Ok(out)
}

/// 必填有限数字字段。
pub(super) fn req_number(req: &Value, key: &str) -> Result<f32, String> {
    let v = req.get(key).ok_or_else(|| format!("missing '{key}'"))?;
    let n = v
        .as_f64()
        .ok_or_else(|| format!("field '{key}' must be a number"))?;
    let f = n as f32;
    if !f.is_finite() {
        return Err(format!("field '{key}' must be a finite number"));
    }
    Ok(f)
}

/// 可选有限数字字段（缺失 / null → `None`；非数字或非有限值报错）。
pub(super) fn opt_number(req: &Value, key: &str) -> Result<Option<f32>, String> {
    match req.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => {
            let f = n
                .as_f64()
                .map(|v| v as f32)
                .ok_or_else(|| format!("field '{key}' is not a finite number"))?;
            if !f.is_finite() {
                return Err(format!("field '{key}' must be a finite number"));
            }
            Ok(Some(f))
        }
        Some(_) => Err(format!("field '{key}' must be a number")),
    }
}

/// 可选字符串字段（缺失 / null → `None`）。
pub(super) fn opt_str<'a>(req: &'a Value, key: &str) -> Result<Option<&'a str>, String> {
    match req.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(format!("field '{key}' must be a string")),
    }
}

/// 必填枚举字段（字符串，大小写不敏感）；报错列出支持的字面量。
pub(super) fn req_enum<T: Copy>(req: &Value, key: &str, opts: &[(&str, T)]) -> Result<T, String> {
    let v = req.get(key).ok_or_else(|| format!("missing '{key}'"))?;
    parse_enum_value(v, key, opts)
}

/// 解析单个枚举值（字符串，大小写不敏感）。
pub(super) fn parse_enum_value<T: Copy>(
    v: &Value,
    key: &str,
    opts: &[(&str, T)],
) -> Result<T, String> {
    let s = v
        .as_str()
        .ok_or_else(|| format!("field '{key}' must be a string"))?;
    let lower = s.to_ascii_lowercase();
    for (name, val) in opts {
        if lower == *name {
            return Ok(*val);
        }
    }
    let names: Vec<&str> = opts.iter().map(|(name, _)| *name).collect();
    Err(format!(
        "invalid '{key}' value '{s}' (supported: {})",
        names.join(", ")
    ))
}

#[cfg(test)]
mod tests;
