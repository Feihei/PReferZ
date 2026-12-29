//! 画框类操作：`frame_preset` / `frame_renumber`（与 GUI 预设菜单、编号角标编辑同源）。

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::rpc::RpcError;

use super::{ids_property, targets, OpSpec, OpsHost};
use crate::commands::{
    Command, FrameGeom, MultiCommand, RenumberFrame, SetFrameFollowGlobal, SetFrameSize,
};
use crate::item::{frame_geom_for_preset, frame_preset_spec, ItemId, ItemKind, FRAME_PRESET_SPECS};

pub(super) fn specs() -> Vec<OpSpec> {
    vec![frame_preset_op(), frame_renumber_op()]
}

fn frame_preset_op() -> OpSpec {
    OpSpec {
        name: "frame_preset",
        description: "Apply a slide ratio or paper preset to frame items (non-frame targets are \
skipped). Ratio presets (16:9, 16:10, 4:3, 3:2, 1:1) keep the current effective long edge and \
recompute the short edge; paper presets (a4_portrait, a4_landscape) use fixed pixels at 96 DPI. \
Geometry is re-centered on the frame center with scale reset to 1, and 'follow global ratio' is \
turned off (same as the GUI preset menu). One undo step. Returns {applied, preset}.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "ids": ids_property(),
                "preset": {
                    "type": "string",
                    "enum": ["16:9", "16:10", "4:3", "3:2", "1:1", "a4_portrait", "a4_landscape"],
                    "description": "Frame preset key"
                }
            },
            "required": ["preset"]
        }),
        read_only: false,
        destructive: false,
        execute: |host, req| frame_preset_run(host, req).map_err(RpcError::from),
    }
}

fn frame_renumber_op() -> OpSpec {
    OpSpec {
        name: "frame_renumber",
        description: "Change a frame's number (exactly one frame target). If another frame \
already uses a number >= the requested one, conflicting frames shift up by one (same conflict \
resolution as editing the frame badge in the GUI). Same number is a no-op. One undo step. \
Returns {renumbered, number, shifted}.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "ids": ids_property(),
                "number": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "New frame number (>= 1)"
                }
            },
            "required": ["number"]
        }),
        read_only: false,
        destructive: false,
        execute: |host, req| frame_renumber_run(host, req).map_err(RpcError::from),
    }
}

// ─────────────────────────── 实现 ───────────────────────────

fn frame_preset_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let session = host.session();
    let ids = targets(session, req)?;
    let key_raw = req
        .get("preset")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing or non-string field 'preset'".to_string())?;
    let (canonical, spec) = frame_preset_spec(key_raw).ok_or_else(|| {
        let keys: Vec<&str> = FRAME_PRESET_SPECS.iter().map(|(k, _)| *k).collect();
        format!(
            "unknown preset '{key_raw}' (supported: {})",
            keys.join(", ")
        )
    })?;

    let mut sizes: Vec<(ItemId, FrameGeom, FrameGeom)> = Vec::new();
    let mut follows: Vec<(ItemId, bool, bool)> = Vec::new();
    let mut changed: HashSet<ItemId> = HashSet::new();
    let mut frame_targets = 0usize;
    for id in &ids {
        let Some(it) = session.scene.get_item(id) else {
            continue;
        };
        let ItemKind::Frame { base_size, .. } = &it.kind else {
            continue;
        };
        frame_targets += 1;
        let old = FrameGeom {
            pos: (it.transform.pos.x, it.transform.pos.y),
            base: *base_size,
            scale: (it.transform.scale.x, it.transform.scale.y),
        };
        let new = frame_geom_for_preset(old, spec);
        if new != old {
            sizes.push((*id, old, new));
            changed.insert(*id);
        }
        let old_follow = it.frame_follows_global_ratio();
        if old_follow {
            follows.push((*id, old_follow, false));
            changed.insert(*id);
        }
    }
    if frame_targets == 0 {
        return Err("frame_preset requires at least one frame target".to_string());
    }
    let applied = changed.len();
    if !sizes.is_empty() || !follows.is_empty() {
        let mut cmds: Vec<Box<dyn Command>> = Vec::new();
        if !sizes.is_empty() {
            cmds.push(Box::new(SetFrameSize::new_batch(sizes)));
        }
        if !follows.is_empty() {
            cmds.push(Box::new(SetFrameFollowGlobal::new_batch(follows)));
        }
        session.push(Box::new(MultiCommand::new(cmds)));
    }
    Ok(json!({ "applied": applied, "preset": canonical }))
}

fn frame_renumber_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let session = host.session();
    let ids = targets(session, req)?;
    if ids.len() != 1 {
        return Err(format!(
            "frame_renumber requires exactly one frame target (got {})",
            ids.len()
        ));
    }
    let id = ids[0];
    let Some(item) = session.scene.get_item(&id) else {
        return Err(format!("no item with id {id}"));
    };
    if !item.is_frame() {
        return Err("frame_renumber target is not a frame".to_string());
    }
    let n = req
        .get("number")
        .ok_or_else(|| "missing 'number'".to_string())?;
    let number =
        n.as_u64()
            .filter(|v| *v >= 1 && *v <= u32::MAX as u64)
            .ok_or_else(|| "field 'number' must be a positive integer".to_string())? as u32;
    let old_number = item.frame_number().unwrap_or(1);
    if old_number == number {
        return Ok(json!({ "renumbered": 0, "number": number, "shifted": 0 }));
    }
    let plan = session.scene.plan_frame_renumber(id, number);
    let shifted = plan.affected.len();
    session.push(Box::new(RenumberFrame::new(plan)));
    Ok(json!({ "renumbered": 1, "number": number, "shifted": shifted }))
}
