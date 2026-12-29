//! 布局类操作：`arrange`（linear / grid / optimal，与 GUI 布局整理同源）。

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::rpc::RpcError;

use super::{opt_ids, opt_number, opt_str, OpSpec, OpsHost};
use crate::arrange::{plan_arrange_anchored, ArrangeMode};
use crate::commands::ArrangeItems;
use crate::item::ItemId;
use crate::scene::Scene;
use crate::spaces::{CanvasPoint, CanvasVector};

pub(super) fn specs() -> Vec<OpSpec> {
    vec![OpSpec {
        name: "arrange",
        description: "Auto-arrange items (the GUI 'arrange' feature): linear row, grid, or \
optimal MaxRects packing. Whole scene by default (bound texts excluded); pass 'ids' to arrange \
a subset. With 'x'/'y' the layout top-left is placed at that point; otherwise it keeps the \
current top-left. One undo step. Returns {arranged}.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "mode": {
                    "type": "string",
                    "enum": ["linear", "grid", "optimal"],
                    "description": "Arrangement strategy, default 'optimal' (space-saving MaxRects packing)"
                },
                "spacing": {
                    "type": "number",
                    "description": "Gap between items in canvas px, default 16 (non-negative)"
                },
                "x": {
                    "type": "number",
                    "description": "Optional anchor x: place the layout's top-left at x (default: keep the selection's current top-left)"
                },
                "y": {
                    "type": "number",
                    "description": "Optional anchor y (default: keep the selection's current top-left)"
                },
                "ids": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Arrange only these items; omitted = whole scene (bound texts are always excluded)"
                }
            },
            "required": []
        }),
        read_only: false,
        destructive: false,
        execute: |host, req| arrange_run(host, req).map_err(RpcError::from),
    }]
}

/// arrange：批量排列（linear 排队 / grid 网格 / optimal MaxRects 装箱）。
///
/// 与旧 dispatch 内实现行为一致：`ids` 缺省/null = 整场景；`x`/`y` 任一给出时布局
/// 左上角落在该点（缺省轴按 0），都不给保持参与项当前包围盒左上角不动；绑定文本
/// 不参与（随容器排版）。显式 `ids` 先校验存在性（缺失 id 报错），去重后过滤绑定文本。
fn arrange_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let session = host.session();
    let mode = match opt_str(req, "mode")? {
        None => ArrangeMode::Optimal,
        Some(s) => match s.to_ascii_lowercase().as_str() {
            "linear" => ArrangeMode::Linear,
            "grid" => ArrangeMode::Grid,
            "optimal" => ArrangeMode::Optimal,
            _ => {
                return Err(format!(
                    "unknown mode '{s}' (supported: linear, grid, optimal)"
                ))
            }
        },
    };
    let spacing = opt_number(req, "spacing")?.unwrap_or(16.0);
    if spacing < 0.0 {
        return Err("spacing must be a finite non-negative number".to_string());
    }
    let has_anchor = ["x", "y"]
        .iter()
        .any(|k| matches!(req.get(*k), Some(v) if !v.is_null()));
    let anchor = if has_anchor {
        let ax = opt_number(req, "x")?.unwrap_or(0.0);
        let ay = opt_number(req, "y")?.unwrap_or(0.0);
        Some(CanvasPoint::new(ax, ay))
    } else {
        None
    };

    // 子场景法（与 GUI arrange_selected 同）：ids 过滤 + 排除绑定文本，
    // plan_arrange_anchored 在子场景上计算，元素保留原 pos，新位置可直接映射回主场景。
    let scene = &session.scene;
    let mut sub = Scene::new();
    match opt_ids(req)? {
        Some(ids) => {
            let mut seen = HashSet::new();
            for id in ids {
                if !seen.insert(id) {
                    continue;
                }
                let it = scene
                    .get_item(&id)
                    .ok_or_else(|| format!("no item with id {id}"))?;
                if !scene.is_bound_text(it) {
                    sub.add_item_preserve_z(it.clone());
                }
            }
        }
        None => {
            for it in scene.items_by_z_order() {
                if !scene.is_bound_text(it) {
                    sub.add_item_preserve_z(it.clone());
                }
            }
        }
    }
    if sub.items.is_empty() {
        return Err("nothing to arrange".to_string());
    }

    let mut moves: Vec<(ItemId, CanvasVector, CanvasVector)> =
        plan_arrange_anchored(&sub, mode, spacing, anchor);
    // 位移过小不记，避免无意义 undo 条目。
    moves.retain(|(_, old, new)| (*new - *old).length() > 1e-4);
    let n = moves.len();
    if n > 0 {
        session.push(Box::new(
            ArrangeItems::new(moves).with_preview_applied(false),
        ));
    }
    Ok(json!({ "arranged": n }))
}
