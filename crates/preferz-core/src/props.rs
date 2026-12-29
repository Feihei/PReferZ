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
    ArrowHeads, Command, EditTextContent, FillState, FreedrawStyle, ReorderItems, ReorderRelative,
    SetArrowHeads, SetClosed, SetCurveType, SetFrameNumber, SetFreedrawStyle, SetGroup, SetLink,
    SetPixmapStyle, SetRoundness, SetShapeFill, SetSloppiness, SetStrokeStyle, SetTextStyle,
};
use crate::item::{sanitize_link, ItemId, ItemKind};
use crate::scene::Scene;
use crate::shape::{
    ArrowHeadStyle, CurveType, DashStyle, FillStyle, FontFamily, PixmapStyle, ShapeType,
    Sloppiness, StrokeStyle, TextAlignH, TextAlignV, TextStyle,
};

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
                name: "color",
                schema: json!({
                    "anyOf": [
                        {"type": "string"},
                        {"type": "array", "items": {"type": "number"}}
                    ],
                    "description": "Shape stroke color / text color / freedraw ink color; \"#rrggbb\" or [r,g,b,a]"
                }),
            },
            FieldSpec {
                name: "stroke_width",
                schema: json!({
                    "type": "number",
                    "exclusiveMinimum": 0,
                    "description": "Shape stroke width or freedraw base width in canvas px"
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
                    "description": "Shape hand-drawn roughness level"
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
        ]
    });
    &SPECS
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

#[derive(Debug, Clone, Copy)]
pub enum ZOrder {
    Front,
    Back,
    Forward,
    Backward,
}

#[derive(Default)]
pub struct PropPatch {
    /// 请求里实际出现的字段名（按解析顺序；用于适用性校验）。
    present: Vec<&'static str>,
    link: Option<Option<String>>,
    z_order: Option<ZOrder>,
    group: Option<bool>,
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
            f.z_order = Some(parse_enum(
                v,
                "z_order",
                &[
                    ("front", ZOrder::Front),
                    ("back", ZOrder::Back),
                    ("forward", ZOrder::Forward),
                    ("backward", ZOrder::Backward),
                ],
            )?);
        }
        if let Some(v) = req.get("group") {
            f.present.push("group");
            f.group = Some(
                v.as_bool()
                    .ok_or_else(|| "field 'group' must be a boolean".to_string())?,
            );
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
        Ok(f)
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
    let mut frame_numbers: Vec<(ItemId, u32, u32)> = Vec::new();
    let mut links: Vec<(ItemId, Option<String>, Option<String>)> = Vec::new();
    let mut z_ids: Vec<ItemId> = Vec::new();
    // Shape 描边色变化，用于驱动绑定文字的跟随色联动。
    let mut stroke_color_effects: Vec<(ItemId, [u8; 4])> = Vec::new();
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
                    if new_stroke.color != stroke.color {
                        stroke_color_effects.push((id, new_stroke.color));
                    }
                    changed_ids.insert(id);
                }

                // fill / fill_style：按最终闭合态判定可填充性；显式 fill 优先于描边色跟随。
                let final_closed = patch.closed.unwrap_or(*closed);
                let fillable = match shape_type {
                    ShapeType::Rectangle | ShapeType::Ellipse | ShapeType::Diamond => true,
                    ShapeType::Polyline => final_closed,
                    ShapeType::Elbow => false,
                };
                let mut new_color = *fill;
                let mut new_style = *fill_style;
                let mut new_follow = *fill_follow_stroke;
                if fillable {
                    if let Some(f) = patch.fill {
                        supported.insert("fill");
                        match f {
                            Some(c) => {
                                new_color = Some(c);
                                new_follow = false;
                            }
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
                // 描边色跟随填充（仅旧态跟随、无显式 fill 时；保留 alpha）。
                if patch.color.is_some()
                    && new_stroke.color != stroke.color
                    && patch.fill.is_none()
                    && *fill_follow_stroke
                {
                    if let Some(c) = new_color.as_mut() {
                        c[0] = new_stroke.color[0];
                        c[1] = new_stroke.color[1];
                        c[2] = new_stroke.color[2];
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
                    new_style.color = c;
                    // 明确手选文字色 → 脱离"跟随容器描边"（同 GUI）。
                    new_style.follow_stroke = false;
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
            ItemKind::Frame { number, .. } => {
                if let Some(n) = patch.number {
                    supported.insert("number");
                    if n != *number {
                        frame_numbers.push((id, *number, n));
                        changed_ids.insert(id);
                    }
                }
            }
            ItemKind::Chart { .. } => {}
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

    // 描边色联动：绑定文字（follow_stroke）随容器描边色变化，非目标项不计入 updated。
    for (shape_id, new_color) in &stroke_color_effects {
        let bound: Vec<ItemId> = scene
            .items
            .iter()
            .filter_map(|t| match &t.kind {
                ItemKind::Text {
                    container_id: Some(cid),
                    ..
                } if cid == shape_id => Some(t.id),
                _ => None,
            })
            .collect();
        for tid in bound {
            if explicit_text_colors.contains(&tid) {
                continue;
            }
            let Some(old_style) = scene.get_item(&tid).and_then(|t| t.kind.text_style()) else {
                continue;
            };
            if !old_style.follow_stroke || old_style.color == *new_color {
                continue;
            }
            if let Some(entry) = text_styles.iter_mut().find(|(id, _, _)| *id == tid) {
                entry.2.color = *new_color;
            } else {
                let mut new_style = old_style;
                new_style.color = *new_color;
                text_styles.push((tid, old_style, new_style));
            }
        }
    }

    let mut cmds: Vec<Box<dyn Command>> = Vec::new();
    for (id, old_content, new_content) in text_contents {
        cmds.push(Box::new(EditTextContent::new(id, old_content, new_content)));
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
    if !frame_numbers.is_empty() {
        cmds.push(Box::new(SetFrameNumber::new_batch(frame_numbers)));
    }
    if !links.is_empty() {
        cmds.push(Box::new(SetLink::new_batch(links)));
    }
    if let Some(z) = patch.z_order {
        z_ids.sort_by_key(|id| scene.get_item(id).map_or(0, |it| it.z));
        let cmd: Box<dyn Command> = match z {
            ZOrder::Front => Box::new(ReorderItems::new(z_ids.clone(), true)),
            ZOrder::Back => Box::new(ReorderItems::new(z_ids.clone(), false)),
            ZOrder::Forward => Box::new(ReorderRelative::new(z_ids.clone(), true)),
            ZOrder::Backward => Box::new(ReorderRelative::new(z_ids.clone(), false)),
        };
        cmds.push(cmd);
        changed_ids.extend(z_ids.iter().copied());
    }
    if let Some(group) = patch.group {
        if group {
            if targets.len() < 2 {
                return Err("'group': true requires at least 2 target items".to_string());
            }
            if let Some(cmd) = SetGroup::group(scene, targets) {
                cmds.push(Box::new(cmd));
                changed_ids.extend(targets.iter().copied());
            }
        } else {
            let grouped: Vec<ItemId> = targets
                .iter()
                .copied()
                .filter(|id| scene.get_item(id).is_some_and(|it| it.group_id.is_some()))
                .collect();
            if !grouped.is_empty() {
                if let Some(cmd) = SetGroup::ungroup(scene, targets) {
                    cmds.push(Box::new(cmd));
                    changed_ids.extend(grouped);
                }
            }
        }
    }

    Ok(Plan {
        commands: cmds,
        changed_ids,
    })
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
    }
}
