//! 群组变换（多选 / 编组统一旋转与等比缩放）的纯几何规划。
//!
//! GUI 拖拽预览（L2）与 MCP ops（[`crate::ops`] 的 `rotate` / `scale`）共用本模块，
//! 避免两套数学漂移。函数只读 `&Scene` 并返回应写入的变换 / 字号，不修改场景——
//! 调用方决定预览直改还是打包成一条 undo 命令。
//!
//! 语义：
//! - 参与项排除绑定文字（随容器排版，不参与独立变换）；
//! - 旋转：每项绕自身视觉中心旋转 `delta`（补偿 `pos`），视觉中心再绕群组公共中心
//!   公转；各项 `rotation` 同步增加 `delta`；
//! - 等比缩放：以 `origin` 为不动点，位置 `pos' = origin + (pos - origin) * factor`；
//!   非文字项 `scale *= factor`，自由文字 `font_size *= factor`（钳到字号上下限）。

use crate::item::{ItemId, ItemKind, TEXT_FONT_SIZE_MAX, TEXT_FONT_SIZE_MIN};
use crate::scene::Scene;
use crate::shape::TextStyle;
use crate::spaces::{CanvasPoint, CanvasRect, CanvasVector};
use crate::transform::Transform;

/// 群组等比缩放规划结果（不直接写场景）。
#[derive(Debug, Default)]
pub struct GroupScalePlan {
    /// `(id, old_transform, new_transform)`，仅含确有变化的项。
    pub transforms: Vec<(ItemId, Transform, Transform)>,
    /// `(id, old_style, new_style)`，仅含字号确有变化的自由文字。
    pub text_styles: Vec<(ItemId, TextStyle, TextStyle)>,
}

/// 给定 ids 的视觉包围盒并集（各 item 画布 AABB；含旋转膨胀）。
///
/// 无任何有效项时返回 `None`。与 `Scene::selection_bounding_rect` 同语义，但可
/// 作用于任意 id 子集（例如排除绑定文字后的参与项）。
pub fn visual_bounds(scene: &Scene, ids: &[ItemId]) -> Option<CanvasRect> {
    let mut bounds: Option<CanvasRect> = None;
    for id in ids {
        let Some(item) = scene.get_item(id) else {
            continue;
        };
        let r = item.bounding_rect();
        bounds = Some(match bounds {
            Some(b) => b.union(&r),
            None => r,
        });
    }
    bounds
}

/// 包围盒中心（群组旋转中心）。
pub fn bounds_center(bounds: CanvasRect) -> CanvasPoint {
    CanvasPoint::new(
        (bounds.min_x() + bounds.max_x()) * 0.5,
        (bounds.min_y() + bounds.max_y()) * 0.5,
    )
}

/// 顺时针旋转向量 `angle` 弧度（画布 y 向下，正角 = 视觉顺时针）。
pub fn rotate_vector(v: CanvasVector, angle: f32) -> CanvasVector {
    let (sin, cos) = angle.sin_cos();
    CanvasVector::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos)
}

/// 群组旋转规划：绕 `center` 旋转 `delta` 弧度（顺时针正）。
///
/// 每项先绕自身视觉中心旋转（`transform_with_rotation` 补偿 `pos`），再让视觉中心
/// 绕 `center` 公转；绑定文字跳过（随容器排版）。返回 `(id, old, new)` 列表，仅含
/// 确有变化者。
pub fn plan_group_rotate(
    scene: &Scene,
    ids: &[ItemId],
    center: CanvasPoint,
    delta: f32,
) -> Vec<(ItemId, Transform, Transform)> {
    let mut changes = Vec::new();
    if delta.abs() < 1e-6 {
        return changes;
    }
    for id in ids {
        let Some(item) = scene.get_item(id) else {
            continue;
        };
        if scene.is_bound_text(item) {
            continue;
        }
        let before_center = item.canvas_center();
        let mut new_tf = item.transform_with_rotation(item.transform.rotation + delta);
        let target_center = center + rotate_vector(before_center - center, delta);
        new_tf.pos += target_center - before_center;
        if new_tf != item.transform {
            changes.push((*id, item.transform, new_tf));
        }
    }
    changes
}

/// 群组等比缩放规划：以 `origin` 为不动点、`factor`（> 0）为倍率。
///
/// - 非文字项：`scale *= factor`，`pos` 绕 `origin` 缩放（旋转项同样精确——等比缩放
///   与旋转可交换）；
/// - 自由文字：`font_size *= factor`（钳到 `[TEXT_FONT_SIZE_MIN, TEXT_FONT_SIZE_MAX]`），
///   `pos` 绕 `origin` 缩放；文字盒相对自身原点的几何随字号同比放大，整体与群组等比
///   缩放一致；
/// - 绑定文字跳过（随容器排版）。
///
/// `factor == 1` 或非正/非有限时返回空规划。
pub fn plan_group_scale(
    scene: &Scene,
    ids: &[ItemId],
    origin: CanvasPoint,
    factor: f32,
) -> GroupScalePlan {
    let mut plan = GroupScalePlan::default();
    if !factor.is_finite() || factor <= 0.0 || (factor - 1.0).abs() < 1e-6 {
        return plan;
    }
    for id in ids {
        let Some(item) = scene.get_item(id) else {
            continue;
        };
        if scene.is_bound_text(item) {
            continue;
        }
        let old_tf = item.transform;
        let scaled_pos = CanvasVector::new(
            origin.x + (old_tf.pos.x - origin.x) * factor,
            origin.y + (old_tf.pos.y - origin.y) * factor,
        );
        if matches!(item.kind, ItemKind::Text { .. }) {
            if let Some(old_style) = item.kind.text_style() {
                let new_size =
                    (old_style.font_size * factor).clamp(TEXT_FONT_SIZE_MIN, TEXT_FONT_SIZE_MAX);
                if (new_size - old_style.font_size).abs() > 1e-4 {
                    let mut new_style = old_style;
                    new_style.font_size = new_size;
                    plan.text_styles.push((*id, old_style, new_style));
                }
            }
            if (scaled_pos - old_tf.pos).length() > 1e-4 {
                let mut new_tf = old_tf;
                new_tf.pos = scaled_pos;
                plan.transforms.push((*id, old_tf, new_tf));
            }
        } else {
            let mut new_tf = old_tf;
            new_tf.scale.x *= factor;
            new_tf.scale.y *= factor;
            new_tf.pos = scaled_pos;
            if new_tf != old_tf {
                plan.transforms.push((*id, old_tf, new_tf));
            }
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;
    use crate::shape::{ShapeType, StrokeStyle};

    fn rect_at(x: f32, y: f32, w: f32, h: f32) -> Item {
        Item::new_shape(
            ShapeType::Rectangle,
            (w, h),
            x,
            y,
            StrokeStyle::default(),
            None,
        )
    }

    /// 两个矩形绕群组中心旋转 90°：视觉中心绕中心公转、自身 rotation += delta，
    /// 绑定文字跳过。
    #[test]
    fn group_rotate_orbits_and_spins_items() {
        let mut scene = Scene::new();
        let a = rect_at(0.0, 0.0, 100.0, 50.0); // center (50,25)
        let b = rect_at(200.0, 100.0, 100.0, 50.0); // center (250,125)
        let (aid, bid) = (a.id, b.id);
        let cid = aid;
        scene.add_item(a);
        scene.add_item(b);
        let bound = Item::new_text_in("label".to_string(), 0.0, 0.0, 18.0, [0; 4], cid);
        let bound_id = bound.id;
        scene.add_item(bound);

        let ids = vec![aid, bid, bound_id];
        let bounds = visual_bounds(&scene, &ids).expect("bounds");
        let center = bounds_center(bounds); // 并集 (0..300, 0..150) → (150,75)
        assert!((center.x - 150.0).abs() < 1e-4 && (center.y - 75.0).abs() < 1e-4);

        let delta = std::f32::consts::FRAC_PI_2;
        let changes = plan_group_rotate(&scene, &ids, center, delta);
        assert_eq!(changes.len(), 2, "绑定文字不参与旋转");
        assert!(
            changes.iter().all(|(id, _, _)| *id != bound_id),
            "绑定文字应跳过"
        );

        // 矩形 A 自身中心 (50,25) 绕 (150,75) 顺时针 90°：
        // 相对向量 (-100,-50) → R90 (x' = x cos - y sin = 50, y' = x sin + y cos = -100)
        // → 新中心 (200,-25)。自身 rotation 90°。
        for (id, _, new_tf) in &changes {
            if *id == aid {
                assert!((new_tf.rotation - delta).abs() < 1e-4);
                assert!((new_tf.scale.x - 1.0).abs() < 1e-4);
                // pos 补偿后中心 = 目标中心；用 transform 反推近似验证：应用后检查
            }
        }
        // 直接应用变更并校验视觉中心
        for (id, _, new_tf) in &changes {
            if let Some(item) = scene.get_item_mut(id) {
                item.transform = *new_tf;
            }
        }
        let ca = scene.get_item(&aid).unwrap().canvas_center();
        assert!(
            (ca.x - 200.0).abs() < 1e-3 && (ca.y - (-25.0)).abs() < 1e-3,
            "A 视觉中心应公转到 (200,-25)，实际 {ca:?}"
        );
        // B 中心 (250,125)：相对 (100,50) → R90 (-50,100) → (100,175)
        let cb = scene.get_item(&bid).unwrap().canvas_center();
        assert!(
            (cb.x - 100.0).abs() < 1e-3 && (cb.y - 175.0).abs() < 1e-3,
            "B 视觉中心应公转到 (100,175)，实际 {cb:?}"
        );
    }

    /// 群组等比缩放以 origin 为不动点：非文字缩放 scale 与 pos；自由文字改字号并
    /// 缩放 pos；绑定文字跳过；factor=1 空规划。
    #[test]
    fn group_scale_scales_positions_scale_and_text_font_size() {
        let mut scene = Scene::new();
        let shape = rect_at(0.0, 0.0, 100.0, 50.0);
        let sid = shape.id;
        scene.add_item(shape);
        let free_text = Item::new_text("hi".to_string(), 200.0, 100.0, 20.0, [0; 4]);
        let fid = free_text.id;
        scene.add_item(free_text);
        let bound = Item::new_text_in("bound".to_string(), 0.0, 0.0, 18.0, [0; 4], sid);
        let bound_id = bound.id;
        scene.add_item(bound);

        let ids = vec![sid, fid, bound_id];
        let origin = CanvasPoint::new(0.0, 0.0);
        assert!(
            plan_group_scale(&scene, &ids, origin, 1.0)
                .transforms
                .is_empty(),
            "factor=1 不应产生变更"
        );

        let plan = plan_group_scale(&scene, &ids, origin, 2.0);
        assert!(
            plan.text_styles.iter().all(|(id, _, _)| *id != bound_id)
                && plan.transforms.iter().all(|(id, _, _)| *id != bound_id),
            "绑定文字应跳过"
        );
        let shape_tf = plan
            .transforms
            .iter()
            .find(|(id, _, _)| *id == sid)
            .map(|(_, _, new)| *new)
            .expect("矩形应有变换");
        assert!((shape_tf.scale.x - 2.0).abs() < 1e-4 && (shape_tf.scale.y - 2.0).abs() < 1e-4);
        assert!(shape_tf.pos.x.abs() < 1e-4 && shape_tf.pos.y.abs() < 1e-4);

        let text_tf = plan
            .transforms
            .iter()
            .find(|(id, _, _)| *id == fid)
            .map(|(_, _, new)| *new)
            .expect("自由文字应有位移");
        assert!((text_tf.pos.x - 400.0).abs() < 1e-4 && (text_tf.pos.y - 200.0).abs() < 1e-4);
        assert!(
            (text_tf.scale.x - 1.0).abs() < 1e-4,
            "文字不改 transform.scale"
        );
        let new_fs = plan
            .text_styles
            .iter()
            .find(|(id, _, _)| *id == fid)
            .map(|(_, _, new)| new.font_size)
            .expect("自由文字应改字号");
        assert!(
            (new_fs - 40.0).abs() < 1e-4,
            "字号 20 × 2 = 40，实际 {new_fs}"
        );
    }

    /// 绕非原点 origin 缩放：锚点（origin）处位置不动的代数性质：pos' = origin + (pos-origin)*f。
    #[test]
    fn group_scale_uses_arbitrary_origin_as_fixed_point() {
        let mut scene = Scene::new();
        let shape = rect_at(100.0, 100.0, 50.0, 50.0);
        let sid = shape.id;
        scene.add_item(shape);
        let origin = CanvasPoint::new(100.0, 100.0);
        let plan = plan_group_scale(&scene, &[sid], origin, 3.0);
        let new_tf = plan.transforms[0].2;
        assert!(
            (new_tf.pos.x - 100.0).abs() < 1e-4 && (new_tf.pos.y - 100.0).abs() < 1e-4,
            "原点恰在 origin 上的项位置不动"
        );
        assert!((new_tf.scale.x - 3.0).abs() < 1e-4);
    }
}
