//! 位图类操作：`normalize`（与 `update.crop` / GUI 归一化同源）。
//!
//! 裁剪由 `update` 的 `crop` 字段承担（原 `crop` 独立工具与 `update.crop` 完全同语义，
//! 已移除；`props::plan_crop_change` 仍被 update 路径使用）。

use serde_json::{json, Value};

use crate::rpc::RpcError;

use super::{ids_property, opt_number, req_enum, targets, OpSpec, OpsHost};
use crate::commands::{NormalizeItems, NormalizeMode};
use crate::item::{Item, ItemId, ItemKind};

pub(super) fn specs() -> Vec<OpSpec> {
    vec![normalize_op()]
}

fn normalize_op() -> OpSpec {
    OpSpec {
        name: "normalize",
        description: "Normalize the size of pixmap items while keeping aspect ratio: 'width' \
(target rendered width), 'height' (target rendered height) or 'area' (target rendered area). \
'target' defaults to the first pixmap target's current value (explicit ids order; selection \
picked by ascending z), which requires at least 2 pixmap targets. Non-pixmap targets are \
skipped; positions are unchanged. One undo step. Returns {normalized, target}.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "ids": ids_property(),
                "mode": {
                    "type": "string",
                    "enum": ["width", "height", "area"],
                    "description": "Which dimension to normalize to 'target'"
                },
                "target": {
                    "type": "number",
                    "exclusiveMinimum": 0,
                    "description": "Target value in canvas px (width/height) or px^2 (area); default = first pixmap's current value"
                }
            },
            "required": ["mode"]
        }),
        read_only: false,
        destructive: false,
        execute: |host, req| normalize_run(host, req).map_err(RpcError::from),
    }
}

// ─────────────────────────── 实现 ───────────────────────────

#[derive(Debug, Clone, Copy)]
enum NormalizeArg {
    Width,
    Height,
    Area,
}

fn normalize_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let session = host.session();
    let ids = targets(session, req)?;
    let mode = req_enum(
        req,
        "mode",
        &[
            ("width", NormalizeArg::Width),
            ("height", NormalizeArg::Height),
            ("area", NormalizeArg::Area),
        ],
    )?;
    let explicit_target = match opt_number(req, "target")? {
        Some(t) => {
            if t <= 0.0 {
                return Err("'target' must be a positive finite number".to_string());
            }
            Some(t)
        }
        None => None,
    };

    // 目标 Pixmap 列表（保持目标解析顺序：显式 ids 按给出顺序，选区按 z 升序）
    let pixmaps: Vec<&Item> = ids
        .iter()
        .filter_map(|id| session.scene.get_item(id))
        .filter(|it| matches!(it.kind, ItemKind::Pixmap { .. }))
        .collect();
    if pixmaps.is_empty() {
        return Err("no pixmap targets to normalize".to_string());
    }
    let current_value = |it: &Item| -> Option<f32> {
        let ItemKind::Pixmap { original_size, .. } = &it.kind else {
            return None;
        };
        let ow = original_size.0 as f32;
        let oh = original_size.1 as f32;
        if ow <= 0.0 || oh <= 0.0 {
            return None;
        }
        Some(match mode {
            NormalizeArg::Width => it.transform.scale.x * ow,
            NormalizeArg::Height => it.transform.scale.y * oh,
            NormalizeArg::Area => it.transform.scale.x * it.transform.scale.y * ow * oh,
        })
    };
    let target = match explicit_target {
        Some(t) => t,
        None => {
            if pixmaps.len() < 2 {
                return Err(
                    "normalize needs at least 2 pixmap targets or an explicit 'target'".to_string(),
                );
            }
            current_value(pixmaps[0])
                .ok_or_else(|| "pixmap has an invalid original size".to_string())?
        }
    };
    if !target.is_finite() || target <= 0.0 {
        return Err("normalize target must be a positive finite number".to_string());
    }

    // 先逐项算新 scale 因子（与 NormalizeItems 同公式），只把实际变化的项交给命令。
    let mut changed: Vec<ItemId> = Vec::new();
    for it in &pixmaps {
        let ItemKind::Pixmap { original_size, .. } = &it.kind else {
            continue;
        };
        let ow = original_size.0 as f32;
        let oh = original_size.1 as f32;
        if ow <= 0.0 || oh <= 0.0 {
            return Err(format!("pixmap {} has an invalid original size", it.id));
        }
        let factor = match mode {
            NormalizeArg::Width => target / ow,
            NormalizeArg::Height => target / oh,
            NormalizeArg::Area => (target / (ow * oh)).sqrt(),
        };
        if !factor.is_finite() || factor <= 0.0 {
            return Err("normalize produced an invalid scale".to_string());
        }
        if (it.transform.scale.x - factor).abs() > 1e-6
            || (it.transform.scale.y - factor).abs() > 1e-6
        {
            changed.push(it.id);
        }
    }
    let n = changed.len();
    if n > 0 {
        let core_mode = match mode {
            NormalizeArg::Width => NormalizeMode::Width,
            NormalizeArg::Height => NormalizeMode::Height,
            NormalizeArg::Area => NormalizeMode::Area,
        };
        session.push(Box::new(NormalizeItems::new(changed, core_mode, target)));
    }
    Ok(json!({ "normalized": n, "target": target }))
}
