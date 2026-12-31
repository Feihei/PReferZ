//! MCP 工具表：26 个工具的 schema（`tools/list` 返回值）。
//!
//! 设计约定：
//! - 表按名称**字典序排列**（2026-07-28 spec 要求工具列表确定性排序）；合并手写
//!   非注册表工具与 `ops` 注册表（S2）后统一排序。
//! - 注册表工具（`ops::all()` 的 19 个：S2 的 9 个文档操作（原 11 个中的 `crop` /
//!   `group` / `z_order` 与 `update` 字段完全同语义，2026-12-31 移除，改走
//!   `update.crop` / `update.group` / `update.z_order`）+ C（2026-12-31 创建类 10 个
//!   `add_*` 合并为 `add` + `add_raw`，原 S3 的 6 个创建类与 C1 的 4 个创建类一并
//!   并入 `add` 的 `kind` 枚举）+ X1 `export` + X2 `present`/`viewport` + S4（X3 触发）
//!   迁入的 `open`/`save`/`list`/`select` + X3 新增的 `copy`/`paste`）的 `description` /
//!   `inputSchema` / annotations 直接取自 [`crate::ops::all`]，与 dispatch 查表执行
//!   同源；其余 7 个工具在此手写。
//! - 工具与 JSONL 命令一一对应：`tools/call` 把 `name` 当 `cmd`、`arguments`
//!   当请求体直接转投 [`crate::rpc::dispatch`]，两套入口共享同一套语义与
//!   undo 通道，不另写映射层。
//! - 工具集刻意精简（D 决策，见 `.agents/CHANGELOG.md` 对应条目）：
//!   `select` 支持 `mode`（replace/add/toggle/remove/all/none）与 `additive`；
//!   单元素详情 = `list` + `ids` 过滤 + `full: true`。
//! - 描述面向 LLM，用英文（与 CLI 协议文档一致；GUI 的 i18n 约定不覆盖本层）。

use std::sync::LazyLock;

use serde_json::{json, Value};

/// 一个 MCP 工具定义（name/description/inputSchema/annotations）。
pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
    /// `readOnlyHint`：只读工具（不改变文档状态）。
    pub read_only: bool,
    /// `destructiveHint`：破坏性工具（删除）。
    pub destructive: bool,
}

/// 手写非注册表工具（协议 / 会话 / 属性 / 删除类）。`json!` 非_const，由 [`TOOLS`] 调用。
fn manual_tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "delete",
            description: "Delete items by id (falls back to the current selection when 'ids' is \
omitted). Deleting a closed shape also deletes its bound texts. One undo step.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "ids": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Item UUIDs; omit = current selection"
                    }
                }
            }),
            read_only: false,
            destructive: true,
        },
        ToolDef {
            name: "new",
            description: "Reset to an empty document: clears the scene, undo history and the \
current file connection.",
            input_schema: json!({"type": "object", "properties": {}}),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "redo",
            description: "Redo the last undone operation.",
            input_schema: json!({"type": "object", "properties": {}}),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "screenshot",
            description: "Capture the visible GUI viewport as a PNG image (MCP image content) to \
visually verify the canvas after changes. Requires a running GUI instance (headless errors); \
the window must not be minimized.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "max_width": {
                        "type": "number",
                        "description": "Optional output width cap in px; wider captures are \
            proportionally downscaled to limit payload size"
                    }
                }
            }),
            read_only: true,
            destructive: false,
        },
        ToolDef {
            name: "stats",
            description: "Get document statistics: path, item/selection counts, undo/redo \
depth, next z and viewport state.",
            input_schema: json!({"type": "object", "properties": {}}),
            read_only: true,
            destructive: false,
        },
        ToolDef {
            name: "undo",
            description: "Undo the last operation.",
            input_schema: json!({"type": "object", "properties": {}}),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "update",
            description: "Update properties of existing items (all fields are in the schema): \
position, rotation, flip, z_order, group, link, colors/styles, text, crop/opacity/grayscale, frame \
name/number/size, chart data/style, connector label/bindings, container_id. Give 'ids' or omit \
for the current selection, plus at least one field. Each field applies only to compatible kinds; \
bound text follows its container, so geometry fields skip it and flip skips text; fails if no \
target supports a field. Everything is validated before any change; one undo step. Unchanged \
values create no undo entry (changed:false). Returns {updated, changed}. normalize / export / \
viewport / present are separate tools.",
            input_schema: update_schema(),
            read_only: false,
            destructive: false,
        },
    ]
}

/// 工具表（首次访问时构建，之后缓存）：手写工具 + `ops` 注册表，按名称字典序。
static TOOLS: LazyLock<Vec<ToolDef>> = LazyLock::new(|| {
    let mut tools = manual_tools();
    for op in crate::ops::all() {
        tools.push(ToolDef {
            name: op.name,
            description: op.description,
            input_schema: op.input_schema.clone(),
            read_only: op.read_only,
            destructive: op.destructive,
        });
    }
    tools.sort_by_key(|t| t.name);
    tools
});

/// `update` 工具的 `inputSchema`：`ids` + 属性字段表（[`crate::props::field_specs`]）。
/// 字段名与每字段 schema 同源，避免 `tools/list` 与实际接受字段漂移。
fn update_schema() -> Value {
    let mut properties = serde_json::Map::new();
    properties.insert(
        "ids".to_string(),
        json!({
            "type": "array",
            "items": {"type": "string"},
            "description": "Item UUIDs; omit = current selection"
        }),
    );
    for spec in crate::props::field_specs() {
        properties.insert(spec.name.to_string(), spec.schema.clone());
    }
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": Value::Object(properties),
    })
}

/// 工具表切片（首次访问时构建，之后缓存）。
pub fn tools() -> &'static [ToolDef] {
    &TOOLS
}

/// `tools/list` 的结果体：工具数组（确定性字典序）+ 结果缓存元数据。
/// 静态表内容不变，缓存 1 小时、仅本连接可见。
pub fn tools_list_result() -> Value {
    let tools: Vec<Value> = tools()
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "inputSchema": t.input_schema,
                "annotations": {
                    "readOnlyHint": t.read_only,
                    "destructiveHint": t.destructive,
                },
            })
        })
        .collect();
    json!({
        "tools": tools,
        "ttlMs": 3_600_000,
        "cacheScope": "private",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_are_sorted_by_name() {
        let mut names: Vec<&str> = tools().iter().map(|t| t.name).collect();
        let sorted = names.clone();
        names.sort_unstable();
        assert_eq!(names, sorted, "工具表必须保持字典序（spec 确定性排序）");
    }

    #[test]
    fn has_twenty_six_tools_unique_and_sorted() {
        assert_eq!(manual_tools().len(), 7);
        assert_eq!(crate::ops::all().len(), 19);
        assert_eq!(tools().len(), 26);
        let mut names: Vec<&str> = tools().iter().map(|t| t.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 26, "工具名必须唯一");
        let list = tools()
            .iter()
            .find(|t| t.name == "list")
            .expect("list tool");
        assert!(list.read_only, "list 必须保留 readOnlyHint");
    }

    /// V5 / X3：`select` 的 schema 暴露 `mode` / `ids` / `additive`，且不强制要求 `ids`。
    #[test]
    fn select_schema_exposes_mode_ids_and_additive() {
        let def = tools()
            .iter()
            .find(|t| t.name == "select")
            .expect("select tool");
        let props = def.input_schema["properties"].as_object().unwrap();
        assert!(props.contains_key("ids") && props.contains_key("additive"));
        assert_eq!(
            props["mode"]["enum"],
            json!(["replace", "add", "toggle", "remove", "all", "none"])
        );
        assert!(def.input_schema.get("required").is_none());
        for migrated in ["open", "save", "list", "select", "copy", "paste"] {
            assert!(
                crate::ops::find(migrated).is_some(),
                "{migrated} 应在 ops 注册表"
            );
            assert!(
                manual_tools().iter().all(|t| t.name != migrated),
                "{migrated} 不应再手写"
            );
        }
    }

    /// 注册表 ops 必须逐一出现在工具表里，且 description / schema / annotations 同源。
    #[test]
    fn registry_ops_are_exposed_verbatim() {
        for op in crate::ops::all() {
            let def = tools()
                .iter()
                .find(|t| t.name == op.name)
                .unwrap_or_else(|| panic!("注册表操作 {} 未出现在工具表", op.name));
            assert_eq!(def.description, op.description, "{}", op.name);
            assert_eq!(def.input_schema, op.input_schema, "{}", op.name);
            assert_eq!(def.read_only, op.read_only, "{}", op.name);
            assert_eq!(def.destructive, op.destructive, "{}", op.name);
        }
    }

    /// `update` 的 schema 字段集合必须与实现接受的白名单一致（防止 schema 漏声明 /
    /// 实现多收字段）。用 dispatch 逐个「仅给该字段」探测：未知字段报 unknown，
    /// 已知字段报「缺少目标」或「无适用字段」等，但不会报 unknown。
    #[test]
    fn update_schema_matches_implementation_fields() {
        let def = tools()
            .iter()
            .find(|t| t.name == "update")
            .expect("update 工具");
        let props: std::collections::BTreeSet<String> = def.input_schema["properties"]
            .as_object()
            .expect("properties object")
            .keys()
            .cloned()
            .collect();
        let expected: std::collections::BTreeSet<String> = [
            "ids",
            "link",
            "z_order",
            "group",
            "x",
            "y",
            "rotation",
            "flip_h",
            "flip_v",
            "crop",
            "color",
            "stroke_width",
            "dash",
            "fill",
            "fill_style",
            "sloppiness",
            "roundness",
            "closed",
            "curve_type",
            "start_arrow",
            "end_arrow",
            "text",
            "font_size",
            "background",
            "font_family",
            "align_h",
            "align_v",
            "opacity",
            "grayscale",
            "number",
            "name",
            "width",
            "height",
            "chart_type",
            "labels",
            "values",
            "label",
            "start_binding",
            "end_binding",
            "container_id",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        assert_eq!(props, expected);

        for field in expected.iter().filter(|f| f.as_str() != "ids") {
            let mut doc = crate::rpc::test_support::TestDoc::new();
            let mut req = json!({"cmd": "update", "ids": []});
            req[field.as_str()] = Value::Null;
            let resp = crate::rpc::dispatch::dispatch(&mut doc, &req);
            // 空 ids → 目标错误；即便把 null 当字段值，也不能是 "unknown update field"
            let err = resp["error"].as_str().unwrap_or_default();
            assert!(
                !err.contains("unknown update field"),
                "field '{field}' declared in schema but rejected as unknown: {err}"
            );
        }
    }

    #[test]
    fn schemas_are_objects_with_type() {
        for t in tools() {
            assert_eq!(
                t.input_schema.get("type").and_then(Value::as_str),
                Some("object"),
                "tool {} inputSchema.type",
                t.name
            );
        }
    }

    /// `add` 的 schema 必须与实现一致：kind 枚举的每个值都能用最小合法参数创建成功，
    /// 旧创建别名（`stroke`/`width`/`height` 字段与各自独立的 `add_*` 工具）已移除。
    #[test]
    fn add_schema_matches_implementation() {
        let def = tools().iter().find(|t| t.name == "add").expect("add 工具");
        let schema = &def.input_schema;
        assert_eq!(schema["required"], json!(["kind"]));
        let kind_enum: Vec<&str> = schema["properties"]["kind"]["enum"]
            .as_array()
            .expect("kind enum")
            .iter()
            .map(|v| v.as_str().expect("kind enum item"))
            .collect();
        assert_eq!(
            kind_enum,
            vec![
                "shape", "text", "chart", "image", "line", "polygon", "elbow", "freedraw",
                "mermaid"
            ]
        );
        let args = [
            json!({"kind": "shape", "shape": "rectangle", "w": 10, "h": 5}),
            json!({"kind": "text", "text": "hi"}),
            json!({"kind": "chart", "labels": ["a"], "values": [1]}),
            json!({"kind": "image", "path": "a.png"}),
            json!({"kind": "line", "points": [[0, 0], [10, 0]]}),
            json!({"kind": "polygon", "points": [[0, 0], [10, 0], [5, 5]]}),
            json!({"kind": "elbow", "points": [[0, 0], [10, 10]]}),
            json!({"kind": "freedraw", "points": [[0, 0], [10, 10]]}),
            json!({"kind": "mermaid", "mermaid": "flowchart TD\n a --> b"}),
        ];
        assert_eq!(args.len(), kind_enum.len());
        for arg in args {
            let kind = arg["kind"].as_str().expect("kind string");
            let mut doc = crate::rpc::test_support::TestDoc::new();
            doc.canned_image = Some(crate::rpc::RpcImage {
                texture_id: 1,
                filename: Some("a.png".into()),
                width: 4,
                height: 4,
            });
            let resp = crate::rpc::dispatch::dispatch(&mut doc, &{
                let mut req = arg.clone();
                req["cmd"] = json!("add");
                req
            });
            assert_eq!(
                resp["ok"], true,
                "kind '{kind}' minimal args failed: {resp}"
            );
        }
        // 旧别名不再暴露；统一字段在 schema 中
        for gone in ["stroke", "width", "height"] {
            assert!(
                schema["properties"].get(gone).is_none(),
                "add schema 不应再有 '{gone}'"
            );
        }
        for kept in ["color", "w", "h", "points", "x", "y"] {
            assert!(
                schema["properties"].get(kept).is_some(),
                "add schema 缺少 '{kept}'"
            );
        }
        // 工具表只剩 add / add_raw，不再有旧 add_* 工具
        let add_named: Vec<&str> = tools()
            .iter()
            .map(|t| t.name)
            .filter(|n| *n == "add" || n.starts_with("add_"))
            .collect();
        assert_eq!(add_named, vec!["add", "add_raw"]);
    }
}
