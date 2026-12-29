//! 几何变换类操作：`move` / `rotate` / `scale` / `flip`。

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::rpc::RpcError;

use super::{ids_property, req_enum, req_number, targets, OpSpec, OpsHost};
use crate::commands::{Command, FlipItems, MoveItems, MultiCommand, SetTextStyle, TransformItem};
use crate::item::{ItemId, ItemKind, TEXT_FONT_SIZE_MAX, TEXT_FONT_SIZE_MIN};
use crate::session::Session;
use crate::spaces::{CanvasPoint, CanvasRect, CanvasVector};
use crate::transform::Transform;

pub(super) fn specs() -> Vec<OpSpec> {
    vec![move_op(), rotate_op(), scale_op(), flip_op()]
}

fn move_op() -> OpSpec {
    OpSpec {
        name: "move",
        description: "Move items by (dx, dy) in canvas coordinates. Targets: 'ids' or the \
current selection. One undo step.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "ids": ids_property(),
                "dx": {"type": "number", "description": "Delta x in canvas px"},
                "dy": {"type": "number", "description": "Delta y in canvas px"}
            },
            "required": ["dx", "dy"]
        }),
        read_only: false,
        destructive: false,
        execute: |host, req| move_run(host, req).map_err(RpcError::from),
    }
}

fn rotate_op() -> OpSpec {
    OpSpec {
        name: "rotate",
        description: "Rotate items by 'angle' degrees (clockwise positive) around the common \
visual center of all participating items (a single item rotates around its own center). \
Applies to all kinds; bound text follows its container and is skipped. One undo step. \
Returns {rotated, angle}.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "ids": ids_property(),
                "angle": {
                    "type": "number",
                    "description": "Rotation delta in degrees (clockwise positive)"
                }
            },
            "required": ["angle"]
        }),
        read_only: false,
        destructive: false,
        execute: |host, req| rotate_run(host, req).map_err(RpcError::from),
    }
}

fn scale_op() -> OpSpec {
    OpSpec {
        name: "scale",
        description: "Scale items uniformly by 'factor' (> 0) around the common visual center \
of all participating items. Regular items scale their transform and position; free text \
scales its font size and position; bound text follows its container and is skipped. \
factor = 1 changes nothing. One undo step. Returns {scaled, factor}.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "ids": ids_property(),
                "factor": {
                    "type": "number",
                    "exclusiveMinimum": 0,
                    "description": "Uniform scale factor (> 0)"
                }
            },
            "required": ["factor"]
        }),
        read_only: false,
        destructive: false,
        execute: |host, req| scale_run(host, req).map_err(RpcError::from),
    }
}

fn flip_op() -> OpSpec {
    OpSpec {
        name: "flip",
        description: "Flip items horizontally or vertically by toggling the flip flag. Text \
items have no mirror semantics and are skipped; the call fails when no target can be \
flipped. One undo step. Returns {flipped, axis}.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "ids": ids_property(),
                "axis": {
                    "type": "string",
                    "enum": ["horizontal", "vertical"],
                    "description": "Flip axis: 'horizontal' mirrors left/right, 'vertical' mirrors top/bottom"
                }
            },
            "required": ["axis"]
        }),
        read_only: false,
        destructive: false,
        execute: |host, req| flip_run(host, req).map_err(RpcError::from),
    }
}

// ─────────────────────────── 实现 ───────────────────────────

fn move_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let session = host.session();
    let ids = targets(session, req)?;
    let dx = req_number(req, "dx")?;
    let dy = req_number(req, "dy")?;
    let n = ids.len();
    session.push(Box::new(
        MoveItems::new(ids, CanvasVector::new(dx, dy)).with_preview_applied(false),
    ));
    Ok(json!({ "moved": n, "dx": dx, "dy": dy }))
}

/// 参与目标视觉包围盒（AABB 并集）中心。
fn visual_center(session: &Session, ids: &[ItemId]) -> Option<CanvasPoint> {
    let mut bounds: Option<CanvasRect> = None;
    for id in ids {
        let Some(item) = session.scene.get_item(id) else {
            continue;
        };
        let r = item.bounding_rect();
        bounds = Some(match bounds {
            Some(b) => b.union(&r),
            None => r,
        });
    }
    bounds.map(|b| CanvasPoint::new((b.min_x() + b.max_x()) * 0.5, (b.min_y() + b.max_y()) * 0.5))
}

/// 逆时针/顺时针按 `angle`（弧度，屏幕坐标 y 向下，正角 = 视觉顺时针）旋转向量。
fn rotate_vector(v: CanvasVector, angle: f32) -> CanvasVector {
    let (sin, cos) = angle.sin_cos();
    CanvasVector::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos)
}

fn non_bound_targets(session: &Session, ids: &[ItemId]) -> Vec<ItemId> {
    ids.iter()
        .copied()
        .filter(|id| {
            session
                .scene
                .get_item(id)
                .is_some_and(|it| !session.scene.is_bound_text(it))
        })
        .collect()
}

fn push_transforms(session: &mut Session, changes: Vec<(ItemId, Transform, Transform)>) -> usize {
    let n = changes.len();
    if n == 0 {
        return 0;
    }
    let cmds: Vec<Box<dyn Command>> = changes
        .into_iter()
        .map(|(id, old, new)| {
            Box::new(TransformItem::new(id, old, new).with_preview_applied(false))
                as Box<dyn Command>
        })
        .collect();
    session.push(Box::new(MultiCommand::new(cmds)));
    n
}

fn rotate_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let session = host.session();
    let ids = targets(session, req)?;
    let angle_deg = req_number(req, "angle")?;
    let eligible = non_bound_targets(session, &ids);
    if eligible.is_empty() {
        return Err("no rotatable targets (bound text follows its container)".to_string());
    }
    if angle_deg.abs() < 1e-6 {
        return Ok(json!({ "rotated": 0, "angle": angle_deg }));
    }
    let center = visual_center(session, &eligible)
        .ok_or_else(|| "cannot compute rotation center".to_string())?;
    let delta = angle_deg.to_radians();
    let mut changes: Vec<(ItemId, Transform, Transform)> = Vec::new();
    for id in &eligible {
        let Some(item) = session.scene.get_item(id) else {
            continue;
        };
        let before_center = item.canvas_center();
        // 绕自身视觉中心旋转（补偿 pos）后，再把视觉中心绕公共中心公转。
        let mut new_tf = item.transform_with_rotation(item.transform.rotation + delta);
        let target_center = center + rotate_vector(before_center - center, delta);
        new_tf.pos += target_center - before_center;
        if new_tf != item.transform {
            changes.push((*id, item.transform, new_tf));
        }
    }
    let rotated = push_transforms(session, changes);
    Ok(json!({ "rotated": rotated, "angle": angle_deg }))
}

fn scale_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let session = host.session();
    let ids = targets(session, req)?;
    let factor = req_number(req, "factor")?;
    if factor <= 0.0 {
        return Err("'factor' must be a positive finite number".to_string());
    }
    let eligible = non_bound_targets(session, &ids);
    if eligible.is_empty() {
        return Err("no scalable targets (bound text follows its container)".to_string());
    }
    if (factor - 1.0).abs() < 1e-6 {
        return Ok(json!({ "scaled": 0, "factor": factor }));
    }
    let center = visual_center(session, &eligible)
        .ok_or_else(|| "cannot compute scale center".to_string())?;
    let mut transforms: Vec<(ItemId, Transform, Transform)> = Vec::new();
    let mut text_styles: Vec<(ItemId, crate::shape::TextStyle, crate::shape::TextStyle)> =
        Vec::new();
    let mut changed: HashSet<ItemId> = HashSet::new();
    for id in &eligible {
        let Some(item) = session.scene.get_item(id) else {
            continue;
        };
        let old_tf = item.transform;
        let scaled_pos = CanvasVector::new(
            center.x + (old_tf.pos.x - center.x) * factor,
            center.y + (old_tf.pos.y - center.y) * factor,
        );
        if let ItemKind::Text { .. } = &item.kind {
            let Some(old_style) = item.kind.text_style() else {
                continue;
            };
            let new_size =
                (old_style.font_size * factor).clamp(TEXT_FONT_SIZE_MIN, TEXT_FONT_SIZE_MAX);
            if (new_size - old_style.font_size).abs() > 1e-4 {
                let mut new_style = old_style;
                new_style.font_size = new_size;
                text_styles.push((*id, old_style, new_style));
                changed.insert(*id);
            }
            if (scaled_pos - old_tf.pos).length() > 1e-4 {
                let mut new_tf = old_tf;
                new_tf.pos = scaled_pos;
                transforms.push((*id, old_tf, new_tf));
                changed.insert(*id);
            }
        } else {
            let mut new_tf = old_tf;
            new_tf.scale.x *= factor;
            new_tf.scale.y *= factor;
            new_tf.pos = scaled_pos;
            if new_tf != old_tf {
                transforms.push((*id, old_tf, new_tf));
                changed.insert(*id);
            }
        }
    }
    let scaled = changed.len();
    if !transforms.is_empty() || !text_styles.is_empty() {
        let mut cmds: Vec<Box<dyn Command>> = transforms
            .into_iter()
            .map(|(id, old, new)| {
                Box::new(TransformItem::new(id, old, new).with_preview_applied(false))
                    as Box<dyn Command>
            })
            .collect();
        if !text_styles.is_empty() {
            cmds.push(Box::new(SetTextStyle::new_batch(text_styles)));
        }
        session.push(Box::new(MultiCommand::new(cmds)));
    }
    Ok(json!({ "scaled": scaled, "factor": factor }))
}

#[derive(Debug, Clone, Copy)]
enum Axis {
    Horizontal,
    Vertical,
}

fn flip_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let session = host.session();
    let ids = targets(session, req)?;
    let axis = req_enum(
        req,
        "axis",
        &[
            ("horizontal", Axis::Horizontal),
            ("vertical", Axis::Vertical),
        ],
    )?;
    let eligible: Vec<ItemId> = ids
        .iter()
        .copied()
        .filter(|id| {
            session
                .scene
                .get_item(id)
                .is_some_and(|it| !matches!(it.kind, ItemKind::Text { .. }))
        })
        .collect();
    if eligible.is_empty() {
        return Err("no flippable targets (text has no mirror semantics)".to_string());
    }
    let n = eligible.len();
    let horizontal = matches!(axis, Axis::Horizontal);
    session.push(Box::new(FlipItems::new(eligible, horizontal)));
    Ok(json!({
        "flipped": n,
        "axis": if horizontal { "horizontal" } else { "vertical" }
    }))
}
