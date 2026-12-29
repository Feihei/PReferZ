//! 层次与编组类操作：`group` / `z_order`（与 `update.group` / `update.z_order` 同源）。

use serde_json::{json, Value};

use crate::rpc::RpcError;

use super::{ids_property, parse_enum_value, targets, OpSpec, OpsHost};
use crate::props::{self, ZOrder};

pub(super) fn specs() -> Vec<OpSpec> {
    vec![group_op(), z_order_op()]
}

fn group_op() -> OpSpec {
    OpSpec {
        name: "group",
        description: "Group or ungroup items ('action' defaults to 'group'). 'group' puts all \
target items into one new group (needs at least 2 targets; items already in another group move \
to the new one). 'ungroup' clears the group id of grouped targets (ungrouped ones are ignored; \
no-op when nothing is grouped). Same semantics as the update tool's 'group' field. One undo \
step. Returns {grouped} or {ungrouped}.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "ids": ids_property(),
                "action": {
                    "type": "string",
                    "enum": ["group", "ungroup"],
                    "description": "Operation to perform, default 'group'"
                }
            }
        }),
        read_only: false,
        destructive: false,
        execute: |host, req| group_run(host, req).map_err(RpcError::from),
    }
}

fn z_order_op() -> OpSpec {
    OpSpec {
        name: "z_order",
        description: "Change stacking order of items: 'front' / 'back' moves them to the very \
top / bottom, 'forward' / 'backward' swaps each selected item one layer at a time with its \
nearest unselected neighbor. Multiple targets keep their relative order. Frames stay at the \
bottom and are skipped; fails if no target can be reordered. Same semantics as the update \
tool's 'z_order' field. One undo step. Returns {reordered, mode}.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "ids": ids_property(),
                "mode": {
                    "type": "string",
                    "enum": ["front", "back", "forward", "backward"],
                    "description": "Stacking order change"
                }
            },
            "required": ["mode"]
        }),
        read_only: false,
        destructive: false,
        execute: |host, req| z_order_run(host, req).map_err(RpcError::from),
    }
}

// ─────────────────────────── 实现 ───────────────────────────

#[derive(Debug, Clone, Copy)]
enum GroupAction {
    Group,
    Ungroup,
}

fn group_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let session = host.session();
    let ids = targets(session, req)?;
    let action = match req.get("action") {
        None | Some(Value::Null) => GroupAction::Group,
        Some(v) => parse_enum_value(
            v,
            "action",
            &[
                ("group", GroupAction::Group),
                ("ungroup", GroupAction::Ungroup),
            ],
        )?,
    };
    match action {
        GroupAction::Group => {
            let Some((cmd, changed)) = props::plan_group(&session.scene, &ids, true)? else {
                return Ok(json!({ "grouped": 0 }));
            };
            let n = changed.len();
            session.push(cmd);
            Ok(json!({ "grouped": n }))
        }
        GroupAction::Ungroup => {
            let Some((cmd, changed)) = props::plan_group(&session.scene, &ids, false)? else {
                return Ok(json!({ "ungrouped": 0 }));
            };
            let n = changed.len();
            session.push(cmd);
            Ok(json!({ "ungrouped": n }))
        }
    }
}

fn z_order_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let session = host.session();
    let ids = targets(session, req)?;
    let mode_val = req
        .get("mode")
        .ok_or_else(|| "missing 'mode' (front/back/forward/backward)".to_string())?;
    let order = ZOrder::parse(mode_val, "mode")?;
    let eligible: Vec<crate::item::ItemId> = ids
        .iter()
        .copied()
        .filter(|id| session.scene.get_item(id).is_some_and(|it| !it.is_frame()))
        .collect();
    if eligible.is_empty() {
        return Err("no reorderable targets (frames stay at the bottom)".to_string());
    }
    let n = eligible.len();
    let Some(cmd) = props::plan_z_order(&session.scene, &eligible, order) else {
        return Ok(json!({ "reordered": 0, "mode": order.as_str() }));
    };
    session.push(cmd);
    Ok(json!({ "reordered": n, "mode": order.as_str() }))
}
