//! 通用 `update` 命令：按 id / 选区批量更新已有元素属性。
//!
//! 契约见 `.agents/specs/mcp-protocol.md` §6：
//! - 先完整校验（字段名 / 类型 / 范围 / 目标存在）再构造命令，任一错误不改文档；
//! - 字段按 kind 适用：作用于支持它的目标；某字段在所有目标上都不适用则报错；
//! - 多字段 / 多目标按命令类型合计成批量快照，整次调用装入一条 [`MultiCommand`]
//!   （一条 undo 记录，含 Shape 改色的跟随填充 / 绑定文字联动）；
//! - 值全与现状相同 → 不入 undo，返回 `changed: false`。

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::commands::{
    ArrowHeads, Command, EditTextContent, FillState, FreedrawStyle, MultiCommand, ReorderItems,
    ReorderRelative, SetArrowHeads, SetClosed, SetCurveType, SetFrameNumber, SetFreedrawStyle,
    SetGroup, SetLink, SetPixmapStyle, SetRoundness, SetShapeFill, SetSloppiness, SetStrokeStyle,
    SetTextStyle,
};
use crate::item::{sanitize_link, ItemId, ItemKind};
use crate::rpc::doc::RpcDoc;
use crate::rpc::protocol;
use crate::shape::{
    ArrowHeadStyle, CurveType, DashStyle, FillStyle, FontFamily, PixmapStyle, ShapeType,
    Sloppiness, StrokeStyle, TextAlignH, TextAlignV, TextStyle,
};

/// 除 `cmd` / `req_id` / `ids` 外的全部可更新字段（与 `tools.rs` 的 schema 同源）。
const FIELDS: &[&str] = &[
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
];

#[derive(Debug, Clone, Copy)]
enum ZOrder {
    Front,
    Back,
    Forward,
    Backward,
}

#[derive(Default)]
struct Fields {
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

impl Fields {
    fn parse(req: &Value) -> Result<Self, String> {
        let Some(obj) = req.as_object() else {
            return Err("update request must be a JSON object".to_string());
        };
        for key in obj.keys() {
            if !matches!(key.as_str(), "cmd" | "req_id" | "ids") && !FIELDS.contains(&key.as_str())
            {
                return Err(format!(
                    "unknown update field '{key}' (supported: {})",
                    FIELDS.join(", ")
                ));
            }
        }
        let mut f = Fields::default();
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
    protocol::parse_color(v).map_err(|e| format!("invalid '{key}': {e}"))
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

/// 更新已有元素属性。永不 panic；任何错误在入栈前返回，文档保持原样。
pub(super) fn run(doc: &mut impl RpcDoc, req: &Value) -> Result<Value, String> {
    let fields = Fields::parse(req)?;
    if fields.present.is_empty() {
        return Err(format!(
            "update requires at least one property field (supported: {})",
            FIELDS.join(", ")
        ));
    }

    let ids = protocol::opt_ids(req)?;
    let mut targets: Vec<ItemId> = match ids {
        Some(v) => v,
        None => doc.session().scene.selection.iter().copied().collect(),
    };
    if targets.is_empty() {
        return Err("no ids given and selection is empty".to_string());
    }
    let mut seen = HashSet::new();
    targets.retain(|id| seen.insert(*id));
    for id in &targets {
        if doc.session().scene.get_item(id).is_none() {
            return Err(format!("no item with id {id}"));
        }
    }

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

    for &id in &targets {
        let item = doc
            .session()
            .scene
            .get_item(&id)
            .expect("targets validated above");

        if let Some(new_link) = &fields.link {
            supported.insert("link");
            if &item.link != new_link {
                links.push((id, item.link.clone(), new_link.clone()));
                changed_ids.insert(id);
            }
        }
        if fields.z_order.is_some() && !item.is_frame() {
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
                if let Some(c) = fields.color {
                    supported.insert("color");
                    new_stroke.color = c;
                }
                if let Some(w) = fields.stroke_width {
                    supported.insert("stroke_width");
                    new_stroke.width = w;
                }
                if let Some(d) = fields.dash {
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
                let final_closed = fields.closed.unwrap_or(*closed);
                let fillable = match shape_type {
                    ShapeType::Rectangle | ShapeType::Ellipse | ShapeType::Diamond => true,
                    ShapeType::Polyline => final_closed,
                    ShapeType::Elbow => false,
                };
                let mut new_color = *fill;
                let mut new_style = *fill_style;
                let mut new_follow = *fill_follow_stroke;
                if fillable {
                    if let Some(f) = fields.fill {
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
                    if let Some(s) = fields.fill_style {
                        if new_color.is_some() {
                            supported.insert("fill_style");
                            new_style = s;
                        }
                    }
                }
                // 描边色跟随填充（仅旧态跟随、无显式 fill 时；保留 alpha）。
                if fields.color.is_some()
                    && new_stroke.color != stroke.color
                    && fields.fill.is_none()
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

                if let Some(s) = fields.sloppiness {
                    supported.insert("sloppiness");
                    if s != *sloppiness {
                        shape_sloppiness.push((id, *sloppiness, s));
                        changed_ids.insert(id);
                    }
                }
                if let Some(r) = fields.roundness {
                    if matches!(shape_type, ShapeType::Rectangle | ShapeType::Elbow) {
                        supported.insert("roundness");
                        if r != *roundness {
                            shape_roundness.push((id, *roundness, r));
                            changed_ids.insert(id);
                        }
                    }
                }
                if let Some(b) = fields.closed {
                    if matches!(shape_type, ShapeType::Polyline) {
                        supported.insert("closed");
                        if b != *closed {
                            shape_closed.push((id, *closed, b));
                            changed_ids.insert(id);
                        }
                    }
                }
                if let Some(ct) = fields.curve_type {
                    if matches!(shape_type, ShapeType::Polyline) {
                        supported.insert("curve_type");
                        if ct != *curve_type {
                            shape_curves.push((id, *curve_type, ct));
                            changed_ids.insert(id);
                        }
                    }
                }
                if (fields.start_arrow.is_some() || fields.end_arrow.is_some())
                    && matches!(shape_type, ShapeType::Polyline | ShapeType::Elbow)
                {
                    if fields.start_arrow.is_some() {
                        supported.insert("start_arrow");
                    }
                    if fields.end_arrow.is_some() {
                        supported.insert("end_arrow");
                    }
                    let old_heads = ArrowHeads {
                        start: *start_arrow,
                        end: *end_arrow,
                    };
                    let new_heads = ArrowHeads {
                        start: fields.start_arrow.unwrap_or(*start_arrow),
                        end: fields.end_arrow.unwrap_or(*end_arrow),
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
                if let Some(c) = fields.color {
                    supported.insert("color");
                    new_style.color = c;
                    // 明确手选文字色 → 脱离"跟随容器描边"（同 GUI）。
                    new_style.follow_stroke = false;
                    explicit_text_colors.insert(id);
                }
                if let Some(size) = fields.font_size {
                    supported.insert("font_size");
                    new_style.font_size = size;
                }
                if let Some(bg) = fields.background {
                    supported.insert("background");
                    new_style.background = bg;
                }
                if let Some(ff) = fields.font_family {
                    supported.insert("font_family");
                    new_style.font_family = ff;
                }
                if let Some(ah) = fields.align_h {
                    supported.insert("align_h");
                    new_style.align_h = ah;
                }
                if let Some(av) = fields.align_v {
                    supported.insert("align_v");
                    new_style.align_v = av;
                }
                if new_style != old_style {
                    upsert_text_style(&mut text_styles, id, old_style, new_style);
                    changed_ids.insert(id);
                }
                if let Some(new_text) = &fields.text {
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
                if let Some(c) = fields.color {
                    supported.insert("color");
                    new_style.color = c;
                }
                if let Some(w) = fields.stroke_width {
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
                if let Some(o) = fields.opacity {
                    supported.insert("opacity");
                    new_style.opacity = o;
                }
                if let Some(g) = fields.grayscale {
                    supported.insert("grayscale");
                    new_style.grayscale = g;
                }
                if new_style != old_style {
                    pixmap_styles.push((id, old_style, new_style));
                    changed_ids.insert(id);
                }
            }
            ItemKind::Frame { number, .. } => {
                if let Some(n) = fields.number {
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

    if fields.group.is_some() {
        supported.insert("group");
    }
    for &name in &fields.present {
        if !supported.contains(name) {
            let mut kinds: Vec<&str> = targets
                .iter()
                .filter_map(|id| {
                    doc.session()
                        .scene
                        .get_item(id)
                        .map(|it| kind_name(&it.kind))
                })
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
        let bound: Vec<ItemId> = doc
            .session()
            .scene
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
            let Some(old_style) = doc
                .session()
                .scene
                .get_item(&tid)
                .and_then(|t| t.kind.text_style())
            else {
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
    if let Some(z) = fields.z_order {
        z_ids.sort_by_key(|id| doc.session().scene.get_item(id).map_or(0, |it| it.z));
        let cmd: Box<dyn Command> = match z {
            ZOrder::Front => Box::new(ReorderItems::new(z_ids.clone(), true)),
            ZOrder::Back => Box::new(ReorderItems::new(z_ids.clone(), false)),
            ZOrder::Forward => Box::new(ReorderRelative::new(z_ids.clone(), true)),
            ZOrder::Backward => Box::new(ReorderRelative::new(z_ids.clone(), false)),
        };
        cmds.push(cmd);
        changed_ids.extend(z_ids.iter().copied());
    }
    if let Some(group) = fields.group {
        if group {
            if targets.len() < 2 {
                return Err("'group': true requires at least 2 target items".to_string());
            }
            if let Some(cmd) = SetGroup::group(&doc.session().scene, &targets) {
                cmds.push(Box::new(cmd));
                changed_ids.extend(targets.iter().copied());
            }
        } else {
            let grouped: Vec<ItemId> = targets
                .iter()
                .copied()
                .filter(|id| {
                    doc.session()
                        .scene
                        .get_item(id)
                        .is_some_and(|it| it.group_id.is_some())
                })
                .collect();
            if !grouped.is_empty() {
                if let Some(cmd) = SetGroup::ungroup(&doc.session().scene, &targets) {
                    cmds.push(Box::new(cmd));
                    changed_ids.extend(grouped);
                }
            }
        }
    }

    let changed = !cmds.is_empty();
    if changed {
        doc.session().push(Box::new(MultiCommand::new(cmds)));
    }
    let updated = if changed { changed_ids.len() } else { 0 };
    Ok(json!({ "updated": updated, "changed": changed }))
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
    use crate::commands::AddItem;
    use crate::item::Item;
    use crate::rpc::dispatch::dispatch;
    use crate::rpc::test_support::TestDoc;
    use crate::shape::{DashStyle, FillStyle, FontFamily, Sloppiness, TextAlignH, TextAlignV};

    fn id_from(resp: &Value) -> ItemId {
        protocol::parse_id(resp["id"].as_str().expect("id")).expect("uuid")
    }

    fn add_shape(doc: &mut TestDoc, shape: &str, w: f32, h: f32) -> ItemId {
        let resp = dispatch(
            doc,
            &json!({"cmd": "add_shape", "shape": shape, "w": w, "h": h}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        id_from(&resp)
    }

    fn push_item(doc: &mut TestDoc, item: Item) -> ItemId {
        let id = item.id;
        doc.session.push(Box::new(AddItem::new(item)));
        id
    }

    fn undo_len(doc: &mut TestDoc) -> usize {
        doc.session.undo_stack.undo_len()
    }

    #[test]
    fn link_set_replace_clear_and_undo() {
        let mut doc = TestDoc::new();
        let id = add_shape(&mut doc, "rectangle", 100.0, 50.0);
        let id_str = id.to_string();

        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "link": "  https://example.com/a  "}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 1);
        assert_eq!(resp["changed"], true);
        assert_eq!(
            doc.session.scene.get_item(&id).unwrap().link.as_deref(),
            Some("https://example.com/a")
        );
        // list 摘要可读到 link
        let listed = dispatch(&mut doc, &json!({"cmd": "list", "ids": [id_str]}));
        assert_eq!(listed["items"][0]["link"], "https://example.com/a");

        // 空串等价清除
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "link": "   "}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["changed"], true);
        assert_eq!(doc.session.scene.get_item(&id).unwrap().link, None);

        // 一条 undo 回到设置后，再一条回到无链接
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        assert_eq!(
            doc.session.scene.get_item(&id).unwrap().link.as_deref(),
            Some("https://example.com/a")
        );
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        assert_eq!(doc.session.scene.get_item(&id).unwrap().link, None);
    }

    #[test]
    fn multi_field_update_is_one_undo_and_roundtrips() {
        let mut doc = TestDoc::new();
        let id = add_shape(&mut doc, "rectangle", 100.0, 50.0);
        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [id.to_string()],
                "color": "#ff0000",
                "stroke_width": 7.0,
                "dash": "dashed",
                "fill": "#00ff00",
                "fill_style": "hachure",
                "sloppiness": "artist",
                "roundness": 0.5
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 1);
        assert_eq!(undo_len(&mut doc), before + 1, "多字段合成一条 undo");

        let item = doc.session.scene.get_item(&id).unwrap();
        let ItemKind::Shape {
            stroke,
            fill,
            fill_style,
            fill_follow_stroke,
            sloppiness,
            roundness,
            seed,
            ..
        } = &item.kind
        else {
            panic!("shape expected");
        };
        assert_eq!(stroke.color, [255, 0, 0, 255]);
        assert_eq!(stroke.width, 7.0);
        assert_eq!(stroke.dash, DashStyle::Dashed);
        assert_eq!(*fill, Some([0, 255, 0, 255]));
        assert!(!*fill_follow_stroke, "显式填充色解除跟随");
        assert_eq!(*fill_style, FillStyle::Hachure);
        assert_eq!(*sloppiness, Sloppiness::Artist);
        assert_eq!(*roundness, 0.5);
        assert_ne!(*seed, 0, "非 Off 档位生成抖动种子");

        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        let item = doc.session.scene.get_item(&id).unwrap();
        let ItemKind::Shape {
            stroke,
            fill,
            fill_style,
            fill_follow_stroke,
            sloppiness,
            roundness,
            ..
        } = &item.kind
        else {
            panic!("shape expected");
        };
        assert_eq!(stroke, &StrokeStyle::default());
        assert_eq!(*fill, None);
        assert_eq!(*fill_style, FillStyle::Solid);
        assert!(*fill_follow_stroke);
        assert_eq!(*sloppiness, Sloppiness::Off);
        assert_eq!(*roundness, 0.0);
    }

    #[test]
    fn shape_color_follows_fill_and_bound_text_in_one_undo() {
        let mut doc = TestDoc::new();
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
        let shape_id = push_item(&mut doc, shape);
        let text = Item::new_text_in(
            "label".to_string(),
            50.0,
            25.0,
            16.0,
            [10, 20, 30, 255],
            shape_id,
        );
        let text_id = push_item(&mut doc, text);
        let before = undo_len(&mut doc);

        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [shape_id.to_string()], "color": "#ff0000"}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 1, "联动项不计入 updated");
        assert_eq!(undo_len(&mut doc), before + 1);

        let ItemKind::Shape { stroke, fill, .. } =
            &doc.session.scene.get_item(&shape_id).unwrap().kind
        else {
            panic!("shape");
        };
        assert_eq!(stroke.color, [255, 0, 0, 255]);
        assert_eq!(*fill, Some([255, 0, 0, 128]), "填充 RGB 跟随、alpha 保留");
        let text_style = doc
            .session
            .scene
            .get_item(&text_id)
            .unwrap()
            .kind
            .text_style()
            .unwrap();
        assert_eq!(text_style.color, [255, 0, 0, 255], "绑定文字跟随描边色");
        assert!(text_style.follow_stroke);

        // 一条 undo 同时回滚描边、填充、绑定文字
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        let ItemKind::Shape { stroke, fill, .. } =
            &doc.session.scene.get_item(&shape_id).unwrap().kind
        else {
            panic!("shape");
        };
        assert_eq!(stroke.color, StrokeStyle::default().color);
        assert_eq!(*fill, Some([10, 20, 30, 128]));
        let text_style = doc
            .session
            .scene
            .get_item(&text_id)
            .unwrap()
            .kind
            .text_style()
            .unwrap();
        assert_eq!(text_style.color, [10, 20, 30, 255]);

        // 同请求显式 fill 优先：不跟随描边色，且解除 fill_follow_stroke
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [shape_id.to_string()],
                "color": "#0000ff",
                "fill": "#00ff00"
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let ItemKind::Shape {
            stroke,
            fill,
            fill_follow_stroke,
            ..
        } = &doc.session.scene.get_item(&shape_id).unwrap().kind
        else {
            panic!("shape");
        };
        assert_eq!(stroke.color, [0, 0, 255, 255]);
        assert_eq!(*fill, Some([0, 255, 0, 255]));
        assert!(!*fill_follow_stroke);
    }

    #[test]
    fn text_color_sets_follow_false_and_fields_update_together() {
        let mut doc = TestDoc::new();
        let shape = Item::new_shape(
            ShapeType::Rectangle,
            (120.0, 60.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let shape_id = push_item(&mut doc, shape);
        let text = Item::new_text_in(
            "old".to_string(),
            60.0,
            30.0,
            16.0,
            [10, 20, 30, 255],
            shape_id,
        );
        let text_id = push_item(&mut doc, text);
        let before = undo_len(&mut doc);

        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [text_id.to_string()],
                "text": "new",
                "font_size": 32.0,
                "color": "#112233",
                "background": [1, 2, 3, 4],
                "font_family": "handwriting",
                "align_h": "right",
                "align_v": "bottom"
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 1);
        assert_eq!(undo_len(&mut doc), before + 1);
        let item = doc.session.scene.get_item(&text_id).unwrap();
        let ItemKind::Text { content, .. } = &item.kind else {
            panic!("text");
        };
        assert_eq!(content, "new");
        let style = item.kind.text_style().unwrap();
        assert_eq!(style.font_size, 32.0);
        assert_eq!(style.color, [17, 34, 51, 255]);
        assert!(!style.follow_stroke, "手选文字色脱离跟随");
        assert_eq!(style.background, Some([1, 2, 3, 4]));
        assert_eq!(style.font_family, FontFamily::Handwriting);
        assert_eq!(style.align_h, TextAlignH::Right);
        assert_eq!(style.align_v, TextAlignV::Bottom);

        // background: null 清背景；与 undo 往返
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [text_id.to_string()], "background": null}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(
            doc.session
                .scene
                .get_item(&text_id)
                .unwrap()
                .kind
                .text_style()
                .unwrap()
                .background,
            None
        );
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        assert_eq!(
            doc.session
                .scene
                .get_item(&text_id)
                .unwrap()
                .kind
                .text_style()
                .unwrap()
                .background,
            Some([1, 2, 3, 4])
        );
    }

    #[test]
    fn polyline_and_elbow_properties() {
        let mut doc = TestDoc::new();
        let poly = Item::new_polyline(
            vec![(0.0, 0.0), (50.0, 20.0)],
            (50.0, 20.0),
            None,
            None,
            false,
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        let poly_id = push_item(&mut doc, poly);
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [poly_id.to_string()],
                "closed": true,
                "fill": "#00ff00",
                "fill_style": "dots",
                "curve_type": "curved",
                "start_arrow": "arrow",
                "end_arrow": "triangle_outline"
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let ItemKind::Shape {
            closed,
            fill,
            fill_style,
            curve_type,
            start_arrow,
            end_arrow,
            ..
        } = &doc.session.scene.get_item(&poly_id).unwrap().kind
        else {
            panic!("polyline");
        };
        assert!(*closed);
        assert_eq!(*fill, Some([0, 255, 0, 255]));
        assert_eq!(*fill_style, FillStyle::Dots);
        assert_eq!(*curve_type, CurveType::Curved);
        assert_eq!(*start_arrow, Some(ArrowHeadStyle::Arrow));
        assert_eq!(*end_arrow, Some(ArrowHeadStyle::TriangleOutline));

        // null 移除箭头
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [poly_id.to_string()],
                "start_arrow": null
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let ItemKind::Shape { start_arrow, .. } =
            &doc.session.scene.get_item(&poly_id).unwrap().kind
        else {
            panic!("polyline");
        };
        assert_eq!(*start_arrow, None);

        // 开放折线 fill 不适用（错误不改文档、不入 undo）
        let open = Item::new_polyline(
            vec![(0.0, 0.0), (10.0, 10.0)],
            (10.0, 10.0),
            None,
            None,
            false,
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        let open_id = push_item(&mut doc, open);
        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [open_id.to_string()], "fill": "#ff0000"}),
        );
        assert_eq!(resp["ok"], false);
        assert!(
            resp["error"]
                .as_str()
                .unwrap_or_default()
                .contains("does not apply"),
            "{resp}"
        );
        assert_eq!(undo_len(&mut doc), before);
        let ItemKind::Shape { fill, .. } = &doc.session.scene.get_item(&open_id).unwrap().kind
        else {
            panic!("polyline");
        };
        assert_eq!(*fill, None);

        // elapsed / elbow：箭头 + 圆角可用，fill 不适用
        let elbow = Item::new_elbow(
            vec![(0.0, 0.0), (60.0, 0.0)],
            (60.0, 0.0),
            None,
            None,
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        let elbow_id = push_item(&mut doc, elbow);
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [elbow_id.to_string()],
                "start_arrow": "dot",
                "roundness": 0.25
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [elbow_id.to_string()], "fill": "#ff0000"}),
        );
        assert_eq!(resp["ok"], false);
    }

    #[test]
    fn pixmap_and_frame_properties() {
        let mut doc = TestDoc::new();
        let pix = Item::new_pixmap(7, Some("a.png".to_string()), (200, 100), 0.0, 0.0, 1.0, 1.0);
        let pix_id = push_item(&mut doc, pix);
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [pix_id.to_string()],
                "opacity": 0.5,
                "grayscale": true
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let ItemKind::Pixmap {
            opacity, grayscale, ..
        } = &doc.session.scene.get_item(&pix_id).unwrap().kind
        else {
            panic!("pixmap");
        };
        assert_eq!(*opacity, 0.5);
        assert!(*grayscale);
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        let ItemKind::Pixmap {
            opacity, grayscale, ..
        } = &doc.session.scene.get_item(&pix_id).unwrap().kind
        else {
            panic!("pixmap");
        };
        assert_eq!(*opacity, 1.0);
        assert!(!*grayscale);

        let frame = Item::new_frame(1, (800.0, 600.0), 0.0, 0.0, None);
        let frame_id = push_item(&mut doc, frame);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [frame_id.to_string()], "number": 3}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let ItemKind::Frame { number, .. } = &doc.session.scene.get_item(&frame_id).unwrap().kind
        else {
            panic!("frame");
        };
        assert_eq!(*number, 3);

        // 非法取值先报错，不改文档
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [pix_id.to_string()], "opacity": 1.5}),
        );
        assert_eq!(resp["ok"], false);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [frame_id.to_string()], "number": 1.5}),
        );
        assert_eq!(resp["ok"], false);
    }

    #[test]
    fn mixed_selection_common_fields_and_validation_errors() {
        let mut doc = TestDoc::new();
        let shape = Item::new_shape(
            ShapeType::Rectangle,
            (10.0, 10.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let shape_id = push_item(&mut doc, shape);
        let text = Item::new_text("hi".to_string(), 0.0, 0.0, 20.0, [30, 30, 30, 255]);
        let text_id = push_item(&mut doc, text);
        let ink = Item::new_freedraw(
            &[(0.0, 0.0), (10.0, 10.0)],
            &[1.0, 1.0],
            4.0,
            [0, 0, 0, 255],
        );
        let ink_id = push_item(&mut doc, ink);
        let all = json!([
            shape_id.to_string(),
            text_id.to_string(),
            ink_id.to_string()
        ]);

        // color 跨 shape/text/freedraw；stroke_width 跨 shape/freedraw；text 忽略
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": all, "color": "#112233", "stroke_width": 6.0}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 3);
        let ItemKind::Shape { stroke, .. } = &doc.session.scene.get_item(&shape_id).unwrap().kind
        else {
            panic!("shape");
        };
        assert_eq!(stroke.color, [17, 34, 51, 255]);
        assert_eq!(stroke.width, 6.0);
        let text_style = doc
            .session
            .scene
            .get_item(&text_id)
            .unwrap()
            .kind
            .text_style()
            .unwrap();
        assert_eq!(text_style.color, [17, 34, 51, 255]);
        let ItemKind::Freedraw {
            color,
            stroke_width,
            ..
        } = &doc.session.scene.get_item(&ink_id).unwrap().kind
        else {
            panic!("freedraw");
        };
        assert_eq!(*color, [17, 34, 51, 255]);
        assert_eq!(*stroke_width, 6.0);

        let before = undo_len(&mut doc);
        // 字段在所有目标上都不适用 → 报错且不入 undo
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": all, "opacity": 0.5}),
        );
        assert_eq!(resp["ok"], false);
        assert!(
            resp["error"]
                .as_str()
                .unwrap_or_default()
                .contains("does not apply"),
            "{resp}"
        );
        assert_eq!(undo_len(&mut doc), before);

        // 未知字段 / 空更新 / 缺目标
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [shape_id.to_string()], "bogus": 1}),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("unknown update field"));
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [shape_id.to_string()]}),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("at least one property"));
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": ["00000000-0000-0000-0000-000000000000"],
                "link": "https://x.y"
            }),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("no item with id"));

        // 值全同 → 不入 undo
        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": all, "color": "#112233", "stroke_width": 6.0}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["changed"], false);
        assert_eq!(resp["updated"], 0);
        assert_eq!(undo_len(&mut doc), before);

        // 选区回退：不传 ids 用当前选区
        let _ = dispatch(
            &mut doc,
            &json!({"cmd": "select", "ids": [text_id.to_string()]}),
        );
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "link": "https://selection.example"}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(
            doc.session
                .scene
                .get_item(&text_id)
                .unwrap()
                .link
                .as_deref(),
            Some("https://selection.example")
        );

        // 校验失败（值非法）先于写入：合法字段与非法字段混传时不改任何字段
        let before = undo_len(&mut doc);
        let old_link = doc.session.scene.get_item(&shape_id).unwrap().link.clone();
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [shape_id.to_string()],
                "link": "https://should-not-apply.example",
                "stroke_width": 0.0
            }),
        );
        assert_eq!(resp["ok"], false);
        assert_eq!(
            doc.session.scene.get_item(&shape_id).unwrap().link,
            old_link
        );
        assert_eq!(undo_len(&mut doc), before);
    }

    #[test]
    fn z_order_and_group() {
        let mut doc = TestDoc::new();
        let a = add_shape(&mut doc, "rectangle", 10.0, 10.0);
        let b = add_shape(&mut doc, "rectangle", 10.0, 10.0);
        let c = add_shape(&mut doc, "rectangle", 10.0, 10.0);
        let z = |doc: &mut TestDoc, id: ItemId| doc.session.scene.get_item(&id).unwrap().z;
        assert!(z(&mut doc, a) < z(&mut doc, b) && z(&mut doc, b) < z(&mut doc, c));

        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [a.to_string()], "z_order": "front"}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert!(z(&mut doc, a) > z(&mut doc, c));
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [a.to_string()], "z_order": "back"}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert!(z(&mut doc, a) < z(&mut doc, b));
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [a.to_string()], "z_order": "forward"}),
        );
        assert_eq!(resp["ok"], true, "{resp}");

        // 编组 / 解组
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [a.to_string(), b.to_string()], "group": true}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 2);
        let ga = doc.session.scene.get_item(&a).unwrap().group_id;
        let gb = doc.session.scene.get_item(&b).unwrap().group_id;
        assert!(ga.is_some() && ga == gb);

        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [a.to_string()], "group": false}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 1);
        assert_eq!(doc.session.scene.get_item(&a).unwrap().group_id, None);
        assert_eq!(doc.session.scene.get_item(&b).unwrap().group_id, gb);

        // 单目标 group:true 报错且不改文档
        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [c.to_string()], "group": true}),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("at least 2"));
        assert_eq!(undo_len(&mut doc), before);

        // Frame 不参与 z_order
        let frame = Item::new_frame(1, (800.0, 600.0), 0.0, 0.0, None);
        let frame_id = push_item(&mut doc, frame);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [frame_id.to_string()], "z_order": "front"}),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("does not apply"));
    }

    #[test]
    fn fill_null_clears_and_fill_style_requires_fill() {
        let mut doc = TestDoc::new();
        let id = add_shape(&mut doc, "rectangle", 40.0, 30.0);
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [id.to_string()],
                "fill": "#00ff00",
                "fill_style": "hachure"
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let ItemKind::Shape {
            fill, fill_style, ..
        } = &doc.session.scene.get_item(&id).unwrap().kind
        else {
            panic!("shape");
        };
        assert_eq!(*fill, Some([0, 255, 0, 255]));
        assert_eq!(*fill_style, FillStyle::Hachure);

        // 显式 null 清填充并复位样式；可 undo 回滚
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id.to_string()], "fill": null}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let ItemKind::Shape {
            fill, fill_style, ..
        } = &doc.session.scene.get_item(&id).unwrap().kind
        else {
            panic!("shape");
        };
        assert_eq!(*fill, None);
        assert_eq!(*fill_style, FillStyle::Solid);
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        let ItemKind::Shape {
            fill, fill_style, ..
        } = &doc.session.scene.get_item(&id).unwrap().kind
        else {
            panic!("shape");
        };
        assert_eq!(*fill, Some([0, 255, 0, 255]));
        assert_eq!(*fill_style, FillStyle::Hachure);

        // 无填充图形只给 fill_style → 不适用错误，不改文档、不入 undo
        let bare = add_shape(&mut doc, "rectangle", 20.0, 20.0);
        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [bare.to_string()], "fill_style": "dots"}),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("does not apply"));
        assert_eq!(undo_len(&mut doc), before);
        let ItemKind::Shape { fill, .. } = &doc.session.scene.get_item(&bare).unwrap().kind else {
            panic!("shape");
        };
        assert_eq!(*fill, None);
    }
}
