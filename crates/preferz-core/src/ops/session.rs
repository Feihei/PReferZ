//! S4（X3）会话/文件与选择命令：`open` / `save` / `list` / `select`（含 V5 `additive` 与模式补全）。
//!
//! `open` / `save` 委托 [`OpsHost::open_path`] / [`OpsHost::save_path`]（GUI 与 headless 的
//! 既有文件、写锁与磁盘签名逻辑不变），错误直接透传 [`RpcError`] 保留 `code`。
//! `list` / `select` 只操作 `Session`；选区不入 undo、不置脏。

use std::path::Path;

use serde_json::{json, Value};

use super::{opt_ids, opt_str, parse_enum_value, OpSpec, OpsHost};
use crate::item::{Item, ItemKind};
use crate::rpc::protocol::req_str;
use crate::rpc::RpcError;

pub(super) fn specs() -> Vec<OpSpec> {
    vec![open_op(), save_op(), list_op(), select_op()]
}

fn open_op() -> OpSpec {
    OpSpec {
        name: "open",
        description: "Open a .prz file, replacing the current document. Replaces the scene, \
images and viewport state via the host (GUI or headless); returns {path, items} with the number \
of loaded items. Does not push an undo step.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "Path to a .prz file"}
            },
            "required": ["path"]
        }),
        read_only: false,
        destructive: false,
        execute: open_run,
    }
}

fn save_op() -> OpSpec {
    OpSpec {
        name: "save",
        description: "Save the document. Without 'path' saves to the current file (errors if \
never saved); with a different 'path' performs save-as. Returns {path}. If another process holds \
the document write lock or the file changed on disk, fails with structured code document_busy \
or document_changed in the error payload.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "Target .prz path for save-as"}
            }
        }),
        read_only: false,
        destructive: false,
        execute: save_run,
    }
}

fn list_op() -> OpSpec {
    OpSpec {
        name: "list",
        description: "List items, topmost first (z descending). Default entries are compact \
summaries (id, kind, x/y, rotation, selected, kind-specific fields, group, link). Use 'ids' to \
fetch specific item UUIDs (an unknown id errors the whole call) and 'full' to get complete item \
JSON (the same representation stored in .prz files). Does not modify anything.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "ids": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Only list these item UUIDs (unknown id -> error)"
                },
                "full": {
                    "type": "boolean",
                    "description": "Return full item JSON instead of summaries, default false"
                }
            }
        }),
        read_only: true,
        destructive: false,
        execute: list_run,
    }
}

fn select_op() -> OpSpec {
    OpSpec {
        name: "select",
        description: "Change the item selection (session state only: no undo step, not saved as \
document content). Returns {selected} = total selected count after the call. mode: 'replace' \
(default; 'ids' [] deselects all), 'add' (add to selection; 'additive': true with no mode is the \
legacy alias), 'toggle' (flip membership), 'remove' (deselect given ids), 'all' (select all items \
except bound texts, which follow their containers) and 'none' (clear selection). 'ids' is required \
for replace/add/toggle/remove and must not be given for all/none. Nonexistent ids in 'ids' are \
skipped. Explicit 'ids' select exact items without expanding groups.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "mode": {
                    "type": "string",
                    "enum": ["replace", "add", "toggle", "remove", "all", "none"],
                    "description": "Selection mode; default 'replace' ('add' when additive=true and mode omitted)"
                },
                "ids": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Item UUIDs (required for replace/add/toggle/remove; omit for all/none); unknown ids skipped"
                },
                "additive": {
                    "type": "boolean",
                    "description": "Legacy shorthand: additive=true without mode means mode 'add'"
                }
            }
        }),
        read_only: false,
        destructive: false,
        execute: select_run,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectMode {
    Replace,
    Add,
    Toggle,
    Remove,
    All,
    None,
}

impl SelectMode {
    fn label(self) -> &'static str {
        match self {
            Self::Replace => "replace",
            Self::Add => "add",
            Self::Toggle => "toggle",
            Self::Remove => "remove",
            Self::All => "all",
            Self::None => "none",
        }
    }
}

fn open_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, RpcError> {
    let path = req_str(req, "path")?;
    let count = host.open_path(Path::new(path))?;
    Ok(json!({ "path": path, "items": count }))
}

fn save_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, RpcError> {
    let target = opt_str(req, "path")?.map(std::path::Path::new);
    let saved = host.save_path(target)?;
    Ok(json!({ "path": saved.to_string_lossy() }))
}

fn list_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, RpcError> {
    let filter = opt_ids(req)?;
    let session = host.session();
    if let Some(ids) = &filter {
        for id in ids {
            if session.scene.get_item(id).is_none() {
                return Err(RpcError::new(format!("no item with id {id}")));
            }
        }
    }
    let full = match req.get("full") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(RpcError::new("field 'full' must be a boolean")),
    };
    let items: Vec<Value> = session
        .scene
        .items_by_z_order()
        .into_iter()
        .rev()
        .filter(|item| filter.as_ref().is_none_or(|ids| ids.contains(&item.id)))
        .map(|item| {
            if full {
                serde_json::to_value(item)
                    .map_err(|e| RpcError::new(format!("serialize item failed: {e}")))
            } else {
                Ok(summarize_item(session, item))
            }
        })
        .collect::<Result<Vec<_>, RpcError>>()?;
    Ok(json!({ "items": items }))
}

fn select_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, RpcError> {
    let additive = match req.get("additive") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(RpcError::new("field 'additive' must be a boolean")),
    };
    let has_mode = !matches!(req.get("mode"), None | Some(Value::Null));
    let mode = if has_mode {
        parse_enum_value(
            &req["mode"],
            "mode",
            &[
                ("replace", SelectMode::Replace),
                ("add", SelectMode::Add),
                ("toggle", SelectMode::Toggle),
                ("remove", SelectMode::Remove),
                ("all", SelectMode::All),
                ("none", SelectMode::None),
            ],
        )?
    } else if additive {
        SelectMode::Add
    } else {
        SelectMode::Replace
    };
    if has_mode && additive && mode != SelectMode::Add {
        return Err(RpcError::new("'additive' conflicts with 'mode'"));
    }

    if matches!(mode, SelectMode::All | SelectMode::None) {
        if !matches!(req.get("ids"), None | Some(Value::Null)) {
            return Err(RpcError::new(format!(
                "field 'ids' does not apply to mode '{}'",
                mode.label()
            )));
        }
        let scene = &mut host.session().scene;
        if mode == SelectMode::All {
            scene.deselect_all();
            scene.select_all();
        } else {
            scene.deselect_all();
        }
        return Ok(json!({ "selected": scene.selection.len() }));
    }

    let ids = opt_ids(req)?.ok_or_else(|| RpcError::new("missing 'ids' array"))?;
    let scene = &mut host.session().scene;
    if mode == SelectMode::Replace {
        scene.deselect_all();
    }
    for id in ids {
        if scene.get_item(&id).is_none() {
            continue;
        }
        match mode {
            SelectMode::Replace | SelectMode::Add => scene.select(id),
            SelectMode::Toggle => scene.toggle_selection(id),
            SelectMode::Remove => {
                scene.selection.remove(&id);
            }
            SelectMode::All | SelectMode::None => unreachable!(),
        }
    }
    Ok(json!({ "selected": scene.selection.len() }))
}

/// `list` 元素的类型标签（小写，稳定的协议字面量）。
fn kind_label(kind: &ItemKind) -> &'static str {
    match kind {
        ItemKind::Pixmap { .. } => "pixmap",
        ItemKind::Text { .. } => "text",
        ItemKind::Shape { .. } => "shape",
        ItemKind::Frame { .. } => "frame",
        ItemKind::Freedraw { .. } => "freedraw",
        ItemKind::Chart { .. } => "chart",
    }
}

/// 每个 item 一行精简摘要（供 `list` 的默认精简模式）。
fn summarize_item(session: &crate::session::Session, item: &Item) -> Value {
    // x/y 与 `update` 的 x/y 同义：未旋转外框左上角（旋转不改它；未旋转时即 transform.pos）
    let top_left = item.unrotated_top_left();
    let mut v = json!({
        "id": item.id.to_string(),
        "kind": kind_label(&item.kind),
        "z": item.z,
        "x": top_left.x,
        "y": top_left.y,
        "rotation": item.transform.rotation.to_degrees(),
        "selected": session.scene.selection_contains(&item.id),
    });
    let map = v.as_object_mut().expect("object");
    match &item.kind {
        ItemKind::Shape {
            shape_type,
            base_size,
            points,
            closed,
            label,
            start_binding,
            end_binding,
            ..
        } => {
            map.insert("shape".to_string(), json!(format!("{shape_type:?}")));
            map.insert("w".to_string(), json!(base_size.0));
            map.insert("h".to_string(), json!(base_size.1));
            map.insert("points".to_string(), json!(points.len()));
            map.insert("closed".to_string(), json!(closed));
            if label.as_deref().is_some_and(|s| !s.is_empty()) {
                map.insert("label".to_string(), json!(label));
            }
            if let Some(b) = start_binding {
                map.insert("start_binding".to_string(), json!(b));
            }
            if let Some(b) = end_binding {
                map.insert("end_binding".to_string(), json!(b));
            }
        }
        ItemKind::Text {
            content,
            font_size,
            container_id,
            ..
        } => {
            let preview: String = content.chars().take(80).collect();
            map.insert("text".to_string(), json!(preview));
            map.insert("font_size".to_string(), json!(*font_size));
            if let Some(cid) = container_id {
                map.insert("container".to_string(), json!(cid.to_string()));
            }
        }
        ItemKind::Frame {
            base_size,
            number,
            name,
            ..
        } => {
            map.insert("number".to_string(), json!(*number));
            map.insert("w".to_string(), json!(base_size.0));
            map.insert("h".to_string(), json!(base_size.1));
            if let Some(n) = name {
                map.insert("name".to_string(), json!(n));
            }
        }
        ItemKind::Pixmap {
            texture_id,
            filename,
            original_size,
            ..
        } => {
            map.insert("texture_id".to_string(), json!(*texture_id));
            if let Some(f) = filename {
                map.insert("filename".to_string(), json!(f));
            }
            map.insert("w".to_string(), json!(original_size.0));
            map.insert("h".to_string(), json!(original_size.1));
        }
        ItemKind::Freedraw {
            points,
            stroke_width,
            ..
        } => {
            map.insert("points".to_string(), json!(points.len()));
            map.insert("stroke_width".to_string(), json!(*stroke_width));
        }
        ItemKind::Chart {
            chart_type,
            base_size,
            labels,
            ..
        } => {
            map.insert("chart".to_string(), json!(format!("{chart_type:?}")));
            map.insert("w".to_string(), json!(base_size.0));
            map.insert("h".to_string(), json!(base_size.1));
            map.insert("series".to_string(), json!(labels.len()));
        }
    }
    if let Some(gid) = item.group_id {
        map.insert("group".to_string(), json!(gid.to_string()));
    }
    if let Some(link) = &item.link {
        map.insert("link".to_string(), json!(link));
    }
    v
}
