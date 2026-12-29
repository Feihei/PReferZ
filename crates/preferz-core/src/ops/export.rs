//! `export`：X1 图像导出操作（PNG / SVG，选区或整画布）。
//!
//! 不改文档、不入 undo：core 负责参数校验、目标解析（选区 / 整画布 / 绑定文字
//! 双向联动）、导出区域与像素上限；渲染与写文件经 [`OpsHost::export_image`] 交给
//! 宿主。headless 宿主的 `RpcDoc::export_image` 默认实现返回结构化错误；GUI 的
//! `GuiDoc` 用离屏收集 + 软件光栅化 / 矢量生成写文件。

use std::path::PathBuf;

use serde_json::{json, Value};

use crate::rpc::RpcError;

use super::{opt_ids, opt_number, req_enum, OpSpec, OpsHost};
use crate::item::Item;
use crate::rpc::protocol::req_str;
use crate::rpc::{ExportKind, ExportRequest};
use crate::scene::{export_region, MAX_EXPORT_PIXELS};

pub(super) fn specs() -> Vec<OpSpec> {
    vec![export_op()]
}

fn export_op() -> OpSpec {
    OpSpec {
        name: "export",
        description: "Export the selected items (or the whole canvas when the selection is empty) \
to a PNG raster or SVG vector file. Offscreen rendering requires a running GUI instance \
(headless mode errors); the call is synchronous and writes 'path' directly (no extension \
rewriting, parent directory must exist). Bound text follows its container both ways. \
Does not modify the document or create an undo step. Returns {path, format, width, height, bytes}.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "format": {
                    "type": "string",
                    "enum": ["png", "svg"],
                    "description": "Output format: 'png' (offscreen raster) or 'svg' (vector)"
                },
                "path": {
                    "type": "string",
                    "description": "Output file path (absolute, or relative to the server working directory)"
                },
                "ids": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Item UUIDs to export (bound text is included both ways); omit to use the current selection, and an empty selection exports the whole canvas"
                },
                "scale": {
                    "type": "number",
                    "description": "PNG only: output pixel scale in (0, 8], default 2; rejected for SVG"
                },
                "transparent": {
                    "type": "boolean",
                    "description": "Transparent background (default false = current theme canvas background)"
                }
            },
            "required": ["format", "path"]
        }),
        read_only: false,
        destructive: false,
        execute: |host, req| export_run(host, req).map_err(RpcError::from),
    }
}

fn export_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let kind = req_enum(
        req,
        "format",
        &[("png", ExportKind::Png), ("svg", ExportKind::Svg)],
    )?;
    let path_str = req_str(req, "path")?;
    if path_str.trim().is_empty() {
        return Err("field 'path' must not be empty".to_string());
    }
    let raw_scale = opt_number(req, "scale")?;
    let scale = match kind {
        ExportKind::Png => match raw_scale {
            Some(s) if s > 0.0 && s <= 8.0 => s,
            Some(_) => return Err("'scale' must be a number in (0, 8]".to_string()),
            None => 2.0,
        },
        ExportKind::Svg => {
            if raw_scale.is_some() {
                return Err("'scale' only applies to 'format': 'png'".to_string());
            }
            1.0
        }
    };
    let transparent = match req.get("transparent") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err("field 'transparent' must be a boolean".to_string()),
    };

    // 目标解析 + 导出区域（块结束时释放 session 借用，随后交给宿主渲染）。
    let (ids, region) = {
        let session = host.session();
        let scene = &session.scene;
        let base: Vec<_> = match opt_ids(req)? {
            Some(ids) => {
                if ids.is_empty() {
                    return Err("'ids' must not be empty".to_string());
                }
                for id in &ids {
                    if scene.get_item(id).is_none() {
                        return Err(format!("no item with id {id}"));
                    }
                }
                ids
            }
            None => {
                if scene.selection.is_empty() {
                    scene.items.iter().map(|it| it.id).collect()
                } else {
                    scene.selection.iter().copied().collect()
                }
            }
        };
        let ids = scene.expand_export_ids(&base);
        if ids.is_empty() {
            return Err("nothing to export (the canvas is empty)".to_string());
        }
        let items: Vec<Item> = ids
            .iter()
            .filter_map(|id| scene.get_item(id).cloned())
            .collect();
        let region = export_region(&items)
            .ok_or_else(|| "nothing to export (the canvas is empty)".to_string())?;
        (ids, region)
    };

    if kind == ExportKind::Png {
        let out_w = (region.width() * scale).ceil().max(1.0);
        let out_h = (region.height() * scale).ceil().max(1.0);
        let pixels = (out_w as usize).saturating_mul(out_h as usize);
        if pixels > MAX_EXPORT_PIXELS {
            return Err(format!(
                "export size {}x{} exceeds the {} pixel limit; lower 'scale' or export fewer items",
                out_w, out_h, MAX_EXPORT_PIXELS
            ));
        }
    }

    let reply = host.export_image(&ExportRequest {
        kind,
        path: PathBuf::from(path_str),
        ids,
        region,
        scale,
        transparent,
    })?;
    Ok(json!({
        "path": path_str,
        "format": kind.as_str(),
        "width": reply.width,
        "height": reply.height,
        "bytes": reply.bytes,
    }))
}
