//! MCP 工具表：19 个工具的 schema（`tools/list` 返回值）。
//!
//! 设计约定：
//! - 表按名称**字典序排列**（2026-07-28 spec 要求工具列表确定性排序），新增工具
//!   必须插到正确位置。
//! - 工具与 JSONL 命令一一对应：`tools/call` 把 `name` 当 `cmd`、`arguments`
//!   当请求体直接转投 [`crate::rpc::dispatch`]，两套入口共享同一套语义与
//!   undo 通道，不另写映射层。
//! - 工具集刻意精简（D 决策，见 `.agents/CHANGELOG.md` 对应条目）：
//!   `select` 传空数组 = 全不选；全选 = `list` 拿 ids 再 `select`；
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

/// 工具表（字典序，勿打乱）。`json!` 非_const，静态构建走 `LazyLock`。
static TOOLS: LazyLock<Vec<ToolDef>> = LazyLock::new(|| {
    vec![
        ToolDef {
            name: "add_chart",
            description: "Create a single-series bar or line chart from two-column data. \
Provide EITHER 'data' (TSV/CSV text: label<TAB>value per line, same parser as GUI \
clipboard paste) OR 'labels' + 'values' arrays. The chart is placed with its \
top-left corner at (x, y).",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "data": {
                        "type": "string",
                        "description": "Two-column TSV/CSV text: label<TAB>value per line"
                    },
                    "labels": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Category labels (alternative to 'data')"
                    },
                    "values": {
                        "type": "array",
                        "items": {"type": "number"},
                        "description": "Numeric values, same length as 'labels'"
                    },
                    "chart_type": {
                        "type": "string",
                        "enum": ["bar", "line"],
                        "description": "Chart kind, default bar"
                    },
                    "x": {"type": "number", "description": "Top-left x, default 0"},
                    "y": {"type": "number", "description": "Top-left y, default 0"}
                }
            }),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "add_image",
            description: "Import an image file from disk as a picture item. Decodes the file \
(absolute path), registers the asset so save embeds it into the .prz. One undo \
step. Returns the new item id and sizes (original width/height, displayed w/h).",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Absolute image file path (png/jpg/gif/webp/bmp)"
                    },
                    "x": {"type": "number", "description": "Top-left x, default 0"},
                    "y": {"type": "number", "description": "Top-left y, default 0"},
                    "w": {"type": "number", "description": "Display width in canvas px; default = original; giving only one of w/h keeps the aspect ratio"},
                    "h": {"type": "number", "description": "Display height in canvas px; same default/aspect rule as w"}
                },
                "required": ["path"]
            }),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "add_item",
            description: "Escape hatch: create an arbitrary item from a raw ItemKind JSON object \
(same shape as stored inside .prz files). Prefer add_shape / add_text / add_mermaid \
/ add_chart when they fit.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "kind": {
                        "type": "object",
                        "description": "ItemKind JSON, e.g. {\"Frame\": {\"base_size\": [800.0, 600.0], \"number\": 1}}"
                    },
                    "x": {"type": "number", "description": "Top-left x, default 0"},
                    "y": {"type": "number", "description": "Top-left y, default 0"}
                },
                "required": ["kind"]
            }),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "add_mermaid",
            description: "Create a flowchart on the canvas from a mermaid `flowchart`/`graph` DSL \
snippet. Supported: TD/TB/BT/LR/RL direction, node shapes [] () {} (( )) etc. \
(approximated as rectangle/ellipse/diamond), edges --> --- -.-> -.- ==> === <--> \
with labels (`-->|text|` or `-- text -->`), `&` branching, `<br>` line breaks. \
NOT supported: subgraph/style/classDef and non-flowchart diagram kinds. Nodes get \
an auto layered layout with orthogonal elbow connectors; the whole batch is one \
undo step. Anchor (x, y) is the top-left of the generated bounding box.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "mermaid": {
                        "type": "string",
                        "description": "Mermaid flowchart DSL, e.g. \"flowchart TD\\n a[Start] -->|yes| b{Check?}\""
                    },
                    "x": {"type": "number", "description": "Anchor top-left x, default 0"},
                    "y": {"type": "number", "description": "Anchor top-left y, default 0"},
                    "stroke": {"type": "string", "description": "Stroke/label color for all generated nodes and edges, \"#rrggbb\" or [r,g,b,a]; omitted = app theme default"},
                    "stroke_width": {"type": "number", "description": "Stroke width in canvas px; omitted = app default"}
                },
                "required": ["mermaid"]
            }),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "add_shape",
            description: "Create a basic shape (rectangle / ellipse / diamond) at (x, y) with \
size w×h. Aliases accepted: 'rect' for 'rectangle', 'circle' for 'ellipse', and \
'width'/'height' for 'w'/'h'. One undo step. Returns the new item id.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "shape": {
                        "type": "string",
                        "enum": ["rectangle", "rect", "ellipse", "circle", "diamond"],
                        "description": "Shape kind ('rect' = rectangle, 'circle' = ellipse)"
                    },
                    "x": {"type": "number", "description": "Top-left x, default 0"},
                    "y": {"type": "number", "description": "Top-left y, default 0"},
                    "w": {"type": "number", "description": "Width (alternative: 'width')"},
                    "h": {"type": "number", "description": "Height (alternative: 'height')"},
                    "width": {"type": "number", "description": "Alias of 'w'"},
                    "height": {"type": "number", "description": "Alias of 'h'"},
                    "stroke": {"type": "string", "description": "Stroke color, \"#rrggbb\" or [r,g,b,a]; omitted = app theme default"},
                    "stroke_width": {"type": "number", "description": "Stroke width in canvas px"},
                    "fill": {"type": "string", "description": "Fill color; omit for no fill"}
                },
                "required": ["shape"],
                "anyOf": [
                    {"required": ["w", "h"]},
                    {"required": ["w", "height"]},
                    {"required": ["width", "h"]},
                    {"required": ["width", "height"]}
                ]
            }),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "add_text",
            description: "Create a free text item at (x, y). Returns the new item id.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "text": {"type": "string", "description": "Text content"},
                    "x": {"type": "number", "description": "Top-left x, default 0"},
                    "y": {"type": "number", "description": "Top-left y, default 0"},
                    "font_size": {"type": "number", "description": "Font size, default 20"},
                    "color": {"type": "string", "description": "Color, \"#rrggbb\" or [r,g,b,a]; omitted = app theme default"}
                },
                "required": ["text"]
            }),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "arrange",
            description: "Auto-arrange items (the GUI 'arrange' feature): linear row, grid, or \
optimal MaxRects packing. Whole scene by default (bound texts excluded); pass \
'ids' to arrange a subset. One undo step. Returns the moved count.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "mode": {
                        "type": "string",
                        "enum": ["linear", "grid", "optimal"],
                        "description": "Arrangement strategy, default 'optimal' (space-saving MaxRects packing)"
                    },
                    "spacing": {"type": "number", "description": "Gap between items in canvas px, default 16"},
                    "x": {"type": "number", "description": "Optional anchor x: place the layout's top-left at x (default: keep the selection's current top-left)"},
                    "y": {"type": "number", "description": "Optional anchor y (default: keep the selection's current top-left)"},
                    "ids": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Arrange only these items; omitted = whole scene"
                    }
                },
                "required": []
            }),
            read_only: false,
            destructive: false,
        },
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
                        "description": "Item UUIDs; omit to use the current selection"
                    }
                }
            }),
            read_only: false,
            destructive: true,
        },
        ToolDef {
            name: "list",
            description: "List items, topmost first. Default entries are compact summaries \
(id, kind, position, selected, ...). Use 'ids' to fetch specific items and \
'full' to get the complete item JSON (the same representation stored in .prz \
files) — this replaces a separate get tool.",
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
        },
        ToolDef {
            name: "move",
            description: "Move items by (dx, dy) in canvas coordinates, by id or via the \
current selection. One undo step.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "ids": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Item UUIDs; omit to use the current selection"
                    },
                    "dx": {"type": "number", "description": "Delta x"},
                    "dy": {"type": "number", "description": "Delta y"}
                },
                "required": ["dx", "dy"]
            }),
            read_only: false,
            destructive: false,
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
            name: "open",
            description: "Open a .prz file, replacing the current document.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Path to a .prz file"}
                },
                "required": ["path"]
            }),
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
            name: "save",
            description: "Save the document. Without 'path' saves to the current file (errors \
if never saved); with a different 'path' performs save-as.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Target .prz path for save-as"}
                }
            }),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "screenshot",
            description: "Capture the visible GUI window viewport as a PNG image, returned as \
MCP image content. Use this to visually verify what the canvas actually looks \
like after making changes. Requires a running GUI instance (headless mode has \
no renderer and always errors); the window must not be minimized.",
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
            name: "select",
            description: "Set the selection to the given item ids. An empty array deselects \
everything. To select all items: call list first, then pass its ids.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "ids": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Item UUIDs to select; empty array = deselect all"
                    }
                },
                "required": ["ids"]
            }),
            read_only: false,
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
            description: "Update properties of existing items (link, z-order, grouping, colors, \
shapes, text, pixmap, frame number). Give 'ids' or omit to use the current selection, plus \
at least one field. Fields apply only to compatible kinds (shape/text/freedraw/pixmap/frame); \
if none of the targets support a requested field the call fails. All fields are validated \
before any change; the whole update is one undo step (including color-follow side effects). \
Values already equal to the current state do not create an undo entry (changed:false). \
Returns {updated, changed}. Unsupported in v1: chart styling, pixmap crop/normalize, \
rotate/scale/flip, frame name/size/ratio, connector bindings, new drawing kinds, export.",
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "ids": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Target item UUIDs; omit to use the current selection"
                    },
                    "link": {
                        "anyOf": [{"type": "string"}, {"type": "null"}],
                        "description": "Element link: web URL or local file/folder path; null or blank clears it"
                    },
                    "z_order": {
                        "type": "string",
                        "enum": ["front", "back", "forward", "backward"],
                        "description": "Change stacking order (frames are excluded)"
                    },
                    "group": {
                        "type": "boolean",
                        "description": "true groups all target items (needs >=2); false ungroups them"
                    },
                    "color": {
                        "anyOf": [
                            {"type": "string"},
                            {"type": "array", "items": {"type": "number"}}
                        ],
                        "description": "Shape stroke color / text color / freedraw ink color; \"#rrggbb\" or [r,g,b,a]"
                    },
                    "stroke_width": {
                        "type": "number",
                        "exclusiveMinimum": 0,
                        "description": "Shape stroke width or freedraw base width in canvas px"
                    },
                    "dash": {
                        "type": "string",
                        "enum": ["solid", "dashed", "dotted"],
                        "description": "Shape stroke dash style"
                    },
                    "fill": {
                        "anyOf": [
                            {"type": "string"},
                            {"type": "array", "items": {"type": "number"}},
                            {"type": "null"}
                        ],
                        "description": "Shape fill color (null removes fill; explicit color stops following stroke)"
                    },
                    "fill_style": {
                        "type": "string",
                        "enum": ["solid", "hachure", "crosshatch", "zigzag", "dots"],
                        "description": "Shape fill pattern (requires a fill on the shape or a 'fill' in the same call)"
                    },
                    "sloppiness": {
                        "type": "string",
                        "enum": ["off", "architect", "artist", "cartoonist"],
                        "description": "Shape hand-drawn roughness level"
                    },
                    "roundness": {
                        "type": "number",
                        "minimum": 0,
                        "maximum": 1,
                        "description": "Corner roundness ratio (rectangle or elbow shapes only)"
                    },
                    "closed": {
                        "type": "boolean",
                        "description": "Close/open a polyline"
                    },
                    "curve_type": {
                        "type": "string",
                        "enum": ["straight", "curved"],
                        "description": "Polyline curve mode"
                    },
                    "start_arrow": {
                        "anyOf": [
                            {"type": "string", "enum": ["arrow", "triangle", "triangle_outline", "dot"]},
                            {"type": "null"}
                        ],
                        "description": "Arrowhead style at the start of a polyline or elbow; null removes it"
                    },
                    "end_arrow": {
                        "anyOf": [
                            {"type": "string", "enum": ["arrow", "triangle", "triangle_outline", "dot"]},
                            {"type": "null"}
                        ],
                        "description": "Arrowhead style at the end of a polyline or elbow; null removes it"
                    },
                    "text": {"type": "string", "description": "Replace text item content"},
                    "font_size": {
                        "type": "number",
                        "exclusiveMinimum": 0,
                        "description": "Text font size"
                    },
                    "background": {
                        "anyOf": [
                            {"type": "string"},
                            {"type": "array", "items": {"type": "number"}},
                            {"type": "null"}
                        ],
                        "description": "Text background color (null = transparent)"
                    },
                    "font_family": {
                        "type": "string",
                        "enum": ["normal", "handwriting"],
                        "description": "Text font family"
                    },
                    "align_h": {
                        "type": "string",
                        "enum": ["left", "center", "right"],
                        "description": "Text horizontal alignment (bound texts)"
                    },
                    "align_v": {
                        "type": "string",
                        "enum": ["top", "middle", "bottom"],
                        "description": "Text vertical alignment (bound texts)"
                    },
                    "opacity": {
                        "type": "number",
                        "minimum": 0,
                        "maximum": 1,
                        "description": "Pixmap opacity (1 = opaque)"
                    },
                    "grayscale": {
                        "type": "boolean",
                        "description": "Show pixmap in grayscale"
                    },
                    "number": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Frame number"
                    }
                }
            }),
            read_only: false,
            destructive: false,
        },
    ]
});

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
    fn has_exactly_nineteen_tools() {
        assert_eq!(tools().len(), 19);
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

    /// `add_shape` 的 schema 必须与实现一致：enum 里的每个 shape 名与声明的
    /// `width`/`height` 别名都能被 dispatch 接受（反之不出现未声明的别名）。
    #[test]
    fn add_shape_schema_matches_implementation() {
        let def = tools()
            .iter()
            .find(|t| t.name == "add_shape")
            .expect("add_shape 工具");
        let schema = &def.input_schema;
        let shape_enum = schema["properties"]["shape"]["enum"]
            .as_array()
            .expect("shape enum");
        for value in shape_enum {
            let shape = value.as_str().expect("shape enum item");
            let mut doc = crate::rpc::test_support::TestDoc::new();
            let resp = crate::rpc::dispatch::dispatch(
                &mut doc,
                &json!({"cmd": "add_shape", "shape": shape, "w": 10, "h": 5}),
            );
            assert_eq!(
                resp["ok"], true,
                "schema enum value '{shape}' must be accepted: {resp}"
            );
        }
        assert!(schema["properties"].get("width").is_some());
        assert!(schema["properties"].get("height").is_some());
        let mut doc = crate::rpc::test_support::TestDoc::new();
        let resp = crate::rpc::dispatch::dispatch(
            &mut doc,
            &json!({"cmd": "add_shape", "shape": "circle", "width": 10, "height": 5}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
    }
}
