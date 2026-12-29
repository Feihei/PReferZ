//! 元素属性的共享语义层（L1，egui-free）：字段描述表、解析校验与变更规划。
//!
//! 同一张字段表驱动：
//! - RPC `update` 命令（`rpc/update.rs` 薄适配层）与 MCP `update` 工具 schema（`rpc/tools.rs`）；
//! - GUI 属性栏可复用同一套适用 kind、取值校验与联动规则（描边色 → 跟随填充 / 绑定文字）。
//!
//! 契约见 `.agents/specs/mcp-protocol.md` §6：
//! - 先完整校验（字段名 / 类型 / 范围 / 目标存在）再构造命令，任一错误不改文档；
//! - 字段按 kind 适用：作用于支持它的目标；某字段在所有目标上都不适用则报错；
//! - 多字段 / 多目标按命令类型合计成批量快照，整次调用装入一条 `MultiCommand`
//!   （一条 undo 记录，含 Shape 改色的跟随填充 / 绑定文字联动）；
//! - 值全与现状相同 → 无命令（RPC 返回 `changed: false`）。

use std::collections::HashSet;
use std::sync::LazyLock;

use serde_json::{json, Value};

use crate::commands::{
    ArrowHeads, ChartState, Command, CropItems, EditShapePoints, EditTextContent, FillState,
    FrameGeom, FreedrawStyle, ReorderItems, ReorderRelative, SetArrowHeads, SetChart, SetClosed,
    SetCurveType, SetFrameFollowGlobal, SetFrameName, SetFrameNumber, SetFrameSize,
    SetFreedrawStyle, SetGroup, SetLink, SetPixmapStyle, SetRoundness, SetShapeFill, SetShapeLabel,
    SetSloppiness, SetStrokeStyle, SetTextContainer, SetTextStyle, TransformItem,
};
use crate::item::{sanitize_link, ChartType, CropRect, EndpointBinding, Item, ItemId, ItemKind};
use crate::scene::Scene;
use crate::shape::{
    ArrowHeadStyle, CurveType, DashStyle, FillStyle, FontFamily, PixmapStyle, ShapeType,
    Sloppiness, StrokeStyle, TextAlignH, TextAlignV, TextStyle,
};
use crate::transform::Transform;

/// 解析 RGBA 颜色：`"#rgb"` / `"#rrggbb"` / `"#rrggbbaa"`（# 可省略），
/// 或数组 `[r,g,b]` / `[r,g,b,a]`（0–255）。
pub fn parse_color(v: &Value) -> Result<[u8; 4], String> {
    match v {
        Value::String(s) => parse_hex_color(s.trim_start_matches('#')),
        Value::Array(arr) => {
            let comps: Result<Vec<u8>, String> = arr
                .iter()
                .map(|c| {
                    c.as_f64()
                        .map(|n| n.clamp(0.0, 255.0) as u8)
                        .ok_or_else(|| "color array entries must be numbers".to_string())
                })
                .collect();
            let comps = comps?;
            match comps.len() {
                3 => Ok([comps[0], comps[1], comps[2], 255]),
                4 => Ok([comps[0], comps[1], comps[2], comps[3]]),
                _ => Err("color array must have 3 (rgb) or 4 (rgba) entries".to_string()),
            }
        }
        _ => Err("color must be a hex string or an [r,g,b,a] array".to_string()),
    }
}

fn parse_hex_color(hex: &str) -> Result<[u8; 4], String> {
    let mut chars = hex.chars();
    let nibbles: Vec<u8> = chars
        .by_ref()
        .map(|c| {
            c.to_digit(16)
                .map(|d| d as u8)
                .ok_or_else(|| format!("invalid hex digit '{c}' in color"))
        })
        .collect::<Result<_, _>>()?;
    match nibbles.len() {
        // rgb → 每位置双份
        3 => Ok([nibbles[0] * 17, nibbles[1] * 17, nibbles[2] * 17, 255]),
        6 => Ok([
            (nibbles[0] << 4) | nibbles[1],
            (nibbles[2] << 4) | nibbles[3],
            (nibbles[4] << 4) | nibbles[5],
            255,
        ]),
        8 => Ok([
            (nibbles[0] << 4) | nibbles[1],
            (nibbles[2] << 4) | nibbles[3],
            (nibbles[4] << 4) | nibbles[5],
            (nibbles[6] << 4) | nibbles[7],
        ]),
        n => Err(format!("hex color must be 3/6/8 hex digits, got {n}")),
    }
}

/// 一个可更新字段的对外元数据：字段名 + 在 MCP `update.inputSchema.properties`
/// 中的 JSON Schema 片段（含面向 LLM 的描述）。字段顺序即报错提示顺序。
pub struct FieldSpec {
    pub name: &'static str,
    pub schema: Value,
}

/// 全部可更新字段（单一事实源：解析白名单、报错列表与 MCP schema 都来自这里）。
pub fn field_specs() -> &'static [FieldSpec] {
    static SPECS: LazyLock<Vec<FieldSpec>> = LazyLock::new(|| {
        vec![
            FieldSpec {
                name: "link",
                schema: json!({
                    "anyOf": [{"type": "string"}, {"type": "null"}],
                    "description": "Element link: web URL or local file/folder path; null or blank clears it"
                }),
            },
            FieldSpec {
                name: "z_order",
                schema: json!({
                    "type": "string",
                    "enum": ["front", "back", "forward", "backward"],
                    "description": "Change stacking order (frames are excluded)"
                }),
            },
            FieldSpec {
                name: "group",
                schema: json!({
                    "type": "boolean",
                    "description": "true groups all target items (needs >=2); false ungroups them"
                }),
            },
            FieldSpec {
                name: "x",
                schema: json!({
                    "type": "number",
                    "description": "Canvas X of the unrotated bounding box top-left corner (rotation does not change it; bound text follows its container and is excluded)"
                }),
            },
            FieldSpec {
                name: "y",
                schema: json!({
                    "type": "number",
                    "description": "Canvas Y of the unrotated bounding box top-left corner (rotation does not change it; bound text follows its container and is excluded)"
                }),
            },
            FieldSpec {
                name: "rotation",
                schema: json!({
                    "type": "number",
                    "description": "Absolute rotation in degrees (clockwise); rotates around the visual center"
                }),
            },
            FieldSpec {
                name: "flip_h",
                schema: json!({
                    "type": "boolean",
                    "description": "Mirror horizontally (absolute; text items have no mirror semantics)"
                }),
            },
            FieldSpec {
                name: "flip_v",
                schema: json!({
                    "type": "boolean",
                    "description": "Mirror vertically (absolute; text items have no mirror semantics)"
                }),
            },
            FieldSpec {
                name: "crop",
                schema: json!({
                    "anyOf": [
                        {
                            "type": "object",
                            "additionalProperties": false,
                            "properties": {
                                "x": {"type": "number", "minimum": 0},
                                "y": {"type": "number", "minimum": 0},
                                "width": {"type": "number", "exclusiveMinimum": 0},
                                "height": {"type": "number", "exclusiveMinimum": 0}
                            },
                            "required": ["x", "y", "width", "height"]
                        },
                        {"type": "null"}
                    ],
                    "description": "Pixmap crop rectangle in original-image pixel coordinates; null removes the crop. Crop keeps the visible region in place and adjusts transform (same as GUI crop)"
                }),
            },
            FieldSpec {
                name: "color",
                schema: json!({
                    "anyOf": [
                        {"type": "string"},
                        {"type": "array", "items": {"type": "number"}}
                    ],
                    "description": "Shape stroke color / text color / freedraw ink color / chart series color; \"#rrggbb\" or [r,g,b,a]"
                }),
            },
            FieldSpec {
                name: "stroke_width",
                schema: json!({
                    "type": "number",
                    "exclusiveMinimum": 0,
                    "description": "Shape stroke width / freedraw base width / chart line or bar stroke width in canvas px"
                }),
            },
            FieldSpec {
                name: "dash",
                schema: json!({
                    "type": "string",
                    "enum": ["solid", "dashed", "dotted"],
                    "description": "Shape stroke dash style"
                }),
            },
            FieldSpec {
                name: "fill",
                schema: json!({
                    "anyOf": [
                        {"type": "string"},
                        {"type": "array", "items": {"type": "number"}},
                        {"type": "null"}
                    ],
                    "description": "Shape fill color (null removes fill; explicit color stops following stroke)"
                }),
            },
            FieldSpec {
                name: "fill_style",
                schema: json!({
                    "type": "string",
                    "enum": ["solid", "hachure", "crosshatch", "zigzag", "dots"],
                    "description": "Shape fill pattern (requires a fill on the shape or a 'fill' in the same call)"
                }),
            },
            FieldSpec {
                name: "sloppiness",
                schema: json!({
                    "type": "string",
                    "enum": ["off", "architect", "artist", "cartoonist"],
                    "description": "Shape or chart hand-drawn roughness level"
                }),
            },
            FieldSpec {
                name: "chart_type",
                schema: json!({
                    "type": "string",
                    "enum": ["bar", "line"],
                    "description": "Chart type"
                }),
            },
            FieldSpec {
                name: "labels",
                schema: json!({
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Chart category labels (final labels and values must have the same length >= 1; to change the point count pass both 'labels' and 'values')"
                }),
            },
            FieldSpec {
                name: "values",
                schema: json!({
                    "type": "array",
                    "items": {"type": "number"},
                    "description": "Chart numeric values (finite numbers, negatives allowed; final labels and values must have the same length >= 1)"
                }),
            },
            FieldSpec {
                name: "roundness",
                schema: json!({
                    "type": "number",
                    "minimum": 0,
                    "maximum": 1,
                    "description": "Corner roundness ratio (rectangle or elbow shapes only)"
                }),
            },
            FieldSpec {
                name: "closed",
                schema: json!({
                    "type": "boolean",
                    "description": "Close/open a polyline"
                }),
            },
            FieldSpec {
                name: "curve_type",
                schema: json!({
                    "type": "string",
                    "enum": ["straight", "curved"],
                    "description": "Polyline curve mode"
                }),
            },
            FieldSpec {
                name: "start_arrow",
                schema: json!({
                    "anyOf": [
                        {"type": "string", "enum": ["arrow", "triangle", "triangle_outline", "dot"]},
                        {"type": "null"}
                    ],
                    "description": "Arrowhead style at the start of a polyline or elbow; null removes it"
                }),
            },
            FieldSpec {
                name: "end_arrow",
                schema: json!({
                    "anyOf": [
                        {"type": "string", "enum": ["arrow", "triangle", "triangle_outline", "dot"]},
                        {"type": "null"}
                    ],
                    "description": "Arrowhead style at the end of a polyline or elbow; null removes it"
                }),
            },
            FieldSpec {
                name: "text",
                schema: json!({"type": "string", "description": "Replace text item content"}),
            },
            FieldSpec {
                name: "font_size",
                schema: json!({
                    "type": "number",
                    "exclusiveMinimum": 0,
                    "description": "Text font size"
                }),
            },
            FieldSpec {
                name: "background",
                schema: json!({
                    "anyOf": [
                        {"type": "string"},
                        {"type": "array", "items": {"type": "number"}},
                        {"type": "null"}
                    ],
                    "description": "Text background color (null = transparent)"
                }),
            },
            FieldSpec {
                name: "font_family",
                schema: json!({
                    "type": "string",
                    "enum": ["normal", "handwriting"],
                    "description": "Text font family"
                }),
            },
            FieldSpec {
                name: "align_h",
                schema: json!({
                    "type": "string",
                    "enum": ["left", "center", "right"],
                    "description": "Text horizontal alignment (bound texts)"
                }),
            },
            FieldSpec {
                name: "align_v",
                schema: json!({
                    "type": "string",
                    "enum": ["top", "middle", "bottom"],
                    "description": "Text vertical alignment (bound texts)"
                }),
            },
            FieldSpec {
                name: "opacity",
                schema: json!({
                    "type": "number",
                    "minimum": 0,
                    "maximum": 1,
                    "description": "Pixmap opacity (1 = opaque)"
                }),
            },
            FieldSpec {
                name: "grayscale",
                schema: json!({
                    "type": "boolean",
                    "description": "Show pixmap in grayscale"
                }),
            },
            FieldSpec {
                name: "number",
                schema: json!({
                    "type": "integer",
                    "minimum": 1,
                    "description": "Frame number"
                }),
            },
            FieldSpec {
                name: "name",
                schema: json!({
                    "anyOf": [{"type": "string"}, {"type": "null"}],
                    "description": "Frame name; leading/trailing whitespace is trimmed and blank or null clears it"
                }),
            },
            FieldSpec {
                name: "width",
                schema: json!({
                    "type": "number",
                    "exclusiveMinimum": 0,
                    "description": "Frame effective width in canvas px (top-left anchored, keeps the unrotated box top-left; base_size is written and scale reset to 1; turns off follow-global-ratio)"
                }),
            },
            FieldSpec {
                name: "height",
                schema: json!({
                    "type": "number",
                    "exclusiveMinimum": 0,
                    "description": "Frame effective height in canvas px (top-left anchored, keeps the unrotated box top-left; base_size is written and scale reset to 1; turns off follow-global-ratio)"
                }),
            },
            FieldSpec {
                name: "label",
                schema: json!({
                    "anyOf": [{"type": "string"}, {"type": "null"}],
                    "description": "Edge label on a linear connector (Polyline/Elbow line or arrow); rendered at the segment midpoint and follows routing. String sets it (empty string clears), null clears. Rectangle/Ellipse/Diamond do not support labels."
                }),
            },
            FieldSpec {
                name: "start_binding",
                schema: binding_field_schema("start"),
            },
            FieldSpec {
                name: "end_binding",
                schema: binding_field_schema("end"),
            },
            FieldSpec {
                name: "container_id",
                schema: json!({
                    "anyOf": [{"type": "string"}, {"type": "null"}],
                    "description": "Bind this Text item into a closed-shape container (its item UUID: Rectangle, Ellipse, Diamond or closed Polyline), or null to unbind into a free text at its current transform position. Text lays out inside the container bounds; style fields are unchanged."
                }),
            },
        ]
    });
    &SPECS
}

fn binding_field_schema(side: &str) -> Value {
    json!({
        "anyOf": [
            {"type": "null"},
            {"type": "string"},
            {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "target": {"type": "string"},
                    "anchor": {
                        "anyOf": [
                            {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2},
                            {"type": "null"}
                        ]
                    }
                },
                "required": ["target"]
            }
        ],
        "description": format!(
            "Bind the {side} endpoint to a target item. Value: null (unbind, endpoint stays in place), \
    a target item UUID string (auto anchor = nearest outline point to the other endpoint), or an object \
    {{\"target\": \"<uuid>\", \"anchor\"?: [x, y]}} where anchor is in target local coordinates (Item::local_to_canvas \
    space, e.g. [100, 30] for the right edge of an unscaled 100x60 shape; omit or null anchor for automatic nearest \
    outline point). Target must be bindable: Rectangle/Ellipse/Diamond, Pixmap, Frame, Chart or unbound free Text. \
    Applies to Polyline (including line/arrow) and Elbow only."
        )
    })
}

/// 报错提示用：逗号分隔的受支持字段名列表。
pub fn supported_fields() -> String {
    field_specs()
        .iter()
        .map(|s| s.name)
        .collect::<Vec<_>>()
        .join(", ")
}

impl PropPatch {
    /// 请求里是否一个属性字段都没给（`ids`/`cmd` 不算）。
    pub fn is_empty(&self) -> bool {
        self.present.is_empty()
    }

    /// 请求里实际出现的字段名（按解析顺序，解析时已校验）。
    pub fn present(&self) -> &[&'static str] {
        &self.present
    }
}

/// 一次属性更新的规划结果：待入栈的命令批次与发生变化的元素集合。
pub struct Plan {
    commands: Vec<Box<dyn Command>>,
    changed_ids: HashSet<ItemId>,
}

impl Plan {
    /// 是否有实际变化（无变化时调用方不应入 undo 栈）。
    pub fn is_changed(&self) -> bool {
        !self.commands.is_empty()
    }

    /// 计入 `updated` 的目标数（不含描边色联动的绑定文字）。
    pub fn updated(&self) -> usize {
        if self.commands.is_empty() {
            0
        } else {
            self.changed_ids.len()
        }
    }

    /// 拆出命令批次（调用方通常包成一条 `MultiCommand` 入栈）。
    pub fn into_commands(self) -> Vec<Box<dyn Command>> {
        self.commands
    }
}

/// `update.z_order` / 独立 `z_order` 操作共用的层序指令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZOrder {
    Front,
    Back,
    Forward,
    Backward,
}

impl ZOrder {
    /// 协议字面量（与 `field_specs` schema 的 enum 同源）。
    pub fn as_str(self) -> &'static str {
        match self {
            ZOrder::Front => "front",
            ZOrder::Back => "back",
            ZOrder::Forward => "forward",
            ZOrder::Backward => "backward",
        }
    }

    /// 解析取值：`front` / `back` / `forward` / `backward`（大小写不敏感；
    /// `field` 是报错信息里的字段名——`update` 用 `z_order`，独立操作用 `mode`）。
    pub fn parse(v: &Value, field: &str) -> Result<ZOrder, String> {
        parse_enum(
            v,
            field,
            &[
                ("front", ZOrder::Front),
                ("back", ZOrder::Back),
                ("forward", ZOrder::Forward),
                ("backward", ZOrder::Backward),
            ],
        )
    }
}

/// 解析 `update.z_order` 取值。
pub fn parse_z_order(v: &Value) -> Result<ZOrder, String> {
    ZOrder::parse(v, "z_order")
}

#[derive(Default)]
pub struct PropPatch {
    /// 请求里实际出现的字段名（按解析顺序；用于适用性校验）。
    present: Vec<&'static str>,
    link: Option<Option<String>>,
    z_order: Option<ZOrder>,
    group: Option<bool>,
    x: Option<f32>,
    y: Option<f32>,
    /// 绝对旋转角（度，顺时针为正）。
    rotation: Option<f32>,
    flip_h: Option<bool>,
    flip_v: Option<bool>,
    /// 外层 Some 表示字段出现；内层 None = 显式 null（移除裁剪恢复全图）。
    crop: Option<Option<CropRect>>,
    color: Option<[u8; 4]>,
    stroke_width: Option<f32>,
    dash: Option<DashStyle>,
    /// 外层 Some 表示字段出现；内层 None = 显式 null（清填充）。
    fill: Option<Option<[u8; 4]>>,
    fill_style: Option<FillStyle>,
    sloppiness: Option<Sloppiness>,
    roundness: Option<f32>,
    closed: Option<bool>,
    curve_type: Option<CurveType>,
    /// 外层 Some 表示字段出现；内层 None = 显式 null（移除箭头）。
    start_arrow: Option<Option<ArrowHeadStyle>>,
    end_arrow: Option<Option<ArrowHeadStyle>>,
    text: Option<String>,
    font_size: Option<f32>,
    background: Option<Option<[u8; 4]>>,
    font_family: Option<FontFamily>,
    align_h: Option<TextAlignH>,
    align_v: Option<TextAlignV>,
    opacity: Option<f32>,
    grayscale: Option<bool>,
    number: Option<u32>,
    /// 外层 Some 表示字段出现；内层 None = 显式 null/空白（清除名称）。
    frame_name: Option<Option<String>>,
    width: Option<f32>,
    height: Option<f32>,
    chart_type: Option<ChartType>,
    labels: Option<Vec<String>>,
    values: Option<Vec<f32>>,
    /// 外层 Some 表示出现；内层 None = null 或空串（清除边标签）。
    label: Option<Option<String>>,
    /// 外层 Some 表示出现；内层 None = null（解绑端点）。
    start_binding: Option<Option<EndpointBindingInput>>,
    end_binding: Option<Option<EndpointBindingInput>>,
    /// 外层 Some 表示出现；内层 None = null（解绑为自由文本）。
    container_id: Option<Option<ItemId>>,
}

#[derive(Debug, Clone, PartialEq)]
struct EndpointBindingInput {
    target: ItemId,
    anchor: Option<(f32, f32)>,
}

impl PropPatch {
    pub fn parse(req: &Value) -> Result<Self, String> {
        let Some(obj) = req.as_object() else {
            return Err("update request must be a JSON object".to_string());
        };
        for key in obj.keys() {
            if !matches!(key.as_str(), "cmd" | "req_id" | "ids")
                && !field_specs().iter().any(|s| s.name == key.as_str())
            {
                return Err(format!(
                    "unknown update field '{key}' (supported: {})",
                    supported_fields()
                ));
            }
        }
        let mut f = PropPatch::default();
        if let Some(v) = req.get("link") {
            f.present.push("link");
            f.link = Some(match v {
                Value::Null => None,
                Value::String(s) => sanitize_link(s),
                _ => return Err("field 'link' must be a string or null".to_string()),
            });
        }
        if let Some(v) = req.get("z_order") {
            f.present.push("z_order");
            f.z_order = Some(parse_z_order(v)?);
        }
        if let Some(v) = req.get("group") {
            f.present.push("group");
            f.group = Some(
                v.as_bool()
                    .ok_or_else(|| "field 'group' must be a boolean".to_string())?,
            );
        }
        if let Some(v) = req.get("x") {
            f.present.push("x");
            f.x = Some(parse_number(v, "x")?);
        }
        if let Some(v) = req.get("y") {
            f.present.push("y");
            f.y = Some(parse_number(v, "y")?);
        }
        if let Some(v) = req.get("rotation") {
            f.present.push("rotation");
            f.rotation = Some(parse_number(v, "rotation")?);
        }
        if let Some(v) = req.get("flip_h") {
            f.present.push("flip_h");
            f.flip_h = Some(
                v.as_bool()
                    .ok_or_else(|| "field 'flip_h' must be a boolean".to_string())?,
            );
        }
        if let Some(v) = req.get("flip_v") {
            f.present.push("flip_v");
            f.flip_v = Some(
                v.as_bool()
                    .ok_or_else(|| "field 'flip_v' must be a boolean".to_string())?,
            );
        }
        if let Some(v) = req.get("crop") {
            f.present.push("crop");
            f.crop = Some(parse_crop(v)?);
        }
        if let Some(v) = req.get("color") {
            f.present.push("color");
            f.color = Some(parse_color_field(v, "color")?);
        }
        if let Some(v) = req.get("stroke_width") {
            f.present.push("stroke_width");
            let w = parse_number(v, "stroke_width")?;
            if w <= 0.0 {
                return Err("stroke_width must be a positive finite number".to_string());
            }
            f.stroke_width = Some(w);
        }
        if let Some(v) = req.get("dash") {
            f.present.push("dash");
            f.dash = Some(parse_enum(
                v,
                "dash",
                &[
                    ("solid", DashStyle::Solid),
                    ("dashed", DashStyle::Dashed),
                    ("dotted", DashStyle::Dotted),
                ],
            )?);
        }
        if let Some(v) = req.get("fill") {
            f.present.push("fill");
            f.fill = Some(parse_nullable_color(v, "fill")?);
        }
        if let Some(v) = req.get("fill_style") {
            f.present.push("fill_style");
            f.fill_style = Some(parse_enum(
                v,
                "fill_style",
                &[
                    ("solid", FillStyle::Solid),
                    ("hachure", FillStyle::Hachure),
                    ("crosshatch", FillStyle::CrossHatch),
                    ("zigzag", FillStyle::Zigzag),
                    ("dots", FillStyle::Dots),
                ],
            )?);
        }
        if let Some(v) = req.get("sloppiness") {
            f.present.push("sloppiness");
            f.sloppiness = Some(parse_enum(
                v,
                "sloppiness",
                &[
                    ("off", Sloppiness::Off),
                    ("architect", Sloppiness::Architect),
                    ("artist", Sloppiness::Artist),
                    ("cartoonist", Sloppiness::Cartoonist),
                ],
            )?);
        }
        if let Some(v) = req.get("roundness") {
            f.present.push("roundness");
            let r = parse_number(v, "roundness")?;
            if !(0.0..=1.0).contains(&r) {
                return Err("roundness must be between 0 and 1".to_string());
            }
            f.roundness = Some(r);
        }
        if let Some(v) = req.get("closed") {
            f.present.push("closed");
            f.closed = Some(
                v.as_bool()
                    .ok_or_else(|| "field 'closed' must be a boolean".to_string())?,
            );
        }
        if let Some(v) = req.get("curve_type") {
            f.present.push("curve_type");
            f.curve_type = Some(parse_enum(
                v,
                "curve_type",
                &[
                    ("straight", CurveType::Straight),
                    ("curved", CurveType::Curved),
                ],
            )?);
        }
        if let Some(v) = req.get("start_arrow") {
            f.present.push("start_arrow");
            f.start_arrow = Some(parse_nullable_arrow(v, "start_arrow")?);
        }
        if let Some(v) = req.get("end_arrow") {
            f.present.push("end_arrow");
            f.end_arrow = Some(parse_nullable_arrow(v, "end_arrow")?);
        }
        if let Some(v) = req.get("text") {
            f.present.push("text");
            f.text = Some(
                v.as_str()
                    .ok_or_else(|| "field 'text' must be a string".to_string())?
                    .to_string(),
            );
        }
        if let Some(v) = req.get("font_size") {
            f.present.push("font_size");
            let size = parse_number(v, "font_size")?;
            if size <= 0.0 {
                return Err("font_size must be a positive finite number".to_string());
            }
            f.font_size = Some(size);
        }
        if let Some(v) = req.get("background") {
            f.present.push("background");
            f.background = Some(parse_nullable_color(v, "background")?);
        }
        if let Some(v) = req.get("font_family") {
            f.present.push("font_family");
            f.font_family = Some(parse_enum(
                v,
                "font_family",
                &[
                    ("normal", FontFamily::Normal),
                    ("handwriting", FontFamily::Handwriting),
                ],
            )?);
        }
        if let Some(v) = req.get("align_h") {
            f.present.push("align_h");
            f.align_h = Some(parse_enum(
                v,
                "align_h",
                &[
                    ("left", TextAlignH::Left),
                    ("center", TextAlignH::Center),
                    ("right", TextAlignH::Right),
                ],
            )?);
        }
        if let Some(v) = req.get("align_v") {
            f.present.push("align_v");
            f.align_v = Some(parse_enum(
                v,
                "align_v",
                &[
                    ("top", TextAlignV::Top),
                    ("middle", TextAlignV::Middle),
                    ("bottom", TextAlignV::Bottom),
                ],
            )?);
        }
        if let Some(v) = req.get("opacity") {
            f.present.push("opacity");
            let o = parse_number(v, "opacity")?;
            if !(0.0..=1.0).contains(&o) {
                return Err("opacity must be between 0 and 1".to_string());
            }
            f.opacity = Some(o);
        }
        if let Some(v) = req.get("grayscale") {
            f.present.push("grayscale");
            f.grayscale = Some(
                v.as_bool()
                    .ok_or_else(|| "field 'grayscale' must be a boolean".to_string())?,
            );
        }
        if let Some(v) = req.get("number") {
            f.present.push("number");
            let n = v
                .as_u64()
                .ok_or_else(|| "field 'number' must be a positive integer".to_string())?;
            if n == 0 || n > u32::MAX as u64 {
                return Err("field 'number' must be a positive integer".to_string());
            }
            f.number = Some(n as u32);
        }
        if let Some(v) = req.get("name") {
            f.present.push("name");
            f.frame_name = Some(match v {
                Value::Null => None,
                Value::String(s) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
                    }
                }
                _ => return Err("field 'name' must be a string or null".to_string()),
            });
        }
        if let Some(v) = req.get("width") {
            f.present.push("width");
            let w = parse_number(v, "width")?;
            if w <= 0.0 {
                return Err("width must be a positive finite number".to_string());
            }
            f.width = Some(w);
        }
        if let Some(v) = req.get("height") {
            f.present.push("height");
            let h = parse_number(v, "height")?;
            if h <= 0.0 {
                return Err("height must be a positive finite number".to_string());
            }
            f.height = Some(h);
        }
        if let Some(v) = req.get("chart_type") {
            f.present.push("chart_type");
            f.chart_type = Some(parse_enum(
                v,
                "chart_type",
                &[("bar", ChartType::Bar), ("line", ChartType::Line)],
            )?);
        }
        if let Some(v) = req.get("labels") {
            f.present.push("labels");
            let arr = v
                .as_array()
                .ok_or_else(|| "field 'labels' must be an array of strings".to_string())?;
            let mut labels = Vec::with_capacity(arr.len());
            for entry in arr {
                let s = entry
                    .as_str()
                    .ok_or_else(|| "every entry of 'labels' must be a string".to_string())?;
                labels.push(s.to_string());
            }
            f.labels = Some(labels);
        }
        if let Some(v) = req.get("values") {
            f.present.push("values");
            let arr = v
                .as_array()
                .ok_or_else(|| "field 'values' must be an array of numbers".to_string())?;
            let mut values = Vec::with_capacity(arr.len());
            for entry in arr {
                let n = entry
                    .as_f64()
                    .ok_or_else(|| "every entry of 'values' must be a number".to_string())?;
                let val = n as f32;
                if !val.is_finite() {
                    return Err("every entry of 'values' must be a finite number".to_string());
                }
                values.push(val);
            }
            f.values = Some(values);
        }
        if let Some(v) = req.get("label") {
            f.present.push("label");
            f.label = Some(match v {
                Value::Null => None,
                Value::String(s) if s.is_empty() => None,
                Value::String(s) => Some(s.clone()),
                _ => return Err("field 'label' must be a string or null".to_string()),
            });
        }
        if let Some(v) = req.get("start_binding") {
            f.present.push("start_binding");
            f.start_binding = Some(parse_binding_input(v, "start_binding")?);
        }
        if let Some(v) = req.get("end_binding") {
            f.present.push("end_binding");
            f.end_binding = Some(parse_binding_input(v, "end_binding")?);
        }
        if let Some(v) = req.get("container_id") {
            f.present.push("container_id");
            f.container_id = Some(match v {
                Value::Null => None,
                Value::String(s) => Some(parse_item_uuid(s, "container_id")?),
                _ => {
                    return Err(
                        "field 'container_id' must be an item UUID string or null".to_string()
                    )
                }
            });
        }
        Ok(f)
    }
}

fn parse_item_uuid(s: &str, key: &str) -> Result<ItemId, String> {
    ItemId::parse_str(s.trim()).map_err(|_| format!("field '{key}' has invalid UUID '{s}'"))
}

fn parse_binding_input(v: &Value, key: &str) -> Result<Option<EndpointBindingInput>, String> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(EndpointBindingInput {
            target: parse_item_uuid(s, key)?,
            anchor: None,
        })),
        Value::Object(obj) => {
            for k in obj.keys() {
                if k != "target" && k != "anchor" {
                    return Err(format!(
                        "field '{key}' binding object only accepts 'target' and 'anchor' (unknown key '{k}')"
                    ));
                }
            }
            let target_str = obj
                .get("target")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("field '{key}' requires a string 'target' UUID"))?;
            let target = parse_item_uuid(target_str, key)?;
            let anchor = match obj.get("anchor") {
                None | Some(Value::Null) => None,
                Some(Value::Array(arr)) if arr.len() == 2 => {
                    let x = parse_number(&arr[0], "anchor")?;
                    let y = parse_number(&arr[1], "anchor")?;
                    Some((x, y))
                }
                Some(_) => {
                    return Err(format!(
                        "field '{key}'.anchor must be a [x, y] array of two finite numbers or null"
                    ))
                }
            };
            Ok(Some(EndpointBindingInput { target, anchor }))
        }
        _ => Err(format!(
            "field '{key}' must be null, a target UUID string, or {{\"target\": uuid, \"anchor\"?: [x, y]}}"
        )),
    }
}

fn parse_number(v: &Value, key: &str) -> Result<f32, String> {
    let n = v
        .as_f64()
        .ok_or_else(|| format!("field '{key}' must be a number"))?;
    let f = n as f32;
    if !f.is_finite() {
        return Err(format!("field '{key}' must be a finite number"));
    }
    Ok(f)
}

fn parse_color_field(v: &Value, key: &str) -> Result<[u8; 4], String> {
    if v.is_null() {
        return Err(format!("field '{key}' must not be null"));
    }
    parse_color(v).map_err(|e| format!("invalid '{key}': {e}"))
}

fn parse_nullable_color(v: &Value, key: &str) -> Result<Option<[u8; 4]>, String> {
    if v.is_null() {
        Ok(None)
    } else {
        parse_color_field(v, key).map(Some)
    }
}

/// `crop`: `{x, y, width, height}`（原图像素坐标）或 `null`（移除裁剪）。
/// 图像边界校验在 [`plan_crop_change`] / `plan` 里做（需要 Pixmap 的 `original_size`）。
pub fn parse_crop(v: &Value) -> Result<Option<CropRect>, String> {
    if v.is_null() {
        return Ok(None);
    }
    let Some(obj) = v.as_object() else {
        return Err("field 'crop' must be an object {x, y, width, height} or null".to_string());
    };
    for key in obj.keys() {
        if !matches!(key.as_str(), "x" | "y" | "width" | "height") {
            return Err(format!(
                "unknown crop field '{key}' (supported: x, y, width, height)"
            ));
        }
    }
    let get = |key: &str| -> Result<f32, String> {
        let value = obj
            .get(key)
            .ok_or_else(|| format!("crop is missing '{key}'"))?;
        parse_number(value, &format!("crop.{key}"))
    };
    let x = get("x")?;
    let y = get("y")?;
    let width = get("width")?;
    let height = get("height")?;
    if x < 0.0 || y < 0.0 {
        return Err("crop x and y must be non-negative".to_string());
    }
    if width <= 0.0 || height <= 0.0 {
        return Err("crop width and height must be positive".to_string());
    }
    Ok(Some(CropRect::new(x, y, width, height)))
}

fn parse_nullable_arrow(v: &Value, key: &str) -> Result<Option<ArrowHeadStyle>, String> {
    if v.is_null() {
        return Ok(None);
    }
    parse_enum(
        v,
        key,
        &[
            ("arrow", ArrowHeadStyle::Arrow),
            ("triangle", ArrowHeadStyle::Triangle),
            ("triangle_outline", ArrowHeadStyle::TriangleOutline),
            ("dot", ArrowHeadStyle::Dot),
        ],
    )
    .map(Some)
}

fn parse_enum<T: Copy>(v: &Value, key: &str, opts: &[(&str, T)]) -> Result<T, String> {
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

fn kind_name(kind: &ItemKind) -> &'static str {
    match kind {
        ItemKind::Pixmap { .. } => "pixmap",
        ItemKind::Text { .. } => "text",
        ItemKind::Shape { .. } => "shape",
        ItemKind::Frame { .. } => "frame",
        ItemKind::Freedraw { .. } => "freedraw",
        ItemKind::Chart { .. } => "chart",
    }
}

/// Shape 是否可填充（按最终闭合态；RPC `fill`/`fill_style` 与 GUI 属性栏共用）：
/// Rectangle / Ellipse / Diamond 恒可，Polyline 需闭合，Elbow 不可。
pub fn shape_fillable(shape_type: ShapeType, closed: bool) -> bool {
    match shape_type {
        ShapeType::Rectangle | ShapeType::Ellipse | ShapeType::Diamond => true,
        ShapeType::Polyline => closed,
        ShapeType::Elbow => false,
    }
}

/// 明确指定填充色：写入颜色并脱离「跟随描边」（GUI 选色与 RPC `fill` 同语义）。
pub fn explicit_fill(fill: &mut Option<[u8; 4]>, follow_stroke: &mut bool, color: [u8; 4]) {
    *fill = Some(color);
    *follow_stroke = false;
}

/// 明确指定文字色：写入颜色并脱离「跟随容器描边」（GUI 选色与 RPC `color` 同语义）。
pub fn explicit_text_color(color: &mut [u8; 4], follow_stroke: &mut bool, new: [u8; 4]) {
    *color = new;
    *follow_stroke = false;
}

/// 描边色变更的联动结果（`props::plan` 与 GUI 预览共用同一套规则）：
/// - `fills`：跟随描边的填充，RGB 跟随新描边色、保留 alpha；
/// - `texts`：跟随描边的绑定文字，颜色跟随新描边色。
#[derive(Debug, Default)]
pub struct StrokeColorSideEffects {
    pub fills: Vec<(ItemId, FillState, FillState)>,
    pub texts: Vec<(ItemId, TextStyle, TextStyle)>,
}

/// 计算 `shape_colors`（Shape id → 新描边色）的联动变更，**不修改 `scene`**。
///
/// 只返回「跟随中且确有色差」的项；调用方可按需过滤（同请求显式 `fill` 跳过填充、
/// 显式改色的文字跳过文字）。
pub fn stroke_color_side_effects(
    scene: &Scene,
    shape_colors: &[(ItemId, [u8; 4])],
) -> StrokeColorSideEffects {
    let mut out = StrokeColorSideEffects::default();
    for &(shape_id, color) in shape_colors {
        let Some(ItemKind::Shape {
            fill,
            fill_style,
            fill_follow_stroke,
            ..
        }) = scene.get_item(&shape_id).map(|it| &it.kind)
        else {
            continue;
        };
        if *fill_follow_stroke {
            if let Some(f) = fill {
                if f[0] != color[0] || f[1] != color[1] || f[2] != color[2] {
                    let new_fill = [color[0], color[1], color[2], f[3]];
                    out.fills.push((
                        shape_id,
                        FillState {
                            color: Some(*f),
                            style: *fill_style,
                            follow_stroke: *fill_follow_stroke,
                        },
                        FillState {
                            color: Some(new_fill),
                            style: *fill_style,
                            follow_stroke: *fill_follow_stroke,
                        },
                    ));
                }
            }
        }
        for t in &scene.items {
            let ItemKind::Text {
                container_id: Some(cid),
                ..
            } = &t.kind
            else {
                continue;
            };
            if *cid != shape_id {
                continue;
            }
            let Some(old_style) = t.kind.text_style() else {
                continue;
            };
            if !old_style.follow_stroke || old_style.color == color {
                continue;
            }
            let mut new_style = old_style;
            new_style.color = color;
            out.texts.push((t.id, old_style, new_style));
        }
    }
    out
}

/// Pixmap 裁剪变更快照（`update.crop` 与独立 `crop` 操作共用）。
pub struct CropChange {
    pub id: ItemId,
    pub old_crop: Option<CropRect>,
    pub new_crop: Option<CropRect>,
    pub old_tf: Transform,
    pub new_tf: Transform,
}

/// 计算把 `item`（Pixmap）的 crop 设为 `crop_opt`（`None` = 移除裁剪）所需的变更；
/// 值相同或整图归一为无裁剪时返回 `Ok(None)`。非 Pixmap 调用方不应调用。
///
/// 语义与 `update.crop` 一致：`x`/`y` ≥ 0、宽高 > 0、不得越出原图边界（容差 1e-3）；
/// 整图矩形归一为 `None`；裁剪保持可见区域原位（[`Item::transform_after_crop`]）。
pub fn plan_crop_change(
    item: &Item,
    crop_opt: Option<CropRect>,
) -> Result<Option<CropChange>, String> {
    let ItemKind::Pixmap {
        original_size,
        crop: current_crop,
        ..
    } = &item.kind
    else {
        return Ok(None);
    };
    let ow = original_size.0 as f32;
    let oh = original_size.1 as f32;
    if ow <= 0.0 || oh <= 0.0 {
        return Err("pixmap has no valid original size for 'crop'".to_string());
    }
    let full = CropRect::new(0.0, 0.0, ow, oh);
    let target = match crop_opt {
        None => None,
        Some(c) => {
            if c.x + c.width > ow + 1e-3 || c.y + c.height > oh + 1e-3 {
                return Err(format!("crop rectangle exceeds image bounds ({ow}x{oh})"));
            }
            if c == full {
                None
            } else {
                Some(c)
            }
        }
    };
    if target == *current_crop {
        return Ok(None);
    }
    let new_tf = item
        .transform_after_crop(target.unwrap_or(full))
        .ok_or_else(|| format!("cannot crop item {}: invalid geometry", item.id))?;
    Ok(Some(CropChange {
        id: item.id,
        old_crop: *current_crop,
        new_crop: target,
        old_tf: item.transform,
        new_tf,
    }))
}

/// 构造 `z_order` 重排命令（`update.z_order` 与独立 `z_order` 操作共用）：
/// 先按当前 z 升序排序（多目标先按既有层次），再生成 `ReorderItems`（front/back）
/// 或 `ReorderRelative`（forward/backward）。`z_ids` 为空返回 `None`。
pub fn plan_z_order(scene: &Scene, z_ids: &[ItemId], order: ZOrder) -> Option<Box<dyn Command>> {
    if z_ids.is_empty() {
        return None;
    }
    let mut sorted = z_ids.to_vec();
    sorted.sort_by_key(|id| scene.get_item(id).map_or(0, |it| it.z));
    Some(match order {
        ZOrder::Front => Box::new(ReorderItems::new(sorted, true)),
        ZOrder::Back => Box::new(ReorderItems::new(sorted, false)),
        ZOrder::Forward => Box::new(ReorderRelative::new(sorted, true)),
        ZOrder::Backward => Box::new(ReorderRelative::new(sorted, false)),
    })
}

/// 编组 / 解组计划的产物：待入栈命令 + 实际变更的目标集合。
pub type GroupPlan = (Box<dyn Command>, Vec<ItemId>);

/// 构造编组 / 解组命令（`update.group` 与独立 `group` 操作共用）。
///
/// - `group = true`：把全部目标编为一组（新组 id；已属别组则换组），目标少于 2 个报错；
/// - `group = false`：仅解组已有 `group_id` 的目标（其余忽略）；无可解组返回 `Ok(None)`。
///
/// 返回 `(命令, 实际变更的目标集合)`；`Ok(None)` 表示无需入栈。
pub fn plan_group(
    scene: &Scene,
    targets: &[ItemId],
    group: bool,
) -> Result<Option<GroupPlan>, String> {
    if group {
        if targets.len() < 2 {
            return Err("grouping requires at least 2 target items".to_string());
        }
        let Some(cmd) = SetGroup::group(scene, targets) else {
            return Ok(None);
        };
        Ok(Some((Box::new(cmd), targets.to_vec())))
    } else {
        let grouped: Vec<ItemId> = targets
            .iter()
            .copied()
            .filter(|id| scene.get_item(id).is_some_and(|it| it.group_id.is_some()))
            .collect();
        if grouped.is_empty() {
            return Ok(None);
        }
        let Some(cmd) = SetGroup::ungroup(scene, targets) else {
            return Ok(None);
        };
        Ok(Some((Box::new(cmd), grouped)))
    }
}

/// 规划一次属性更新：校验字段对目标的适用性并构造批量命令（纯函数，不改 `scene`）。
///
/// 调用方负责：解析请求、确定去重且存在的目标 id 列表，`plan` 返回后自行入栈。
pub fn plan(scene: &Scene, targets: &[ItemId], patch: &PropPatch) -> Result<Plan, String> {
    let mut shape_strokes: Vec<(ItemId, StrokeStyle, StrokeStyle)> = Vec::new();
    let mut shape_fills: Vec<(ItemId, FillState, FillState)> = Vec::new();
    let mut shape_sloppiness: Vec<(ItemId, Sloppiness, Sloppiness)> = Vec::new();
    let mut shape_roundness: Vec<(ItemId, f32, f32)> = Vec::new();
    let mut shape_closed: Vec<(ItemId, bool, bool)> = Vec::new();
    let mut shape_curves: Vec<(ItemId, CurveType, CurveType)> = Vec::new();
    let mut shape_arrows: Vec<(ItemId, ArrowHeads, ArrowHeads)> = Vec::new();
    let mut text_styles: Vec<(ItemId, TextStyle, TextStyle)> = Vec::new();
    let mut text_contents: Vec<(ItemId, String, String)> = Vec::new();
    let mut freedraw_styles: Vec<(ItemId, FreedrawStyle, FreedrawStyle)> = Vec::new();
    let mut pixmap_styles: Vec<(ItemId, PixmapStyle, PixmapStyle)> = Vec::new();
    let mut chart_states: Vec<(ItemId, ChartState, ChartState)> = Vec::new();
    let mut frame_numbers: Vec<(ItemId, u32, u32)> = Vec::new();
    let mut frame_names: Vec<(ItemId, Option<String>, Option<String>)> = Vec::new();
    let mut frame_sizes: Vec<(ItemId, FrameGeom, FrameGeom)> = Vec::new();
    let mut frame_follows: Vec<(ItemId, bool, bool)> = Vec::new();
    let mut links: Vec<(ItemId, Option<String>, Option<String>)> = Vec::new();
    let mut transforms: Vec<(ItemId, Transform, Transform)> = Vec::new();
    let mut crops: Vec<CropChange> = Vec::new();
    let mut z_ids: Vec<ItemId> = Vec::new();
    let mut explicit_text_colors: HashSet<ItemId> = HashSet::new();
    let mut supported: HashSet<&'static str> = HashSet::new();
    let mut changed_ids: HashSet<ItemId> = HashSet::new();

    for &id in targets {
        let item = scene.get_item(&id).expect("targets validated above");

        if let Some(new_link) = &patch.link {
            supported.insert("link");
            if &item.link != new_link {
                links.push((id, item.link.clone(), new_link.clone()));
                changed_ids.insert(id);
            }
        }
        if patch.z_order.is_some() && !item.is_frame() {
            supported.insert("z_order");
            z_ids.push(id);
        }

        // 几何字段（x / y / rotation / flip_h / flip_v）与 Pixmap crop：先算最终 transform。
        // 绑定文字随容器排版，无独立几何语义（不适用）；文字无镜像语义（flip 不适用）。
        // 顺序：crop（保持裁剪区原位）→ rotation（绕视觉中心）→ flip（绝对）→ x/y（最终
        // 未旋转外框左上角）。rotation 与 x/y 可交换（前者保中心、后者平移）。
        let bound_text = scene.is_bound_text(item);
        let is_text = matches!(item.kind, ItemKind::Text { .. });
        let mut probe = item.clone();
        let mut crop_change: Option<CropChange> = None;
        if let Some(crop_opt) = patch.crop {
            if matches!(item.kind, ItemKind::Pixmap { .. }) {
                supported.insert("crop");
                if let Some(change) = plan_crop_change(item, crop_opt)? {
                    probe.transform = change.new_tf;
                    crop_change = Some(change);
                }
            }
        }
        if !bound_text
            && (patch.x.is_some()
                || patch.y.is_some()
                || patch.rotation.is_some()
                || patch.flip_h.is_some()
                || patch.flip_v.is_some())
        {
            if patch.x.is_some() {
                supported.insert("x");
            }
            if patch.y.is_some() {
                supported.insert("y");
            }
            if let Some(deg) = patch.rotation {
                supported.insert("rotation");
                let rad = deg.to_radians();
                if (probe.transform.rotation - rad).abs() > 1e-6 {
                    probe.transform = probe.transform_with_rotation(rad);
                }
            }
            if !is_text {
                if let Some(fh) = patch.flip_h {
                    supported.insert("flip_h");
                    probe.transform.flip_h = fh;
                }
                if let Some(fv) = patch.flip_v {
                    supported.insert("flip_v");
                    probe.transform.flip_v = fv;
                }
            }
            if let Some(x) = patch.x {
                probe.transform = probe.transform_with_top_left(Some(x), None);
            }
            if let Some(y) = patch.y {
                probe.transform = probe.transform_with_top_left(None, Some(y));
            }
        }
        if let Some(mut change) = crop_change {
            // crop 与几何同请求时，合并后的最终 transform 写回同一条 CropItems。
            change.new_tf = probe.transform;
            crops.push(change);
            changed_ids.insert(id);
        } else if probe.transform != item.transform {
            transforms.push((id, item.transform, probe.transform));
            changed_ids.insert(id);
        }

        match &item.kind {
            ItemKind::Shape {
                shape_type,
                closed,
                stroke,
                fill,
                fill_style,
                fill_follow_stroke,
                sloppiness,
                roundness,
                curve_type,
                start_arrow,
                end_arrow,
                ..
            } => {
                let mut new_stroke = *stroke;
                if let Some(c) = patch.color {
                    supported.insert("color");
                    new_stroke.color = c;
                }
                if let Some(w) = patch.stroke_width {
                    supported.insert("stroke_width");
                    new_stroke.width = w;
                }
                if let Some(d) = patch.dash {
                    supported.insert("dash");
                    new_stroke.dash = d;
                }
                if new_stroke != *stroke {
                    shape_strokes.push((id, *stroke, new_stroke));
                    changed_ids.insert(id);
                }

                // fill / fill_style：按最终闭合态判定可填充性；显式 fill 优先于描边色跟随。
                let final_closed = patch.closed.unwrap_or(*closed);
                let fillable = shape_fillable(*shape_type, final_closed);
                let mut new_color = *fill;
                let mut new_style = *fill_style;
                let mut new_follow = *fill_follow_stroke;
                if fillable {
                    if let Some(f) = patch.fill {
                        supported.insert("fill");
                        match f {
                            Some(c) => explicit_fill(&mut new_color, &mut new_follow, c),
                            None => {
                                new_color = None;
                                new_style = FillStyle::Solid;
                            }
                        }
                    }
                    if let Some(s) = patch.fill_style {
                        if new_color.is_some() {
                            supported.insert("fill_style");
                            new_style = s;
                        }
                    }
                }
                if new_color != *fill
                    || new_style != *fill_style
                    || new_follow != *fill_follow_stroke
                {
                    shape_fills.push((
                        id,
                        FillState {
                            color: *fill,
                            style: *fill_style,
                            follow_stroke: *fill_follow_stroke,
                        },
                        FillState {
                            color: new_color,
                            style: new_style,
                            follow_stroke: new_follow,
                        },
                    ));
                    changed_ids.insert(id);
                }

                if let Some(s) = patch.sloppiness {
                    supported.insert("sloppiness");
                    if s != *sloppiness {
                        shape_sloppiness.push((id, *sloppiness, s));
                        changed_ids.insert(id);
                    }
                }
                if let Some(r) = patch.roundness {
                    if matches!(shape_type, ShapeType::Rectangle | ShapeType::Elbow) {
                        supported.insert("roundness");
                        if r != *roundness {
                            shape_roundness.push((id, *roundness, r));
                            changed_ids.insert(id);
                        }
                    }
                }
                if let Some(b) = patch.closed {
                    if matches!(shape_type, ShapeType::Polyline) {
                        supported.insert("closed");
                        if b != *closed {
                            shape_closed.push((id, *closed, b));
                            changed_ids.insert(id);
                        }
                    }
                }
                if let Some(ct) = patch.curve_type {
                    if matches!(shape_type, ShapeType::Polyline) {
                        supported.insert("curve_type");
                        if ct != *curve_type {
                            shape_curves.push((id, *curve_type, ct));
                            changed_ids.insert(id);
                        }
                    }
                }
                if (patch.start_arrow.is_some() || patch.end_arrow.is_some())
                    && matches!(shape_type, ShapeType::Polyline | ShapeType::Elbow)
                {
                    if patch.start_arrow.is_some() {
                        supported.insert("start_arrow");
                    }
                    if patch.end_arrow.is_some() {
                        supported.insert("end_arrow");
                    }
                    let old_heads = ArrowHeads {
                        start: *start_arrow,
                        end: *end_arrow,
                    };
                    let new_heads = ArrowHeads {
                        start: patch.start_arrow.unwrap_or(*start_arrow),
                        end: patch.end_arrow.unwrap_or(*end_arrow),
                    };
                    if new_heads != old_heads {
                        shape_arrows.push((id, old_heads, new_heads));
                        changed_ids.insert(id);
                    }
                }
            }
            ItemKind::Text {
                content,
                font_size,
                color,
                background,
                align_h,
                align_v,
                font_family,
                follow_stroke,
                ..
            } => {
                let old_style = TextStyle {
                    font_size: *font_size,
                    color: *color,
                    background: *background,
                    align_h: *align_h,
                    align_v: *align_v,
                    font_family: *font_family,
                    follow_stroke: *follow_stroke,
                };
                let mut new_style = old_style;
                if let Some(c) = patch.color {
                    supported.insert("color");
                    explicit_text_color(&mut new_style.color, &mut new_style.follow_stroke, c);
                    explicit_text_colors.insert(id);
                }
                if let Some(size) = patch.font_size {
                    supported.insert("font_size");
                    new_style.font_size = size;
                }
                if let Some(bg) = patch.background {
                    supported.insert("background");
                    new_style.background = bg;
                }
                if let Some(ff) = patch.font_family {
                    supported.insert("font_family");
                    new_style.font_family = ff;
                }
                if let Some(ah) = patch.align_h {
                    supported.insert("align_h");
                    new_style.align_h = ah;
                }
                if let Some(av) = patch.align_v {
                    supported.insert("align_v");
                    new_style.align_v = av;
                }
                if new_style != old_style {
                    upsert_text_style(&mut text_styles, id, old_style, new_style);
                    changed_ids.insert(id);
                }
                if let Some(new_text) = &patch.text {
                    supported.insert("text");
                    if new_text != content {
                        text_contents.push((id, content.clone(), new_text.clone()));
                        changed_ids.insert(id);
                    }
                }
            }
            ItemKind::Freedraw {
                stroke_width,
                color,
                ..
            } => {
                let old_style = FreedrawStyle {
                    color: *color,
                    stroke_width: *stroke_width,
                };
                let mut new_style = old_style;
                if let Some(c) = patch.color {
                    supported.insert("color");
                    new_style.color = c;
                }
                if let Some(w) = patch.stroke_width {
                    supported.insert("stroke_width");
                    new_style.stroke_width = w;
                }
                if new_style != old_style {
                    freedraw_styles.push((id, old_style, new_style));
                    changed_ids.insert(id);
                }
            }
            ItemKind::Pixmap {
                opacity, grayscale, ..
            } => {
                let old_style = PixmapStyle {
                    opacity: *opacity,
                    grayscale: *grayscale,
                };
                let mut new_style = old_style;
                if let Some(o) = patch.opacity {
                    supported.insert("opacity");
                    new_style.opacity = o;
                }
                if let Some(g) = patch.grayscale {
                    supported.insert("grayscale");
                    new_style.grayscale = g;
                }
                if new_style != old_style {
                    pixmap_styles.push((id, old_style, new_style));
                    changed_ids.insert(id);
                }
            }
            ItemKind::Frame {
                base_size,
                number,
                name,
                follow_global_ratio,
            } => {
                if let Some(n) = patch.number {
                    supported.insert("number");
                    if n != *number {
                        frame_numbers.push((id, *number, n));
                        changed_ids.insert(id);
                    }
                }
                if let Some(new_name) = &patch.frame_name {
                    supported.insert("name");
                    if name != new_name {
                        frame_names.push((id, name.clone(), new_name.clone()));
                        changed_ids.insert(id);
                    }
                }
                // width/height：有效尺寸（base×scale），左上角锚定（同 x/y 语义）、scale 归 1；
                // 以几何字段处理后的 `probe` 为基准，保留旋转/翻转，按左上角反推最终 pos。
                if patch.width.is_some() || patch.height.is_some() {
                    if patch.width.is_some() {
                        supported.insert("width");
                    }
                    if patch.height.is_some() {
                        supported.insert("height");
                    }
                    let (sx, sy) = (item.transform.scale.x, item.transform.scale.y);
                    let new_w = patch.width.unwrap_or(base_size.0 * sx);
                    let new_h = patch.height.unwrap_or(base_size.1 * sy);
                    let old = FrameGeom {
                        pos: (item.transform.pos.x, item.transform.pos.y),
                        base: *base_size,
                        scale: (sx, sy),
                    };
                    let anchor = probe.unrotated_top_left();
                    let mut shaped = probe.clone();
                    if let ItemKind::Frame { base_size: pb, .. } = &mut shaped.kind {
                        *pb = (new_w, new_h);
                    }
                    shaped.transform.scale.x = 1.0;
                    shaped.transform.scale.y = 1.0;
                    let tf = shaped.transform_with_top_left(Some(anchor.x), Some(anchor.y));
                    let new = FrameGeom {
                        pos: (tf.pos.x, tf.pos.y),
                        base: (new_w, new_h),
                        scale: (tf.scale.x, tf.scale.y),
                    };
                    if new != old {
                        frame_sizes.push((id, old, new));
                        changed_ids.insert(id);
                    }
                    if *follow_global_ratio {
                        frame_follows.push((id, true, false));
                        changed_ids.insert(id);
                    }
                }
            }
            ItemKind::Chart {
                chart_type,
                labels,
                values,
                color,
                stroke_width,
                sloppiness,
                ..
            } => {
                let old = ChartState {
                    chart_type: *chart_type,
                    labels: labels.clone(),
                    values: values.clone(),
                    color: *color,
                    stroke_width: *stroke_width,
                    sloppiness: *sloppiness,
                };
                let mut new_state = old.clone();
                if let Some(ct) = patch.chart_type {
                    supported.insert("chart_type");
                    new_state.chart_type = ct;
                }
                if let Some(new_labels) = &patch.labels {
                    supported.insert("labels");
                    new_state.labels = new_labels.clone();
                }
                if let Some(new_values) = &patch.values {
                    supported.insert("values");
                    new_state.values = new_values.clone();
                }
                if let Some(c) = patch.color {
                    supported.insert("color");
                    new_state.color = c;
                }
                if let Some(w) = patch.stroke_width {
                    supported.insert("stroke_width");
                    new_state.stroke_width = w;
                }
                if let Some(s) = patch.sloppiness {
                    supported.insert("sloppiness");
                    new_state.sloppiness = s;
                }
                if patch.chart_type.is_some() || patch.labels.is_some() || patch.values.is_some() {
                    if new_state.labels.is_empty() {
                        return Err("chart needs at least one data point".to_string());
                    }
                    if new_state.labels.len() != new_state.values.len() {
                        return Err(format!(
                            "labels ({}) and values ({}) lengths differ",
                            new_state.labels.len(),
                            new_state.values.len()
                        ));
                    }
                }
                if new_state != old {
                    chart_states.push((id, old, new_state));
                    changed_ids.insert(id);
                }
            }
        }
    }

    // V4：边标签、端点绑定、文本容器绑定。端点在局部 sim 上按先起点后终点依次解析，
    // 任一目标/参数错误直接 Err，真实场景与 undo 完全不变。
    let mut shape_labels: Vec<(ItemId, Option<String>, Option<String>)> = Vec::new();
    let mut text_containers: Vec<(ItemId, Option<ItemId>, Option<ItemId>)> = Vec::new();
    let mut v4_endpoint_cmds: Vec<Box<dyn Command>> = Vec::new();

    if patch.label.is_some() || patch.start_binding.is_some() || patch.end_binding.is_some() {
        let mut sim = if patch.start_binding.is_some() || patch.end_binding.is_some() {
            Some(scene.clone())
        } else {
            None
        };
        for &id in targets {
            let Some(item) = scene.get_item(&id) else {
                continue;
            };
            if !matches!(
                &item.kind,
                ItemKind::Shape {
                    shape_type: ShapeType::Polyline | ShapeType::Elbow,
                    ..
                }
            ) {
                continue;
            }
            if let Some(new_label) = &patch.label {
                supported.insert("label");
                let old_label = item.label().map(str::to_string);
                if *new_label != old_label {
                    shape_labels.push((id, old_label, new_label.clone()));
                    changed_ids.insert(id);
                }
            }
            if (patch.start_binding.is_some() || patch.end_binding.is_some())
                && matches!(&item.kind, ItemKind::Shape { points, .. } if points.len() >= 2)
            {
                let sim = sim.as_mut().expect("sim built when bindings present");
                if let Some(sb) = &patch.start_binding {
                    supported.insert("start_binding");
                    let cur = sim.get_item(&id).and_then(Item::start_binding);
                    let resolved = resolve_binding_input(sim, sb, id, true)?;
                    if resolved != cur {
                        apply_endpoint_on_sim(sim, id, true, resolved)?;
                    }
                }
                if let Some(eb) = &patch.end_binding {
                    supported.insert("end_binding");
                    let cur = sim.get_item(&id).and_then(Item::end_binding);
                    let resolved = resolve_binding_input(sim, eb, id, false)?;
                    if resolved != cur {
                        apply_endpoint_on_sim(sim, id, false, resolved)?;
                    }
                }
                let new_item = sim.get_item(&id).expect("line in sim");
                let old_pts = shape_points(item);
                let new_pts = shape_points(new_item);
                let old_s = item.start_binding();
                let new_s = new_item.start_binding();
                let old_e = item.end_binding();
                let new_e = new_item.end_binding();
                let old_axis = item_elbow_axis(item);
                let new_axis = item_elbow_axis(new_item);
                if new_pts != old_pts || new_s != old_s || new_e != old_e || new_axis != old_axis {
                    v4_endpoint_cmds.push(Box::new(
                        EditShapePoints::new(id, old_pts, new_pts)
                            .with_binding_change(old_s, new_s, old_e, new_e)
                            .with_elbow_axis_change(old_axis, new_axis)
                            .with_preview_applied(false),
                    ));
                    changed_ids.insert(id);
                }
            }
        }
    }

    if let Some(cid_opt) = &patch.container_id {
        for &id in targets {
            let Some(item) = scene.get_item(&id) else {
                continue;
            };
            let ItemKind::Text {
                container_id: old_cid,
                ..
            } = &item.kind
            else {
                continue;
            };
            supported.insert("container_id");
            let new_cid = *cid_opt;
            if let Some(tid) = new_cid {
                let target = scene
                    .get_item(&tid)
                    .ok_or_else(|| format!("no item with id {tid}"))?;
                if !target.shape_can_host_text() {
                    return Err(format!(
                        "container_id target {tid} cannot host text (must be Rectangle/Ellipse/Diamond or a closed Polyline)"
                    ));
                }
            }
            if *old_cid != new_cid {
                text_containers.push((id, *old_cid, new_cid));
                changed_ids.insert(id);
            }
        }
    }

    if patch.group.is_some() {
        supported.insert("group");
    }
    for &name in &patch.present {
        if !supported.contains(name) {
            let mut kinds: Vec<&str> = targets
                .iter()
                .filter_map(|id| scene.get_item(id).map(|it| kind_name(&it.kind)))
                .collect();
            kinds.sort_unstable();
            kinds.dedup();
            return Err(format!(
                "field '{name}' does not apply to the target items (kinds: {})",
                kinds.join(", ")
            ));
        }
    }

    // 描边色联动（与 GUI 预览共用 `stroke_color_side_effects`）：填充跟随（同请求显式
    // `fill` 优先跳过）、绑定文字跟随（同请求显式改色文字优先跳过）；不计入 updated。
    let shape_color_changes: Vec<(ItemId, [u8; 4])> = shape_strokes
        .iter()
        .filter(|(_, old, new)| old.color != new.color)
        .map(|(id, _, new)| (*id, new.color))
        .collect();
    let side_effects = stroke_color_side_effects(scene, &shape_color_changes);
    if patch.fill.is_none() {
        for (id, old_fill, new_fill) in side_effects.fills {
            if let Some(entry) = shape_fills.iter_mut().find(|(eid, _, _)| *eid == id) {
                // 保留同请求的 fill_style / follow 结果，只让 RGB 跟随描边色、alpha 不变。
                if let (Some(cur), Some(target)) = (entry.2.color.as_mut(), new_fill.color) {
                    let alpha = cur[3];
                    *cur = [target[0], target[1], target[2], alpha];
                }
            } else {
                shape_fills.push((id, old_fill, new_fill));
            }
        }
    }
    for (tid, old_style, new_style) in side_effects.texts {
        if explicit_text_colors.contains(&tid) {
            continue;
        }
        upsert_text_style(&mut text_styles, tid, old_style, new_style);
    }

    // V4 端点命令排在 transforms 之前：若同请求移动了绑定目标，后续 TransformItem 的
    // `apply_transform` 会调 `resolve_bindings` 把已绑定端点按锚点推到目标新位置。
    let mut cmds: Vec<Box<dyn Command>> = v4_endpoint_cmds;
    for (id, old_content, new_content) in text_contents {
        cmds.push(Box::new(EditTextContent::new(id, old_content, new_content)));
    }
    for c in crops {
        cmds.push(Box::new(CropItems::new(
            c.id, c.old_crop, c.new_crop, c.old_tf, c.new_tf,
        )));
    }
    for (id, old_tf, new_tf) in transforms {
        cmds.push(Box::new(
            TransformItem::new(id, old_tf, new_tf).with_preview_applied(false),
        ));
    }
    if !shape_strokes.is_empty() {
        cmds.push(Box::new(SetStrokeStyle::new_batch(shape_strokes)));
    }
    if !shape_fills.is_empty() {
        cmds.push(Box::new(SetShapeFill::new_batch(shape_fills)));
    }
    if !shape_sloppiness.is_empty() {
        cmds.push(Box::new(SetSloppiness::new_batch(shape_sloppiness)));
    }
    if !shape_roundness.is_empty() {
        cmds.push(Box::new(SetRoundness::new_batch(shape_roundness)));
    }
    if !shape_closed.is_empty() {
        cmds.push(Box::new(SetClosed::new_batch(shape_closed)));
    }
    if !shape_curves.is_empty() {
        cmds.push(Box::new(SetCurveType::new_batch(shape_curves)));
    }
    if !shape_arrows.is_empty() {
        cmds.push(Box::new(SetArrowHeads::new_batch(shape_arrows)));
    }
    if !text_styles.is_empty() {
        cmds.push(Box::new(SetTextStyle::new_batch(text_styles)));
    }
    if !freedraw_styles.is_empty() {
        cmds.push(Box::new(SetFreedrawStyle::new_batch(freedraw_styles)));
    }
    if !pixmap_styles.is_empty() {
        cmds.push(Box::new(SetPixmapStyle::new_batch(pixmap_styles)));
    }
    if !chart_states.is_empty() {
        cmds.push(Box::new(SetChart::new_batch(chart_states)));
    }
    if !frame_numbers.is_empty() {
        cmds.push(Box::new(SetFrameNumber::new_batch(frame_numbers)));
    }
    if !frame_names.is_empty() {
        cmds.push(Box::new(SetFrameName::new_batch(frame_names)));
    }
    if !frame_sizes.is_empty() {
        cmds.push(Box::new(SetFrameSize::new_batch(frame_sizes)));
    }
    if !frame_follows.is_empty() {
        cmds.push(Box::new(SetFrameFollowGlobal::new_batch(frame_follows)));
    }
    if !links.is_empty() {
        cmds.push(Box::new(SetLink::new_batch(links)));
    }
    if !shape_labels.is_empty() {
        cmds.push(Box::new(SetShapeLabel::new_batch(shape_labels)));
    }
    if !text_containers.is_empty() {
        cmds.push(Box::new(SetTextContainer::new_batch(text_containers)));
    }
    if let Some(z) = patch.z_order {
        if let Some(cmd) = plan_z_order(scene, &z_ids, z) {
            cmds.push(cmd);
            changed_ids.extend(z_ids.iter().copied());
        }
    }
    if let Some(group) = patch.group {
        if let Some((cmd, changed)) = plan_group(scene, targets, group)? {
            cmds.push(cmd);
            changed_ids.extend(changed);
        }
    }

    Ok(Plan {
        commands: cmds,
        changed_ids,
    })
}

fn shape_points(item: &Item) -> Vec<(f32, f32)> {
    match &item.kind {
        ItemKind::Shape { points, .. } => points.clone(),
        _ => Vec::new(),
    }
}

fn item_elbow_axis(item: &Item) -> Option<crate::shape::ElbowAxis> {
    match &item.kind {
        ItemKind::Shape { elbow_axis, .. } => *elbow_axis,
        _ => None,
    }
}

/// 把解析后的绑定输入（UUID/对象 → `BindingInput`）换算为落绑的 `EndpointBinding`：
/// 未给 `anchor` 时以线另一端当前画布位置求最近轮廓点，并固化为目标局部锚点 `Some(local)`。
fn resolve_binding_input(
    sim: &Scene,
    input: &Option<EndpointBindingInput>,
    line_id: ItemId,
    is_start: bool,
) -> Result<Option<EndpointBinding>, String> {
    let Some(inp) = input else {
        return Ok(None);
    };
    if sim.get_item(&inp.target).is_none() {
        return Err(format!("no item with id {}", inp.target));
    }
    let shape = sim.binding_target(&inp.target).ok_or_else(|| {
        format!(
            "binding target {} is not a valid binding target (must be Rectangle/Ellipse/Diamond, \
             Pixmap, Frame, Chart or unbound free Text)",
            inp.target
        )
    })?;
    if inp.anchor.is_some() {
        return Ok(Some(EndpointBinding {
            target: inp.target,
            anchor: inp.anchor,
        }));
    }
    let line = sim
        .get_item(&line_id)
        .ok_or_else(|| format!("no item with id {line_id}"))?;
    let pts = shape_points(line);
    let other_idx = if is_start {
        pts.len().saturating_sub(1)
    } else {
        0
    };
    let other_local = pts.get(other_idx).copied().unwrap_or((0.0, 0.0));
    let other_canvas = line.local_point_to_canvas(other_local);
    let np = crate::snap::nearest_outline_point(shape, other_canvas);
    Ok(Some(EndpointBinding {
        target: inp.target,
        anchor: shape.canvas_to_local_point(np),
    }))
}

fn apply_endpoint_on_sim(
    sim: &mut Scene,
    line_id: ItemId,
    is_start: bool,
    binding: Option<EndpointBinding>,
) -> Result<(), String> {
    let line = sim
        .get_item(&line_id)
        .ok_or_else(|| format!("no item with id {line_id}"))?;
    let pts_len = shape_points(line).len();
    let idx = if is_start {
        0
    } else {
        pts_len.saturating_sub(1)
    };

    if let Some(b) = &binding {
        let np = {
            let shape = sim.binding_target(&b.target).ok_or_else(|| {
                format!("binding target {} is not a valid binding target", b.target)
            })?;
            match b.anchor {
                Some((ax, ay)) => shape.local_point_to_canvas((ax, ay)),
                None => {
                    let pts = shape_points(line);
                    let other_idx = if is_start {
                        pts.len().saturating_sub(1)
                    } else {
                        0
                    };
                    let other_local = pts.get(other_idx).copied().unwrap_or((0.0, 0.0));
                    let other_c = line.local_point_to_canvas(other_local);
                    crate::snap::nearest_outline_point(shape, other_c)
                }
            }
        };
        let local_np = line
            .canvas_to_local_point(np)
            .ok_or_else(|| format!("line {line_id} transform cannot be inverted"))?;
        let next_pts = {
            let line = sim
                .get_item_mut(&line_id)
                .ok_or_else(|| format!("no item with id {line_id}"))?;
            if let ItemKind::Shape { points, .. } = &mut line.kind {
                if let Some(p) = points.get_mut(idx) {
                    *p = local_np;
                }
                points.clone()
            } else {
                return Err(format!("item {line_id} is not a shape"));
            }
        };
        if let Some(line) = sim.get_item_mut(&line_id) {
            line.kind.set_line_points(next_pts);
            if is_start {
                line.set_start_binding(binding);
            } else {
                line.set_end_binding(binding);
            }
        }
    } else if let Some(line) = sim.get_item_mut(&line_id) {
        if is_start {
            line.set_start_binding(None);
        } else {
            line.set_end_binding(None);
        }
    }
    sim.refresh_elbow_axis(line_id);
    Ok(())
}

fn upsert_text_style(
    list: &mut Vec<(ItemId, TextStyle, TextStyle)>,
    id: ItemId,
    old_style: TextStyle,
    new_style: TextStyle,
) {
    if let Some(entry) = list.iter_mut().find(|(eid, _, _)| *eid == id) {
        entry.2 = new_style;
    } else {
        list.push((id, old_style, new_style));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;

    /// 字段表是 schema 与解析白名单的单一事实源：名字唯一、每个字段都带面向 LLM 的描述。
    #[test]
    fn field_specs_are_unique_and_described() {
        let mut seen = HashSet::new();
        for spec in field_specs() {
            assert!(seen.insert(spec.name), "重复字段名 {}", spec.name);
            assert!(
                spec.schema
                    .get("description")
                    .and_then(Value::as_str)
                    .is_some_and(|d| !d.is_empty()),
                "字段 {} 缺少 schema description",
                spec.name
            );
        }
        assert!(!field_specs().is_empty());
        assert!(supported_fields().contains("link"));
        for expected in [
            "x",
            "y",
            "rotation",
            "flip_h",
            "flip_v",
            "crop",
            "chart_type",
            "labels",
            "values",
            "name",
            "width",
            "height",
            "label",
            "start_binding",
            "end_binding",
            "container_id",
        ] {
            assert!(supported_fields().contains(expected), "缺少字段 {expected}");
        }
    }

    #[test]
    fn shared_rule_helpers_match_rpc_and_gui_semantics() {
        // 可填充性：矩形族恒可；折线看闭合；Elbow 不可
        assert!(shape_fillable(ShapeType::Rectangle, false));
        assert!(shape_fillable(ShapeType::Ellipse, false));
        assert!(shape_fillable(ShapeType::Diamond, false));
        assert!(!shape_fillable(ShapeType::Polyline, false));
        assert!(shape_fillable(ShapeType::Polyline, true));
        assert!(!shape_fillable(ShapeType::Elbow, true));

        // 显式填色/文字色都脱离跟随
        let mut fill = None;
        let mut follow = true;
        explicit_fill(&mut fill, &mut follow, [1, 2, 3, 255]);
        assert_eq!(fill, Some([1, 2, 3, 255]));
        assert!(!follow);

        let mut color = [9, 9, 9, 255];
        let mut text_follow = true;
        explicit_text_color(&mut color, &mut text_follow, [4, 5, 6, 255]);
        assert_eq!(color, [4, 5, 6, 255]);
        assert!(!text_follow);

        // 描边色联动：跟随时填充保 alpha；跟随时绑定文字变；独立的不动
        let mut scene = Scene::new();
        let mut shape = Item::new_shape(
            ShapeType::Rectangle,
            (100.0, 50.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            Some([10, 20, 30, 128]),
        );
        if let ItemKind::Shape {
            fill_follow_stroke, ..
        } = &mut shape.kind
        {
            *fill_follow_stroke = true;
        }
        let shape_id = shape.id;
        scene.add_item(shape);
        let mut bound = Item::new_text_in("l".into(), 0.0, 0.0, 16.0, [10, 20, 30, 255], shape_id);
        if let ItemKind::Text {
            follow_stroke,
            color,
            ..
        } = &mut bound.kind
        {
            *follow_stroke = true;
            *color = [10, 20, 30, 255];
        }
        let bound_id = bound.id;
        scene.add_item(bound);
        let mut independent =
            Item::new_text_in("i".into(), 0.0, 0.0, 16.0, [10, 20, 30, 255], shape_id);
        if let ItemKind::Text { follow_stroke, .. } = &mut independent.kind {
            *follow_stroke = false;
        }
        let independent_id = independent.id;
        scene.add_item(independent);

        let fx = stroke_color_side_effects(&scene, &[(shape_id, [255, 0, 0, 255])]);
        assert_eq!(fx.fills.len(), 1);
        assert_eq!(fx.fills[0].1.color, Some([10, 20, 30, 128]));
        assert_eq!(fx.fills[0].2.color, Some([255, 0, 0, 128]));
        assert_eq!(
            fx.texts.iter().map(|(id, _, _)| *id).collect::<Vec<_>>(),
            vec![bound_id]
        );
        assert_eq!(fx.texts[0].2.color, [255, 0, 0, 255]);
        assert!(fx.texts.iter().all(|(id, _, _)| *id != independent_id));

        // 同色不产生联动（幂等）
        let same = stroke_color_side_effects(&scene, &[(shape_id, [10, 20, 30, 255])]);
        assert!(same.fills.is_empty());
        assert!(same.texts.is_empty());
    }
}
