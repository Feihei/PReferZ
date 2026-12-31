//! 创建类操作：10 个 `add_*` 工具于 2026-12-31 合并为单个 `add` 操作（C1 平铺
//! union：`kind` 必填枚举 + 各 kind 字段各声明一次），`add_item` 转义舱改名
//! `add_raw` 独立保留。
//!
//! - `add` 按 `kind` 路由到各类型创建执行器；共享字段 schema 直接 clone 自
//!   `props::field_specs()`（与 `update` 同源，C2），经 [`apply_update_fields`]
//!   在临时场景预演后随创建一条 `AddItem` undo 提交。
//! - 与所选 `kind` 无关的字段一律报错（旧行为是静默忽略）；旧创建端别名
//!   `stroke` / `width` / `height` 与 shape 别名 `rect` / `circle` 已移除，
//!   统一用 `color` / `w` / `h` 与 `rectangle` / `ellipse` / `diamond`。
//! - 点列类（line / polygon / elbow / freedraw）接收**画布坐标**点列，统一归一化为
//!   AABB 局部坐标（`transform.pos` = AABB 左上角、`base_size` = AABB 宽高，同 GUI
//!   `drag.rs` 约定）。
//! - 先完成全部参数校验再 `AddItem`（单条 undo）；失败不改文档。
//! - `add_raw` 是任意 `ItemKind` 的转义舱（Frame 的唯一创建入口），参数 `item`。

use std::path::Path;

use serde_json::{json, Value};

use crate::rpc::RpcError;

use super::{parse_enum_value, req_enum, OpSpec, OpsHost};
use crate::commands::{AddItem, AddItems};
use crate::item::{ChartType, Item, ItemKind};
use crate::props;
use crate::rpc::protocol::{opt_f32, opt_str, req_f32, req_str};
use crate::scene::Scene;
use crate::shape::{ArrowHeadStyle, CurveType, FontFamily, ShapeType, Sloppiness, StrokeStyle};

/// `add` 的 `kind` 枚举。
#[derive(Clone, Copy, PartialEq, Eq)]
enum CreateKind {
    Shape,
    Text,
    Chart,
    Image,
    Line,
    Polygon,
    Elbow,
    Freedraw,
    Mermaid,
}

const CREATE_KINDS: &[(&str, CreateKind)] = &[
    ("shape", CreateKind::Shape),
    ("text", CreateKind::Text),
    ("chart", CreateKind::Chart),
    ("image", CreateKind::Image),
    ("line", CreateKind::Line),
    ("polygon", CreateKind::Polygon),
    ("elbow", CreateKind::Elbow),
    ("freedraw", CreateKind::Freedraw),
    ("mermaid", CreateKind::Mermaid),
];

impl CreateKind {
    fn name(self) -> &'static str {
        CREATE_KINDS
            .iter()
            .find(|(_, k)| *k == self)
            .map(|(n, _)| *n)
            .unwrap_or("?")
    }

    /// 该 kind 允许出现的字段（`kind` 自身由调用方跳过）。
    fn allowed_fields(self) -> &'static [&'static str] {
        match self {
            CreateKind::Shape => SHAPE_FIELDS,
            CreateKind::Text => TEXT_FIELDS,
            CreateKind::Chart => CHART_FIELDS,
            CreateKind::Image => IMAGE_FIELDS,
            CreateKind::Line => LINE_FIELDS,
            CreateKind::Polygon => POLYGON_FIELDS,
            CreateKind::Elbow => ELBOW_FIELDS,
            CreateKind::Freedraw => FREEDRAW_FIELDS,
            CreateKind::Mermaid => MERMAID_FIELDS,
        }
    }
}

/// C2：各创建 op 复用 `update` 字段表的共享字段白名单（`props::field_specs` 中的名字）。
const SHAPE_UPDATE_FIELDS: &[&str] = &[
    "link",
    "color",
    "dash",
    "fill_style",
    "sloppiness",
    "roundness",
];
const TEXT_UPDATE_FIELDS: &[&str] = &["link", "background", "font_family", "align_h", "align_v"];
const LINE_UPDATE_FIELDS: &[&str] = &[
    "link",
    "color",
    "dash",
    "fill_style",
    "sloppiness",
    "label",
    "start_binding",
    "end_binding",
];
const POLYGON_UPDATE_FIELDS: &[&str] =
    &["link", "color", "dash", "fill_style", "sloppiness", "label"];
const ELBOW_UPDATE_FIELDS: &[&str] = &[
    "link",
    "color",
    "dash",
    "sloppiness",
    "label",
    "start_binding",
    "end_binding",
];
const FREEDRAW_UPDATE_FIELDS: &[&str] = &["link"];
const CHART_UPDATE_FIELDS: &[&str] = &["link", "color", "stroke_width", "sloppiness"];
const IMAGE_UPDATE_FIELDS: &[&str] = &["link", "opacity", "grayscale", "crop"];

/// 每个 kind 的全部可接受字段（kind 专属字段 + 共享字段 + 本地解析字段）。
const SHAPE_FIELDS: &[&str] = &[
    "shape",
    "x",
    "y",
    "w",
    "h",
    "color",
    "stroke_width",
    "fill",
    "link",
    "dash",
    "fill_style",
    "sloppiness",
    "roundness",
];
const TEXT_FIELDS: &[&str] = &[
    "text",
    "x",
    "y",
    "font_size",
    "color",
    "link",
    "background",
    "font_family",
    "align_h",
    "align_v",
];
const CHART_FIELDS: &[&str] = &[
    "data",
    "labels",
    "values",
    "chart_type",
    "x",
    "y",
    "link",
    "color",
    "stroke_width",
    "sloppiness",
];
const IMAGE_FIELDS: &[&str] = &[
    "path",
    "x",
    "y",
    "w",
    "h",
    "link",
    "opacity",
    "grayscale",
    "crop",
];
const LINE_FIELDS: &[&str] = &[
    "points",
    "closed",
    "curve_type",
    "start_arrow",
    "end_arrow",
    "color",
    "stroke_width",
    "fill",
    "link",
    "dash",
    "fill_style",
    "sloppiness",
    "label",
    "start_binding",
    "end_binding",
];
const POLYGON_FIELDS: &[&str] = &[
    "points",
    "curve_type",
    "color",
    "stroke_width",
    "fill",
    "link",
    "dash",
    "fill_style",
    "sloppiness",
    "label",
];
const ELBOW_FIELDS: &[&str] = &[
    "points",
    "start_arrow",
    "end_arrow",
    "color",
    "stroke_width",
    "roundness",
    "link",
    "dash",
    "sloppiness",
    "label",
    "start_binding",
    "end_binding",
];
const FREEDRAW_FIELDS: &[&str] = &["points", "pressures", "stroke_width", "color", "link"];
const MERMAID_FIELDS: &[&str] = &["mermaid", "x", "y", "color", "stroke_width"];

/// `add` 的 schema 从 `props::field_specs()` 复用（clone）的字段名。
const ADD_SHARED_FIELDS: &[&str] = &[
    "link",
    "x",
    "y",
    "crop",
    "color",
    "stroke_width",
    "dash",
    "fill",
    "fill_style",
    "sloppiness",
    "chart_type",
    "labels",
    "values",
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
    "label",
    "start_binding",
    "end_binding",
];

pub(super) fn specs() -> Vec<OpSpec> {
    vec![add_op(), add_raw_op()]
}

fn add_op() -> OpSpec {
    OpSpec {
        name: "add",
        description: "Create an item; 'kind' selects the type and which fields apply. \
Kinds: shape (shape + w + h, optional x/y, fill, roundness on rectangle); \
text (text, optional x/y, font_size, background, font_family, align_h/v); \
line (points >=2; closed needs >=3 and allows fill; optional curve_type, start_arrow, end_arrow); \
polygon (points >=3; optional curve_type, fill); \
elbow (points exactly 2; end_arrow defaults to arrow; optional roundness); \
freedraw (points >=2; optional pressures); \
chart (data TSV/CSV or labels+values; optional chart_type, x/y); \
image (path; optional x/y, w/h); \
mermaid (mermaid DSL; optional x/y). \
Shared fields apply per kind: color, stroke_width, fill, dash, fill_style, sloppiness, link, \
label, start_binding, end_binding. Fields not applicable to the chosen kind are rejected. \
One undo step. Returns the new item id (image also sizes; chart points; mermaid ids).",
        input_schema: add_schema(),
        read_only: false,
        destructive: false,
        execute: |host, req| add_run(host, req).map_err(RpcError::from),
    }
}

/// `add` 的平铺 union schema：kind 专属字段 + 共享字段各声明一次。
fn add_schema() -> Value {
    let mut properties = serde_json::Map::new();
    properties.insert(
        "kind".to_string(),
        json!({
            "type": "string",
            "enum": CREATE_KINDS.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
            "description": "Item kind to create; selects which other fields apply"
        }),
    );
    properties.insert(
        "shape".to_string(),
        json!({
            "type": "string",
            "enum": ["rectangle", "ellipse", "diamond"],
            "description": "Shape kind (kind=shape)"
        }),
    );
    properties.insert(
        "w".to_string(),
        json!({
            "type": "number",
            "description": "Width in canvas px: required >0 for shape; optional for image (default original; giving only one of w/h keeps aspect)"
        }),
    );
    properties.insert(
        "h".to_string(),
        json!({
            "type": "number",
            "description": "Height in canvas px: required >0 for shape; same rule as w for image"
        }),
    );
    properties.insert(
        "points".to_string(),
        json!({
            "type": "array",
            "items": {
                "type": "array",
                "items": {"type": "number"},
                "minItems": 2,
                "maxItems": 2
            },
            "minItems": 2,
            "description": "Canvas [x, y] points: line >=2 (closed needs >=3), polygon >=3, elbow exactly 2, freedraw >=2"
        }),
    );
    properties.insert(
        "pressures".to_string(),
        json!({
            "type": "array",
            "items": {"type": "number", "exclusiveMinimum": 0, "maximum": 1},
            "description": "Freedraw per-point width multiplier in (0, 1], same length as points; omitted = all 1.0"
        }),
    );
    properties.insert(
        "data".to_string(),
        json!({
            "type": "string",
            "description": "Chart two-column TSV/CSV text: label<TAB>value per line (alternative to labels+values)"
        }),
    );
    properties.insert(
        "path".to_string(),
        json!({
            "type": "string",
            "description": "Image file path (absolute; png/jpg/gif/webp/bmp)"
        }),
    );
    properties.insert(
        "mermaid".to_string(),
        json!({
            "type": "string",
            "description": "Mermaid flowchart DSL (flowchart/graph): TD/TB/BT/LR/RL; node shapes [] () {} (( )) approximated as rectangle/ellipse/diamond; edges --> --- -.-> -.- ==> === <--> with labels via -->|text| or -- text -->; & branching; <br>; no subgraph/style/classDef. e.g. \"flowchart TD\\n a[Start] -->|yes| b{Check?}\""
        }),
    );
    for spec in props::field_specs() {
        if ADD_SHARED_FIELDS.contains(&spec.name) {
            properties.insert(spec.name.to_string(), spec.schema.clone());
        }
    }
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["kind"],
        "properties": Value::Object(properties),
    })
}

fn add_raw_op() -> OpSpec {
    OpSpec {
        name: "add_raw",
        description: "Escape hatch: create an arbitrary item from a raw ItemKind JSON object \
(same shape as stored inside .prz files; the only way to create a Frame). \
Prefer add(kind=...) when it fits.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "item": {
                    "type": "object",
                    "description": "ItemKind JSON, e.g. {\"Frame\": {\"base_size\": [800.0, 600.0], \"number\": 1}}"
                },
                "x": {"type": "number", "description": "Top-left x, default 0"},
                "y": {"type": "number", "description": "Top-left y, default 0"}
            },
            "required": ["item"]
        }),
        read_only: false,
        destructive: false,
        execute: |host, req| add_raw_run(host, req).map_err(RpcError::from),
    }
}

/// 拒绝与所选 kind 无关的字段（含旧别名），错误从简且确定性排序。
fn check_kind_fields(kind: CreateKind, req: &Value) -> Result<(), String> {
    let Some(obj) = req.as_object() else {
        return Ok(());
    };
    let allowed = kind.allowed_fields();
    let mut unknown: Vec<&str> = obj
        .keys()
        .map(String::as_str)
        .filter(|k| !matches!(*k, "cmd" | "req_id" | "kind") && !allowed.contains(k))
        .collect();
    if unknown.is_empty() {
        return Ok(());
    }
    unknown.sort_unstable();
    let msgs: Vec<String> = unknown
        .iter()
        .map(|field| {
            let hint = match *field {
                "stroke" => " (use 'color' instead)",
                "width" => " (use 'w' instead)",
                "height" => " (use 'h' instead)",
                _ => "",
            };
            format!(
                "field '{field}' is not supported for kind '{}'{hint}",
                kind.name()
            )
        })
        .collect();
    Err(msgs.join("; "))
}

/// `add` 的唯一入口：解析 `kind` → 校验字段集合 → 路由到各类型创建执行器。
fn add_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let kind = req_enum(req, "kind", CREATE_KINDS)?;
    check_kind_fields(kind, req)?;
    match kind {
        CreateKind::Shape => add_shape_run(host, req),
        CreateKind::Text => add_text_run(host, req),
        CreateKind::Chart => add_chart_run(host, req),
        CreateKind::Image => add_image_run(host, req),
        CreateKind::Line => add_line_run(host, req),
        CreateKind::Polygon => add_polygon_run(host, req),
        CreateKind::Elbow => add_elbow_run(host, req),
        CreateKind::Freedraw => add_freedraw_run(host, req),
        CreateKind::Mermaid => add_mermaid_run(host, req),
    }
}

/// C2 核心：把白名单内出现的字段交给 `PropPatch::parse` + `props::plan` 在临时 `Scene`
/// 上预演，回读新 item 的最终快照；真实场景仍只 push 一条 `AddItem`，一条 undo 撤回全部。
/// 白名单字段未出现时直接返回原 item（不克隆场景），保证不传新参数时行为逐字节不变。
fn apply_update_fields(
    scene: &Scene,
    item: Item,
    req: &Value,
    allowed: &[&str],
) -> Result<Item, String> {
    let mut map = serde_json::Map::new();
    for &name in allowed {
        if let Some(v) = req.get(name) {
            map.insert(name.to_string(), v.clone());
        }
    }
    if map.is_empty() {
        return Ok(item);
    }
    let patch = props::PropPatch::parse(&Value::Object(map))?;
    let id = item.id;
    let z = item.z;
    let mut tmp = scene.clone();
    tmp.add_item(item);
    let plan = props::plan(&tmp, &[id], &patch)?;
    for mut cmd in plan.into_commands() {
        cmd.redo(&mut tmp);
    }
    let mut final_item = tmp
        .get_item(&id)
        .cloned()
        .ok_or_else(|| "staged item missing after applying shared fields".to_string())?;
    final_item.z = z;
    Ok(final_item)
}

// ─────────────────────────── 迁移的旧创建命令 ───────────────────────────

fn add_shape_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let shape = match req_str(req, "shape")?.to_ascii_lowercase().as_str() {
        "rectangle" => ShapeType::Rectangle,
        "ellipse" => ShapeType::Ellipse,
        "diamond" => ShapeType::Diamond,
        other => {
            return Err(format!(
                "unknown shape '{other}' (supported: rectangle, ellipse, diamond)"
            ))
        }
    };
    let x = opt_f32(req, "x", 0.0)?;
    let y = opt_f32(req, "y", 0.0)?;
    let w = req_f32(req, "w")?;
    let h = req_f32(req, "h")?;
    if w <= 0.0 || h <= 0.0 || !w.is_finite() || !h.is_finite() {
        return Err("w/h must be positive finite numbers".to_string());
    }

    let mut stroke = StrokeStyle::default();
    if let Some(v) = req.get("color") {
        if !v.is_null() {
            stroke.color = props::parse_color(v)?;
        }
    }
    let stroke_width = opt_f32(req, "stroke_width", stroke.width)?;
    if stroke_width > 0.0 && stroke_width.is_finite() {
        stroke.width = stroke_width;
    } else {
        return Err("stroke_width must be a positive finite number".to_string());
    }
    let fill = parse_optional_color(req, "fill")?;

    let mut item = Item::new_shape(shape, (w, h), x, y, stroke, fill);
    // 显式给了填充色就解除"跟随描边色"，否则改描边会偷偷改填充。
    if fill.is_some() {
        if let ItemKind::Shape {
            fill_follow_stroke, ..
        } = &mut item.kind
        {
            *fill_follow_stroke = false;
        }
    }
    let final_item = {
        let scene = &host.session().scene;
        apply_update_fields(scene, item, req, SHAPE_UPDATE_FIELDS)?
    };
    let id = final_item.id;
    host.session().push(Box::new(AddItem::new(final_item)));
    Ok(json!({ "id": id.to_string() }))
}

fn add_text_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let text = req_str(req, "text")?.to_string();
    let x = opt_f32(req, "x", 0.0)?;
    let y = opt_f32(req, "y", 0.0)?;
    let font_size = opt_f32(req, "font_size", 20.0)?;
    if font_size <= 0.0 {
        return Err("font_size must be positive".to_string());
    }
    let color = match req.get("color") {
        Some(v) => props::parse_color(v)?,
        None => [30, 30, 30, 255],
    };
    let item = Item::new_text(text, x, y, font_size, color);
    let final_item = {
        let scene = &host.session().scene;
        apply_update_fields(scene, item, req, TEXT_UPDATE_FIELDS)?
    };
    let id = final_item.id;
    host.session().push(Box::new(AddItem::new(final_item)));
    Ok(json!({ "id": id.to_string() }))
}

/// 通用转义舱：直接传 `item`（ItemKind 的 JSON 形态，与 `.prz` 内 kind blob 同源）
/// 创建任意类型元素，可选 `x`/`y` 指定位置。
fn add_raw_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let kind_value = req
        .get("item")
        .ok_or("missing 'item' object (ItemKind JSON, same shape as in .prz files)")?
        .clone();
    let kind: ItemKind =
        serde_json::from_value(kind_value).map_err(|e| format!("invalid ItemKind: {e}"))?;
    let x = opt_f32(req, "x", 0.0)?;
    let y = opt_f32(req, "y", 0.0)?;
    let item = Item {
        id: crate::item::ItemId::new_v4(),
        kind,
        transform: crate::transform::Transform::new(x, y, 1.0, 1.0),
        z: 0,
        group_id: None,
        link: None,
    };
    let id = item.id;
    host.session().push(Box::new(AddItem::new(item)));
    Ok(json!({ "id": id.to_string() }))
}

/// mermaid 流程图 → 分层布局元素批（节点+绑定文字+Elbow 连接器），
/// 整批一条 `AddItems` undo。锚点：`x`/`y`（缺省 0,0）为生成内容包围盒左上角。
fn add_mermaid_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let src = req_str(req, "mermaid")?;
    let fc = crate::mermaid::parse_mermaid_flowchart(src)?;
    let layout = crate::mermaid::layout_flowchart(&fc);
    // 布局包围盒左上角 → 把锚点平移进去
    let (mut bx0, mut by0) = (f32::MAX, f32::MAX);
    for ln in &layout {
        bx0 = bx0.min(ln.x);
        by0 = by0.min(ln.y);
    }
    let x = opt_f32(req, "x", 0.0)?;
    let y = opt_f32(req, "y", 0.0)?;
    let mut stroke = StrokeStyle::default();
    if let Some(v) = req.get("color") {
        if !v.is_null() {
            stroke.color = props::parse_color(v)?;
        }
    }
    if let Some(w) = req.get("stroke_width") {
        if !w.is_null() {
            let width = w
                .as_f64()
                .map(|n| n as f32)
                .ok_or("'stroke_width' must be a number")?;
            if width <= 0.0 || !width.is_finite() {
                return Err("stroke_width must be a positive finite number".to_string());
            }
            stroke.width = width;
        }
    }
    let style = crate::mermaid::FlowchartStyle {
        stroke,
        sloppiness: Sloppiness::Artist,
        font_family: FontFamily::Handwriting,
        label_font_size: 18.0,
    };
    let built = crate::mermaid::build_flowchart_items(&fc, &layout, (x - bx0, y - by0), &style);
    let nodes = fc.nodes.len();
    let edges = fc.edges.len();
    let ids: Vec<String> = built.items.iter().map(|it| it.id.to_string()).collect();
    host.session().push(Box::new(AddItems::new(built.items)));
    Ok(json!({ "nodes": nodes, "edges": edges, "ids": ids }))
}

/// 两列数据 → 单系列图表（柱状/折线）。数据源二选一：
/// `data`（TSV/CSV 文本，与 GUI 剪贴板路径同一解析器）或 `labels`+`values` 数组。
fn add_chart_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let (labels, values) = match req.get("data") {
        Some(Value::Null) | None => {
            let labels = req
                .get("labels")
                .and_then(Value::as_array)
                .ok_or("missing 'data' string or 'labels' array")?
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_string)
                        .ok_or_else(|| "every entry of 'labels' must be a string".to_string())
                })
                .collect::<Result<Vec<String>, String>>()?;
            let values = req
                .get("values")
                .and_then(Value::as_array)
                .ok_or("missing 'data' string or 'labels'/'values' arrays")?
                .iter()
                .map(|v| {
                    v.as_f64()
                        .map(|n| n as f32)
                        .ok_or_else(|| "every entry of 'values' must be a number".to_string())
                })
                .collect::<Result<Vec<f32>, String>>()?;
            (labels, values)
        }
        Some(text) => crate::parse_two_column_data(text.as_str().ok_or("'data' must be a string")?)
            .ok_or_else(|| "could not parse 'data' as two-column TSV/CSV".to_string())?,
    };
    if labels.is_empty() {
        return Err("chart needs at least one data point".to_string());
    }
    if labels.len() != values.len() {
        return Err(format!(
            "labels ({}) and values ({}) lengths differ",
            labels.len(),
            values.len()
        ));
    }
    if values.iter().any(|v| !v.is_finite()) {
        return Err("values must be finite numbers".to_string());
    }
    let chart_type = match opt_str(req, "chart_type").unwrap_or("bar") {
        "bar" => ChartType::Bar,
        "line" => ChartType::Line,
        other => {
            return Err(format!(
                "unknown chart_type '{other}' (supported: bar, line)"
            ))
        }
    };
    let x = opt_f32(req, "x", 0.0)?;
    let y = opt_f32(req, "y", 0.0)?;
    let points = labels.len();
    let item = Item::new_chart(chart_type, labels, values, x, y);
    let final_item = {
        let scene = &host.session().scene;
        apply_update_fields(scene, item, req, CHART_UPDATE_FIELDS)?
    };
    let id = final_item.id;
    host.session().push(Box::new(AddItem::new(final_item)));
    Ok(json!({ "id": id.to_string(), "points": points }))
}

/// add_image：从文件路径导入图片为 `Pixmap` 项。解码由宿主
/// [`OpsHost::load_image`] 同步完成；item 创建走 AddItem undo 通道。
fn add_image_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let path = req_str(req, "path")?;
    let img = host.load_image(Path::new(path))?;
    let (ow, oh) = (img.width as f32, img.height as f32);
    if !(ow > 0.0 && oh > 0.0) {
        return Err("decoded image has invalid dimensions".to_string());
    }
    // w/h 缺省语义：都缺 = 原始尺寸；只给其一 = 按宽高比推另一维。
    let w_req = super::opt_number(req, "w")?;
    let h_req = super::opt_number(req, "h")?;
    let (w, h) = match (w_req, h_req) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w * oh / ow),
        (None, Some(h)) => (h * ow / oh, h),
        (None, None) => (ow, oh),
    };
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return Err("w/h must be finite positive numbers".to_string());
    }
    let x = opt_f32(req, "x", 0.0)?;
    let y = opt_f32(req, "y", 0.0)?;
    let item = Item::new_pixmap(
        img.texture_id,
        img.filename,
        (img.width, img.height),
        x,
        y,
        w / ow,
        h / oh,
    );
    let final_item = {
        let scene = &host.session().scene;
        apply_update_fields(scene, item, req, IMAGE_UPDATE_FIELDS)?
    };
    let id = final_item.id;
    host.session().push(Box::new(AddItem::new(final_item)));
    Ok(json!({
        "id": id.to_string(),
        "width": img.width,
        "height": img.height,
        "w": w,
        "h": h,
    }))
}

// ─────────────────────────── C1 新增创建命令 ───────────────────────────

const ARROW_OPTS: &[(&str, ArrowHeadStyle)] = &[
    ("arrow", ArrowHeadStyle::Arrow),
    ("triangle", ArrowHeadStyle::Triangle),
    ("triangle_outline", ArrowHeadStyle::TriangleOutline),
    ("dot", ArrowHeadStyle::Dot),
];

/// 点列归一化结果：局部坐标（AABB 左上角为原点）+ AABB 尺寸与位置。
struct Normalized {
    local: Vec<(f32, f32)>,
    base_size: (f32, f32),
    x: f32,
    y: f32,
}

/// 解析 `points`：必填的 `[x, y]` 有限数字对数组。
fn parse_points(req: &Value) -> Result<Vec<(f32, f32)>, String> {
    let arr = req
        .get("points")
        .ok_or_else(|| "missing 'points'".to_string())?
        .as_array()
        .ok_or_else(|| "field 'points' must be an array of [x, y] pairs".to_string())?;
    let mut pts = Vec::with_capacity(arr.len());
    for v in arr {
        let pair = v
            .as_array()
            .filter(|p| p.len() == 2)
            .ok_or_else(|| "every entry of 'points' must be an array of 2 numbers".to_string())?;
        let x = pair[0]
            .as_f64()
            .ok_or_else(|| "every entry of 'points' must be an array of 2 numbers".to_string())?
            as f32;
        let y = pair[1]
            .as_f64()
            .ok_or_else(|| "every entry of 'points' must be an array of 2 numbers".to_string())?
            as f32;
        if !x.is_finite() || !y.is_finite() {
            return Err("'points' must contain finite numbers".to_string());
        }
        pts.push((x, y));
    }
    Ok(pts)
}

/// 全点重合 → 报错（零面积图形无意义，且会让包围盒退化）。
fn ensure_not_all_identical(points: &[(f32, f32)]) -> Result<(), String> {
    let first = points[0];
    if points.iter().all(|&p| p == first) {
        return Err("'points' must not all be identical".to_string());
    }
    Ok(())
}

/// 画布点列 → AABB 局部坐标（同 GUI `drag.rs`：`transform.pos` = AABB 左上角）。
fn normalize_points(points: &[(f32, f32)]) -> Normalized {
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &(x, y) in points {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    Normalized {
        local: points
            .iter()
            .map(|&(x, y)| (x - min_x, y - min_y))
            .collect(),
        base_size: (max_x - min_x, max_y - min_y),
        x: min_x,
        y: min_y,
    }
}

fn parse_optional_color(req: &Value, key: &str) -> Result<Option<[u8; 4]>, String> {
    match req.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => props::parse_color(v).map(Some),
    }
}

/// 描边样式：`color` + `stroke_width`（>0 有限数，默认 4.0）。
fn parse_stroke(req: &Value) -> Result<StrokeStyle, String> {
    let mut stroke = StrokeStyle::default();
    if let Some(v) = req.get("color") {
        if !v.is_null() {
            stroke.color = props::parse_color(v)?;
        }
    }
    let width = opt_f32(req, "stroke_width", stroke.width)?;
    if width > 0.0 && width.is_finite() {
        stroke.width = width;
    } else {
        return Err("stroke_width must be a positive finite number".to_string());
    }
    Ok(stroke)
}

fn parse_curve_type(req: &Value) -> Result<CurveType, String> {
    match req.get("curve_type") {
        None | Some(Value::Null) => Ok(CurveType::Straight),
        Some(v) => parse_enum_value(
            v,
            "curve_type",
            &[
                ("straight", CurveType::Straight),
                ("curved", CurveType::Curved),
            ],
        ),
    }
}

fn parse_arrow(
    req: &Value,
    key: &str,
    default: Option<ArrowHeadStyle>,
) -> Result<Option<ArrowHeadStyle>, String> {
    match req.get(key) {
        None => Ok(default),
        Some(Value::Null) => Ok(None),
        Some(v) => parse_enum_value(v, key, ARROW_OPTS).map(Some),
    }
}

fn parse_roundness(req: &Value) -> Result<f32, String> {
    match req.get("roundness") {
        None | Some(Value::Null) => Ok(0.0),
        Some(v) => {
            let r = v
                .as_f64()
                .map(|n| n as f32)
                .ok_or_else(|| "field 'roundness' must be a number".to_string())?;
            if !r.is_finite() || !(0.0..=1.0).contains(&r) {
                return Err("roundness must be between 0 and 1".to_string());
            }
            Ok(r)
        }
    }
}

fn add_line_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let points = parse_points(req)?;
    if points.len() < 2 {
        return Err(format!(
            "'points' needs at least 2 points (got {})",
            points.len()
        ));
    }
    let closed = match req.get("closed") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err("field 'closed' must be a boolean".to_string()),
    };
    if closed && points.len() < 3 {
        return Err(format!(
            "a closed line needs at least 3 points (got {})",
            points.len()
        ));
    }
    ensure_not_all_identical(&points)?;
    let curve_type = parse_curve_type(req)?;
    let start_arrow = parse_arrow(req, "start_arrow", None)?;
    let end_arrow = parse_arrow(req, "end_arrow", None)?;
    let stroke = parse_stroke(req)?;
    let fill = parse_optional_color(req, "fill")?;
    if fill.is_some() && !closed {
        return Err("'fill' requires a closed line (set 'closed': true)".to_string());
    }
    let norm = normalize_points(&points);
    let mut item = Item::new_polyline(
        norm.local,
        norm.base_size,
        start_arrow,
        end_arrow,
        closed,
        norm.x,
        norm.y,
        stroke,
    );
    if let ItemKind::Shape {
        curve_type: ct,
        fill: item_fill,
        fill_follow_stroke,
        ..
    } = &mut item.kind
    {
        *ct = curve_type;
        if let Some(c) = fill {
            *item_fill = Some(c);
            *fill_follow_stroke = false;
        }
    }
    let final_item = {
        let scene = &host.session().scene;
        apply_update_fields(scene, item, req, LINE_UPDATE_FIELDS)?
    };
    let id = final_item.id;
    host.session().push(Box::new(AddItem::new(final_item)));
    Ok(json!({ "id": id.to_string() }))
}

fn add_polygon_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let points = parse_points(req)?;
    if points.len() < 3 {
        return Err(format!(
            "a polygon needs at least 3 points (got {})",
            points.len()
        ));
    }
    ensure_not_all_identical(&points)?;
    let curve_type = parse_curve_type(req)?;
    let stroke = parse_stroke(req)?;
    let fill = parse_optional_color(req, "fill")?;
    let norm = normalize_points(&points);
    let mut item = Item::new_polyline(
        norm.local,
        norm.base_size,
        None,
        None,
        true,
        norm.x,
        norm.y,
        stroke,
    );
    if let ItemKind::Shape {
        curve_type: ct,
        fill: item_fill,
        fill_follow_stroke,
        ..
    } = &mut item.kind
    {
        *ct = curve_type;
        if let Some(c) = fill {
            *item_fill = Some(c);
            *fill_follow_stroke = false;
        }
    }
    let final_item = {
        let scene = &host.session().scene;
        apply_update_fields(scene, item, req, POLYGON_UPDATE_FIELDS)?
    };
    let id = final_item.id;
    host.session().push(Box::new(AddItem::new(final_item)));
    Ok(json!({ "id": id.to_string() }))
}

fn add_elbow_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let points = parse_points(req)?;
    if points.len() != 2 {
        return Err(format!(
            "'elbow' needs exactly 2 points (got {})",
            points.len()
        ));
    }
    ensure_not_all_identical(&points)?;
    let start_arrow = parse_arrow(req, "start_arrow", None)?;
    let end_arrow = parse_arrow(req, "end_arrow", Some(ArrowHeadStyle::Arrow))?;
    let stroke = parse_stroke(req)?;
    let roundness = parse_roundness(req)?;
    let norm = normalize_points(&points);
    let mut item = Item::new_elbow(
        norm.local,
        norm.base_size,
        start_arrow,
        end_arrow,
        norm.x,
        norm.y,
        stroke,
    );
    if let ItemKind::Shape { roundness: r, .. } = &mut item.kind {
        *r = roundness;
    }
    let final_item = {
        let scene = &host.session().scene;
        apply_update_fields(scene, item, req, ELBOW_UPDATE_FIELDS)?
    };
    let id = final_item.id;
    host.session().push(Box::new(AddItem::new(final_item)));
    Ok(json!({ "id": id.to_string() }))
}

fn add_freedraw_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let points = parse_points(req)?;
    if points.len() < 2 {
        return Err(format!(
            "'points' needs at least 2 points (got {})",
            points.len()
        ));
    }
    ensure_not_all_identical(&points)?;
    let pressures = match req.get("pressures") {
        None | Some(Value::Null) => vec![1.0; points.len()],
        Some(v) => {
            let arr = v
                .as_array()
                .ok_or_else(|| "field 'pressures' must be an array of numbers".to_string())?;
            if arr.len() != points.len() {
                return Err(format!(
                    "'pressures' length ({}) must match 'points' length ({})",
                    arr.len(),
                    points.len()
                ));
            }
            let mut out = Vec::with_capacity(arr.len());
            for e in arr {
                let p = e
                    .as_f64()
                    .map(|n| n as f32)
                    .ok_or_else(|| "'pressures' entries must be numbers in (0, 1]".to_string())?;
                if !p.is_finite() || p <= 0.0 || p > 1.0 {
                    return Err("'pressures' entries must be numbers in (0, 1]".to_string());
                }
                out.push(p);
            }
            out
        }
    };
    let stroke_width = match req.get("stroke_width") {
        None | Some(Value::Null) => StrokeStyle::default().width,
        Some(v) => {
            let w = v
                .as_f64()
                .map(|n| n as f32)
                .ok_or_else(|| "field 'stroke_width' must be a number".to_string())?;
            if w <= 0.0 || !w.is_finite() {
                return Err("stroke_width must be a positive finite number".to_string());
            }
            w
        }
    };
    let color = match req.get("color") {
        None | Some(Value::Null) => StrokeStyle::default().color,
        Some(v) => props::parse_color(v)?,
    };
    let item = Item::new_freedraw(&points, &pressures, stroke_width, color);
    let final_item = {
        let scene = &host.session().scene;
        apply_update_fields(scene, item, req, FREEDRAW_UPDATE_FIELDS)?
    };
    let id = final_item.id;
    host.session().push(Box::new(AddItem::new(final_item)));
    Ok(json!({ "id": id.to_string() }))
}
