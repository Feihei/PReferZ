//! 请求分发：解析 `cmd` 并在实现 [`RpcDoc`] 的文档上执行，返回统一 JSON 响应。
//!
//! 所有写操作都经 `session.push(Command)` 走 undo 通道，与 GUI 共享同一套
//! core 命令语义；headless 调用方没有"拖拽预览直改"阶段，故 `MoveItems`
//! 等默认 preview 的命令必须显式 `with_preview_applied(false)`。

use crate::commands::DeleteItems;
use crate::item::{Item, ItemId, ItemKind};
use crate::rpc::doc::{RpcDoc, RpcError};
use crate::rpc::protocol::{self, ok, opt_bool, opt_str, req_str};
use serde_json::{json, Value};

/// 分发一条已解析为 JSON 值的请求。永不 panic：任何错误都收敛成失败响应。
pub fn dispatch(doc: &mut impl RpcDoc, req: &Value) -> Value {
    let Some(cmd) = req.get("cmd").and_then(Value::as_str) else {
        return protocol::fail("<none>", req, "request must be an object with string 'cmd'");
    };
    match run(doc, cmd, req) {
        Ok(data) => ok(cmd, req, data),
        Err(err) => protocol::fail_err(cmd, req, &err),
    }
}

fn run(doc: &mut impl RpcDoc, cmd: &str, req: &Value) -> Result<Value, RpcError> {
    // 注册表命中的文档操作（S2）：OpSpec 同时供 MCP schema 与执行，避免双写漂移。
    if let Some(op) = crate::ops::find(cmd) {
        return (op.execute)(doc, req).map_err(RpcError::from);
    }
    match cmd {
        "ping" => Ok(json!({ "pong": true, "version": env!("CARGO_PKG_VERSION") })),
        "version" => Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "format": "prz"
        })),

        "new" => {
            doc.reset();
            Ok(json!({ "cleared": true }))
        }
        "open" => {
            let path = req_str(req, "path")?;
            let count = doc.open_path(std::path::Path::new(path))?;
            Ok(json!({ "path": path, "items": count }))
        }
        "save" => {
            let target = opt_str(req, "path").map(std::path::Path::new);
            let saved = doc.save_path(target)?;
            Ok(json!({ "path": saved.to_string_lossy() }))
        }

        "stats" => Ok(stats(doc)),
        "list" => list(doc, req).map_err(RpcError::from),

        "select" => {
            let ids = protocol::opt_ids(req)?.ok_or_else(|| "missing 'ids' array".to_string())?;
            if !opt_bool(req, "additive", false) {
                doc.session().scene.deselect_all();
            }
            let mut selected = 0usize;
            for id in ids {
                if doc.session().scene.get_item(&id).is_some() {
                    doc.session().scene.select(id);
                    selected += 1;
                }
            }
            Ok(json!({ "selected": selected }))
        }
        "select_all" => {
            doc.session().scene.select_all();
            Ok(json!({ "selected": doc.session().scene.selection.len() }))
        }
        "deselect" => {
            doc.session().scene.deselect_all();
            Ok(json!({ "selected": 0 }))
        }

        "delete" => {
            let ids = target_ids(doc, req).map_err(RpcError::from)?;
            if ids.is_empty() {
                return Err(RpcError::new("no ids given and selection is empty"));
            }
            let n = ids.len();
            doc.session().push(Box::new(DeleteItems::new(ids)));
            Ok(json!({ "deleted": n }))
        }

        "undo" => Ok(json!({ "performed": doc.session().undo() })),
        "redo" => Ok(json!({ "performed": doc.session().redo() })),

        "update" => super::update::run(doc, req).map_err(RpcError::from),

        // 截图：JSONL 文本协议只回尺寸元数据（PNG 字节走 MCP image content
        // 通道）；headless 宿主无渲染器，`capture_screenshot` 返回结构化错误。
        "screenshot" => {
            let max_width = opt_number(req, "max_width")?.map(|v| v as u32);
            if let Some(w) = max_width {
                if w == 0 {
                    return Err(RpcError::new("max_width must be a positive number"));
                }
            }
            let shot = doc.capture_screenshot(max_width)?;
            Ok(json!({
                "width": shot.width,
                "height": shot.height,
                "bytes": shot.png.len(),
            }))
        }

        other => Err(RpcError::new(format!("unknown command '{other}'"))),
    }
}

/// 命令的目标 id 列表：显式 `ids` 优先，否则回退到当前选区。
fn target_ids(doc: &mut impl RpcDoc, req: &Value) -> Result<Vec<ItemId>, String> {
    match protocol::opt_ids(req)? {
        Some(ids) => Ok(ids),
        None => Ok(doc.session().scene.selection.iter().copied().collect()),
    }
}

fn stats(doc: &mut impl RpcDoc) -> Value {
    let path = doc.path().map(|p| p.to_string_lossy().to_string());
    let s = doc.session();
    json!({
        "path": path,
        "items": s.scene.items.len(),
        "selected": s.scene.selection.len(),
        "undo_depth": s.undo_stack.undo_len(),
        "redo_depth": s.undo_stack.redo_len(),
        "next_z": s.scene.next_z,
        "viewport": {
            "pan_x": s.viewport.pan.x,
            "pan_y": s.viewport.pan.y,
            "zoom": s.viewport.zoom,
        },
    })
}

/// list 元素的类型标签（小写，稳定的协议字面量）。
fn kind_label(kind: &ItemKind) -> &'static str {
    match kind {
        ItemKind::Pixmap { .. } => "pixmap",
        ItemKind::Text { .. } => "text",
        ItemKind::Shape { .. } => "shape",
        ItemKind::Frame { .. } => "frame",
        ItemKind::Freedraw { .. } => "freedraw",
        ItemKind::Chart { .. } => "chart",
    }
}

/// list：每个 item 一条摘要（z 序倒序，顶层在前）。参数：
/// - `ids`（可选，UUID 数组）：只列出这些元素；任一 id 不存在则整体报错
///   （原 `get` 命令的语义并入此处：`{"cmd":"list","ids":[..],"full":true}`）；
/// - `full`（可选，默认 false）：true 时返回完整 Item JSON（与 `.prz` 内表示同源）。
fn list(doc: &mut impl RpcDoc, req: &Value) -> Result<Value, String> {
    let filter = protocol::opt_ids(req)?;
    if let Some(ids) = &filter {
        for id in ids {
            if doc.session().scene.get_item(id).is_none() {
                return Err(format!("no item with id {id}"));
            }
        }
    }
    let full = opt_bool(req, "full", false);
    let session = doc.session();
    let items: Vec<Value> = session
        .scene
        .items_by_z_order()
        .into_iter()
        .rev()
        .filter(|item| filter.as_ref().is_none_or(|ids| ids.contains(&item.id)))
        .map(|item| {
            if full {
                serde_json::to_value(item).map_err(|e| format!("serialize item failed: {e}"))
            } else {
                Ok(summarize_item(session, item))
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(json!({ "items": items }))
}

/// 每个 item 一行精简摘要（供 [`list`] 的默认精简模式）。
fn summarize_item(session: &crate::session::Session, item: &Item) -> Value {
    // x/y 与 `update` 的 x/y 同义：未旋转外框左上角（旋转不改它；未旋转时即 transform.pos）
    let top_left = item.unrotated_top_left();
    let mut v = json!({
        "id": item.id.to_string(),
        "kind": kind_label(&item.kind),
        "z": item.z,
        "x": top_left.x,
        "y": top_left.y,
        "rotation": item.transform.rotation.to_degrees(),
        "selected": session.scene.selection_contains(&item.id),
    });
    let map = v.as_object_mut().expect("object");
    match &item.kind {
        ItemKind::Shape {
            shape_type,
            base_size,
            points,
            closed,
            ..
        } => {
            map.insert("shape".to_string(), json!(format!("{shape_type:?}")));
            map.insert("w".to_string(), json!(base_size.0));
            map.insert("h".to_string(), json!(base_size.1));
            map.insert("points".to_string(), json!(points.len()));
            map.insert("closed".to_string(), json!(closed));
        }
        ItemKind::Text {
            content,
            font_size,
            container_id,
            ..
        } => {
            let preview: String = content.chars().take(80).collect();
            map.insert("text".to_string(), json!(preview));
            map.insert("font_size".to_string(), json!(*font_size));
            if let Some(cid) = container_id {
                map.insert("container".to_string(), json!(cid.to_string()));
            }
        }
        ItemKind::Frame {
            base_size,
            number,
            name,
            ..
        } => {
            map.insert("number".to_string(), json!(*number));
            map.insert("w".to_string(), json!(base_size.0));
            map.insert("h".to_string(), json!(base_size.1));
            if let Some(n) = name {
                map.insert("name".to_string(), json!(n));
            }
        }
        ItemKind::Pixmap {
            texture_id,
            filename,
            original_size,
            ..
        } => {
            map.insert("texture_id".to_string(), json!(*texture_id));
            if let Some(f) = filename {
                map.insert("filename".to_string(), json!(f));
            }
            map.insert("w".to_string(), json!(original_size.0));
            map.insert("h".to_string(), json!(original_size.1));
        }
        ItemKind::Freedraw {
            points,
            stroke_width,
            ..
        } => {
            map.insert("points".to_string(), json!(points.len()));
            map.insert("stroke_width".to_string(), json!(*stroke_width));
        }
        ItemKind::Chart {
            chart_type,
            base_size,
            labels,
            ..
        } => {
            map.insert("chart".to_string(), json!(format!("{chart_type:?}")));
            map.insert("w".to_string(), json!(base_size.0));
            map.insert("h".to_string(), json!(base_size.1));
            map.insert("series".to_string(), json!(labels.len()));
        }
    }
    if let Some(gid) = item.group_id {
        map.insert("group".to_string(), json!(gid.to_string()));
    }
    if let Some(link) = &item.link {
        map.insert("link".to_string(), json!(link));
    }
    v
}

/// 可选 number 字段（区分「缺省」与 0）。
fn opt_number(req: &Value, key: &str) -> Result<Option<f32>, String> {
    match req.get(key) {
        Some(Value::Null) | None => Ok(None),
        Some(Value::Number(n)) => n
            .as_f64()
            .map(|v| Some(v as f32))
            .ok_or_else(|| format!("field '{key}' is not a finite number")),
        Some(_) => Err(format!("field '{key}' must be a number")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rpc::doc::RpcImage;
    use crate::rpc::test_support::TestDoc;
    use serde_json::json;

    fn handle(doc: &mut TestDoc, v: Value) -> Value {
        dispatch(doc, &v)
    }

    #[test]
    fn full_headless_workflow() {
        let mut doc = TestDoc::new();

        let r = handle(&mut doc, json!({"cmd": "ping"}));
        assert!(r["ok"].as_bool().unwrap());

        // 加一个矩形
        let r = handle(
            &mut doc,
            json!({"cmd": "add_shape", "shape": "rect", "x": 10.0, "y": 20.0, "w": 100.0, "h": 50.0}),
        );
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        let id = r["id"].as_str().unwrap().to_string();

        // list / stats / get（full 单条）
        let r = handle(&mut doc, json!({"cmd": "list"}));
        assert_eq!(r["items"].as_array().unwrap().len(), 1);
        assert_eq!(r["items"][0]["kind"], "shape");
        assert_eq!(r["items"][0]["shape"], "Rectangle");

        let r = handle(&mut doc, json!({"cmd": "stats"}));
        assert_eq!(r["items"], 1);
        assert_eq!(r["undo_depth"], 1);

        let r = handle(&mut doc, json!({"cmd": "list", "ids": [id], "full": true}));
        assert_eq!(r["items"].as_array().unwrap().len(), 1);
        assert_eq!(r["items"][0]["id"], id);
        assert!(r["items"][0]["transform"].is_object());
        // list ids 过滤遇到不存在的 id → 报错（get 语义并入）
        assert!(
            !handle(&mut doc, json!({"cmd": "list", "ids": ["not-a-uuid"]}))["ok"]
                .as_bool()
                .unwrap()
        );

        // 选中 + 移动（走选区回退）
        let r = handle(&mut doc, json!({"cmd": "select", "ids": [id]}));
        assert_eq!(r["selected"], 1);
        let r = handle(&mut doc, json!({"cmd": "move", "dx": 5.0, "dy": -5.0}));
        assert_eq!(r["moved"], 1);
        // euclid Vector2D 序列化为数组 [x, y]。
        let got = handle(&mut doc, json!({"cmd": "list", "ids": [id], "full": true}));
        let pos_x = got["items"][0]["transform"]["pos"][0].as_f64().unwrap();
        assert!((pos_x - 15.0).abs() < 1e-4, "pos_x={pos_x}");

        // undo 回到 10，redo 再到 15
        assert!(handle(&mut doc, json!({"cmd": "undo"}))["performed"]
            .as_bool()
            .unwrap());
        let pos_x = handle(&mut doc, json!({"cmd": "list", "ids": [id], "full": true}))["items"][0]
            ["transform"]["pos"][0]
            .as_f64()
            .unwrap();
        assert!((pos_x - 10.0).abs() < 1e-4);
        assert!(handle(&mut doc, json!({"cmd": "redo"}))["performed"]
            .as_bool()
            .unwrap());

        // 文字
        let r = handle(
            &mut doc,
            json!({"cmd": "add_text", "text": "hello", "x": 1.0, "y": 2.0}),
        );
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        assert_eq!(handle(&mut doc, json!({"cmd": "stats"}))["items"], 2);

        // 删除（显式 ids）
        let r = handle(&mut doc, json!({"cmd": "delete", "ids": [id]}));
        assert_eq!(r["deleted"], 1);

        // 未知命令 / 坏参数不 panic，返回结构化错误
        assert!(!handle(&mut doc, json!({"cmd": "nope"}))["ok"]
            .as_bool()
            .unwrap());
        assert!(
            !handle(&mut doc, json!({"cmd": "list", "ids": ["not-a-uuid"]}))["ok"]
                .as_bool()
                .unwrap()
        );
    }

    #[test]
    fn add_shape_accepts_documented_aliases_and_canonical_names() {
        for (input, expected) in [
            ("rectangle", "Rectangle"),
            ("rect", "Rectangle"),
            ("ellipse", "Ellipse"),
            ("circle", "Ellipse"),
            ("diamond", "Diamond"),
        ] {
            let mut doc = TestDoc::new();
            let r = handle(
                &mut doc,
                json!({"cmd": "add_shape", "shape": input, "w": 10.0, "h": 5.0}),
            );
            assert_eq!(r["ok"], true, "{input}: {r}");
            let listed = handle(&mut doc, json!({"cmd": "list"}));
            assert_eq!(listed["items"][0]["shape"], expected, "{input}: {listed}");
        }
        // 四种 w/width × h/height 别名组合都应成功
        for (kw, kh) in [
            ("w", "h"),
            ("w", "height"),
            ("width", "h"),
            ("width", "height"),
        ] {
            let mut doc = TestDoc::new();
            let mut req = json!({"cmd": "add_shape", "shape": "rectangle"});
            req[kw] = json!(10.0);
            req[kh] = json!(5.0);
            let r = handle(&mut doc, req);
            assert_eq!(r["ok"], true, "{kw}/{kh}: {r}");
        }
    }

    #[test]
    fn open_save_unsupported_yields_structured_error() {
        let mut doc = TestDoc::new();
        let r = handle(&mut doc, json!({"cmd": "open", "path": "x.prz"}));
        assert!(!r["ok"].as_bool().unwrap());
        // 普通错误不带 code 字段（保持旧响应形状）
        assert!(r.get("code").is_none(), "{r}");
        let r = handle(&mut doc, json!({"cmd": "save"}));
        assert!(!r["ok"].as_bool().unwrap());
        assert!(r.get("code").is_none(), "{r}");
    }

    /// 结构化错误码透传：RpcDoc 返回带 code 的 RpcError 时，失败响应带
    /// `"code"` 字段（ADR-0009 / T5 busy 错误）。
    #[test]
    fn coded_doc_error_surfaces_code_field() {
        let mut doc = TestDoc::new();
        doc.busy_save = true;
        let r = handle(&mut doc, json!({"cmd": "save"}));
        assert!(!r["ok"].as_bool().unwrap());
        assert_eq!(r["code"], crate::rpc::ERR_DOCUMENT_BUSY, "{r}");
        assert!(r["error"].as_str().unwrap().contains("locked"), "{r}");
    }

    #[test]
    fn screenshot_metadata_and_structured_error() {
        use crate::rpc::doc::ScreenshotReply;

        let mut doc = TestDoc::new();
        // 无 canned → 结构化错误（headless 语义）
        let r = handle(&mut doc, json!({"cmd": "screenshot"}));
        assert!(!r["ok"].as_bool().unwrap());
        assert!(r["error"].as_str().unwrap().contains("screenshot"));

        // canned + max_width 降采样：JSONL 只回尺寸元数据，不内嵌像素
        doc.canned_screenshot = Some(ScreenshotReply {
            png: vec![1, 2, 3],
            width: 800,
            height: 600,
        });
        let r = handle(&mut doc, json!({"cmd": "screenshot", "max_width": 400}));
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        assert_eq!(r["width"], 400);
        assert_eq!(r["height"], 300);
        assert_eq!(r["bytes"], 3);

        // 非法 max_width → 结构化错误
        let r = handle(&mut doc, json!({"cmd": "screenshot", "max_width": 0}));
        assert!(!r["ok"].as_bool().unwrap());
    }

    #[test]
    fn add_mermaid_builds_flowchart_and_undoes() {
        let mut doc = TestDoc::new();
        let r = handle(
            &mut doc,
            json!({"cmd": "add_mermaid", "mermaid": "flowchart TD\n a[开始] -->|是| b{判断}"}),
        );
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        assert_eq!(r["nodes"], 2);
        assert_eq!(r["edges"], 1);
        // 2 节点 + 2 绑定文字 + 1 连接器
        assert_eq!(r["ids"].as_array().unwrap().len(), 5);
        assert_eq!(handle(&mut doc, json!({"cmd": "stats"}))["items"], 5);
        // 坏语法报错不 panic
        let r = handle(
            &mut doc,
            json!({"cmd": "add_mermaid", "mermaid": "subgraph x"}),
        );
        assert!(!r["ok"].as_bool().unwrap());
        // 一条 undo 撤掉整批
        assert!(handle(&mut doc, json!({"cmd": "undo"}))["performed"]
            .as_bool()
            .unwrap());
        assert_eq!(handle(&mut doc, json!({"cmd": "stats"}))["items"], 0);
    }

    #[test]
    fn add_mermaid_accepts_explicit_stroke() {
        let mut doc = TestDoc::new();
        let r = handle(
            &mut doc,
            json!({"cmd": "add_mermaid", "mermaid": "flowchart TD\n a --> b", "stroke": [10, 20, 30, 255], "stroke_width": 5.0}),
        );
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        // 全批元素的描边色 / 标签文字色都取显式 stroke（full list 反序列化回
        // Item 后按类型断言，避开 full JSON 的 kind 枚举形态差异）。
        let list = handle(&mut doc, json!({"cmd": "list", "full": true}));
        for v in list["items"].as_array().unwrap() {
            let item: Item = serde_json::from_value(v.clone()).expect("valid item json");
            match &item.kind {
                ItemKind::Shape { stroke, .. } => {
                    assert_eq!(stroke.color, [10, 20, 30, 255], "{item:?}");
                }
                ItemKind::Text { color, .. } => {
                    assert_eq!(*color, [10, 20, 30, 255], "{item:?}");
                }
                other => panic!("unexpected kind in flowchart batch: {other:?}"),
            }
        }
        // 坏的 stroke_width 报结构化错误
        assert!(!handle(
            &mut doc,
            json!({"cmd": "add_mermaid", "mermaid": "flowchart TD\n a --> b", "stroke_width": -1})
        )["ok"]
            .as_bool()
            .unwrap());
    }

    #[test]
    fn add_chart_from_data_text_and_arrays() {
        let mut doc = TestDoc::new();
        // TSV 文本（与 GUI 剪贴板同源解析器）
        let r = handle(
            &mut doc,
            json!({"cmd": "add_chart", "data": "一月\t10\n二月\t20", "chart_type": "line"}),
        );
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        assert_eq!(r["points"], 2);
        // labels/values 数组
        let r = handle(
            &mut doc,
            json!({"cmd": "add_chart", "labels": ["a", "b"], "values": [1, 2]}),
        );
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        // 长度不一致 / 坏数据 / 未知类型报错
        assert!(!handle(
            &mut doc,
            json!({"cmd": "add_chart", "labels": ["a"], "values": [1, 2]})
        )["ok"]
            .as_bool()
            .unwrap());
        assert!(
            !handle(&mut doc, json!({"cmd": "add_chart", "data": "not numbers"}))["ok"]
                .as_bool()
                .unwrap()
        );
        assert!(!handle(
            &mut doc,
            json!({"cmd": "add_chart", "labels": ["a"], "values": [1], "chart_type": "pie"})
        )["ok"]
            .as_bool()
            .unwrap());
    }

    #[test]
    fn add_item_raw_escape_hatch() {
        let mut doc = TestDoc::new();
        // ItemKind::Frame 的 JSON（与 .prz 内 kind blob 同形）
        let kind = json!({
            "Frame": {
                "base_size": [800.0, 600.0],
                "number": 1,
                "name": null,
                "follow_global_ratio": false
            }
        });
        let r = handle(
            &mut doc,
            json!({"cmd": "add_item", "kind": kind, "x": 0.0, "y": 0.0}),
        );
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        let list = handle(&mut doc, json!({"cmd": "list"}));
        assert_eq!(list["items"][0]["kind"], "frame");
        assert_eq!(list["items"][0]["number"], 1);
    }

    fn canned(w: u32, h: u32) -> RpcImage {
        RpcImage {
            texture_id: 7,
            filename: Some("C:/pics/a.png".to_string()),
            width: w,
            height: h,
        }
    }

    #[test]
    fn add_image_creates_pixmap_and_undoes() {
        let mut doc = TestDoc::new();
        doc.canned_image = Some(canned(200, 100));

        // 缺省尺寸 = 原始尺寸
        let r = handle(
            &mut doc,
            json!({"cmd": "add_image", "path": "C:/pics/a.png", "x": 10.0, "y": 20.0}),
        );
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        assert_eq!(r["width"], 200);
        assert_eq!(r["height"], 100);
        assert_eq!(r["w"], 200.0);
        assert_eq!(r["h"], 100.0);
        let id = r["id"].as_str().unwrap().to_string();

        let list = handle(&mut doc, json!({"cmd": "list", "ids": [id], "full": true}));
        let item: Item = serde_json::from_value(list["items"][0].clone()).unwrap();
        match &item.kind {
            ItemKind::Pixmap {
                texture_id,
                filename,
                original_size,
                ..
            } => {
                assert_eq!(*texture_id, 7);
                assert_eq!(filename.as_deref(), Some("C:/pics/a.png"));
                assert_eq!(original_size.0, 200);
                assert_eq!(original_size.1, 100);
            }
            other => panic!("expected pixmap, got {other:?}"),
        }
        assert_eq!(item.transform.pos.x, 10.0);
        assert_eq!(item.transform.pos.y, 20.0);
        assert!((item.transform.scale.x - 1.0).abs() < 1e-6);
        assert!((item.transform.scale.y - 1.0).abs() < 1e-6);

        // undo 后元素消失
        assert!(handle(&mut doc, json!({"cmd": "undo"}))["performed"]
            .as_bool()
            .unwrap());
        assert_eq!(doc.session.scene.items.len(), 0);
    }

    #[test]
    fn add_image_single_side_keeps_aspect_ratio() {
        let mut doc = TestDoc::new();
        doc.canned_image = Some(canned(400, 200));

        // 只给 w：h 按宽高比推（100 → 50）
        let r = handle(
            &mut doc,
            json!({"cmd": "add_image", "path": "a.png", "w": 100.0}),
        );
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        assert_eq!(r["w"], 100.0);
        assert_eq!(r["h"], 50.0);

        // 只给 h：w 按宽高比推（60 → 120）
        let r = handle(
            &mut doc,
            json!({"cmd": "add_image", "path": "a.png", "h": 60.0}),
        );
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        assert_eq!(r["w"], 120.0);
        assert_eq!(r["h"], 60.0);

        // 非法尺寸 → 结构化报错
        let r = handle(
            &mut doc,
            json!({"cmd": "add_image", "path": "a.png", "w": 0.0}),
        );
        assert_eq!(r["ok"], false, "{r}");
    }

    #[test]
    fn add_image_without_asset_is_structured_error() {
        let mut doc = TestDoc::new();
        let r = handle(&mut doc, json!({"cmd": "add_image", "path": "missing.png"}));
        assert_eq!(r["ok"], false);
        assert!(r["error"].as_str().unwrap().contains("load_image"));
    }

    #[test]
    fn arrange_linear_moves_and_undoes() {
        let mut doc = TestDoc::new();
        let mut ids = Vec::new();
        for (i, (x, y)) in [(500.0, 300.0), (0.0, 0.0), (100.0, 900.0)]
            .iter()
            .enumerate()
        {
            let r = handle(
                &mut doc,
                json!({"cmd": "add_shape", "shape": "rect", "x": x, "y": y,
                       "w": 100.0 + i as f64, "h": 50.0}),
            );
            ids.push(r["id"].as_str().unwrap().to_string());
        }

        // ids 过滤 + linear + 锚点：按 z 序排成一行，起点 (100, 50)
        let r = handle(
            &mut doc,
            json!({"cmd": "arrange", "mode": "linear", "spacing": 10.0,
                   "x": 100.0, "y": 50.0, "ids": ids}),
        );
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        assert_eq!(r["arranged"], 3);

        let list = handle(&mut doc, json!({"cmd": "list", "full": true}));
        let items = list["items"].as_array().unwrap();
        assert_eq!(items.len(), 3);
        let mut xs = Vec::new();
        for it in items {
            let x = it["transform"]["pos"][0].as_f64().unwrap();
            let y = it["transform"]["pos"][1].as_f64().unwrap();
            assert!((y - 50.0).abs() < 1e-3, "y 应对齐锚点 50，got {y}");
            xs.push(x);
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        // 首元素锚在 100，后续依次 + 宽度 + spacing（宽度 100/101/102）
        assert!((xs[0] - 100.0).abs() < 1e-3, "xs={xs:?}");
        assert!((xs[1] - 210.0).abs() < 1e-3, "xs={xs:?}");
        assert!((xs[2] - 321.0).abs() < 1e-3, "xs={xs:?}");

        // 一步 undo 全部还原
        assert!(handle(&mut doc, json!({"cmd": "undo"}))["performed"]
            .as_bool()
            .unwrap());
        let list = handle(&mut doc, json!({"cmd": "list", "full": true}));
        let ys: Vec<f64> = list["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| it["transform"]["pos"][1].as_f64().unwrap())
            .collect();
        assert!(
            ys.contains(&300.0) && ys.contains(&0.0) && ys.contains(&900.0),
            "undo 后应回到原位: {ys:?}"
        );
    }

    /// 回归：不给 x/y 锚点时保持选区当前左上角（与 GUI 一致），不再把元素搬到画布原点。
    #[test]
    fn arrange_without_anchor_keeps_selection_position() {
        let mut doc = TestDoc::new();
        for (x, y) in [(500.0, 300.0), (100.0, 900.0)] {
            handle(
                &mut doc,
                json!({"cmd": "add_shape", "shape": "rect", "x": x, "y": y,
                       "w": 100.0, "h": 50.0}),
            );
        }
        let r = handle(
            &mut doc,
            json!({"cmd": "arrange", "mode": "linear", "spacing": 10.0}),
        );
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        let list = handle(&mut doc, json!({"cmd": "list", "full": true}));
        let items = list["items"].as_array().unwrap();
        let mut xs: Vec<f64> = items
            .iter()
            .map(|it| it["transform"]["pos"][0].as_f64().unwrap())
            .collect();
        let mut ys: Vec<f64> = items
            .iter()
            .map(|it| it["transform"]["pos"][1].as_f64().unwrap())
            .collect();
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert!(ys.iter().all(|y| (*y - 300.0).abs() < 1e-3), "{ys:?}");
        assert!((xs[0] - 100.0).abs() < 1e-3, "{xs:?}");
        assert!((xs[1] - 210.0).abs() < 1e-3, "{xs:?}");
    }

    #[test]
    fn arrange_nothing_is_structured_error() {
        let mut doc = TestDoc::new();
        // 空场景
        let r = handle(&mut doc, json!({"cmd": "arrange"}));
        assert_eq!(r["ok"], false);
        // 未知 mode
        let r = handle(
            &mut doc,
            json!({"cmd": "add_shape", "shape": "rect", "w": 10.0, "h": 10.0}),
        );
        let _ = r;
        let r = handle(&mut doc, json!({"cmd": "arrange", "mode": "spiral"}));
        assert_eq!(r["ok"], false);
        assert!(r["error"].as_str().unwrap().contains("unknown mode"));
        // 非法 spacing
        let r = handle(&mut doc, json!({"cmd": "arrange", "spacing": -1.0}));
        assert_eq!(r["ok"], false);
    }
}
