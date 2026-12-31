//! 通用 `update` 命令的 RPC 适配层（属性语义见 [`crate::props`]）。
//!
//! 请求解析：属性字段表 + 解析校验在 `props::PropPatch::parse`；
//! 目标解析（`ids` / 选区回退 / 去重 / 存在性）与入栈在本文件；
//! 建命令与联动逻辑在 `props::plan`。契约见 `.agents/specs/mcp-protocol.md` §6。

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::commands::MultiCommand;
use crate::item::ItemId;
use crate::props::{self, PropPatch};
use crate::rpc::doc::RpcDoc;
use crate::rpc::protocol;

/// 更新已有元素属性。永不 panic；任何错误在入栈前返回，文档保持原样。
pub(super) fn run(doc: &mut impl RpcDoc, req: &Value) -> Result<Value, String> {
    let patch = PropPatch::parse(req)?;
    if patch.is_empty() {
        return Err(format!(
            "update requires at least one property field (supported: {})",
            props::supported_fields()
        ));
    }

    let ids = protocol::opt_ids(req)?;
    let mut targets: Vec<ItemId> = match ids {
        Some(v) => v,
        None => doc.session().scene.selection.iter().copied().collect(),
    };
    if targets.is_empty() {
        return Err("no ids given and selection is empty".to_string());
    }
    let mut seen = HashSet::new();
    targets.retain(|id| seen.insert(*id));
    for id in &targets {
        if doc.session().scene.get_item(id).is_none() {
            return Err(format!("no item with id {id}"));
        }
    }

    let plan = props::plan(&doc.session().scene, &targets, &patch)?;
    let changed = plan.is_changed();
    let updated = plan.updated();
    if changed {
        doc.session()
            .push(Box::new(MultiCommand::new(plan.into_commands())));
    }
    Ok(json!({ "updated": updated, "changed": changed }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::AddItem;
    use crate::item::{CropRect, Item, ItemKind};
    use crate::rpc::dispatch::dispatch;
    use crate::rpc::test_support::TestDoc;
    use crate::shape::{
        ArrowHeadStyle, CurveType, DashStyle, FillStyle, FontFamily, ShapeType, Sloppiness,
        StrokeStyle, TextAlignH, TextAlignV,
    };

    fn id_from(resp: &Value) -> ItemId {
        protocol::parse_id(resp["id"].as_str().expect("id")).expect("uuid")
    }

    fn add_shape(doc: &mut TestDoc, shape: &str, w: f32, h: f32) -> ItemId {
        let resp = dispatch(
            doc,
            &json!({"cmd": "add", "kind": "shape", "shape": shape, "w": w, "h": h}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        id_from(&resp)
    }

    fn push_item(doc: &mut TestDoc, item: Item) -> ItemId {
        let id = item.id;
        doc.session.push(Box::new(AddItem::new(item)));
        id
    }

    fn undo_len(doc: &mut TestDoc) -> usize {
        doc.session.undo_stack.undo_len()
    }

    #[test]
    fn link_set_replace_clear_and_undo() {
        let mut doc = TestDoc::new();
        let id = add_shape(&mut doc, "rectangle", 100.0, 50.0);
        let id_str = id.to_string();

        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "link": "  https://example.com/a  "}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 1);
        assert_eq!(resp["changed"], true);
        assert_eq!(
            doc.session.scene.get_item(&id).unwrap().link.as_deref(),
            Some("https://example.com/a")
        );
        // list 摘要可读到 link
        let listed = dispatch(&mut doc, &json!({"cmd": "list", "ids": [id_str]}));
        assert_eq!(listed["items"][0]["link"], "https://example.com/a");

        // 空串等价清除
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "link": "   "}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["changed"], true);
        assert_eq!(doc.session.scene.get_item(&id).unwrap().link, None);

        // 一条 undo 回到设置后，再一条回到无链接
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        assert_eq!(
            doc.session.scene.get_item(&id).unwrap().link.as_deref(),
            Some("https://example.com/a")
        );
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        assert_eq!(doc.session.scene.get_item(&id).unwrap().link, None);
    }

    #[test]
    fn multi_field_update_is_one_undo_and_roundtrips() {
        let mut doc = TestDoc::new();
        let id = add_shape(&mut doc, "rectangle", 100.0, 50.0);
        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [id.to_string()],
                "color": "#ff0000",
                "stroke_width": 7.0,
                "dash": "dashed",
                "fill": "#00ff00",
                "fill_style": "hachure",
                "sloppiness": "artist",
                "roundness": 0.5
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 1);
        assert_eq!(undo_len(&mut doc), before + 1, "多字段合成一条 undo");

        let item = doc.session.scene.get_item(&id).unwrap();
        let ItemKind::Shape {
            stroke,
            fill,
            fill_style,
            fill_follow_stroke,
            sloppiness,
            roundness,
            seed,
            ..
        } = &item.kind
        else {
            panic!("shape expected");
        };
        assert_eq!(stroke.color, [255, 0, 0, 255]);
        assert_eq!(stroke.width, 7.0);
        assert_eq!(stroke.dash, DashStyle::Dashed);
        assert_eq!(*fill, Some([0, 255, 0, 255]));
        assert!(!*fill_follow_stroke, "显式填充色解除跟随");
        assert_eq!(*fill_style, FillStyle::Hachure);
        assert_eq!(*sloppiness, Sloppiness::Artist);
        assert_eq!(*roundness, 0.5);
        assert_ne!(*seed, 0, "非 Off 档位生成抖动种子");

        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        let item = doc.session.scene.get_item(&id).unwrap();
        let ItemKind::Shape {
            stroke,
            fill,
            fill_style,
            fill_follow_stroke,
            sloppiness,
            roundness,
            ..
        } = &item.kind
        else {
            panic!("shape expected");
        };
        assert_eq!(stroke, &StrokeStyle::default());
        assert_eq!(*fill, None);
        assert_eq!(*fill_style, FillStyle::Solid);
        assert!(*fill_follow_stroke);
        assert_eq!(*sloppiness, Sloppiness::Off);
        assert_eq!(*roundness, 0.0);
    }

    #[test]
    fn shape_color_follows_fill_and_bound_text_in_one_undo() {
        let mut doc = TestDoc::new();
        let mut shape = Item::new_shape(
            ShapeType::Rectangle,
            (100.0, 50.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            Some([10, 20, 30, 128]),
        );
        if let ItemKind::Shape {
            fill_follow_stroke, ..
        } = &mut shape.kind
        {
            *fill_follow_stroke = true;
        }
        let shape_id = push_item(&mut doc, shape);
        let text = Item::new_text_in(
            "label".to_string(),
            50.0,
            25.0,
            16.0,
            [10, 20, 30, 255],
            shape_id,
        );
        let text_id = push_item(&mut doc, text);
        let before = undo_len(&mut doc);

        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [shape_id.to_string()], "color": "#ff0000"}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 1, "联动项不计入 updated");
        assert_eq!(undo_len(&mut doc), before + 1);

        let ItemKind::Shape { stroke, fill, .. } =
            &doc.session.scene.get_item(&shape_id).unwrap().kind
        else {
            panic!("shape");
        };
        assert_eq!(stroke.color, [255, 0, 0, 255]);
        assert_eq!(*fill, Some([255, 0, 0, 128]), "填充 RGB 跟随、alpha 保留");
        let text_style = doc
            .session
            .scene
            .get_item(&text_id)
            .unwrap()
            .kind
            .text_style()
            .unwrap();
        assert_eq!(text_style.color, [255, 0, 0, 255], "绑定文字跟随描边色");
        assert!(text_style.follow_stroke);

        // 一条 undo 同时回滚描边、填充、绑定文字
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        let ItemKind::Shape { stroke, fill, .. } =
            &doc.session.scene.get_item(&shape_id).unwrap().kind
        else {
            panic!("shape");
        };
        assert_eq!(stroke.color, StrokeStyle::default().color);
        assert_eq!(*fill, Some([10, 20, 30, 128]));
        let text_style = doc
            .session
            .scene
            .get_item(&text_id)
            .unwrap()
            .kind
            .text_style()
            .unwrap();
        assert_eq!(text_style.color, [10, 20, 30, 255]);

        // 同请求显式 fill 优先：不跟随描边色，且解除 fill_follow_stroke
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [shape_id.to_string()],
                "color": "#0000ff",
                "fill": "#00ff00"
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let ItemKind::Shape {
            stroke,
            fill,
            fill_follow_stroke,
            ..
        } = &doc.session.scene.get_item(&shape_id).unwrap().kind
        else {
            panic!("shape");
        };
        assert_eq!(stroke.color, [0, 0, 255, 255]);
        assert_eq!(*fill, Some([0, 255, 0, 255]));
        assert!(!*fill_follow_stroke);
    }

    #[test]
    fn text_color_sets_follow_false_and_fields_update_together() {
        let mut doc = TestDoc::new();
        let shape = Item::new_shape(
            ShapeType::Rectangle,
            (120.0, 60.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let shape_id = push_item(&mut doc, shape);
        let text = Item::new_text_in(
            "old".to_string(),
            60.0,
            30.0,
            16.0,
            [10, 20, 30, 255],
            shape_id,
        );
        let text_id = push_item(&mut doc, text);
        let before = undo_len(&mut doc);

        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [text_id.to_string()],
                "text": "new",
                "font_size": 32.0,
                "color": "#112233",
                "background": [1, 2, 3, 4],
                "font_family": "handwriting",
                "align_h": "right",
                "align_v": "bottom"
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 1);
        assert_eq!(undo_len(&mut doc), before + 1);
        let item = doc.session.scene.get_item(&text_id).unwrap();
        let ItemKind::Text { content, .. } = &item.kind else {
            panic!("text");
        };
        assert_eq!(content, "new");
        let style = item.kind.text_style().unwrap();
        assert_eq!(style.font_size, 32.0);
        assert_eq!(style.color, [17, 34, 51, 255]);
        assert!(!style.follow_stroke, "手选文字色脱离跟随");
        assert_eq!(style.background, Some([1, 2, 3, 4]));
        assert_eq!(style.font_family, FontFamily::Handwriting);
        assert_eq!(style.align_h, TextAlignH::Right);
        assert_eq!(style.align_v, TextAlignV::Bottom);

        // background: null 清背景；与 undo 往返
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [text_id.to_string()], "background": null}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(
            doc.session
                .scene
                .get_item(&text_id)
                .unwrap()
                .kind
                .text_style()
                .unwrap()
                .background,
            None
        );
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        assert_eq!(
            doc.session
                .scene
                .get_item(&text_id)
                .unwrap()
                .kind
                .text_style()
                .unwrap()
                .background,
            Some([1, 2, 3, 4])
        );
    }

    #[test]
    fn polyline_and_elbow_properties() {
        let mut doc = TestDoc::new();
        let poly = Item::new_polyline(
            vec![(0.0, 0.0), (50.0, 20.0)],
            (50.0, 20.0),
            None,
            None,
            false,
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        let poly_id = push_item(&mut doc, poly);
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [poly_id.to_string()],
                "closed": true,
                "fill": "#00ff00",
                "fill_style": "dots",
                "curve_type": "curved",
                "start_arrow": "arrow",
                "end_arrow": "triangle_outline"
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let ItemKind::Shape {
            closed,
            fill,
            fill_style,
            curve_type,
            start_arrow,
            end_arrow,
            ..
        } = &doc.session.scene.get_item(&poly_id).unwrap().kind
        else {
            panic!("polyline");
        };
        assert!(*closed);
        assert_eq!(*fill, Some([0, 255, 0, 255]));
        assert_eq!(*fill_style, FillStyle::Dots);
        assert_eq!(*curve_type, CurveType::Curved);
        assert_eq!(*start_arrow, Some(ArrowHeadStyle::Arrow));
        assert_eq!(*end_arrow, Some(ArrowHeadStyle::TriangleOutline));

        // null 移除箭头
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [poly_id.to_string()],
                "start_arrow": null
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let ItemKind::Shape { start_arrow, .. } =
            &doc.session.scene.get_item(&poly_id).unwrap().kind
        else {
            panic!("polyline");
        };
        assert_eq!(*start_arrow, None);

        // 开放折线 fill 不适用（错误不改文档、不入 undo）
        let open = Item::new_polyline(
            vec![(0.0, 0.0), (10.0, 10.0)],
            (10.0, 10.0),
            None,
            None,
            false,
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        let open_id = push_item(&mut doc, open);
        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [open_id.to_string()], "fill": "#ff0000"}),
        );
        assert_eq!(resp["ok"], false);
        assert!(
            resp["error"]
                .as_str()
                .unwrap_or_default()
                .contains("does not apply"),
            "{resp}"
        );
        assert_eq!(undo_len(&mut doc), before);
        let ItemKind::Shape { fill, .. } = &doc.session.scene.get_item(&open_id).unwrap().kind
        else {
            panic!("polyline");
        };
        assert_eq!(*fill, None);

        // elapsed / elbow：箭头 + 圆角可用，fill 不适用
        let elbow = Item::new_elbow(
            vec![(0.0, 0.0), (60.0, 0.0)],
            (60.0, 0.0),
            None,
            None,
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        let elbow_id = push_item(&mut doc, elbow);
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [elbow_id.to_string()],
                "start_arrow": "dot",
                "roundness": 0.25
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [elbow_id.to_string()], "fill": "#ff0000"}),
        );
        assert_eq!(resp["ok"], false);
    }

    #[test]
    fn pixmap_and_frame_properties() {
        let mut doc = TestDoc::new();
        let pix = Item::new_pixmap(7, Some("a.png".to_string()), (200, 100), 0.0, 0.0, 1.0, 1.0);
        let pix_id = push_item(&mut doc, pix);
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [pix_id.to_string()],
                "opacity": 0.5,
                "grayscale": true
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let ItemKind::Pixmap {
            opacity, grayscale, ..
        } = &doc.session.scene.get_item(&pix_id).unwrap().kind
        else {
            panic!("pixmap");
        };
        assert_eq!(*opacity, 0.5);
        assert!(*grayscale);
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        let ItemKind::Pixmap {
            opacity, grayscale, ..
        } = &doc.session.scene.get_item(&pix_id).unwrap().kind
        else {
            panic!("pixmap");
        };
        assert_eq!(*opacity, 1.0);
        assert!(!*grayscale);

        let frame = Item::new_frame(1, (800.0, 600.0), 0.0, 0.0, None);
        let frame_id = push_item(&mut doc, frame);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [frame_id.to_string()], "number": 3}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let ItemKind::Frame { number, .. } = &doc.session.scene.get_item(&frame_id).unwrap().kind
        else {
            panic!("frame");
        };
        assert_eq!(*number, 3);

        // 非法取值先报错，不改文档
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [pix_id.to_string()], "opacity": 1.5}),
        );
        assert_eq!(resp["ok"], false);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [frame_id.to_string()], "number": 1.5}),
        );
        assert_eq!(resp["ok"], false);
    }

    #[test]
    fn mixed_selection_common_fields_and_validation_errors() {
        let mut doc = TestDoc::new();
        let shape = Item::new_shape(
            ShapeType::Rectangle,
            (10.0, 10.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let shape_id = push_item(&mut doc, shape);
        let text = Item::new_text("hi".to_string(), 0.0, 0.0, 20.0, [30, 30, 30, 255]);
        let text_id = push_item(&mut doc, text);
        let ink = Item::new_freedraw(
            &[(0.0, 0.0), (10.0, 10.0)],
            &[1.0, 1.0],
            4.0,
            [0, 0, 0, 255],
        );
        let ink_id = push_item(&mut doc, ink);
        let all = json!([
            shape_id.to_string(),
            text_id.to_string(),
            ink_id.to_string()
        ]);

        // color 跨 shape/text/freedraw；stroke_width 跨 shape/freedraw；text 忽略
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": all, "color": "#112233", "stroke_width": 6.0}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 3);
        let ItemKind::Shape { stroke, .. } = &doc.session.scene.get_item(&shape_id).unwrap().kind
        else {
            panic!("shape");
        };
        assert_eq!(stroke.color, [17, 34, 51, 255]);
        assert_eq!(stroke.width, 6.0);
        let text_style = doc
            .session
            .scene
            .get_item(&text_id)
            .unwrap()
            .kind
            .text_style()
            .unwrap();
        assert_eq!(text_style.color, [17, 34, 51, 255]);
        let ItemKind::Freedraw {
            color,
            stroke_width,
            ..
        } = &doc.session.scene.get_item(&ink_id).unwrap().kind
        else {
            panic!("freedraw");
        };
        assert_eq!(*color, [17, 34, 51, 255]);
        assert_eq!(*stroke_width, 6.0);

        let before = undo_len(&mut doc);
        // 字段在所有目标上都不适用 → 报错且不入 undo
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": all, "opacity": 0.5}),
        );
        assert_eq!(resp["ok"], false);
        assert!(
            resp["error"]
                .as_str()
                .unwrap_or_default()
                .contains("does not apply"),
            "{resp}"
        );
        assert_eq!(undo_len(&mut doc), before);

        // 未知字段 / 空更新 / 缺目标
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [shape_id.to_string()], "bogus": 1}),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("unknown update field"));
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [shape_id.to_string()]}),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("at least one property"));
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": ["00000000-0000-0000-0000-000000000000"],
                "link": "https://x.y"
            }),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("no item with id"));

        // 值全同 → 不入 undo
        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": all, "color": "#112233", "stroke_width": 6.0}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["changed"], false);
        assert_eq!(resp["updated"], 0);
        assert_eq!(undo_len(&mut doc), before);

        // 选区回退：不传 ids 用当前选区
        let _ = dispatch(
            &mut doc,
            &json!({"cmd": "select", "ids": [text_id.to_string()]}),
        );
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "link": "https://selection.example"}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(
            doc.session
                .scene
                .get_item(&text_id)
                .unwrap()
                .link
                .as_deref(),
            Some("https://selection.example")
        );

        // 校验失败（值非法）先于写入：合法字段与非法字段混传时不改任何字段
        let before = undo_len(&mut doc);
        let old_link = doc.session.scene.get_item(&shape_id).unwrap().link.clone();
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [shape_id.to_string()],
                "link": "https://should-not-apply.example",
                "stroke_width": 0.0
            }),
        );
        assert_eq!(resp["ok"], false);
        assert_eq!(
            doc.session.scene.get_item(&shape_id).unwrap().link,
            old_link
        );
        assert_eq!(undo_len(&mut doc), before);
    }

    #[test]
    fn z_order_and_group() {
        let mut doc = TestDoc::new();
        let a = add_shape(&mut doc, "rectangle", 10.0, 10.0);
        let b = add_shape(&mut doc, "rectangle", 10.0, 10.0);
        let c = add_shape(&mut doc, "rectangle", 10.0, 10.0);
        let z = |doc: &mut TestDoc, id: ItemId| doc.session.scene.get_item(&id).unwrap().z;
        assert!(z(&mut doc, a) < z(&mut doc, b) && z(&mut doc, b) < z(&mut doc, c));

        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [a.to_string()], "z_order": "front"}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert!(z(&mut doc, a) > z(&mut doc, c));
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [a.to_string()], "z_order": "back"}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert!(z(&mut doc, a) < z(&mut doc, b));
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [a.to_string()], "z_order": "forward"}),
        );
        assert_eq!(resp["ok"], true, "{resp}");

        // 编组 / 解组
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [a.to_string(), b.to_string()], "group": true}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 2);
        let ga = doc.session.scene.get_item(&a).unwrap().group_id;
        let gb = doc.session.scene.get_item(&b).unwrap().group_id;
        assert!(ga.is_some() && ga == gb);

        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [a.to_string()], "group": false}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 1);
        assert_eq!(doc.session.scene.get_item(&a).unwrap().group_id, None);
        assert_eq!(doc.session.scene.get_item(&b).unwrap().group_id, gb);

        // 单目标 group:true 报错且不改文档
        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [c.to_string()], "group": true}),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("at least 2"));
        assert_eq!(undo_len(&mut doc), before);

        // Frame 不参与 z_order
        let frame = Item::new_frame(1, (800.0, 600.0), 0.0, 0.0, None);
        let frame_id = push_item(&mut doc, frame);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [frame_id.to_string()], "z_order": "front"}),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("does not apply"));
    }

    #[test]
    fn fill_null_clears_and_fill_style_requires_fill() {
        let mut doc = TestDoc::new();
        let id = add_shape(&mut doc, "rectangle", 40.0, 30.0);
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [id.to_string()],
                "fill": "#00ff00",
                "fill_style": "hachure"
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let ItemKind::Shape {
            fill, fill_style, ..
        } = &doc.session.scene.get_item(&id).unwrap().kind
        else {
            panic!("shape");
        };
        assert_eq!(*fill, Some([0, 255, 0, 255]));
        assert_eq!(*fill_style, FillStyle::Hachure);

        // 显式 null 清填充并复位样式；可 undo 回滚
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id.to_string()], "fill": null}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let ItemKind::Shape {
            fill, fill_style, ..
        } = &doc.session.scene.get_item(&id).unwrap().kind
        else {
            panic!("shape");
        };
        assert_eq!(*fill, None);
        assert_eq!(*fill_style, FillStyle::Solid);
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        let ItemKind::Shape {
            fill, fill_style, ..
        } = &doc.session.scene.get_item(&id).unwrap().kind
        else {
            panic!("shape");
        };
        assert_eq!(*fill, Some([0, 255, 0, 255]));
        assert_eq!(*fill_style, FillStyle::Hachure);

        // 无填充图形只给 fill_style → 不适用错误，不改文档、不入 undo
        let bare = add_shape(&mut doc, "rectangle", 20.0, 20.0);
        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [bare.to_string()], "fill_style": "dots"}),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("does not apply"));
        assert_eq!(undo_len(&mut doc), before);
        let ItemKind::Shape { fill, .. } = &doc.session.scene.get_item(&bare).unwrap().kind else {
            panic!("shape");
        };
        assert_eq!(*fill, None);
    }

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn geometry_position_rotation_flip_and_undo() {
        let mut doc = TestDoc::new();
        let id = add_shape(&mut doc, "rectangle", 100.0, 50.0);
        let id_str = id.to_string();

        // x / y：未旋转外框左上角
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "x": 30.0, "y": 40.0}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 1);
        let item = doc.session.scene.get_item(&id).unwrap();
        assert!(approx(item.unrotated_top_left().x, 30.0));
        assert!(approx(item.unrotated_top_left().y, 40.0));
        assert!(approx(item.transform.pos.x, 30.0));
        assert!(approx(item.transform.pos.y, 40.0));

        // rotation：绝对角度（度），绕视觉中心旋转，x/y 不变
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "rotation": 90.0}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["changed"], true);
        let item = doc.session.scene.get_item(&id).unwrap();
        assert!(approx(item.transform.rotation, std::f32::consts::FRAC_PI_2));
        assert!(approx(item.unrotated_top_left().x, 30.0));
        assert!(approx(item.unrotated_top_left().y, 40.0));
        assert!(approx(item.canvas_center().x, 80.0));
        assert!(approx(item.canvas_center().y, 65.0));
        let listed = dispatch(&mut doc, &json!({"cmd": "list", "ids": [id_str]}));
        assert!(approx(
            listed["items"][0]["x"].as_f64().unwrap() as f32,
            30.0
        ));
        assert!(approx(
            listed["items"][0]["y"].as_f64().unwrap() as f32,
            40.0
        ));
        assert!(approx(
            listed["items"][0]["rotation"].as_f64().unwrap() as f32,
            90.0
        ));

        // flip 为绝对布尔
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "flip_h": true, "flip_v": true}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let item = doc.session.scene.get_item(&id).unwrap();
        assert!(item.transform.flip_h && item.transform.flip_v);
        // 重复同值幂等：不产生 undo、changed=false
        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "rotation": 90.0, "flip_h": true}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["changed"], false);
        assert_eq!(resp["updated"], 0);
        assert_eq!(undo_len(&mut doc), before);

        // 同请求组合：rotation + x/y 最终未旋转外框落在 (100, 200)
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "x": 100.0, "y": 200.0, "rotation": 45.0}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let item = doc.session.scene.get_item(&id).unwrap();
        assert!(approx(item.unrotated_top_left().x, 100.0));
        assert!(approx(item.unrotated_top_left().y, 200.0));
        assert!(approx(item.transform.rotation.to_degrees(), 45.0));

        // 一条 undo 回到组合前（rotation 90 / flip 开 / 位置 30,40 中心 80,65）
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        let item = doc.session.scene.get_item(&id).unwrap();
        assert!(approx(item.transform.rotation.to_degrees(), 90.0));
        assert!(item.transform.flip_h && item.transform.flip_v);
        assert!(approx(item.unrotated_top_left().x, 30.0));
        assert!(approx(item.unrotated_top_left().y, 40.0));
    }

    #[test]
    fn geometry_skips_text_and_bound_text() {
        let mut doc = TestDoc::new();
        let shape_id = add_shape(&mut doc, "rectangle", 100.0, 50.0);
        let free = Item::new_text("hi".to_string(), 5.0, 6.0, 16.0, [0, 0, 0, 255]);
        let free_id = push_item(&mut doc, free);
        let bound = Item::new_text_in(
            "label".to_string(),
            50.0,
            25.0,
            16.0,
            [0, 0, 0, 255],
            shape_id,
        );
        let bound_id = push_item(&mut doc, bound);

        // 混选 flip_h：只翻 shape；文字（自由/绑定）跳过且不报错
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [shape_id.to_string(), free_id.to_string(), bound_id.to_string()],
                "flip_h": true
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 1);
        assert!(
            doc.session
                .scene
                .get_item(&shape_id)
                .unwrap()
                .transform
                .flip_h
        );
        assert!(
            !doc.session
                .scene
                .get_item(&free_id)
                .unwrap()
                .transform
                .flip_h
        );
        assert!(
            !doc.session
                .scene
                .get_item(&bound_id)
                .unwrap()
                .transform
                .flip_h
        );

        // 只给文字 flip → 全部不适用 → 报错且不改文档
        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [free_id.to_string()], "flip_h": true}),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("does not apply"));
        assert_eq!(undo_len(&mut doc), before);

        // 自由文字可定位/旋转；绑定文字不可（随容器）
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [free_id.to_string()],
                "x": 20.0,
                "y": 30.0,
                "rotation": 30.0
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let free_item = doc.session.scene.get_item(&free_id).unwrap();
        assert!(approx(free_item.unrotated_top_left().x, 20.0));
        assert!(approx(free_item.unrotated_top_left().y, 30.0));
        assert!(approx(free_item.transform.rotation.to_degrees(), 30.0));
        assert!(!free_item.transform.flip_h);

        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [bound_id.to_string()], "x": 1.0}),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("does not apply"));
        assert_eq!(undo_len(&mut doc), before);
    }

    #[test]
    fn pixmap_crop_keeps_region_in_place_and_combines_with_geometry() {
        let mut doc = TestDoc::new();
        let pix = Item::new_pixmap(1, None, (100, 50), 0.0, 0.0, 1.0, 1.0);
        let id = push_item(&mut doc, pix);
        let id_str = id.to_string();

        // 裁剪到原图 (10,5)-(50,25)：可见区域在原画布位置不变（视觉框即该区域）
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [id_str],
                "crop": {"x": 10.0, "y": 5.0, "width": 40.0, "height": 20.0}
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 1);
        let item = doc.session.scene.get_item(&id).unwrap();
        let ItemKind::Pixmap { crop, .. } = &item.kind else {
            panic!("pixmap");
        };
        assert_eq!(*crop, Some(CropRect::new(10.0, 5.0, 40.0, 20.0)));
        let tl = item.unrotated_top_left();
        assert!(approx(tl.x, 10.0) && approx(tl.y, 5.0), "top-left {tl:?}");
        let size = item.base_size();
        assert!(approx(size.x * item.transform.scale.x, 40.0));
        assert!(approx(size.y * item.transform.scale.y, 20.0));

        // 同值裁剪幂等
        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [id_str],
                "crop": {"x": 10.0, "y": 5.0, "width": 40.0, "height": 20.0}
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["changed"], false);
        assert_eq!(undo_len(&mut doc), before);

        // 越界 / 非法 crop 在入栈前报错
        for bad in [
            json!({"x": 80.0, "y": 0.0, "width": 30.0, "height": 10.0}),
            json!({"x": -1.0, "y": 0.0, "width": 10.0, "height": 10.0}),
            json!({"x": 0.0, "y": 0.0, "width": 0.0, "height": 10.0}),
            json!({"x": 0.0, "y": 0.0, "width": 10.0}),
        ] {
            let resp = dispatch(
                &mut doc,
                &json!({"cmd": "update", "ids": [id_str], "crop": bad}),
            );
            assert_eq!(resp["ok"], false, "should reject {bad}");
            assert_eq!(undo_len(&mut doc), before);
        }

        // 同请求 crop + x/y + 旋转：crop 先调整 transform，x/y 最终定位
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [id_str],
                "crop": null,
                "x": 0.0,
                "y": 0.0,
                "rotation": 90.0
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let item = doc.session.scene.get_item(&id).unwrap();
        let ItemKind::Pixmap { crop, .. } = &item.kind else {
            panic!("pixmap");
        };
        assert_eq!(*crop, None);
        let tl = item.unrotated_top_left();
        assert!(approx(tl.x, 0.0) && approx(tl.y, 0.0), "top-left {tl:?}");
        assert!(approx(item.transform.rotation.to_degrees(), 90.0));
        assert!(approx(item.base_size().x * item.transform.scale.x, 100.0));
        assert!(approx(item.base_size().y * item.transform.scale.y, 50.0));

        // 一条 undo 同时回滚 crop、位置与旋转
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        let item = doc.session.scene.get_item(&id).unwrap();
        let ItemKind::Pixmap { crop, .. } = &item.kind else {
            panic!("pixmap");
        };
        assert_eq!(*crop, Some(CropRect::new(10.0, 5.0, 40.0, 20.0)));
        assert!(approx(item.transform.rotation, 0.0));

        // 非 Pixmap 不接受 crop
        let shape = add_shape(&mut doc, "rectangle", 10.0, 10.0);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [shape.to_string()], "crop": null}),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("does not apply"));
    }

    #[test]
    fn chart_data_type_and_style_fields() {
        use crate::item::{ChartType, CHART_DEFAULT_COLOR};
        let mut doc = TestDoc::new();
        let chart = Item::new_chart(
            ChartType::Bar,
            vec!["a".to_string(), "b".to_string()],
            vec![1.0, 2.0],
            10.0,
            20.0,
        );
        let chart_id = push_item(&mut doc, chart);
        let chart_str = chart_id.to_string();
        let before = undo_len(&mut doc);

        // 全字段更新：数据点数改变（labels+values 同给）+ 类型 + 样式，一条 undo
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [chart_str],
                "chart_type": "line",
                "labels": ["x", "y", "z"],
                "values": [3.0, -1.5, 4.0],
                "color": "#ff0000",
                "stroke_width": 4.5,
                "sloppiness": "artist"
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 1);
        assert_eq!(resp["changed"], true);
        assert_eq!(undo_len(&mut doc), before + 1, "多字段合成一条 undo");
        let ItemKind::Chart {
            chart_type,
            labels,
            values,
            color,
            stroke_width,
            sloppiness,
            ..
        } = &doc.session.scene.get_item(&chart_id).unwrap().kind
        else {
            panic!("chart expected");
        };
        assert_eq!(*chart_type, ChartType::Line);
        assert_eq!(
            labels,
            &vec!["x".to_string(), "y".to_string(), "z".to_string()]
        );
        assert_eq!(values, &vec![3.0, -1.5, 4.0]);
        assert_eq!(*color, [255, 0, 0, 255]);
        assert_eq!(*stroke_width, 4.5);
        assert_eq!(*sloppiness, Sloppiness::Artist);

        // 一条 undo 还原类型/数据/样式
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        let ItemKind::Chart {
            chart_type,
            labels,
            values,
            color,
            stroke_width,
            sloppiness,
            ..
        } = &doc.session.scene.get_item(&chart_id).unwrap().kind
        else {
            panic!("chart expected");
        };
        assert_eq!(*chart_type, ChartType::Bar);
        assert_eq!(labels, &vec!["a".to_string(), "b".to_string()]);
        assert_eq!(values, &vec![1.0, 2.0]);
        assert_eq!(*color, CHART_DEFAULT_COLOR);
        assert_eq!(*stroke_width, 2.0);
        assert_eq!(*sloppiness, Sloppiness::Architect);

        // 只改 labels 但长度与现有 values 不符 → 整次报错、不改任何字段、不入栈
        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [chart_str],
                "labels": ["only"],
                "color": "#00ff00"
            }),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("lengths differ"));
        let ItemKind::Chart { color, labels, .. } =
            &doc.session.scene.get_item(&chart_id).unwrap().kind
        else {
            panic!("chart expected");
        };
        assert_eq!(*color, CHART_DEFAULT_COLOR, "校验失败不得写入同批字段");
        assert_eq!(labels.len(), 2);
        assert_eq!(undo_len(&mut doc), before);

        // 只改 values：等长 OK；空数组报错
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [chart_str], "values": [-2.0, 5.0]}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [chart_str], "labels": [], "values": []}),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("at least one data point"));
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        let ItemKind::Chart { values, .. } = &doc.session.scene.get_item(&chart_id).unwrap().kind
        else {
            panic!("chart expected");
        };
        assert_eq!(values, &vec![1.0, 2.0]);

        // 类型/枚举校验
        let before = undo_len(&mut doc);
        for bad in [
            json!({"labels": "a,b"}),
            json!({"labels": [1, 2]}),
            json!({"values": [1.0, "x"]}),
            json!({"chart_type": "pie"}),
        ] {
            let mut req = json!({"cmd": "update", "ids": [chart_str]});
            for (k, v) in bad.as_object().unwrap() {
                req[k.as_str()] = v.clone();
            }
            let resp = dispatch(&mut doc, &req);
            assert_eq!(resp["ok"], false, "should reject {bad}");
        }
        assert_eq!(undo_len(&mut doc), before);

        // 混选 shape + chart：color / stroke_width / sloppiness 都适用，
        // chart_type 跳过 shape（不报错）；chart 专属字段给 shape 报 does not apply
        let shape_id = add_shape(&mut doc, "rectangle", 10.0, 10.0);
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [shape_id.to_string(), chart_str],
                "color": "#112233",
                "stroke_width": 6.0,
                "sloppiness": "cartoonist",
                "chart_type": "bar"
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 2);
        let ItemKind::Shape { stroke, .. } = &doc.session.scene.get_item(&shape_id).unwrap().kind
        else {
            panic!("shape");
        };
        assert_eq!(stroke.color, [17, 34, 51, 255]);
        assert_eq!(stroke.width, 6.0);
        let ItemKind::Chart {
            chart_type,
            color,
            stroke_width,
            sloppiness,
            ..
        } = &doc.session.scene.get_item(&chart_id).unwrap().kind
        else {
            panic!("chart");
        };
        assert_eq!(*chart_type, ChartType::Bar);
        assert_eq!(*color, [17, 34, 51, 255]);
        assert_eq!(*stroke_width, 6.0);
        assert_eq!(*sloppiness, Sloppiness::Cartoonist);

        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [shape_id.to_string()], "chart_type": "bar"}),
        );
        assert_eq!(resp["ok"], false);
        assert!(resp["error"]
            .as_str()
            .unwrap_or_default()
            .contains("does not apply"));
    }

    #[test]
    fn frame_name_width_height_and_follow_fields() {
        let mut doc = TestDoc::new();
        let mut frame = Item::new_frame(1, (200.0, 100.0), 10.0, 20.0, None);
        frame.transform.scale.x = 2.0;
        frame.transform.scale.y = 2.0;
        let id = push_item(&mut doc, frame);
        let id_str = id.to_string();
        assert!(doc
            .session
            .scene
            .get_item(&id)
            .unwrap()
            .frame_follows_global_ratio());
        let before = undo_len(&mut doc);

        // name + width：左上角保持 (10,20)，有效宽 300、高保持 200，scale 归一，follow 解除
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "name": "  Intro  ", "width": 300.0}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["updated"], 1);
        assert_eq!(resp["changed"], true);
        assert_eq!(undo_len(&mut doc), before + 1);
        let item = doc.session.scene.get_item(&id).unwrap();
        assert_eq!(item.frame_name(), Some("Intro"));
        assert!(!item.frame_follows_global_ratio());
        let ItemKind::Frame { base_size, .. } = &item.kind else {
            panic!("frame");
        };
        assert_eq!(*base_size, (300.0, 200.0));
        assert!(approx(item.transform.scale.x, 1.0) && approx(item.transform.scale.y, 1.0));
        assert!(approx(item.transform.pos.x, 10.0) && approx(item.transform.pos.y, 20.0));
        assert!(approx(item.unrotated_top_left().x, 10.0));
        assert!(approx(item.unrotated_top_left().y, 20.0));

        // 一条 undo 还原名称、尺寸、scale、位置与 follow 状态
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );
        let item = doc.session.scene.get_item(&id).unwrap();
        assert_eq!(item.frame_name(), None);
        assert!(item.frame_follows_global_ratio());
        let ItemKind::Frame { base_size, .. } = &item.kind else {
            panic!("frame");
        };
        assert_eq!(*base_size, (200.0, 100.0));
        assert!(approx(item.transform.scale.x, 2.0) && approx(item.transform.scale.y, 2.0));
        assert!(approx(item.transform.pos.x, 10.0) && approx(item.transform.pos.y, 20.0));

        // 只给 height：有效高 50、宽保持 400（200×2），scale 归一，follow 解除
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "height": 50.0}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let item = doc.session.scene.get_item(&id).unwrap();
        let ItemKind::Frame { base_size, .. } = &item.kind else {
            panic!("frame");
        };
        assert_eq!(*base_size, (400.0, 50.0));
        assert!(approx(item.transform.scale.x, 1.0) && approx(item.transform.scale.y, 1.0));
        assert!(!item.frame_follows_global_ratio());
        assert!(approx(item.unrotated_top_left().x, 10.0));
        assert!(approx(item.unrotated_top_left().y, 20.0));
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );

        // 与 x/y 同批：左上角落在 (100,200)，尺寸同时生效（先定位后定尺寸）
        let resp = dispatch(
            &mut doc,
            &json!({
                "cmd": "update",
                "ids": [id_str],
                "x": 100.0,
                "y": 200.0,
                "width": 300.0,
                "height": 150.0
            }),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let item = doc.session.scene.get_item(&id).unwrap();
        let ItemKind::Frame { base_size, .. } = &item.kind else {
            panic!("frame");
        };
        assert_eq!(*base_size, (300.0, 150.0));
        assert!(approx(item.transform.scale.x, 1.0) && approx(item.transform.scale.y, 1.0));
        assert!(approx(item.unrotated_top_left().x, 100.0));
        assert!(approx(item.unrotated_top_left().y, 200.0));
        assert_eq!(
            dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"],
            true
        );

        // 名称清空：空白串与 null 等价清除
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "name": "A"}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "name": "   "}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(doc.session.scene.get_item(&id).unwrap().frame_name(), None);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "name": "B"}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "name": null}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(doc.session.scene.get_item(&id).unwrap().frame_name(), None);

        // 同值幂等：scale 已 1、follow 已关、尺寸相同 → changed=false 不入栈
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "width": 300.0, "height": 150.0}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let before = undo_len(&mut doc);
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [id_str], "width": 300.0, "height": 150.0, "name": null}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        assert_eq!(resp["changed"], false);
        assert_eq!(resp["updated"], 0);
        assert_eq!(undo_len(&mut doc), before);

        // 非法取值先报错，不改文档、不入栈
        for bad in [
            json!({"width": 0.0}),
            json!({"width": -5.0}),
            json!({"width": "wide"}),
            json!({"height": 0.0}),
            json!({"height": -1.0}),
            json!({"name": 123}),
        ] {
            let mut req = json!({"cmd": "update", "ids": [id_str]});
            for (k, v) in bad.as_object().unwrap() {
                req[k.as_str()] = v.clone();
            }
            let resp = dispatch(&mut doc, &req);
            assert_eq!(resp["ok"], false, "should reject {bad}");
        }
        assert_eq!(undo_len(&mut doc), before);

        // 非 Frame 不接受 name / width / height
        let shape_id = add_shape(&mut doc, "rectangle", 10.0, 10.0);
        for field in [
            json!({"name": "x"}),
            json!({"width": 10.0}),
            json!({"height": 10.0}),
        ] {
            let mut req = json!({"cmd": "update", "ids": [shape_id.to_string()]});
            for (k, v) in field.as_object().unwrap() {
                req[k.as_str()] = v.clone();
            }
            let resp = dispatch(&mut doc, &req);
            assert_eq!(resp["ok"], false, "shape must reject {field}");
            assert!(resp["error"]
                .as_str()
                .unwrap_or_default()
                .contains("does not apply"));
        }

        // 旋转画框改尺寸：左上角（x/y 语义）仍保持不动
        let mut rotated = Item::new_frame(2, (200.0, 100.0), 0.0, 0.0, None);
        rotated.transform.rotation = 45f32.to_radians();
        rotated.transform.pos = crate::spaces::CanvasVector::new(-10.0, 30.0);
        let rot_id = push_item(&mut doc, rotated);
        let tl_before = doc
            .session
            .scene
            .get_item(&rot_id)
            .unwrap()
            .unrotated_top_left();
        let resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [rot_id.to_string()], "width": 300.0}),
        );
        assert_eq!(resp["ok"], true, "{resp}");
        let item = doc.session.scene.get_item(&rot_id).unwrap();
        let tl_after = item.unrotated_top_left();
        assert!(approx(tl_after.x, tl_before.x) && approx(tl_after.y, tl_before.y));
        assert!(approx(item.transform.rotation.to_degrees(), 45.0));
        let ItemKind::Frame { base_size, .. } = &item.kind else {
            panic!("frame");
        };
        assert_eq!(*base_size, (300.0, 100.0));
    }

    fn add_text_item(doc: &mut TestDoc, text: &str) -> ItemId {
        let r = dispatch(doc, &json!({"cmd": "add", "kind": "text", "text": text}));
        assert_eq!(r["ok"], true, "{r}");
        id_from(&r)
    }

    fn add_line_item(doc: &mut TestDoc, a: (f32, f32), b: (f32, f32)) -> ItemId {
        let r = dispatch(
            doc,
            &json!({"cmd": "add", "kind": "line", "points": [[a.0, a.1], [b.0, b.1]]}),
        );
        assert_eq!(r["ok"], true, "{r}");
        id_from(&r)
    }

    fn move_to(doc: &mut TestDoc, id: ItemId, x: f32, y: f32) {
        let r = dispatch(
            doc,
            &json!({"cmd": "update", "ids": [id.to_string()], "x": x, "y": y}),
        );
        assert_eq!(r["ok"], true, "{r}");
    }

    fn canvas_endpoints(doc: &TestDoc, id: ItemId) -> ((f32, f32), (f32, f32)) {
        let it = doc.session.scene.get_item(&id).unwrap();
        let ItemKind::Shape { points, .. } = &it.kind else {
            panic!("shape")
        };
        let s = it.local_point_to_canvas(*points.first().unwrap());
        let e = it.local_point_to_canvas(*points.last().unwrap());
        ((s.x, s.y), (e.x, e.y))
    }

    #[test]
    fn v4_label_and_container_fields() {
        use crate::commands::Command;

        let mut doc = TestDoc::new();
        let r = add_shape(&mut doc, "rectangle", 100.0, 60.0);
        let r2 = add_shape(&mut doc, "rectangle", 100.0, 60.0);
        move_to(&mut doc, r2, 400.0, 200.0);
        let open_poly = add_line_item(&mut doc, (0.0, 0.0), (20.0, 20.0));
        let line = add_line_item(&mut doc, (0.0, 0.0), (100.0, 0.0));

        // label：设置、摘要回读、空串归一清除、null 清除、非字符串报错、矩形族不适用
        let r_resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [line.to_string()], "label": "flow A"}),
        );
        assert_eq!(r_resp["ok"], true, "{r_resp}");
        let listed = dispatch(&mut doc, &json!({"cmd": "list", "ids": [line.to_string()]}));
        assert_eq!(listed["items"][0]["label"], "flow A");

        let r_resp = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [line.to_string()], "label": ""}),
        );
        assert_eq!(r_resp["changed"], true);
        assert_eq!(doc.session.scene.get_item(&line).unwrap().label(), None);
        let listed = dispatch(&mut doc, &json!({"cmd": "list", "ids": [line.to_string()]}));
        assert!(listed["items"][0].get("label").is_none());

        dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [line.to_string()], "label": "keep"}),
        );
        let undo_before = undo_len(&mut doc);
        assert_eq!(
            dispatch(
                &mut doc,
                &json!({"cmd": "update", "ids": [line.to_string()], "label": "keep"})
            )["changed"],
            false
        );
        assert_eq!(undo_len(&mut doc), undo_before, "同值 label 不入 undo");
        dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [line.to_string()], "label": null}),
        );
        assert_eq!(doc.session.scene.get_item(&line).unwrap().label(), None);

        let bad = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [line.to_string()], "label": 42}),
        );
        assert_eq!(bad["ok"], false);
        assert!(bad["error"]
            .as_str()
            .unwrap()
            .contains("field 'label' must be a string or null"));
        let rect_label = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [r.to_string()], "label": "no"}),
        );
        assert_eq!(rect_label["ok"], false);
        assert!(rect_label["error"]
            .as_str()
            .unwrap()
            .contains("does not apply"));

        // container_id：绑定矩形 → 改绑另一容器 → 一条 undo 回滚 → 解绑
        let t = add_text_item(&mut doc, "inside");
        let before_cid_undo = undo_len(&mut doc);
        let c1 = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [t.to_string()], "container_id": r.to_string()}),
        );
        assert_eq!(c1["ok"], true, "{c1}");
        assert_eq!(c1["updated"], 1);
        assert_eq!(undo_len(&mut doc), before_cid_undo + 1);
        assert_eq!(doc.session.scene.texts_bound_to(r), vec![t]);
        let listed = dispatch(&mut doc, &json!({"cmd": "list", "ids": [t.to_string()]}));
        assert_eq!(listed["items"][0]["container"], r.to_string());

        let c2 = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [t.to_string()], "container_id": r2.to_string()}),
        );
        assert_eq!(c2["ok"], true);
        assert!(dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"] == true);
        assert_eq!(
            doc.session.scene.texts_bound_to(r),
            vec![t],
            "undo 恢复旧容器"
        );
        assert!(dispatch(&mut doc, &json!({"cmd": "redo"}))["performed"] == true);
        assert_eq!(
            doc.session.scene.texts_bound_to(r2),
            vec![t],
            "redo 恢复新容器"
        );

        // 不合法容器 / 参数全部原子失败（不改 container_id、不入 undo）
        let undo_before = undo_len(&mut doc);
        let bad_cases = [
            json!({"cmd": "update", "ids": [t.to_string()], "container_id": open_poly.to_string()}),
            json!({"cmd": "update", "ids": [t.to_string()], "container_id": line.to_string()}),
            json!({"cmd": "update", "ids": [t.to_string()], "container_id": ItemId::new_v4().to_string()}),
            json!({"cmd": "update", "ids": [t.to_string()], "container_id": "not-uuid"}),
            json!({"cmd": "update", "ids": [t.to_string()], "container_id": 123}),
        ];
        for req in bad_cases {
            let r_err = dispatch(&mut doc, &req);
            assert_eq!(r_err["ok"], false, "{req}: {r_err}");
            if req["container_id"] == line.to_string()
                || req["container_id"] == open_poly.to_string()
            {
                assert!(
                    r_err["error"]
                        .as_str()
                        .unwrap()
                        .contains("cannot host text"),
                    "{r_err}"
                );
            }
            assert_eq!(undo_len(&mut doc), undo_before);
            assert_eq!(text_cid(&doc, t), Some(r2), "失败不改容器");
        }
        let wrong_kind = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [r.to_string()], "container_id": r2.to_string()}),
        );
        assert_eq!(wrong_kind["ok"], false);
        assert!(wrong_kind["error"]
            .as_str()
            .unwrap()
            .contains("does not apply"));

        let unbind = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [t.to_string()], "container_id": null}),
        );
        assert_eq!(unbind["ok"], true);
        assert_eq!(text_cid(&doc, t), None);

        // Elbow 也支持 label
        let mut el = doc.session.scene.get_item(&line).unwrap().clone();
        if let ItemKind::Shape { shape_type, .. } = &mut el.kind {
            *shape_type = ShapeType::Elbow;
        }
        let el_id = push_item(&mut doc, el);
        let er = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [el_id.to_string()], "label": "elbow"}),
        );
        assert_eq!(er["ok"], true, "{er}");
        assert_eq!(
            doc.session.scene.get_item(&el_id).unwrap().label(),
            Some("elbow")
        );

        // EditShapePoints 默认保持 GUI skip_first_redo=true，with_preview_applied(false) 可覆盖
        use crate::commands::EditShapePoints;
        assert!(EditShapePoints::new(line, vec![], vec![]).skip_first_redo());
        assert!(!EditShapePoints::new(line, vec![], vec![])
            .with_preview_applied(false)
            .skip_first_redo());
    }

    #[test]
    fn v4_endpoint_bindings_anchor_and_undo() {
        let mut doc = TestDoc::new();
        let r1 = add_shape(&mut doc, "rectangle", 100.0, 60.0);
        let r2 = add_shape(&mut doc, "rectangle", 100.0, 60.0);
        move_to(&mut doc, r1, 200.0, 100.0); // 200..300, 100..160
        move_to(&mut doc, r2, 500.0, 100.0); // 500..600, 100..160
        let line = add_line_item(&mut doc, (20.0, 130.0), (120.0, 130.0));
        let free_t = add_text_item(&mut doc, "free label target");

        // 1) UUID 简写自动最近轮廓锚点（线左端远离 r1 左侧 → 落在 x=200 左边上）
        let undo_before = undo_len(&mut doc);
        let r = dispatch(
            &mut doc,
            &json!({
                "cmd": "update", "ids": [line.to_string()], "start_binding": r1.to_string()
            }),
        );
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["changed"], true);
        assert_eq!(undo_len(&mut doc), undo_before + 1);
        let (s1, e1) = canvas_endpoints(&doc, line);
        assert!(
            approx(s1.0, 200.0) && s1.1 >= 100.0 && s1.1 <= 160.0,
            "自动锚点落在左轮廓: {s1:?}"
        );
        assert!(
            approx(e1.0, 120.0) && approx(e1.1, 130.0),
            "起点绑定不应移动终点: {e1:?}"
        );
        let b_s = doc
            .session
            .scene
            .get_item(&line)
            .unwrap()
            .start_binding()
            .unwrap();
        assert_eq!(b_s.target, r1);
        assert!(b_s.anchor.is_some(), "自动锚点固化为局部 Some");

        // 2) 显式 anchor [0, 30] 在 r2 左边缘中点 → 画布 (500, 130)
        let r = dispatch(
            &mut doc,
            &json!({
                "cmd": "update", "ids": [line.to_string()],
                "end_binding": {"target": r2.to_string(), "anchor": [0.0, 30.0]}
            }),
        );
        assert_eq!(r["ok"], true, "{r}");
        let (_, e2) = canvas_endpoints(&doc, line);
        assert!(
            approx(e2.0, 500.0) && approx(e2.1, 130.0),
            "显式锚点端点: {e2:?}"
        );
        let listed = dispatch(&mut doc, &json!({"cmd": "list", "ids": [line.to_string()]}));
        assert_eq!(listed["items"][0]["end_binding"]["target"], r2.to_string());
        assert_eq!(
            listed["items"][0]["start_binding"]["target"],
            r1.to_string()
        );

        // 3) 目标矩形移动后已绑定端点跟随锚点
        move_to(&mut doc, r1, 350.0, 100.0);
        let (s3, _) = canvas_endpoints(&doc, line);
        assert!(approx(s3.0, 350.0), "目标移动后锚点跟随: {s3:?}");

        // 4) 自由 Text 可作绑定目标；绑定后的容器文字不可作绑定目标
        let r = dispatch(
            &mut doc,
            &json!({
                "cmd": "update", "ids": [line.to_string()], "end_binding": free_t.to_string()
            }),
        );
        assert_eq!(r["ok"], true, "自由文本可作目标: {r}");
        let bound_txt = add_text_item(&mut doc, "bound");
        dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [bound_txt.to_string()], "container_id": r2.to_string()}),
        );
        let bad_bound = dispatch(
            &mut doc,
            &json!({
                "cmd": "update", "ids": [line.to_string()], "end_binding": bound_txt.to_string()
            }),
        );
        assert_eq!(bad_bound["ok"], false);
        assert!(bad_bound["error"]
            .as_str()
            .unwrap()
            .contains("not a valid binding target"));

        // 5) 同时设置两端 + label 合成一条 undo；undo 精确还原旧 points/绑定/标签，redo 恢复
        let line_before = doc.session.scene.get_item(&line).unwrap().clone();
        let undo_before = undo_len(&mut doc);
        let r = dispatch(
            &mut doc,
            &json!({
                "cmd": "update", "ids": [line.to_string()],
                "start_binding": {"target": r1.to_string(), "anchor": [100.0, 0.0]},
                "end_binding": {"target": r2.to_string(), "anchor": [0.0, 60.0]},
                "label": "connected"
            }),
        );
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(undo_len(&mut doc), undo_before + 1);
        assert_eq!(
            doc.session.scene.get_item(&line).unwrap().label(),
            Some("connected")
        );
        let (s_c, e_c) = canvas_endpoints(&doc, line);
        assert!(approx(s_c.0, 450.0) && approx(s_c.1, 100.0), "{s_c:?}");
        assert!(approx(e_c.0, 500.0) && approx(e_c.1, 160.0), "{e_c:?}");

        assert!(dispatch(&mut doc, &json!({"cmd": "undo"}))["performed"] == true);
        let after_undo = doc.session.scene.get_item(&line).unwrap().clone();
        assert!(
            shape_pts_eq(&after_undo, &line_before),
            "一条 undo 还原全部 points"
        );
        assert_eq!(after_undo.start_binding(), line_before.start_binding());
        assert_eq!(after_undo.end_binding(), line_before.end_binding());
        assert_eq!(after_undo.label(), line_before.label());

        assert!(dispatch(&mut doc, &json!({"cmd": "redo"}))["performed"] == true);
        let after_redo = doc.session.scene.get_item(&line).unwrap();
        assert_eq!(after_redo.label(), Some("connected"));
        let (s_re, _) = canvas_endpoints(&doc, line);
        assert!(approx(s_re.0, 450.0) && approx(s_re.1, 100.0));

        // 6) null 解绑：端点位置保持原地
        let (s_pre_unbind, _) = canvas_endpoints(&doc, line);
        let r = dispatch(
            &mut doc,
            &json!({"cmd": "update", "ids": [line.to_string()], "start_binding": null}),
        );
        assert_eq!(r["ok"], true);
        assert_eq!(
            doc.session.scene.get_item(&line).unwrap().start_binding(),
            None
        );
        let (s_post_unbind, _) = canvas_endpoints(&doc, line);
        assert!(approx(s_pre_unbind.0, s_post_unbind.0) && approx(s_pre_unbind.1, s_post_unbind.1));

        // 7) 参数/目标错误全部原子失败
        let cur = doc.session.scene.get_item(&line).unwrap().clone();
        let undo_before = undo_len(&mut doc);
        let bad_reqs = [
            json!({"cmd": "update", "ids": [line.to_string()], "start_binding": line.to_string()}), // 绑定线类（含自绑定）非法
            json!({"cmd": "update", "ids": [line.to_string()], "end_binding": ItemId::new_v4().to_string()}),
            json!({"cmd": "update", "ids": [line.to_string()], "start_binding": 123}),
            json!({"cmd": "update", "ids": [line.to_string()], "start_binding": {"target": "bad"}}),
            json!({"cmd": "update", "ids": [line.to_string()], "start_binding": {"target": r2.to_string(), "anchor": [1.0]}}),
            json!({"cmd": "update", "ids": [line.to_string()], "start_binding": {"target": r2.to_string(), "extra": 1}}),
            json!({"cmd": "update", "ids": [line.to_string()], "start_binding": {"anchor": [0, 0]}}),
        ];
        for req in bad_reqs {
            let r_err = dispatch(&mut doc, &req);
            assert_eq!(r_err["ok"], false, "{req}: {r_err}");
            assert_eq!(undo_len(&mut doc), undo_before);
            let now = doc.session.scene.get_item(&line).unwrap();
            assert!(
                shape_pts_eq(now, &cur)
                    && now.start_binding() == cur.start_binding()
                    && now.end_binding() == cur.end_binding()
            );
        }
    }

    fn text_cid(doc: &TestDoc, id: ItemId) -> Option<ItemId> {
        match &doc.session.scene.get_item(&id).unwrap().kind {
            ItemKind::Text { container_id, .. } => *container_id,
            _ => None,
        }
    }

    fn shape_pts_eq(a: &Item, b: &Item) -> bool {
        match (&a.kind, &b.kind) {
            (ItemKind::Shape { points: pa, .. }, ItemKind::Shape { points: pb, .. }) => pa == pb,
            _ => false,
        }
    }
}
