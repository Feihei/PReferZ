use super::*;
use crate::commands::AddItem;
use crate::item::{CropRect, Item, ItemKind};
use crate::rpc::dispatch;
use crate::rpc::test_support::TestDoc;
use crate::rpc::{ExportKind, ExportReply, PresentAction, PresentReply, RpcImage};
use crate::shape::{ArrowHeadStyle, CurveType, ShapeType};
use std::path::PathBuf;

fn call(doc: &mut TestDoc, req: Value) -> Value {
    dispatch(doc, &req)
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn add_shape_at(doc: &mut TestDoc, x: f32, y: f32, w: f32, h: f32) -> ItemId {
    let resp = call(
        doc,
        json!({"cmd": "add_shape", "shape": "rectangle", "x": x, "y": y, "w": w, "h": h}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    ItemId::parse_str(resp["id"].as_str().unwrap()).unwrap()
}

fn push_item(doc: &mut TestDoc, item: Item) -> ItemId {
    let id = item.id;
    doc.session.push(Box::new(AddItem::new(item)));
    id
}

fn add_pixmap(doc: &mut TestDoc, w: u32, h: u32, x: f32, y: f32) -> ItemId {
    push_item(doc, Item::new_pixmap(1, None, (w, h), x, y, 1.0, 1.0))
}

fn add_text(doc: &mut TestDoc, content: &str, x: f32, y: f32, size: f32) -> ItemId {
    push_item(
        doc,
        Item::new_text(content.to_string(), x, y, size, [0, 0, 0, 255]),
    )
}

fn add_bound_text(doc: &mut TestDoc, container: ItemId, x: f32, y: f32) -> ItemId {
    push_item(
        doc,
        Item::new_text_in("label".to_string(), x, y, 14.0, [0, 0, 0, 255], container),
    )
}

fn add_frame(doc: &mut TestDoc, number: u32, w: f32, h: f32, x: f32, y: f32) -> ItemId {
    push_item(doc, Item::new_frame(number, (w, h), x, y, None))
}

fn undo_len(doc: &TestDoc) -> usize {
    doc.session.undo_stack.undo_len()
}

fn undo(doc: &mut TestDoc) -> bool {
    call(doc, json!({"cmd": "undo"}))["performed"]
        .as_bool()
        .unwrap()
}

// ─────────────────────────── 注册表契约 ───────────────────────────

#[test]
fn registry_is_sorted_unique_and_every_op_is_dispatchable() {
    let names: Vec<&str> = all().iter().map(|op| op.name).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted, "注册表必须按名称字典序");
    let mut unique = names.clone();
    unique.dedup();
    assert_eq!(unique.len(), names.len(), "操作名必须唯一");
    assert_eq!(all().len(), 30);
    for op in all() {
        assert_eq!(op.input_schema["type"], "object", "{}", op.name);
        assert!(!op.description.is_empty(), "{} 缺少 description", op.name);
        assert!(!op.destructive, "{}", op.name);
        assert_eq!(
            op.read_only,
            op.name == "list",
            "{} read_only 标记",
            op.name
        );
        assert!(find(op.name).is_some());
        // 经 dispatch 调用时不得落到 unknown command；缺参数/空场景应得到具体校验错误
        //（list 无参合法，应返回 ok:true）。
        let mut doc = TestDoc::new();
        let resp = call(&mut doc, json!({ "cmd": op.name }));
        if op.name == "list" {
            assert_eq!(resp["ok"], true, "list {{}} 应成功: {resp}");
        } else {
            assert_eq!(resp["ok"], false, "{}: {resp}", op.name);
        }
        let err = resp["error"].as_str().unwrap_or_default();
        assert!(
            !err.contains("unknown command"),
            "{} 未被 dispatch 命中：{err}",
            op.name
        );
    }
    assert!(find("no_such_op").is_none());
}

// ─────────────────────────── move ───────────────────────────

#[test]
fn move_op_ids_selection_and_validation() {
    let mut doc = TestDoc::new();
    let a = add_shape_at(&mut doc, 10.0, 20.0, 100.0, 50.0);
    let b = add_shape_at(&mut doc, 50.0, 60.0, 30.0, 30.0);

    let resp = call(
        &mut doc,
        json!({"cmd": "move", "ids": [a.to_string()], "dx": 5.0, "dy": -5.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["moved"], 1);
    let item = doc.session.scene.get_item(&a).unwrap();
    assert!(approx(item.unrotated_top_left().x, 15.0));
    assert!(approx(item.unrotated_top_left().y, 15.0));
    // 未选中项不动
    assert!(approx(
        doc.session.scene.get_item(&b).unwrap().transform.pos.y,
        60.0
    ));

    // 选区回退
    call(&mut doc, json!({"cmd": "select", "ids": [b.to_string()]}));
    let resp = call(&mut doc, json!({"cmd": "move", "dx": 1.0, "dy": 2.0}));
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["moved"], 1);
    assert!(approx(
        doc.session.scene.get_item(&b).unwrap().transform.pos.x,
        51.0
    ));

    // 缺失 id / 空选区 / 非数字
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "move", "ids": [ItemId::new_v4().to_string()], "dx": 1.0, "dy": 1.0}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"].as_str().unwrap().contains("no item with id"));
    call(&mut doc, json!({"cmd": "deselect"}));
    let resp = call(&mut doc, json!({"cmd": "move", "dx": 1.0, "dy": 1.0}));
    assert_eq!(resp["ok"], false);
    assert!(resp["error"].as_str().unwrap().contains("no ids given"));
    let resp = call(
        &mut doc,
        json!({"cmd": "move", "ids": [a.to_string()], "dx": "x", "dy": 1.0}),
    );
    assert_eq!(resp["ok"], false);
    assert_eq!(undo_len(&doc), before, "失败调用不得入 undo");
}

// ─────────────────────────── rotate ───────────────────────────

#[test]
fn rotate_single_around_own_center_and_undo() {
    let mut doc = TestDoc::new();
    let id = add_shape_at(&mut doc, 100.0, 50.0, 100.0, 50.0);
    let center = doc.session.scene.get_item(&id).unwrap().canvas_center();

    let resp = call(
        &mut doc,
        json!({"cmd": "rotate", "ids": [id.to_string()], "angle": 90.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["rotated"], 1);
    assert_eq!(resp["angle"], 90.0);
    let item = doc.session.scene.get_item(&id).unwrap();
    assert!(approx(item.transform.rotation.to_degrees(), 90.0));
    // 绕自身视觉中心旋转：中心不动，未旋转外框左上角也不变。
    assert!(approx(item.canvas_center().x, center.x));
    assert!(approx(item.canvas_center().y, center.y));
    assert!(approx(item.unrotated_top_left().x, 100.0));
    assert!(approx(item.unrotated_top_left().y, 50.0));

    // 列表摘要同一口径
    let listed = call(&mut doc, json!({"cmd": "list", "ids": [id.to_string()]}));
    assert!(approx(
        listed["items"][0]["x"].as_f64().unwrap() as f32,
        100.0
    ));
    assert!(approx(
        listed["items"][0]["rotation"].as_f64().unwrap() as f32,
        90.0
    ));

    // 0 度：无变化、不入栈
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "rotate", "ids": [id.to_string()], "angle": 0.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["rotated"], 0);
    assert_eq!(undo_len(&doc), before);

    assert!(undo(&mut doc));
    let item = doc.session.scene.get_item(&id).unwrap();
    assert!(approx(item.transform.rotation.to_degrees(), 0.0));
    assert!(approx(item.canvas_center().x, center.x));
}

#[test]
fn rotate_multiple_around_common_center_and_skip_bound_text() {
    let mut doc = TestDoc::new();
    let a = add_shape_at(&mut doc, 0.0, 0.0, 100.0, 50.0); // 中心 (50,25)
    let b = add_shape_at(&mut doc, 100.0, 0.0, 100.0, 50.0); // 中心 (150,25)
    let bound = add_bound_text(&mut doc, a, 10.0, 10.0);
    // 并集包围盒 x 0..200, y 0..50 → 公共中心 (100,25)
    let resp = call(
        &mut doc,
        json!({
            "cmd": "rotate",
            "ids": [a.to_string(), b.to_string(), bound.to_string()],
            "angle": 90.0
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["rotated"], 2, "绑定文字不参与旋转");
    let ia = doc.session.scene.get_item(&a).unwrap();
    let ib = doc.session.scene.get_item(&b).unwrap();
    // 屏幕坐标顺时针 90°：(-50, 0) → (0, -50)；(50, 0) → (0, 50)
    assert!(approx(ia.canvas_center().x, 100.0) && approx(ia.canvas_center().y, -25.0));
    assert!(approx(ib.canvas_center().x, 100.0) && approx(ib.canvas_center().y, 75.0));
    assert!(approx(ia.transform.rotation.to_degrees(), 90.0));
    assert!(approx(ib.transform.rotation.to_degrees(), 90.0));
    // 绑定文字 transform 未被动过（渲染层随容器重算）
    assert_eq!(
        doc.session.scene.get_item(&bound).unwrap().transform,
        Item::new_text_in("label".into(), 10.0, 10.0, 14.0, [0, 0, 0, 255], a).transform
    );

    // 只给绑定文字 → 无可旋转目标
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "rotate", "ids": [bound.to_string()], "angle": 30.0}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("no rotatable targets"));
    assert_eq!(undo_len(&doc), before);

    // 一条 undo 同时回滚两个形状
    assert!(undo(&mut doc));
    let ia = doc.session.scene.get_item(&a).unwrap();
    assert!(approx(ia.canvas_center().x, 50.0) && approx(ia.canvas_center().y, 25.0));
    assert!(approx(ia.transform.rotation, 0.0));
}

#[test]
fn rotate_free_text_is_allowed_but_scale_keeps_one() {
    let mut doc = TestDoc::new();
    let t = add_text(&mut doc, "hello", 100.0, 100.0, 20.0);
    let center = doc.session.scene.get_item(&t).unwrap().canvas_center();
    let resp = call(
        &mut doc,
        json!({"cmd": "rotate", "ids": [t.to_string()], "angle": 45.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let item = doc.session.scene.get_item(&t).unwrap();
    assert!(approx(item.transform.rotation.to_degrees(), 45.0));
    assert!(approx(item.canvas_center().x, center.x));
    assert_eq!(item.transform.scale.x, 1.0);
}

// ─────────────────────────── scale ───────────────────────────

#[test]
fn scale_shape_and_multiple_around_common_center() {
    let mut doc = TestDoc::new();
    let id = add_shape_at(&mut doc, 10.0, 20.0, 100.0, 50.0); // 中心 (60,45)
    let resp = call(
        &mut doc,
        json!({"cmd": "scale", "ids": [id.to_string()], "factor": 2.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["scaled"], 1);
    assert_eq!(resp["factor"], 2.0);
    let item = doc.session.scene.get_item(&id).unwrap();
    assert!(approx(item.transform.scale.x, 2.0));
    assert!(approx(item.transform.scale.y, 2.0));
    // P' = C + f (P - C) = (60,45) + 2*(-50,-25) = (-40,-5)
    assert!(approx(item.transform.pos.x, -40.0));
    assert!(approx(item.transform.pos.y, -5.0));
    assert!(approx(item.canvas_center().x, 60.0) && approx(item.canvas_center().y, 45.0));

    // factor=1：无变化、不入栈
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "scale", "ids": [id.to_string()], "factor": 1.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["scaled"], 0);
    assert_eq!(undo_len(&doc), before);

    assert!(undo(&mut doc));
    let item = doc.session.scene.get_item(&id).unwrap();
    assert!(approx(item.transform.scale.x, 1.0));
    assert!(approx(item.transform.pos.x, 10.0));

    // 多目标：公共中心不动，中心间距按 factor 放大
    let mut doc = TestDoc::new();
    let a = add_shape_at(&mut doc, 0.0, 0.0, 100.0, 50.0);
    let b = add_shape_at(&mut doc, 200.0, 0.0, 100.0, 50.0);
    let resp = call(
        &mut doc,
        json!({"cmd": "scale", "ids": [a.to_string(), b.to_string()], "factor": 2.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["scaled"], 2);
    let ia = doc.session.scene.get_item(&a).unwrap();
    let ib = doc.session.scene.get_item(&b).unwrap();
    // 公共中心 (150,25)；a 中心 (50,25) → (150,25)+2*(-100,0)=(-50,25)
    assert!(approx(ia.canvas_center().x, -50.0) && approx(ia.canvas_center().y, 25.0));
    assert!(approx(ib.canvas_center().x, 350.0) && approx(ib.canvas_center().y, 25.0));
    assert!(approx(ia.transform.scale.x, 2.0));

    // factor <= 0 / 缺失 ids
    let resp = call(
        &mut doc,
        json!({"cmd": "scale", "ids": [a.to_string()], "factor": 0.0}),
    );
    assert_eq!(resp["ok"], false);
    let resp = call(&mut doc, json!({"cmd": "scale", "ids": [], "factor": 2.0}));
    assert_eq!(resp["ok"], false);
}

#[test]
fn scale_free_text_changes_font_size_and_clamps() {
    let mut doc = TestDoc::new();
    let t = add_text(&mut doc, "hello", 100.0, 100.0, 20.0);
    let before = doc.session.scene.get_item(&t).unwrap().canvas_center();
    let resp = call(
        &mut doc,
        json!({"cmd": "scale", "ids": [t.to_string()], "factor": 2.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["scaled"], 1);
    let item = doc.session.scene.get_item(&t).unwrap();
    let ItemKind::Text { font_size, .. } = &item.kind else {
        panic!("text");
    };
    assert!(approx(*font_size, 40.0));
    assert_eq!(item.transform.scale.x, 1.0, "文字 transform.scale 恒为 1");
    assert!(approx(item.canvas_center().x, before.x));
    assert!(approx(item.canvas_center().y, before.y));

    // 一条 undo 同时回滚字号与位置
    assert!(undo(&mut doc));
    let item = doc.session.scene.get_item(&t).unwrap();
    let ItemKind::Text { font_size, .. } = &item.kind else {
        panic!("text");
    };
    assert!(approx(*font_size, 20.0));
    assert!(approx(item.transform.pos.x, 100.0));

    // 字号上限夹到 TEXT_FONT_SIZE_MAX
    let resp = call(
        &mut doc,
        json!({"cmd": "scale", "ids": [t.to_string()], "factor": 100.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let item = doc.session.scene.get_item(&t).unwrap();
    let ItemKind::Text { font_size, .. } = &item.kind else {
        panic!("text");
    };
    assert!(approx(*font_size, crate::item::TEXT_FONT_SIZE_MAX));
}

#[test]
fn scale_skips_bound_text_but_scales_container() {
    let mut doc = TestDoc::new();
    let shape = add_shape_at(&mut doc, 0.0, 0.0, 100.0, 50.0);
    let bound = add_bound_text(&mut doc, shape, 10.0, 10.0);
    let resp = call(
        &mut doc,
        json!({
            "cmd": "scale",
            "ids": [shape.to_string(), bound.to_string()],
            "factor": 2.0
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["scaled"], 1);
    assert!(approx(
        doc.session
            .scene
            .get_item(&shape)
            .unwrap()
            .transform
            .scale
            .x,
        2.0
    ));
    let bound_item = doc.session.scene.get_item(&bound).unwrap();
    let ItemKind::Text { font_size, .. } = &bound_item.kind else {
        panic!("text");
    };
    assert!(approx(*font_size, 14.0), "绑定文字字号不随缩放变化");

    // 只给绑定文字 → 无可缩放目标
    let resp = call(
        &mut doc,
        json!({"cmd": "scale", "ids": [bound.to_string()], "factor": 2.0}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("no scalable targets"));
}

// ─────────────────────────── flip ───────────────────────────

#[test]
fn flip_toggles_axis_skips_text_and_undoes() {
    let mut doc = TestDoc::new();
    let shape = add_shape_at(&mut doc, 0.0, 0.0, 100.0, 50.0);
    let text = add_text(&mut doc, "hi", 10.0, 10.0, 16.0);

    let resp = call(
        &mut doc,
        json!({
            "cmd": "flip",
            "ids": [shape.to_string(), text.to_string()],
            "axis": "horizontal"
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["flipped"], 1);
    assert_eq!(resp["axis"], "horizontal");
    assert!(doc.session.scene.get_item(&shape).unwrap().transform.flip_h);
    assert!(!doc.session.scene.get_item(&shape).unwrap().transform.flip_v);
    assert!(!doc.session.scene.get_item(&text).unwrap().transform.flip_h);

    // 同一操作再执行 = 切换关闭（toggle）
    let resp = call(
        &mut doc,
        json!({"cmd": "flip", "ids": [shape.to_string()], "axis": "horizontal"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert!(!doc.session.scene.get_item(&shape).unwrap().transform.flip_h);

    // 垂直翻转 + undo（FlipItems 自反：undo 再翻一次回到翻转前）
    let resp = call(
        &mut doc,
        json!({"cmd": "flip", "ids": [shape.to_string()], "axis": "vertical"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert!(doc.session.scene.get_item(&shape).unwrap().transform.flip_v);
    assert!(undo(&mut doc));
    assert!(!doc.session.scene.get_item(&shape).unwrap().transform.flip_v);

    // 只有文字 → 报错且不入栈
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "flip", "ids": [text.to_string()], "axis": "horizontal"}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("no flippable targets"));
    assert_eq!(undo_len(&doc), before);

    // 非法 axis / 缺 axis
    let resp = call(
        &mut doc,
        json!({"cmd": "flip", "ids": [shape.to_string()], "axis": "diagonal"}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"].as_str().unwrap().contains("supported"));
    let resp = call(&mut doc, json!({"cmd": "flip", "ids": [shape.to_string()]}));
    assert_eq!(resp["ok"], false);
    assert!(resp["error"].as_str().unwrap().contains("missing 'axis'"));
}

// ─────────────────────────── crop ───────────────────────────

#[test]
fn crop_op_matches_update_and_validates_before_writing() {
    let mut doc = TestDoc::new();
    let pix = add_pixmap(&mut doc, 100, 50, 0.0, 0.0);
    let crop = json!({"x": 10.0, "y": 5.0, "width": 40.0, "height": 20.0});
    let resp = call(
        &mut doc,
        json!({"cmd": "crop", "ids": [pix.to_string()], "crop": crop}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["cropped"], 1);
    let item = doc.session.scene.get_item(&pix).unwrap();
    let ItemKind::Pixmap { crop: got, .. } = &item.kind else {
        panic!("pixmap");
    };
    assert_eq!(*got, Some(CropRect::new(10.0, 5.0, 40.0, 20.0)));
    assert!(approx(item.unrotated_top_left().x, 10.0));
    assert!(approx(item.unrotated_top_left().y, 5.0));
    assert!(approx(item.base_size().x * item.transform.scale.x, 40.0));

    // 同值幂等
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "crop", "ids": [pix.to_string()], "crop": crop}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["cropped"], 0);
    assert_eq!(undo_len(&doc), before);

    // 与 update.crop 同语义（另一个文档同样参数）
    let mut other = TestDoc::new();
    let pix2 = add_pixmap(&mut other, 100, 50, 0.0, 0.0);
    let resp = call(
        &mut other,
        json!({"cmd": "update", "ids": [pix2.to_string()], "crop": crop}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let a = doc.session.scene.get_item(&pix).unwrap();
    let b = other.session.scene.get_item(&pix2).unwrap();
    assert_eq!(a.transform, b.transform);
    assert_eq!(
        serde_json::to_value(&a.kind).unwrap(),
        serde_json::to_value(&b.kind).unwrap()
    );

    // 整图矩形归一为无裁剪 → 无变化
    let resp = call(
        &mut doc,
        json!({"cmd": "crop", "ids": [pix.to_string()], "crop": null}),
    );
    assert_eq!(resp["cropped"], 1);
    let html = call(
        &mut doc,
        json!({
            "cmd": "crop",
            "ids": [pix.to_string()],
            "crop": {"x": 0.0, "y": 0.0, "width": 100.0, "height": 50.0}
        }),
    );
    assert_eq!(html["ok"], true, "{html}");
    assert_eq!(html["cropped"], 0, "整图矩形归一为 null（已是 null）");

    // 越界报错且不改文档
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({
            "cmd": "crop",
            "ids": [pix.to_string()],
            "crop": {"x": 80.0, "y": 0.0, "width": 30.0, "height": 10.0}
        }),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("exceeds image bounds"));
    assert_eq!(undo_len(&doc), before);

    // 多目标：第二个越界 → 整批失败，第一个也不得被改
    let p1 = add_pixmap(&mut doc, 100, 50, 0.0, 0.0);
    let p2 = add_pixmap(&mut doc, 10, 10, 0.0, 0.0);
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({
            "cmd": "crop",
            "ids": [p1.to_string(), p2.to_string()],
            "crop": {"x": 0.0, "y": 0.0, "width": 20.0, "height": 10.0}
        }),
    );
    assert_eq!(resp["ok"], false, "{resp}");
    assert_eq!(undo_len(&doc), before);
    let ItemKind::Pixmap { crop: c1, .. } = &doc.session.scene.get_item(&p1).unwrap().kind else {
        panic!("pixmap");
    };
    assert_eq!(*c1, None, "校验失败不得留下部分写入");

    // 非 Pixmap 跳过；全非 Pixmap 报错
    let shape = add_shape_at(&mut doc, 0.0, 0.0, 10.0, 10.0);
    let resp = call(
        &mut doc,
        json!({
            "cmd": "crop",
            "ids": [shape.to_string(), p1.to_string()],
            "crop": {"x": 0.0, "y": 0.0, "width": 20.0, "height": 10.0}
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["cropped"], 1);
    let resp = call(
        &mut doc,
        json!({
            "cmd": "crop",
            "ids": [shape.to_string()],
            "crop": {"x": 0.0, "y": 0.0, "width": 20.0, "height": 10.0}
        }),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("no pixmap targets"));

    // 一条 undo 回滚
    assert!(undo(&mut doc));
    let ItemKind::Pixmap { crop: c1, .. } = &doc.session.scene.get_item(&p1).unwrap().kind else {
        panic!("pixmap");
    };
    assert_eq!(*c1, None);
}

// ─────────────────────────── normalize ───────────────────────────

#[test]
fn normalize_pixmaps_default_and_explicit_target() {
    let mut doc = TestDoc::new();
    let p1 = add_pixmap(&mut doc, 100, 50, 0.0, 0.0);
    let p2 = add_pixmap(&mut doc, 200, 100, 300.0, 0.0);
    let shape = add_shape_at(&mut doc, 0.0, 200.0, 10.0, 10.0);

    // target 缺省 = 首个目标当前宽度（p1 = 100）；shape 跳过
    let resp = call(
        &mut doc,
        json!({
            "cmd": "normalize",
            "ids": [shape.to_string(), p1.to_string(), p2.to_string()],
            "mode": "width"
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["normalized"], 1);
    assert_eq!(resp["target"], 100.0);
    let i1 = doc.session.scene.get_item(&p1).unwrap();
    let i2 = doc.session.scene.get_item(&p2).unwrap();
    assert!(approx(i1.transform.scale.x, 1.0));
    assert!(approx(i2.transform.scale.x, 0.5));
    assert!(approx(i2.transform.scale.y, 0.5), "等比缩放");
    assert!(approx(i2.transform.pos.x, 300.0), "位置不变");

    // 再跑同一操作 → 无变化、不入栈
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({
            "cmd": "normalize",
            "ids": [p1.to_string(), p2.to_string()],
            "mode": "width"
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["normalized"], 0);
    assert_eq!(undo_len(&doc), before);

    assert!(undo(&mut doc));
    assert!(approx(
        doc.session.scene.get_item(&p2).unwrap().transform.scale.x,
        1.0
    ));

    // 显式 target 可用于单个 pixmap
    let resp = call(
        &mut doc,
        json!({
            "cmd": "normalize",
            "ids": [p1.to_string()],
            "mode": "height",
            "target": 25.0
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["normalized"], 1);
    assert_eq!(resp["target"], 25.0);
    assert!(approx(
        doc.session.scene.get_item(&p1).unwrap().transform.scale.x,
        0.5
    ));

    // 面积模式：显式 target = 20000 → 100×50 图 factor 2
    let mut doc2 = TestDoc::new();
    let q = add_pixmap(&mut doc2, 100, 50, 0.0, 0.0);
    let resp = call(
        &mut doc2,
        json!({
            "cmd": "normalize",
            "ids": [q.to_string()],
            "mode": "area",
            "target": 20000.0
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert!(approx(
        doc2.session.scene.get_item(&q).unwrap().transform.scale.x,
        2.0
    ));

    // 选区回退：选区按 z 升序取首个（q1 先加入 → z 更低）
    let mut doc3 = TestDoc::new();
    let q1 = add_pixmap(&mut doc3, 100, 50, 0.0, 0.0);
    let q2 = add_pixmap(&mut doc3, 200, 100, 300.0, 0.0);
    call(
        &mut doc3,
        json!({"cmd": "select", "ids": [q1.to_string(), q2.to_string()]}),
    );
    let resp = call(&mut doc3, json!({"cmd": "normalize", "mode": "area"}));
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["target"], 5000.0, "首个目标（z 升序）面积 100×50");
    assert_eq!(resp["normalized"], 1);
    assert!(approx(
        doc3.session.scene.get_item(&q2).unwrap().transform.scale.x,
        0.5
    ));
}

#[test]
fn normalize_validation_errors() {
    let mut doc = TestDoc::new();
    let p1 = add_pixmap(&mut doc, 100, 50, 0.0, 0.0);

    // 单个 pixmap 且无 target
    let resp = call(
        &mut doc,
        json!({"cmd": "normalize", "ids": [p1.to_string()], "mode": "width"}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("at least 2 pixmap targets"));
    // target <= 0
    let resp = call(
        &mut doc,
        json!({"cmd": "normalize", "ids": [p1.to_string()], "mode": "width", "target": 0.0}),
    );
    assert_eq!(resp["ok"], false);
    // 非 pixmap
    let shape = add_shape_at(&mut doc, 0.0, 0.0, 10.0, 10.0);
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "normalize", "ids": [shape.to_string()], "mode": "width"}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("no pixmap targets"));
    // 非法 mode
    let resp = call(
        &mut doc,
        json!({"cmd": "normalize", "ids": [p1.to_string()], "mode": "depth"}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"].as_str().unwrap().contains("supported"));
    assert_eq!(undo_len(&doc), before, "no-op 操作也不得入 undo");
}

// ─────────────────────────── group / z_order ───────────────────────────

#[test]
fn group_and_ungroup_ops_share_update_semantics() {
    let mut doc = TestDoc::new();
    let a = add_shape_at(&mut doc, 0.0, 0.0, 10.0, 10.0);
    let b = add_shape_at(&mut doc, 20.0, 0.0, 10.0, 10.0);
    let c = add_shape_at(&mut doc, 40.0, 0.0, 10.0, 10.0);

    // 默认 action = group
    let resp = call(
        &mut doc,
        json!({"cmd": "group", "ids": [a.to_string(), b.to_string()]}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["grouped"], 2);
    let ga = doc.session.scene.get_item(&a).unwrap().group_id;
    let gb = doc.session.scene.get_item(&b).unwrap().group_id;
    assert!(ga.is_some());
    assert_eq!(ga, gb);
    assert_eq!(doc.session.scene.get_item(&c).unwrap().group_id, None);

    // 换组：b 与 c 编新组，a 的旧组关闭
    let resp = call(
        &mut doc,
        json!({"cmd": "group", "ids": [b.to_string(), c.to_string()], "action": "group"}),
    );
    assert_eq!(resp["grouped"], 2);
    let gb2 = doc.session.scene.get_item(&b).unwrap().group_id;
    let gc = doc.session.scene.get_item(&c).unwrap().group_id;
    assert!(gb2.is_some() && gb2 != ga);
    assert_eq!(gb2, gc);
    assert_eq!(doc.session.scene.get_item(&a).unwrap().group_id, ga);

    // 一条 undo 回到 b 在旧组
    assert!(undo(&mut doc));
    assert_eq!(doc.session.scene.get_item(&b).unwrap().group_id, ga);
    assert_eq!(doc.session.scene.get_item(&c).unwrap().group_id, None);

    // ungroup 只影响已编组目标；未编组的忽略且无变化不入栈
    let resp = call(
        &mut doc,
        json!({"cmd": "group", "ids": [a.to_string(), c.to_string()], "action": "ungroup"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["ungrouped"], 1);
    assert_eq!(doc.session.scene.get_item(&a).unwrap().group_id, None);
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "group", "ids": [c.to_string()], "action": "ungroup"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["ungrouped"], 0);
    assert_eq!(undo_len(&doc), before);

    // 单目标 grouping → 报错且不改文档
    let resp = call(&mut doc, json!({"cmd": "group", "ids": [c.to_string()]}));
    assert_eq!(resp["ok"], false);
    assert!(resp["error"].as_str().unwrap().contains("at least 2"));
    assert_eq!(undo_len(&doc), before);

    // 与 update.group 同语义（组 id 随机，但行为形态一致）
    let mut other = TestDoc::new();
    let oa = add_shape_at(&mut other, 0.0, 0.0, 10.0, 10.0);
    let ob = add_shape_at(&mut other, 20.0, 0.0, 10.0, 10.0);
    let resp = call(
        &mut other,
        json!({"cmd": "update", "ids": [oa.to_string(), ob.to_string()], "group": true}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["updated"], 2);
    assert!(other
        .session
        .scene
        .get_item(&oa)
        .unwrap()
        .group_id
        .is_some());
    assert_eq!(
        other.session.scene.get_item(&oa).unwrap().group_id,
        other.session.scene.get_item(&ob).unwrap().group_id
    );
}

#[test]
fn z_order_op_front_back_forward_backward_and_frames_excluded() {
    let mut doc = TestDoc::new();
    let a = add_shape_at(&mut doc, 0.0, 0.0, 10.0, 10.0);
    let b = add_shape_at(&mut doc, 20.0, 0.0, 10.0, 10.0);
    let c = add_shape_at(&mut doc, 40.0, 0.0, 10.0, 10.0);
    // 初始 z 升序：a < b < c
    assert!(doc.session.scene.get_item(&a).unwrap().z < doc.session.scene.get_item(&b).unwrap().z);
    assert!(doc.session.scene.get_item(&b).unwrap().z < doc.session.scene.get_item(&c).unwrap().z);

    let resp = call(
        &mut doc,
        json!({"cmd": "z_order", "ids": [a.to_string()], "mode": "front"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["reordered"], 1);
    assert_eq!(resp["mode"], "front");
    assert!(doc.session.scene.get_item(&a).unwrap().z > doc.session.scene.get_item(&c).unwrap().z);

    let resp = call(
        &mut doc,
        json!({"cmd": "z_order", "ids": [a.to_string()], "mode": "backward"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    // 上移一层：a 与紧邻非选中的 c 交换
    let za = doc.session.scene.get_item(&a).unwrap().z;
    let zc = doc.session.scene.get_item(&c).unwrap().z;
    assert!(zc > za, "backward 后 a 应在 c 之下");

    let resp = call(
        &mut doc,
        json!({"cmd": "z_order", "ids": [b.to_string()], "mode": "front"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert!(doc.session.scene.get_item(&b).unwrap().z > zc);

    let resp = call(
        &mut doc,
        json!({"cmd": "z_order", "ids": [b.to_string()], "mode": "back"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert!(doc.session.scene.get_item(&b).unwrap().z < za);

    // 一条 undo 恢复 b 在前
    assert!(undo(&mut doc));
    assert!(doc.session.scene.get_item(&b).unwrap().z > zc);

    // 多目标先按当前 z 排序；Frame 不参与
    let frame = add_frame(&mut doc, 1, 800.0, 600.0, 100.0, 100.0);
    let resp = call(
        &mut doc,
        json!({
            "cmd": "z_order",
            "ids": [frame.to_string(), c.to_string(), a.to_string()],
            "mode": "front"
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["reordered"], 2);
    assert!(
        doc.session.scene.get_item(&c).unwrap().z > doc.session.scene.get_item(&a).unwrap().z,
        "按当前 z 升序依次前置，相对顺序保持"
    );
    assert!(
        doc.session.scene.get_item(&a).unwrap().z > doc.session.scene.get_item(&frame).unwrap().z,
        "Frame 不参与，留在底部"
    );

    // 只给 Frame → 报错且不入栈
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "z_order", "ids": [frame.to_string()], "mode": "front"}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("no reorderable targets"));
    assert_eq!(undo_len(&doc), before);

    // 非法 mode
    let resp = call(
        &mut doc,
        json!({"cmd": "z_order", "ids": [c.to_string()], "mode": "sideways"}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"].as_str().unwrap().contains("supported"));
}

// ─────────────────────────── frame_preset / frame_renumber ───────────────────────────

#[test]
fn frame_preset_ratio_paper_follow_and_undo() {
    let mut doc = TestDoc::new();
    let frame = add_frame(&mut doc, 1, 200.0, 100.0, 0.0, 0.0);
    // 新画框默认 follow_global_ratio = true
    assert!(doc
        .session
        .scene
        .get_item(&frame)
        .unwrap()
        .frame_follows_global_ratio());

    let resp = call(
        &mut doc,
        json!({"cmd": "frame_preset", "ids": [frame.to_string()], "preset": "16:9"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["applied"], 1);
    assert_eq!(resp["preset"], "16:9");
    let item = doc.session.scene.get_item(&frame).unwrap();
    let ItemKind::Frame { base_size, .. } = &item.kind else {
        panic!("frame");
    };
    // 有效长边 200 保持；短边 = 200 * 9 / 16 = 112.5；中心 (100,50) 不动
    assert!(approx(base_size.0, 200.0));
    assert!(approx(base_size.1, 112.5));
    assert!(approx(item.transform.scale.x, 1.0));
    assert!(approx(item.transform.pos.x, 0.0));
    assert!(approx(item.transform.pos.y, -6.25));
    assert!(
        !item.frame_follows_global_ratio(),
        "套用预设 = 解除跟随全局"
    );

    // 同预设再套一次 → 无变化、不入栈
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "frame_preset", "ids": [frame.to_string()], "preset": "16:9"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["applied"], 0);
    assert_eq!(undo_len(&doc), before);

    // 一条 undo 还原几何 + follow 状态
    assert!(undo(&mut doc));
    let item = doc.session.scene.get_item(&frame).unwrap();
    let ItemKind::Frame { base_size, .. } = &item.kind else {
        panic!("frame");
    };
    assert!(approx(base_size.0, 200.0) && approx(base_size.1, 100.0));
    assert!(approx(item.transform.pos.y, 0.0));
    assert!(item.frame_follows_global_ratio());

    // 纸张预设：A4 竖 = 794×1123，中心锚定
    let resp = call(
        &mut doc,
        json!({"cmd": "frame_preset", "ids": [frame.to_string()], "preset": "a4_portrait"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let item = doc.session.scene.get_item(&frame).unwrap();
    let ItemKind::Frame { base_size, .. } = &item.kind else {
        panic!("frame");
    };
    assert!(approx(base_size.0, 794.0) && approx(base_size.1, 1123.0));
    // 原中心 (100,50) → pos = (100-397, 50-561.5)
    assert!(approx(item.transform.pos.x, -297.0));
    assert!(approx(item.transform.pos.y, -511.5));

    // 非 Frame 跳过；全非 Frame 报错；非法 preset 报错
    let shape = add_shape_at(&mut doc, 0.0, 0.0, 10.0, 10.0);
    let resp = call(
        &mut doc,
        json!({
            "cmd": "frame_preset",
            "ids": [shape.to_string(), frame.to_string()],
            "preset": "1:1"
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["applied"], 1, "只统计 Frame 目标");
    let resp = call(
        &mut doc,
        json!({"cmd": "frame_preset", "ids": [shape.to_string()], "preset": "1:1"}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"].as_str().unwrap().contains("frame target"));
    let resp = call(
        &mut doc,
        json!({"cmd": "frame_preset", "ids": [frame.to_string()], "preset": "21:9"}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"].as_str().unwrap().contains("supported"));

    // scale≠1 的旧几何按有效尺寸计算（100×100 @ scale 2 → 有效 200×200）
    let mut doc2 = TestDoc::new();
    let f2 = push_item(&mut doc2, {
        let mut f = Item::new_frame(1, (100.0, 100.0), 0.0, 0.0, None);
        f.transform.scale = crate::spaces::CanvasVector::new(2.0, 2.0);
        f
    });
    let resp = call(
        &mut doc2,
        json!({"cmd": "frame_preset", "ids": [f2.to_string()], "preset": "16:9"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let item = doc2.session.scene.get_item(&f2).unwrap();
    let ItemKind::Frame { base_size, .. } = &item.kind else {
        panic!("frame");
    };
    assert!(approx(base_size.0, 200.0) && approx(base_size.1, 112.5));
    assert!(approx(item.transform.scale.x, 1.0));
}

#[test]
fn frame_renumber_shifts_conflicts_and_validates() {
    let mut doc = TestDoc::new();
    let f1 = add_frame(&mut doc, 1, 100.0, 100.0, 0.0, 0.0);
    let f2 = add_frame(&mut doc, 2, 100.0, 100.0, 200.0, 0.0);
    let f3 = add_frame(&mut doc, 3, 100.0, 100.0, 400.0, 0.0);

    // 同号：无操作、不入栈
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "frame_renumber", "ids": [f2.to_string()], "number": 2}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["renumbered"], 0);
    assert_eq!(resp["shifted"], 0);
    assert_eq!(undo_len(&doc), before);

    // f1 → 2：f2(2) → 3，f3(3) → 4（顺移），f1 → 2
    let resp = call(
        &mut doc,
        json!({"cmd": "frame_renumber", "ids": [f1.to_string()], "number": 2}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["renumbered"], 1);
    assert_eq!(resp["number"], 2);
    assert_eq!(resp["shifted"], 2);
    assert_eq!(
        doc.session.scene.get_item(&f1).unwrap().frame_number(),
        Some(2)
    );
    assert_eq!(
        doc.session.scene.get_item(&f2).unwrap().frame_number(),
        Some(3)
    );
    assert_eq!(
        doc.session.scene.get_item(&f3).unwrap().frame_number(),
        Some(4)
    );

    // 一条 undo 全部还原
    assert!(undo(&mut doc));
    assert_eq!(
        doc.session.scene.get_item(&f1).unwrap().frame_number(),
        Some(1)
    );
    assert_eq!(
        doc.session.scene.get_item(&f2).unwrap().frame_number(),
        Some(2)
    );
    assert_eq!(
        doc.session.scene.get_item(&f3).unwrap().frame_number(),
        Some(3)
    );

    // 选区回退（恰好一个 Frame）
    call(&mut doc, json!({"cmd": "select", "ids": [f3.to_string()]}));
    let resp = call(&mut doc, json!({"cmd": "frame_renumber", "number": 1}));
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["shifted"], 2);
    assert_eq!(
        doc.session.scene.get_item(&f3).unwrap().frame_number(),
        Some(1)
    );

    // 多个目标 / 非 Frame / 非法 number 报错且不改文档
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "frame_renumber", "ids": [f1.to_string(), f2.to_string()], "number": 5}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("exactly one frame target"));
    assert_eq!(undo_len(&doc), before);
    let shape = add_shape_at(&mut doc, 0.0, 0.0, 10.0, 10.0);
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "frame_renumber", "ids": [shape.to_string()], "number": 5}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"].as_str().unwrap().contains("not a frame"));
    let resp = call(
        &mut doc,
        json!({"cmd": "frame_renumber", "ids": [f1.to_string()], "number": 0}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"].as_str().unwrap().contains("positive integer"));
    assert_eq!(undo_len(&doc), before);
}

// ─────────────────────────── arrange（迁移回归）───────────────────────────

#[test]
fn arrange_migrated_behavior_and_validation() {
    let mut doc = TestDoc::new();
    let a = add_shape_at(&mut doc, 0.0, 0.0, 50.0, 50.0);
    let b = add_shape_at(&mut doc, 200.0, 0.0, 50.0, 50.0);
    let bound = add_bound_text(&mut doc, a, 5.0, 5.0);

    // 默认 optimal 整场景（排除绑定文本）：两个形状排成不重叠结果，至少一个移动
    let resp = call(&mut doc, json!({"cmd": "arrange", "spacing": 10.0}));
    assert_eq!(resp["ok"], true, "{resp}");
    assert!(resp["arranged"].as_u64().unwrap() >= 1);

    // 显式 ids 顺序保持；不存在的 id 报错
    let resp = call(
        &mut doc,
        json!({"cmd": "arrange", "ids": [a.to_string(), b.to_string()], "mode": "linear", "x": 0.0, "y": 0.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "arrange", "ids": [ItemId::new_v4().to_string()]}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"].as_str().unwrap().contains("no item with id"));
    assert_eq!(undo_len(&doc), before);

    // 只给绑定文本 → nothing to arrange
    let resp = call(
        &mut doc,
        json!({"cmd": "arrange", "ids": [bound.to_string()]}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("nothing to arrange"));

    // 非法 spacing / mode
    let resp = call(&mut doc, json!({"cmd": "arrange", "spacing": -1.0}));
    assert_eq!(resp["ok"], false);
    let resp = call(&mut doc, json!({"cmd": "arrange", "mode": "spiral"}));
    assert_eq!(resp["ok"], false);
}

// ─────────────────────────── 创建类（S3 / C1） ───────────────────────────

#[test]
fn migrated_create_ops_keep_results_and_single_undo() {
    // add_shape
    let mut doc = TestDoc::new();
    let resp = call(
        &mut doc,
        json!({"cmd": "add_shape", "shape": "rect", "x": 10.0, "y": 20.0, "w": 30.0, "h": 40.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let shape_id = ItemId::parse_str(resp["id"].as_str().unwrap()).unwrap();
    let item = doc.session.scene.get_item(&shape_id).unwrap();
    assert!(matches!(
        &item.kind,
        ItemKind::Shape { shape_type: ShapeType::Rectangle, base_size, .. } if *base_size == (30.0, 40.0)
    ));
    assert!(approx(item.transform.pos.x, 10.0) && approx(item.transform.pos.y, 20.0));

    // add_text
    let resp = call(
        &mut doc,
        json!({"cmd": "add_text", "text": "hi", "font_size": 18}),
    );
    assert_eq!(resp["ok"], true, "{resp}");

    // add_item（Frame 转义舱）
    let kind = json!({"Frame": {"base_size": [800.0, 600.0], "number": 2}});
    let resp = call(&mut doc, json!({"cmd": "add_item", "kind": kind}));
    assert_eq!(resp["ok"], true, "{resp}");

    // add_mermaid：整批一条 undo
    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "add_mermaid", "mermaid": "flowchart TD\n a[开始] --> b{判断}"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["nodes"], 2);
    assert_eq!(resp["edges"], 1);
    assert_eq!(undo_len(&doc), before + 1);
    assert!(undo(&mut doc));
    assert_eq!(doc.session.scene.items.len(), 3);

    // add_chart
    let resp = call(
        &mut doc,
        json!({"cmd": "add_chart", "labels": ["a", "b"], "values": [1, -2], "chart_type": "line"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["points"], 2);

    // add_image 走宿主 load_image
    doc.canned_image = Some(RpcImage {
        texture_id: 9,
        filename: Some("a.png".to_string()),
        width: 200,
        height: 100,
    });
    let resp = call(
        &mut doc,
        json!({"cmd": "add_image", "path": "a.png", "w": 100.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["width"], 200);
    assert_eq!(resp["w"], 100.0);
    assert_eq!(resp["h"], 50.0);
}

#[test]
fn add_line_normalizes_points_and_applies_style() {
    let mut doc = TestDoc::new();
    let resp = call(
        &mut doc,
        json!({"cmd": "add_line", "points": [[100.0, 50.0], [200.0, 50.0], [200.0, 150.0]]}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let id = ItemId::parse_str(resp["id"].as_str().unwrap()).unwrap();
    let item = doc.session.scene.get_item(&id).unwrap();
    assert!(approx(item.transform.pos.x, 100.0) && approx(item.transform.pos.y, 50.0));
    match &item.kind {
        ItemKind::Shape {
            shape_type,
            base_size,
            points,
            closed,
            curve_type,
            start_arrow,
            end_arrow,
            ..
        } => {
            assert_eq!(*shape_type, ShapeType::Polyline);
            assert_eq!(*base_size, (100.0, 100.0));
            assert_eq!(*points, vec![(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)]);
            assert!(!*closed);
            assert_eq!(*curve_type, CurveType::Straight);
            assert!(start_arrow.is_none() && end_arrow.is_none());
        }
        other => panic!("expected polyline, got {other:?}"),
    }
    assert!(undo(&mut doc));
    assert!(doc.session.scene.get_item(&id).is_none());

    // 闭合 + 曲线 + 箭头 + 填充
    let resp = call(
        &mut doc,
        json!({
            "cmd": "add_line",
            "points": [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0]],
            "closed": true,
            "curve_type": "curved",
            "start_arrow": "dot",
            "end_arrow": "triangle",
            "fill": "#ff0000",
            "stroke_width": 6.0
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let id = ItemId::parse_str(resp["id"].as_str().unwrap()).unwrap();
    match &doc.session.scene.get_item(&id).unwrap().kind {
        ItemKind::Shape {
            closed,
            curve_type,
            start_arrow,
            end_arrow,
            fill,
            fill_follow_stroke,
            stroke,
            ..
        } => {
            assert!(*closed);
            assert_eq!(*curve_type, CurveType::Curved);
            assert_eq!(*start_arrow, Some(ArrowHeadStyle::Dot));
            assert_eq!(*end_arrow, Some(ArrowHeadStyle::Triangle));
            assert_eq!(*fill, Some([255, 0, 0, 255]));
            assert!(!*fill_follow_stroke);
            assert!(approx(stroke.width, 6.0));
        }
        other => panic!("expected polyline, got {other:?}"),
    }

    // 校验失败不改文档
    let before = undo_len(&doc);
    for (req, needle) in [
        (json!({"cmd": "add_line"}), "missing 'points'"),
        (
            json!({"cmd": "add_line", "points": [[0.0, 0.0]]}),
            "at least 2 points",
        ),
        (
            json!({"cmd": "add_line", "points": [[0.0, 0.0], [10.0, 10.0]], "closed": true}),
            "at least 3 points",
        ),
        (
            json!({"cmd": "add_line", "points": [[0.0, 0.0], [10.0, 10.0]], "fill": "#fff"}),
            "requires a closed line",
        ),
        (
            json!({"cmd": "add_line", "points": [[5.0, 5.0], [5.0, 5.0]]}),
            "all be identical",
        ),
        (
            json!({
                "cmd": "add_line",
                "points": [[0.0, 0.0], [10.0, 10.0]],
                "end_arrow": "bar"
            }),
            "invalid 'end_arrow'",
        ),
        (
            json!({"cmd": "add_line", "points": [["a", 0.0], [1.0, 1.0]]}),
            "array of 2 numbers",
        ),
    ] {
        let resp = call(&mut doc, req);
        assert_eq!(resp["ok"], false, "{resp}");
        let err = resp["error"].as_str().unwrap_or_default();
        assert!(err.contains(needle), "expected '{needle}' in '{err}'");
    }
    assert_eq!(undo_len(&doc), before);
}

#[test]
fn add_polygon_creates_closed_polyline_with_curve_and_fill() {
    let mut doc = TestDoc::new();
    let resp = call(
        &mut doc,
        json!({
            "cmd": "add_polygon",
            "points": [[10.0, 10.0], [60.0, 10.0], [35.0, 50.0]],
            "curve_type": "curved",
            "fill": "#00ff00"
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let id = ItemId::parse_str(resp["id"].as_str().unwrap()).unwrap();
    let item = doc.session.scene.get_item(&id).unwrap();
    assert!(approx(item.transform.pos.x, 10.0) && approx(item.transform.pos.y, 10.0));
    match &item.kind {
        ItemKind::Shape {
            shape_type,
            base_size,
            closed,
            curve_type,
            fill,
            fill_follow_stroke,
            start_arrow,
            end_arrow,
            ..
        } => {
            assert_eq!(*shape_type, ShapeType::Polyline);
            assert_eq!(*base_size, (50.0, 40.0));
            assert!(*closed);
            assert_eq!(*curve_type, CurveType::Curved);
            assert_eq!(*fill, Some([0, 255, 0, 255]));
            assert!(!*fill_follow_stroke);
            assert!(start_arrow.is_none() && end_arrow.is_none());
        }
        other => panic!("expected polygon, got {other:?}"),
    }

    let before = undo_len(&doc);
    let resp = call(
        &mut doc,
        json!({"cmd": "add_polygon", "points": [[0.0, 0.0], [10.0, 10.0]]}),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("at least 3 points"));
    assert_eq!(undo_len(&doc), before);
}

#[test]
fn add_elbow_defaults_end_arrow_and_honors_overrides() {
    let mut doc = TestDoc::new();
    let resp = call(
        &mut doc,
        json!({"cmd": "add_elbow", "points": [[10.0, 20.0], [30.0, 80.0]]}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let id = ItemId::parse_str(resp["id"].as_str().unwrap()).unwrap();
    let item = doc.session.scene.get_item(&id).unwrap();
    assert!(approx(item.transform.pos.x, 10.0) && approx(item.transform.pos.y, 20.0));
    match &item.kind {
        ItemKind::Shape {
            shape_type,
            base_size,
            start_arrow,
            end_arrow,
            roundness,
            ..
        } => {
            assert_eq!(*shape_type, ShapeType::Elbow);
            assert_eq!(*base_size, (20.0, 60.0));
            assert!(start_arrow.is_none());
            assert_eq!(*end_arrow, Some(ArrowHeadStyle::Arrow));
            assert_eq!(*roundness, 0.0);
        }
        other => panic!("expected elbow, got {other:?}"),
    }

    let resp = call(
        &mut doc,
        json!({
            "cmd": "add_elbow",
            "points": [[0.0, 0.0], [50.0, 50.0]],
            "start_arrow": "triangle_outline",
            "end_arrow": null,
            "roundness": 0.25
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let id = ItemId::parse_str(resp["id"].as_str().unwrap()).unwrap();
    match &doc.session.scene.get_item(&id).unwrap().kind {
        ItemKind::Shape {
            start_arrow,
            end_arrow,
            roundness,
            ..
        } => {
            assert_eq!(*start_arrow, Some(ArrowHeadStyle::TriangleOutline));
            assert!(end_arrow.is_none());
            assert!(approx(*roundness, 0.25));
        }
        other => panic!("expected elbow, got {other:?}"),
    }

    let before = undo_len(&doc);
    for (req, needle) in [
        (
            json!({"cmd": "add_elbow", "points": [[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]]}),
            "exactly 2 points",
        ),
        (
            json!({"cmd": "add_elbow", "points": [[0.0, 0.0], [10.0, 10.0]], "roundness": 1.5}),
            "between 0 and 1",
        ),
        (
            json!({"cmd": "add_elbow", "points": [[0.0, 0.0], [10.0, 10.0]], "stroke_width": 0}),
            "positive finite",
        ),
    ] {
        let resp = call(&mut doc, req);
        assert_eq!(resp["ok"], false, "{resp}");
        let err = resp["error"].as_str().unwrap_or_default();
        assert!(err.contains(needle), "expected '{needle}' in '{err}'");
    }
    assert_eq!(undo_len(&doc), before);
}

#[test]
fn add_freedraw_defaults_pressures_and_color_and_validates() {
    let mut doc = TestDoc::new();
    let resp = call(
        &mut doc,
        json!({"cmd": "add_freedraw", "points": [[10.0, 10.0], [20.0, 30.0]]}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let id = ItemId::parse_str(resp["id"].as_str().unwrap()).unwrap();
    let item = doc.session.scene.get_item(&id).unwrap();
    assert!(approx(item.transform.pos.x, 10.0) && approx(item.transform.pos.y, 10.0));
    match &item.kind {
        ItemKind::Freedraw {
            points,
            pressures,
            stroke_width,
            color,
        } => {
            assert_eq!(*points, vec![(0.0, 0.0), (10.0, 20.0)]);
            assert_eq!(*pressures, vec![1.0, 1.0]);
            assert!(approx(*stroke_width, 4.0));
            assert_eq!(*color, crate::color_space::DEFAULT_INK_RGBA);
        }
        other => panic!("expected freedraw, got {other:?}"),
    }

    let resp = call(
        &mut doc,
        json!({
            "cmd": "add_freedraw",
            "points": [[0.0, 0.0], [10.0, 0.0], [20.0, 10.0]],
            "pressures": [0.5, 1.0, 0.75],
            "stroke_width": 8.0,
            "color": "#ff0000"
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let id = ItemId::parse_str(resp["id"].as_str().unwrap()).unwrap();
    match &doc.session.scene.get_item(&id).unwrap().kind {
        ItemKind::Freedraw {
            pressures,
            stroke_width,
            color,
            ..
        } => {
            assert_eq!(*pressures, vec![0.5, 1.0, 0.75]);
            assert!(approx(*stroke_width, 8.0));
            assert_eq!(*color, [255, 0, 0, 255]);
        }
        other => panic!("expected freedraw, got {other:?}"),
    }

    let before = undo_len(&doc);
    for (req, needle) in [
        (
            json!({"cmd": "add_freedraw", "points": [[0.0, 0.0]]}),
            "at least 2 points",
        ),
        (
            json!({"cmd": "add_freedraw", "points": [[0.0, 0.0], [1.0, 1.0]], "pressures": [1.0]}),
            "must match 'points' length",
        ),
        (
            json!({"cmd": "add_freedraw", "points": [[0.0, 0.0], [1.0, 1.0]], "pressures": [0.0, 1.0]}),
            "in (0, 1]",
        ),
        (
            json!({"cmd": "add_freedraw", "points": [[1.0, 1.0], [1.0, 1.0]]}),
            "all be identical",
        ),
        (
            json!({"cmd": "add_freedraw", "points": [[0.0, 0.0], [1.0, 1.0]], "color": 5}),
            "color must be a hex string",
        ),
    ] {
        let resp = call(&mut doc, req);
        assert_eq!(resp["ok"], false, "{resp}");
        let err = resp["error"].as_str().unwrap_or_default();
        assert!(err.contains(needle), "expected '{needle}' in '{err}'");
    }
    assert_eq!(undo_len(&doc), before);
}

// ─────────────────────────── export（X1） ───────────────────────────

fn canned_export(doc: &mut TestDoc, width: u32, height: u32, bytes: usize) {
    doc.canned_export = Some(ExportReply {
        width,
        height,
        bytes,
    });
}

#[test]
fn export_resolves_selection_whole_canvas_and_bound_text() {
    let mut doc = TestDoc::new();

    // 空画布 + 空选区 → nothing to export，宿主不被调用
    let resp = call(
        &mut doc,
        json!({"cmd": "export", "format": "png", "path": "out.png"}),
    );
    assert_eq!(resp["ok"], false, "{resp}");
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("nothing to export (the canvas is empty)"));
    assert!(doc.last_export.is_none());

    let a = add_shape_at(&mut doc, 10.0, 20.0, 100.0, 60.0);
    let bound = add_bound_text(&mut doc, a, 30.0, 40.0);
    let b = add_shape_at(&mut doc, 200.0, 0.0, 40.0, 40.0);
    canned_export(&mut doc, 232, 152, 999);

    // 空选区 → 整画布（全部 item，含绑定文字）；区域 = 并集 + 8px 边距
    let resp = call(
        &mut doc,
        json!({"cmd": "export", "format": "png", "path": "all.png"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["path"], "all.png");
    assert_eq!(resp["format"], "png");
    assert_eq!(resp["width"], 232);
    assert_eq!(resp["height"], 152);
    assert_eq!(resp["bytes"], 999);
    let req = doc.last_export.clone().expect("host called");
    assert_eq!(req.kind, ExportKind::Png);
    assert_eq!(req.path, PathBuf::from("all.png"));
    assert_eq!(req.scale, 2.0);
    assert!(!req.transparent);
    assert!(req.ids.contains(&a) && req.ids.contains(&bound) && req.ids.contains(&b));
    assert_eq!(req.ids.len(), 3);
    // 全部 bbox (10,0)-(240,80)，外扩 8 → (2,-8) 宽 246 高 96
    assert!(approx(req.region.min_x(), 2.0) && approx(req.region.min_y(), -8.0));
    assert!(approx(req.region.width(), 246.0) && approx(req.region.height(), 96.0));

    // 选中容器 a → 绑定文字随行（不含 b），区域跟随选区
    call(&mut doc, json!({"cmd": "select", "ids": [a.to_string()]}));
    let resp = call(
        &mut doc,
        json!({"cmd": "export", "format": "svg", "path": "sel.svg", "transparent": true}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["path"], "sel.svg");
    assert_eq!(resp["format"], "svg");
    let req = doc.last_export.clone().unwrap();
    assert_eq!(req.kind, ExportKind::Svg);
    assert_eq!(req.scale, 1.0);
    assert!(req.transparent);
    assert!(req.ids.contains(&a) && req.ids.contains(&bound) && !req.ids.contains(&b));
    assert!(approx(req.region.width(), 116.0) && approx(req.region.height(), 76.0));

    // 选中绑定文字 → 容器随行
    call(
        &mut doc,
        json!({"cmd": "select", "ids": [bound.to_string()]}),
    );
    let resp = call(
        &mut doc,
        json!({"cmd": "export", "format": "png", "path": "b.png", "scale": 3.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let req = doc.last_export.clone().unwrap();
    assert_eq!(req.scale, 3.0);
    assert!(req.ids.contains(&a) && req.ids.contains(&bound));

    // 显式 ids：去重 + 展开；与选区无关
    let resp = call(
        &mut doc,
        json!({
            "cmd": "export",
            "format": "PNG",
            "path": "x.png",
            "ids": [b.to_string(), b.to_string()]
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["format"], "png");
    let req = doc.last_export.clone().unwrap();
    assert_eq!(req.ids, vec![b]);
}

#[test]
fn export_validates_before_calling_host_and_enforces_pixel_cap() {
    let mut doc = TestDoc::new();
    let a = add_shape_at(&mut doc, 0.0, 0.0, 100.0, 60.0);
    canned_export(&mut doc, 10, 10, 1);

    let cases = [
        (json!({"cmd": "export"}), "missing 'format'"),
        (
            json!({"cmd": "export", "format": "jpg", "path": "a.png"}),
            "invalid 'format' value 'jpg'",
        ),
        (
            json!({"cmd": "export", "format": "png"}),
            "missing or non-string field 'path'",
        ),
        (
            json!({"cmd": "export", "format": "png", "path": "   "}),
            "'path' must not be empty",
        ),
        (
            json!({"cmd": "export", "format": "png", "path": "a.png", "scale": 0}),
            "'scale' must be a number in (0, 8]",
        ),
        (
            json!({"cmd": "export", "format": "png", "path": "a.png", "scale": 9}),
            "'scale' must be a number in (0, 8]",
        ),
        (
            json!({"cmd": "export", "format": "png", "path": "a.png", "scale": "x"}),
            "field 'scale' must be a number",
        ),
        (
            json!({"cmd": "export", "format": "svg", "path": "a.svg", "scale": 2}),
            "'scale' only applies to 'format': 'png'",
        ),
        (
            json!({"cmd": "export", "format": "png", "path": "a.png", "transparent": "yes"}),
            "field 'transparent' must be a boolean",
        ),
        (
            json!({"cmd": "export", "format": "png", "path": "a.png", "ids": []}),
            "'ids' must not be empty",
        ),
        (
            json!({
                "cmd": "export",
                "format": "png",
                "path": "a.png",
                "ids": [ItemId::new_v4().to_string()]
            }),
            "no item with id",
        ),
    ];
    for (req, needle) in cases {
        doc.last_export = None;
        let resp = call(&mut doc, req);
        assert_eq!(resp["ok"], false, "{resp}");
        let err = resp["error"].as_str().unwrap_or_default();
        assert!(err.contains(needle), "expected '{needle}' in '{err}'");
        assert!(
            doc.last_export.is_none(),
            "validation failure must not call host: {err}"
        );
    }

    // 像素上限：4016x4016 @ 2x = 8032x8032 ≈ 64.5M > 16M，写前拒绝
    let big = add_shape_at(&mut doc, 0.0, 0.0, 4000.0, 4000.0);
    let resp = call(
        &mut doc,
        json!({
            "cmd": "export",
            "format": "png",
            "path": "big.png",
            "ids": [big.to_string()],
            "scale": 2
        }),
    );
    assert_eq!(resp["ok"], false, "{resp}");
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("exceeds the 16000000 pixel limit"));
    assert!(doc.last_export.is_none());
    // SVG 不受像素上限限制，正常交给宿主
    let resp = call(
        &mut doc,
        json!({
            "cmd": "export",
            "format": "svg",
            "path": "big.svg",
            "ids": [big.to_string()]
        }),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert!(doc.last_export.is_some());

    // 宿主错误原样透传（无宿主渲染器时的报错由 RpcDoc 默认实现给出）
    doc.canned_export = None;
    let resp = call(
        &mut doc,
        json!({
            "cmd": "export",
            "format": "png",
            "path": "a.png",
            "ids": [a.to_string()]
        }),
    );
    assert_eq!(resp["ok"], false);
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("export is not available in core tests"));
}

// ─────────────────────────── viewport / present（X2） ───────────────────────────

#[test]
fn viewport_zoom_center_fit_reset_and_validation() {
    let mut doc = TestDoc::new();
    // 视口面板默认占位 800×600（ViewportState::default）；这些 op 不改它。
    let screen = doc.session.viewport.screen_rect;

    // 空场景 fit all → nothing to fit，视口不变
    let resp = call(&mut doc, json!({"cmd": "viewport", "action": "fit"}));
    assert_eq!(resp["ok"], false, "{resp}");
    assert!(resp["error"].as_str().unwrap().contains("nothing to fit"));
    assert!(approx(doc.session.viewport.zoom, 1.0));

    // zoom：绝对缩放（视口中心不动），返回生效值
    let resp = call(
        &mut doc,
        json!({"cmd": "viewport", "action": "zoom", "zoom": 2.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["action"], "zoom");
    assert!(approx(resp["zoom"].as_f64().unwrap() as f32, 2.0));
    assert!(approx(doc.session.viewport.zoom, 2.0));

    // 超上限 → 钳到 max_zoom，返回钳制后的值
    let resp = call(
        &mut doc,
        json!({"cmd": "viewport", "action": "ZOOM", "zoom": 50.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert!(approx(
        resp["zoom"].as_f64().unwrap() as f32,
        doc.session.viewport.max_zoom
    ));

    // center：改视口中心（pan），不改 zoom
    let resp = call(
        &mut doc,
        json!({"cmd": "viewport", "action": "center", "x": 120.0, "y": -80.0}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["pan_x"], 120.0);
    assert_eq!(resp["pan_y"], -80.0);
    assert!(approx(doc.session.viewport.pan.x, 120.0));
    assert!(approx(doc.session.viewport.pan.y, -80.0));
    assert!(approx(
        doc.session.viewport.zoom,
        doc.session.viewport.max_zoom
    ));

    // 两个形状：fit 全部 = 内容 AABB，90% 填充、不钳 min/max
    let a = add_shape_at(&mut doc, 0.0, 0.0, 100.0, 100.0);
    let b = add_shape_at(&mut doc, 300.0, 100.0, 100.0, 100.0);
    let content = doc.session.scene.content_bounding_rect().unwrap();
    let expect = (screen.width() / content.width()).min(screen.height() / content.height()) * 0.9;
    let resp = call(&mut doc, json!({"cmd": "viewport", "action": "fit"}));
    assert_eq!(resp["ok"], true, "{resp}");
    assert!(
        approx(doc.session.viewport.zoom, expect),
        "zoom {} != {}",
        doc.session.viewport.zoom,
        expect
    );
    assert!(approx(doc.session.viewport.pan.x, content.center().x));
    assert!(approx(doc.session.viewport.pan.y, content.center().y));

    // fit selection：只装选中项
    call(&mut doc, json!({"cmd": "select", "ids": [a.to_string()]}));
    let sel = doc.session.scene.selection_bounding_rect().unwrap();
    let expect_sel = (screen.width() / sel.width()).min(screen.height() / sel.height()) * 0.9;
    let resp = call(
        &mut doc,
        json!({"cmd": "viewport", "action": "fit", "target": "selection"}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert!(approx(doc.session.viewport.zoom, expect_sel));
    assert!(approx(doc.session.viewport.pan.x, sel.center().x));

    // fit ids：显式目标（给了 ids 便默认 target=ids，与选区无关）
    let resp = call(
        &mut doc,
        json!({"cmd": "viewport", "action": "fit", "ids": [b.to_string()]}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    let bb = doc.session.scene.get_item(&b).unwrap().bounding_rect();
    assert!(approx(doc.session.viewport.pan.x, bb.center().x));
    assert!(approx(doc.session.viewport.pan.y, bb.center().y));

    // reset：回 100% / 原点
    let resp = call(&mut doc, json!({"cmd": "viewport", "action": "reset"}));
    assert_eq!(resp["ok"], true, "{resp}");
    assert!(approx(doc.session.viewport.zoom, 1.0));
    assert!(approx(doc.session.viewport.pan.x, 0.0));
    assert!(approx(doc.session.viewport.pan.y, 0.0));

    // 错误：任一校验失败都不改视口
    call(&mut doc, json!({"cmd": "deselect"}));
    let before = (doc.session.viewport.zoom, doc.session.viewport.pan);
    let cases = [
        (json!({"cmd": "viewport"}), "missing 'action'"),
        (
            json!({"cmd": "viewport", "action": "pan"}),
            "invalid 'action' value 'pan'",
        ),
        (
            json!({"cmd": "viewport", "action": "zoom"}),
            "missing 'zoom'",
        ),
        (
            json!({"cmd": "viewport", "action": "zoom", "zoom": 0}),
            "'zoom' must be a positive number",
        ),
        (
            json!({"cmd": "viewport", "action": "zoom", "zoom": -1}),
            "'zoom' must be a positive number",
        ),
        (
            json!({"cmd": "viewport", "action": "center", "x": 1}),
            "missing 'y'",
        ),
        (
            json!({"cmd": "viewport", "action": "fit", "target": "selection"}),
            "nothing to fit (the selection is empty)",
        ),
        (
            json!({"cmd": "viewport", "action": "fit", "ids": []}),
            "'ids' must not be empty",
        ),
        (
            json!({
                "cmd": "viewport",
                "action": "fit",
                "target": "ids",
                "ids": [ItemId::new_v4().to_string()]
            }),
            "nothing to fit",
        ),
        (
            json!({
                "cmd": "viewport",
                "action": "fit",
                "target": "all",
                "ids": [a.to_string()]
            }),
            "field 'ids' only applies to 'target': 'ids'",
        ),
        (
            json!({"cmd": "viewport", "action": "fit", "target": "page"}),
            "invalid 'target' value 'page'",
        ),
    ];
    for (req, needle) in cases {
        let resp = call(&mut doc, req);
        assert_eq!(resp["ok"], false, "{resp}");
        let err = resp["error"].as_str().unwrap_or_default();
        assert!(err.contains(needle), "expected '{needle}' in '{err}'");
        assert!(
            approx(doc.session.viewport.zoom, before.0)
                && approx(doc.session.viewport.pan.x, before.1.x)
                && approx(doc.session.viewport.pan.y, before.1.y),
            "validation failure must not move the viewport: {err}"
        );
    }
}

#[test]
fn present_actions_route_to_host_and_validate() {
    let mut doc = TestDoc::new();

    // 无 GUI 宿主（测试宿主）→ 结构化错误，动作仍到达宿主
    // （真实 headless 的「requires a running GUI instance」提示在 `tests/mcp.rs` 覆盖）
    let resp = call(&mut doc, json!({"cmd": "present", "action": "status"}));
    assert_eq!(resp["ok"], false, "{resp}");
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("present is not available in core tests"));
    assert_eq!(doc.last_present, Some(PresentAction::Status));

    // 预置宿主状态 → 原样回 {active, index, count}
    doc.canned_present = Some(PresentReply {
        active: true,
        index: 2,
        count: 5,
    });
    let resp = call(&mut doc, json!({"cmd": "present", "action": "next"}));
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(resp["active"], true);
    assert_eq!(resp["index"], 2);
    assert_eq!(resp["count"], 5);
    assert_eq!(doc.last_present, Some(PresentAction::Next));

    // 其余动作走同一通道（大小写不敏感）
    for (action, expected) in [
        ("START", PresentAction::Start),
        ("exit", PresentAction::Exit),
        ("Prev", PresentAction::Prev),
        ("status", PresentAction::Status),
    ] {
        let resp = call(&mut doc, json!({"cmd": "present", "action": action}));
        assert_eq!(resp["ok"], true, "{action}: {resp}");
        assert_eq!(doc.last_present, Some(expected), "{action}");
    }

    // goto：1 基页码
    let resp = call(
        &mut doc,
        json!({"cmd": "present", "action": "goto", "index": 3}),
    );
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(doc.last_present, Some(PresentAction::Goto(3)));

    // 参数错误：不调宿主（越界页码由宿主按实际页数报错）
    doc.last_present = None;
    let cases = [
        (json!({"cmd": "present"}), "missing 'action'"),
        (
            json!({"cmd": "present", "action": "pause"}),
            "invalid 'action' value 'pause'",
        ),
        (
            json!({"cmd": "present", "action": "goto"}),
            "missing 'index'",
        ),
        (
            json!({"cmd": "present", "action": "goto", "index": 0}),
            "'index' must be an integer >= 1",
        ),
        (
            json!({"cmd": "present", "action": "goto", "index": -2}),
            "'index' must be an integer >= 1",
        ),
        (
            json!({"cmd": "present", "action": "goto", "index": 1.5}),
            "'index' must be an integer >= 1",
        ),
    ];
    for (req, needle) in cases {
        let resp = call(&mut doc, req);
        assert_eq!(resp["ok"], false, "{resp}");
        let err = resp["error"].as_str().unwrap_or_default();
        assert!(err.contains(needle), "expected '{needle}' in '{err}'");
        assert!(
            doc.last_present.is_none(),
            "validation failure must not call host: {err}"
        );
    }

    // 宿主错误原样透传（「未激活 / 页码越界」由 GUI 宿主给具体消息）
    doc.canned_present = None;
    let resp = call(&mut doc, json!({"cmd": "present", "action": "next"}));
    assert_eq!(resp["ok"], false);
    assert!(resp["error"]
        .as_str()
        .unwrap()
        .contains("present is not available in core tests"));
}

/// S4 / X3：`select` 六种 mode、`additive` 兼容与冲突、非法参数不改选区、返回最终选区数。
#[test]
fn select_modes_additive_and_v5_schema() {
    use crate::item::ItemKind;

    let list = crate::rpc::tools_list_result();
    let def = list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "select")
        .expect("select tool");
    let props = def["inputSchema"]["properties"].as_object().unwrap();
    assert!(
        props.contains_key("mode") && props.contains_key("additive") && props.contains_key("ids")
    );
    assert!(def["inputSchema"].get("required").is_none());

    let mut doc = TestDoc::new();
    let a = add_shape_at(&mut doc, 0.0, 0.0, 100.0, 50.0);
    let ta = add_bound_text(&mut doc, a, 10.0, 10.0);
    let b = add_shape_at(&mut doc, 200.0, 0.0, 80.0, 40.0);
    let tf = add_text(&mut doc, "free", 400.0, 0.0, 16.0);
    let unknown = ItemId::new_v4();

    // 默认 replace；additive=true 无 mode 等价 add
    let r = call(&mut doc, json!({"cmd": "select", "ids": [a]}));
    assert_eq!(r["ok"], true);
    assert_eq!(r["selected"], 1);
    assert!(doc.session.scene.selection_contains(&a) && doc.session.scene.selection.len() == 1);
    let r = call(
        &mut doc,
        json!({"cmd": "select", "ids": [b], "additive": true}),
    );
    assert_eq!(r["selected"], 2);
    assert!(doc.session.scene.selection_contains(&a) && doc.session.scene.selection_contains(&b));

    // replace 传空 ids 全不选；additive=true 传空 ids 不动原选区
    let r = call(
        &mut doc,
        json!({"cmd": "select", "ids": [], "additive": true}),
    );
    assert_eq!(r["selected"], 2);
    let r = call(&mut doc, json!({"cmd": "select", "ids": []}));
    assert_eq!(r["selected"], 0);
    assert!(doc.session.scene.selection.is_empty());

    // toggle 翻转已存在项、跳过未知 id
    call(&mut doc, json!({"cmd": "select", "ids": [a, b]}));
    let r = call(
        &mut doc,
        json!({"cmd": "select", "mode": "TOGGLE", "ids": [a, unknown]}),
    );
    assert_eq!(r["selected"], 1);
    assert!(doc.session.scene.selection_contains(&b) && !doc.session.scene.selection_contains(&a));

    // add / remove
    call(
        &mut doc,
        json!({"cmd": "select", "mode": "add", "ids": [a]}),
    );
    assert_eq!(doc.session.scene.selection.len(), 2);
    let r = call(
        &mut doc,
        json!({"cmd": "select", "mode": "remove", "ids": [b]}),
    );
    assert_eq!(r["selected"], 1);
    assert!(doc.session.scene.selection_contains(&a));

    // all 跳过绑定文字
    let r = call(&mut doc, json!({"cmd": "select", "mode": "all"}));
    let non_bound = doc
        .session
        .scene
        .items
        .iter()
        .filter(|it| {
            !matches!(
                it.kind,
                ItemKind::Text {
                    container_id: Some(_),
                    ..
                }
            )
        })
        .count();
    assert_eq!(r["selected"], non_bound as u64);
    assert!(!doc.session.scene.selection_contains(&ta));
    assert!(doc.session.scene.selection_contains(&tf));

    // none 清空
    let r = call(&mut doc, json!({"cmd": "select", "mode": "none"}));
    assert_eq!(r["selected"], 0);

    // 参数错误不改选区
    call(&mut doc, json!({"cmd": "select", "ids": [a]}));
    let cases = [
        (json!({"cmd": "select"}), "missing 'ids' array"),
        (
            json!({"cmd": "select", "ids": [a], "additive": "yes"}),
            "field 'additive' must be a boolean",
        ),
        (
            json!({"cmd": "select", "mode": "none", "additive": true}),
            "'additive' conflicts with 'mode'",
        ),
        (
            json!({"cmd": "select", "mode": "all", "ids": [a]}),
            "does not apply to mode 'all'",
        ),
        (
            json!({"cmd": "select", "mode": "bogus", "ids": [a]}),
            "invalid 'mode'",
        ),
        (
            json!({"cmd": "select", "ids": ["not-a-uuid"]}),
            "invalid item id",
        ),
    ];
    for (req, needle) in cases {
        let r = call(&mut doc, req);
        assert_eq!(r["ok"], false, "{r}");
        assert!(
            r["error"].as_str().unwrap_or_default().contains(needle),
            "{needle} 应在 {r}"
        );
        assert!(doc.session.scene.selection.len() == 1 && doc.session.scene.selection_contains(&a));
    }

    // JSONL 便捷命令保留且不走 MCP 工具表
    assert_eq!(call(&mut doc, json!({"cmd": "select_all"}))["ok"], true);
    assert!(call(&mut doc, json!({"cmd": "deselect"}))["selected"] == 0);
    assert!(crate::ops::find("select_all").is_none() && crate::ops::find("deselect").is_none());
}

/// S4：`open`/`save`/`list`/`select` 已入注册表，`list` 只读，`save` 保留结构化错误码。
#[test]
fn session_ops_migrated_and_save_error_code_preserved() {
    for name in ["open", "save", "list", "select"] {
        let op = crate::ops::find(name).expect("migrated op in registry");
        assert_eq!(op.read_only, name == "list");
        assert!(!op.destructive);
    }

    let mut doc = TestDoc::new();
    let a = add_shape_at(&mut doc, 0.0, 0.0, 100.0, 50.0);
    let b = add_shape_at(&mut doc, 150.0, 0.0, 50.0, 50.0);
    let r = call(&mut doc, json!({"cmd": "list"}));
    assert_eq!(r["ok"], true);
    let items = r["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], b.to_string(), "list 按 z 降序");
    assert_eq!(items[1]["id"], a.to_string());
    let r = call(&mut doc, json!({"cmd": "list", "ids": [a], "full": true}));
    assert_eq!(r["items"].as_array().unwrap().len(), 1);
    let r = call(&mut doc, json!({"cmd": "list", "ids": [ItemId::new_v4()]}));
    assert_eq!(r["ok"], false);
    assert!(r["error"].as_str().unwrap().contains("no item with id"));

    let r = call(&mut doc, json!({"cmd": "open"}));
    assert_eq!(r["ok"], false);
    assert!(r["error"].as_str().unwrap().contains("path"));
    assert_eq!(
        call(&mut doc, json!({"cmd": "save", "path": 123}))["ok"],
        false
    );

    // JSONL 失败响应保留顶层 code
    doc.busy_save = true;
    let r = call(&mut doc, json!({"cmd": "save"}));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "document_busy", "{r}");

    // MCP tools/call 的 isError 文本同样带 code
    let line = json!({
        "jsonrpc": "2.0", "id": 7, "method": "tools/call",
        "params": {"name": "save", "arguments": {}}
    })
    .to_string();
    let resp = crate::rpc::handle_message(&mut doc, &line).unwrap();
    assert_eq!(resp["result"]["isError"], true, "{resp}");
    assert!(resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("document_busy"));
}

/// X3：`copy` / `paste` 缓冲、绑定文字联动、组/容器重映射、落位、z 置顶与单条 undo。
#[test]
fn copy_paste_bound_text_placement_and_undo() {
    let mut doc = TestDoc::new();
    let a = add_shape_at(&mut doc, 100.0, 200.0, 100.0, 60.0);
    let ta = add_bound_text(&mut doc, a, 110.0, 210.0);
    let b = add_shape_at(&mut doc, 400.0, 50.0, 50.0, 50.0);
    assert_eq!(
        call(&mut doc, json!({"cmd": "group", "ids": [a, b]}))["ok"],
        true
    );

    // 空剪贴板 paste 报错且不改文档/undo/选区
    let undo_before = doc.session.undo_stack.undo_len();
    let r = call(&mut doc, json!({"cmd": "paste"}));
    assert_eq!(r["ok"], false);
    assert!(r["error"].as_str().unwrap().contains("clipboard is empty"));
    assert_eq!(doc.session.undo_stack.undo_len(), undo_before);
    assert_eq!(doc.session.scene.items.len(), 3);

    // 单边 x/y 报错且不改缓冲/场景
    let r = call(&mut doc, json!({"cmd": "paste", "x": 50.0}));
    assert_eq!(r["ok"], false);
    assert!(r["error"]
        .as_str()
        .unwrap()
        .contains("'x' and 'y' must be given together"));

    // 显式只复制 a：连带绑定文字 ta（copied=2），a 在组里但 b 未复制 → 副本 group_id 清空
    select_only(&mut doc, a);
    let r = call(&mut doc, json!({"cmd": "copy", "ids": [a]}));
    assert_eq!(r["ok"], true);
    assert_eq!(r["copied"], 2);
    assert!(doc.session.scene.selection_contains(&a) && doc.session.scene.selection.len() == 1);
    assert_eq!(
        doc.session.undo_stack.undo_len(),
        undo_before,
        "copy 不入 undo"
    );

    let old_next_z = doc.session.scene.next_z;

    let r = call(&mut doc, json!({"cmd": "paste", "x": 500.0, "y": 600.0}));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["pasted"], 2);
    let ids: Vec<ItemId> = r["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| ItemId::parse_str(v.as_str().unwrap()).unwrap())
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(!ids.contains(&a) && !ids.contains(&ta));
    assert_eq!(doc.session.scene.items.len(), 5);
    assert!(
        ids.iter()
            .all(|id| doc.session.scene.selection_contains(id))
            && doc.session.scene.selection.len() == 2
    );

    let new_a = ids
        .iter()
        .map(|id| doc.session.scene.get_item(id).unwrap())
        .find(|it| matches!(it.kind, ItemKind::Shape { .. }))
        .expect("pasted container shape")
        .clone();
    let new_ta = ids
        .iter()
        .map(|id| doc.session.scene.get_item(id).unwrap())
        .find(|it| match &it.kind {
            ItemKind::Text { container_id, .. } => *container_id == Some(new_a.id),
            _ => false,
        })
        .cloned()
        .expect("bound text remapped to pasted container");
    assert!(
        new_a.z >= old_next_z && new_ta.z >= old_next_z,
        "副本 z 置顶"
    );

    let new_union_cx = (new_a
        .bounding_rect()
        .min()
        .x
        .min(new_ta.bounding_rect().min().x)
        + new_a
            .bounding_rect()
            .max()
            .x
            .max(new_ta.bounding_rect().max().x))
        / 2.0;
    let new_union_cy = (new_a
        .bounding_rect()
        .min()
        .y
        .min(new_ta.bounding_rect().min().y)
        + new_a
            .bounding_rect()
            .max()
            .y
            .max(new_ta.bounding_rect().max().y))
        / 2.0;
    assert!(
        approx(new_union_cx, 500.0) && approx(new_union_cy, 600.0),
        "{new_union_cx},{new_union_cy}"
    );

    // 一条 undo 整批撤销、redo 恢复同一批 UUID
    assert!(doc.session.undo());
    assert_eq!(doc.session.scene.items.len(), 3);
    assert!(ids
        .iter()
        .all(|id| doc.session.scene.get_item(id).is_none()));
    assert!(doc.session.redo());
    assert_eq!(doc.session.scene.items.len(), 5);
    assert!(ids
        .iter()
        .all(|id| doc.session.scene.get_item(id).is_some()));

    // 默认落位 +10 偏移；缓冲跨 session reset 保留；整组复制重映射 group_id
    let mut doc2 = TestDoc::new();
    let x1 = add_shape_at(&mut doc2, 0.0, 0.0, 40.0, 40.0);
    let x2 = add_shape_at(&mut doc2, 100.0, 0.0, 40.0, 40.0);
    assert_eq!(
        call(&mut doc2, json!({"cmd": "group", "ids": [x1, x2]}))["ok"],
        true
    );
    assert_eq!(
        call(&mut doc2, json!({"cmd": "copy", "ids": [x1, x2]}))["copied"],
        2
    );
    doc2.session = crate::session::Session::new();
    assert_eq!(doc2.session.scene.items.len(), 0);
    let r = call(&mut doc2, json!({"cmd": "paste"}));
    assert_eq!(r["pasted"], 2, "缓冲跨 reset 保留: {r}");
    let copies: Vec<&Item> = r["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            doc2.session
                .scene
                .get_item(&ItemId::parse_str(v.as_str().unwrap()).unwrap())
                .unwrap()
        })
        .collect();
    assert!(copies
        .iter()
        .all(|it| it.group_id.is_some() && it.group_id == copies[0].group_id));
    let xs: Vec<f32> = copies.iter().map(|it| it.unrotated_top_left().x).collect();
    assert!(approx(xs[0].min(xs[1]), 10.0), "默认偏移 +10: {xs:?}");

    // 只复制组内单个普通形状（无绑定文字）→ 部分组不保留 group_id
    let sole = copies[0].id;
    let r = call(&mut doc2, json!({"cmd": "copy", "ids": [sole]}));
    assert_eq!(r["copied"], 1, "{r}");
    let r = call(&mut doc2, json!({"cmd": "paste"}));
    assert_eq!(r["pasted"], 1);
    let partial_id = ItemId::parse_str(r["ids"][0].as_str().unwrap()).unwrap();
    assert_eq!(
        doc2.session.scene.get_item(&partial_id).unwrap().group_id,
        None
    );

    // 复制空选区报错
    call(&mut doc2, json!({"cmd": "select", "ids": []}));
    let r = call(&mut doc2, json!({"cmd": "copy"}));
    assert_eq!(r["ok"], false);
}

fn select_only(doc: &mut TestDoc, id: ItemId) {
    call(doc, json!({"cmd": "select", "ids": [id]}));
}

// ─────────────────────────── C2 创建参数与 update 字段对齐 ───────────────────────────

fn merge_json(base: &Value, extra: &Value) -> Value {
    let mut obj = base.as_object().unwrap().clone();
    for (k, v) in extra.as_object().unwrap() {
        obj.insert(k.clone(), v.clone());
    }
    Value::Object(obj)
}

/// 比较 ItemKind 快照时剔除随机种子与文本测量缓存。
fn norm_kind(item: &Item) -> Value {
    let mut v = serde_json::to_value(&item.kind).unwrap();
    if let Some(inner) = v
        .as_object_mut()
        .and_then(|m| m.values_mut().next())
        .and_then(Value::as_object_mut)
    {
        inner.remove("seed");
        inner.remove("measured_size");
    }
    v
}

fn assert_create_update_parity(base: Value, shared: Value) {
    let mut doc = TestDoc::new();
    doc.canned_image = Some(RpcImage {
        texture_id: 9,
        filename: Some("c2.png".to_string()),
        width: 200,
        height: 100,
    });

    // A：创建时直接带共享字段（必须只占一步 undo）
    let u_before = undo_len(&doc);
    let ra = call(&mut doc, merge_json(&base, &shared));
    assert_eq!(ra["ok"], true, "create with shared fields failed: {ra}");
    let id_a = ItemId::parse_str(ra["id"].as_str().unwrap()).unwrap();
    assert_eq!(
        undo_len(&doc),
        u_before + 1,
        "create must push one undo entry"
    );
    let ia = doc.session.scene.get_item(&id_a).unwrap().clone();

    // 一步 undo 完整移除，redo 恢复带完整样式的快照
    assert!(undo(&mut doc));
    assert!(doc.session.scene.get_item(&id_a).is_none());
    let _ = call(&mut doc, json!({"cmd": "redo"}));
    let ir = doc
        .session
        .scene
        .get_item(&id_a)
        .expect("redo restores created item");
    assert_eq!(norm_kind(ir), norm_kind(&ia));
    assert_eq!(ir.link, ia.link);

    // B：基础创建后再 update 同一组共享字段 → 最终样式与 link 应与 A 一致
    let rb = call(&mut doc, base);
    assert_eq!(rb["ok"], true, "{rb}");
    let id_b = ItemId::parse_str(rb["id"].as_str().unwrap()).unwrap();
    let ureq = merge_json(
        &json!({"cmd": "update", "ids": [id_b.to_string()]}),
        &shared,
    );
    let ru = call(&mut doc, ureq);
    assert_eq!(ru["ok"], true, "update failed: {ru}");
    let ib = doc.session.scene.get_item(&id_b).unwrap();
    assert_eq!(ia.link, ib.link);
    assert_eq!(norm_kind(&ia), norm_kind(ib));
    assert!(
        approx(ia.transform.pos.x, ib.transform.pos.x)
            && approx(ia.transform.pos.y, ib.transform.pos.y)
            && approx(ia.transform.scale.x, ib.transform.scale.x)
            && approx(ia.transform.scale.y, ib.transform.scale.y),
        "transform mismatch: {:?} vs {:?}",
        ia.transform,
        ib.transform
    );
}

#[test]
fn c2_create_shared_fields_match_update_and_single_undo() {
    // 1. add_shape：dash / fill_style / sloppiness / roundness / link / color
    assert_create_update_parity(
        json!({"cmd": "add_shape", "shape": "rect", "x": 10, "y": 20, "w": 120, "h": 80, "fill": "#ffeedd"}),
        json!({
            "link": "https://example.com/shape",
            "color": "#123456",
            "dash": "dashed",
            "fill_style": "hachure",
            "sloppiness": "artist",
            "roundness": 0.3
        }),
    );
    // 2. add_shape 用 width/height 别名：不得误触 update Frame-only 的 width 报错
    assert_create_update_parity(
        json!({"cmd": "add_shape", "shape": "ellipse", "width": 100, "height": 60}),
        json!({"link": "https://example.com/ellipse", "dash": "dotted", "color": "#445566"}),
    );
    // 3. add_text
    assert_create_update_parity(
        json!({"cmd": "add_text", "text": "hello", "x": 5, "y": 6, "font_size": 22}),
        json!({
            "link": "https://example.com/t",
            "background": "#eeffee",
            "font_family": "handwriting",
            "align_h": "left",
            "align_v": "top"
        }),
    );
    // 4. add_line（闭合、带填充与图案）
    assert_create_update_parity(
        json!({"cmd": "add_line", "points": [[10, 10], [110, 10], [110, 90]], "closed": true, "stroke_width": 3, "fill": "#ffee00"}),
        json!({
            "link": "https://line.example",
            "color": "#aa0000",
            "dash": "dotted",
            "fill_style": "zigzag",
            "sloppiness": "architect",
            "label": "edge A"
        }),
    );
    // 5. add_polygon
    assert_create_update_parity(
        json!({"cmd": "add_polygon", "points": [[0, 0], [60, 0], [30, 50]], "fill": "#ffe0e0"}),
        json!({
            "link": "https://poly.example",
            "color": "#00aa00",
            "fill_style": "crosshatch",
            "sloppiness": "cartoonist",
            "label": "tri"
        }),
    );
    // 6. add_elbow
    assert_create_update_parity(
        json!({"cmd": "add_elbow", "points": [[0, 0], [100, 100]], "roundness": 0.2}),
        json!({
            "link": "https://elbow.example",
            "color": "#0000aa",
            "dash": "dashed",
            "sloppiness": "artist",
            "label": "conn"
        }),
    );
    // 7. add_freedraw（link）
    assert_create_update_parity(
        json!({"cmd": "add_freedraw", "points": [[0, 0], [10, 4], [20, 0]], "color": "#222222", "stroke_width": 4}),
        json!({"link": "https://draw.example"}),
    );
    // 8. add_chart（color / stroke_width / sloppiness / link）
    assert_create_update_parity(
        json!({"cmd": "add_chart", "labels": ["a", "b"], "values": [3, 7], "chart_type": "line"}),
        json!({
            "link": "https://chart.example",
            "color": "#3355ff",
            "stroke_width": 5,
            "sloppiness": "artist"
        }),
    );
    // 9. add_image（link / opacity / grayscale / crop，像素坐标 crop）
    assert_create_update_parity(
        json!({"cmd": "add_image", "path": "c2.png", "x": 40, "y": 50, "w": 120}),
        json!({
            "link": "https://img.example",
            "opacity": 0.5,
            "grayscale": true,
            "crop": {"x": 10, "y": 5, "width": 80, "height": 40}
        }),
    );

    // 10. 创建即带端点绑定与 label（add_line / add_elbow）：与先建线再 update 的绑定结果一致
    for (cmd, extra_points) in [
        ("add_line", json!({"points": [[0, 50], [400, 50]]})),
        ("add_elbow", json!({"points": [[0, 50], [400, 50]]})),
    ] {
        let mut doc = TestDoc::new();
        let ca = add_shape_at(&mut doc, 0.0, 0.0, 100.0, 100.0);
        let cb = add_shape_at(&mut doc, 300.0, 0.0, 100.0, 100.0);
        let bind = json!({
            "start_binding": ca.to_string(),
            "end_binding": cb.to_string(),
            "label": "linked"
        });
        let base_req = merge_json(&json!({"cmd": cmd}), &extra_points);
        let u_before = undo_len(&doc);
        let ra = call(&mut doc, merge_json(&base_req, &bind));
        assert_eq!(ra["ok"], true, "{cmd} create-bound failed: {ra}");
        assert_eq!(undo_len(&doc), u_before + 1);
        let id_a = ItemId::parse_str(ra["id"].as_str().unwrap()).unwrap();
        let ia = doc.session.scene.get_item(&id_a).unwrap().clone();

        let rb = call(&mut doc, base_req);
        let id_b = ItemId::parse_str(rb["id"].as_str().unwrap()).unwrap();
        let ru = call(
            &mut doc,
            merge_json(&json!({"cmd": "update", "ids": [id_b.to_string()]}), &bind),
        );
        assert_eq!(ru["ok"], true, "{ru}");
        let ib = doc.session.scene.get_item(&id_b).unwrap();
        assert_eq!(norm_kind(&ia), norm_kind(ib), "{cmd} bound kind differs");
        assert!(approx(ia.transform.pos.x, ib.transform.pos.x));
        assert!(approx(ia.transform.pos.y, ib.transform.pos.y));

        assert!(undo(&mut doc)); // 撤掉 B 的 update
        assert!(undo(&mut doc)); // 撤掉 B 的创建
        assert!(doc.session.scene.get_item(&id_b).is_none());
        assert!(undo(&mut doc)); // 一步撤掉 A 的创建+绑定
        assert!(doc.session.scene.get_item(&id_a).is_none());
    }
}

#[test]
fn c2_create_shared_fields_validation_atomic_and_schema() {
    let mut doc = TestDoc::new();
    let keep = add_shape_at(&mut doc, 0.0, 0.0, 50.0, 50.0);
    select_only(&mut doc, keep);
    doc.canned_image = Some(RpcImage {
        texture_id: 7,
        filename: None,
        width: 100,
        height: 100,
    });
    let missing = uuid::Uuid::new_v4().to_string();

    let cases: Vec<(Value, &str)> = vec![
        (
            json!({"cmd": "add_shape", "shape": "rect", "w": 10, "h": 10, "stroke": "#ff0000", "color": "#00ff00"}),
            "fields 'stroke' and 'color' are aliases here; pass only one",
        ),
        (
            json!({"cmd": "add_line", "points": [[0, 0], [10, 0]], "stroke": "#ff0000", "color": "#00ff00"}),
            "fields 'stroke' and 'color' are aliases here; pass only one",
        ),
        (
            json!({"cmd": "add_shape", "shape": "ellipse", "w": 10, "h": 10, "roundness": 0.4}),
            "field 'roundness' does not apply",
        ),
        (
            json!({"cmd": "add_shape", "shape": "rect", "w": 10, "h": 10, "fill_style": "hachure"}),
            "field 'fill_style' does not apply",
        ),
        (
            json!({"cmd": "add_shape", "shape": "rect", "w": 10, "h": 10, "color": 123}),
            "",
        ),
        (
            json!({"cmd": "add_shape", "shape": "rect", "w": 10, "h": 10, "link": 123}),
            "",
        ),
        (
            json!({"cmd": "add_shape", "shape": "rect", "w": 10, "h": 10, "sloppiness": "ultra"}),
            "",
        ),
        (
            json!({"cmd": "add_image", "path": "x.png", "opacity": "opaque"}),
            "",
        ),
        (
            json!({"cmd": "add_image", "path": "x.png", "crop": {"x": 0, "y": 0, "width": 0, "height": 10}}),
            "",
        ),
        (
            json!({"cmd": "add_line", "points": [[0, 0], [10, 0]], "start_binding": missing}),
            "",
        ),
        (
            json!({"cmd": "add_line", "points": [[0, 0], [10, 0]], "label": 123}),
            "",
        ),
        (
            json!({"cmd": "add_chart", "labels": ["a"], "values": [1], "sloppiness": "rough"}),
            "",
        ),
        (
            json!({"cmd": "add_line", "points": [[0, 0], [10, 0]], "fill": "#ff0000"}),
            "requires a closed line",
        ),
    ];
    for (req, needle) in cases {
        let items_before = doc.session.scene.items.len();
        let undo_before = undo_len(&doc);
        let resp = call(&mut doc, req);
        assert_eq!(resp["ok"], false, "expected failure: {resp}");
        let err = resp["error"].as_str().unwrap_or_default();
        assert!(!err.is_empty(), "{resp}");
        if !needle.is_empty() {
            assert!(err.contains(needle), "expected '{needle}' in '{err}'");
        }
        assert_eq!(doc.session.scene.items.len(), items_before, "items changed");
        assert_eq!(undo_len(&doc), undo_before, "undo stack changed on error");
        assert!(
            doc.session.scene.selection.len() == 1 && doc.session.scene.selection_contains(&keep),
            "selection changed on error"
        );
    }

    // schema 同源：白名单字段 schema（去 description）与 props::field_specs() 完全一致
    let expected: std::collections::HashMap<&str, Value> = crate::props::field_specs()
        .iter()
        .map(|s| (s.name, s.schema.clone()))
        .collect();
    let strip_desc = |mut v: Value| {
        if let Some(o) = v.as_object_mut() {
            o.remove("description");
        }
        v
    };
    let shared_cases: &[(&str, &[&str])] = &[
        (
            "add_shape",
            &[
                "link",
                "color",
                "dash",
                "fill_style",
                "sloppiness",
                "roundness",
            ],
        ),
        (
            "add_text",
            &["link", "background", "font_family", "align_h", "align_v"],
        ),
        (
            "add_line",
            &[
                "link",
                "color",
                "dash",
                "fill_style",
                "sloppiness",
                "label",
                "start_binding",
                "end_binding",
            ],
        ),
        (
            "add_polygon",
            &["link", "color", "dash", "fill_style", "sloppiness", "label"],
        ),
        (
            "add_elbow",
            &[
                "link",
                "color",
                "dash",
                "sloppiness",
                "label",
                "start_binding",
                "end_binding",
            ],
        ),
        ("add_freedraw", &["link"]),
        (
            "add_chart",
            &["link", "color", "stroke_width", "sloppiness"],
        ),
        ("add_image", &["link", "opacity", "grayscale", "crop"]),
    ];
    for &(op_name, fields) in shared_cases {
        let spec = find(op_name).expect("op in registry");
        let props_obj = spec.input_schema["properties"].as_object().unwrap();
        for &f in fields {
            let actual = props_obj
                .get(f)
                .unwrap_or_else(|| panic!("{op_name} schema missing {f}"));
            assert_eq!(
                strip_desc(actual.clone()),
                strip_desc(expected[f].clone()),
                "{op_name}.{f} schema diverged from update"
            );
        }
    }
    for escape in ["add_item", "add_mermaid"] {
        let spec = find(escape).unwrap();
        let props_obj = spec.input_schema["properties"].as_object().unwrap();
        for f in ["link", "sloppiness", "fill_style", "dash"] {
            assert!(
                props_obj.get(f).is_none(),
                "{escape} must not advertise {f}"
            );
        }
    }
}
