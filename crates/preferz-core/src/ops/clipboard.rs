//! X3 `copy` / `paste`：画布元素剪贴板（ops 注册表）。
//!
//! 缓冲由宿主保存（GUI `PReferZApp.clipboard_items` / headless `CliDoc.clipboard_items`），
//! 跨文档打开保留；`copy` 不改文档与选区、不入 undo，`paste` 一条 `AddItems` undo。
//! 只处理内部画布元素缓冲；外部系统剪贴板的文件列表 / 位图导入 / 图表弹窗属于 GUI 交互粘贴。

use serde_json::{json, Value};

use super::{ids_property, opt_number, targets, OpSpec, OpsHost};
use crate::commands::AddItems;
use crate::item::{Item, ItemId};
use crate::rpc::RpcError;
use crate::scene::Scene;
use crate::spaces::{CanvasPoint, CanvasVector};

pub(super) fn specs() -> Vec<OpSpec> {
    vec![copy_op(), paste_op()]
}

fn copy_op() -> OpSpec {
    OpSpec {
        name: "copy",
        description: "Copy items to the internal canvas clipboard (also writes visible pixels \
to the system clipboard when exactly one image item is copied in the GUI). Bound texts follow \
their container shapes (frames do not pull in their members). Omit 'ids' to copy the current \
selection. Works in headless and GUI; does not change the selection, document or undo stack. \
Use 'paste' afterwards to insert duplicates. Returns {copied} including linked bound texts.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "ids": ids_property(),
            }
        }),
        read_only: false,
        destructive: false,
        execute: copy_run,
    }
}

fn paste_op() -> OpSpec {
    OpSpec {
        name: "paste",
        description: "Paste items from the internal canvas clipboard (populated by 'copy') as \
new item duplicates. Pastes the whole buffer: by default shifts items by (10, 10) canvas px; \
when both 'x' and 'y' are given, aligns the pasted content's bounding-box center to canvas point \
(x, y). Assigns new UUIDs and remaps group membership, container text and connector bindings \
within the pasted set (references outside it are dropped). Pasted items are placed on top, become \
the new selection, and form a single undo step. Works in headless and GUI; does not import \
external system-clipboard files/bitmaps/chart dialogs. Returns {pasted, ids}.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "x": {
                    "type": "number",
                    "description": "Canvas x of the pasted content's bounding-box center (must pair with y)"
                },
                "y": {
                    "type": "number",
                    "description": "Canvas y of the pasted content's bounding-box center (must pair with x)"
                }
            }
        }),
        read_only: false,
        destructive: false,
        execute: paste_run,
    }
}

fn copy_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, RpcError> {
    let items: Vec<Item> = {
        let session = host.session();
        let base = targets(session, req)?;
        let mut collected = base.clone();
        for sid in &base {
            collected.extend(session.scene.texts_bound_to(*sid));
        }
        collected.sort();
        collected.dedup();
        let mut items: Vec<Item> = collected
            .iter()
            .filter_map(|id| session.scene.get_item(id).cloned())
            .collect();
        items.sort_by(|a, b| a.z.cmp(&b.z).then_with(|| a.id.cmp(&b.id)));
        // 缓冲跨文档、跨会话保留且不存组清单：不完整组在入缓冲时先摘除 group_id，
        // 否则 paste 的临时 probe 看不到组外成员会把部分组误判成整组。
        let snapshot_ids: std::collections::HashSet<ItemId> =
            items.iter().map(|it| it.id).collect();
        let incomplete: std::collections::HashSet<uuid::Uuid> = items
            .iter()
            .filter_map(|it| it.group_id)
            .filter(|gid| {
                session
                    .scene
                    .items
                    .iter()
                    .filter(|src| src.group_id == Some(*gid))
                    .any(|src| !snapshot_ids.contains(&src.id))
            })
            .collect();
        for it in &mut items {
            if it.group_id.is_some_and(|g| incomplete.contains(&g)) {
                it.group_id = None;
            }
        }
        items
    };
    let n = items.len();
    host.set_clipboard_items(items)?;
    Ok(json!({ "copied": n }))
}

fn paste_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, RpcError> {
    let x = opt_number(req, "x")?;
    let y = opt_number(req, "y")?;
    if x.is_some() != y.is_some() {
        return Err(RpcError::new("fields 'x' and 'y' must be given together"));
    }
    let mut snapshots = host.clipboard_items()?;
    if snapshots.is_empty() {
        return Err(RpcError::new("clipboard is empty (copy items first)"));
    }
    snapshots.sort_by(|a, b| a.z.cmp(&b.z).then_with(|| a.id.cmp(&b.id)));

    let mut min = CanvasPoint::new(f32::MAX, f32::MAX);
    let mut max = CanvasPoint::new(f32::MIN, f32::MIN);
    for it in &snapshots {
        let r = it.bounding_rect();
        min.x = min.x.min(r.min().x);
        min.y = min.y.min(r.min().y);
        max.x = max.x.max(r.max().x);
        max.y = max.y.max(r.max().y);
    }
    let center = CanvasPoint::new((min.x + max.x) / 2.0, (min.y + max.y) / 2.0);
    let target = match (x, y) {
        (Some(x), Some(y)) => CanvasPoint::new(x, y),
        _ => center + CanvasVector::new(10.0, 10.0),
    };
    let offset = target - center;

    let mut probe = Scene::default();
    for it in &snapshots {
        probe.add_item(it.clone());
    }
    let ids: Vec<ItemId> = snapshots.iter().map(|it| it.id).collect();
    let mut dups = probe.duplicate_items(&ids, offset);
    let base_z = host.session().scene.next_z;
    for (i, dup) in dups.iter_mut().enumerate() {
        dup.z = base_z + i as i32;
    }

    let new_ids: Vec<String> = dups.iter().map(|it| it.id.to_string()).collect();
    let n = dups.len();
    host.session().push(Box::new(AddItems::new(dups.clone())));
    let scene = &mut host.session().scene;
    scene.deselect_all();
    for dup in &dups {
        scene.select(dup.id);
    }
    Ok(json!({ "pasted": n, "ids": new_ids }))
}
