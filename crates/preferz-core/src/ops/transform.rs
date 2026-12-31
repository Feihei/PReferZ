//! 几何变换类操作：`move` / `rotate` / `scale` / `flip`。

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::rpc::RpcError;

use super::{ids_property, req_enum, req_number, targets, OpSpec, OpsHost};
use crate::commands::{Command, FlipItems, MoveItems, MultiCommand, SetTextStyle, TransformItem};
use crate::group_transform;
use crate::item::{ItemId, ItemKind};
use crate::session::Session;
use crate::spaces::CanvasVector;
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
    // 群组几何（公共旋转中心 / 每项旋转与公转）与 GUI 拖拽共用
    // `group_transform` 的同一套纯函数，避免两套数学漂移。
    let bounds = group_transform::visual_bounds(&session.scene, &eligible)
        .ok_or_else(|| "cannot compute rotation center".to_string())?;
    let center = group_transform::bounds_center(bounds);
    let delta = angle_deg.to_radians();
    let changes = group_transform::plan_group_rotate(&session.scene, &eligible, center, delta);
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
    let bounds = group_transform::visual_bounds(&session.scene, &eligible)
        .ok_or_else(|| "cannot compute scale center".to_string())?;
    let center = group_transform::bounds_center(bounds);
    let plan = group_transform::plan_group_scale(&session.scene, &eligible, center, factor);
    let scaled = plan
        .transforms
        .iter()
        .map(|(id, _, _)| *id)
        .chain(plan.text_styles.iter().map(|(id, _, _)| *id))
        .collect::<HashSet<ItemId>>()
        .len();
    if !plan.transforms.is_empty() || !plan.text_styles.is_empty() {
        let mut cmds: Vec<Box<dyn Command>> = plan
            .transforms
            .into_iter()
            .map(|(id, old, new)| {
                Box::new(TransformItem::new(id, old, new).with_preview_applied(false))
                    as Box<dyn Command>
            })
            .collect();
        if !plan.text_styles.is_empty() {
            cmds.push(Box::new(SetTextStyle::new_batch(plan.text_styles)));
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
