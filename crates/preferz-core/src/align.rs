//! E7 拖拽对齐参考线：移动选中组时，以组 AABB 的 left/centerX/right、
//! top/centerY/bottom 与其它（非移动组）项的 AABB 求最近对齐，返回最小吸附
//! 位移与匹配到的参考线线段；缩放时用 [`best_anchor_delta`] 对单条被拖边求吸附、
//! 再用 [`collect_anchor_guides`] 生成参考线。纯 L1 规划（egui-free），画布坐标输入输出。

use crate::spaces::{CanvasPoint, CanvasRect, CanvasSize, CanvasVector};

/// 参考线方向：竖直参考线对齐 x 坐标，水平参考线对齐 y 坐标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideAxis {
    Vertical,
    Horizontal,
}

/// 一条对齐参考线（画布坐标）。`pos` 为对齐轴上的坐标（竖直参考线的 x /
/// 水平参考线的 y）；`start..end` 为垂直于对齐轴的跨度（竖直参考线的 y 范围、
/// 水平参考线的 x 范围）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlignGuide {
    pub axis: GuideAxis,
    pub pos: f32,
    pub start: f32,
    pub end: f32,
}

/// 对齐吸附规划结果。
#[derive(Debug, Clone, PartialEq)]
pub struct AlignSnap {
    /// 叠加到移动组位移上的吸附修正量（未启用的轴恒为 0）。
    pub delta: CanvasVector,
    /// 匹配到的参考线（同一坐标的多条已合并跨度）。
    pub guides: Vec<AlignGuide>,
}

const EPS: f32 = 1e-3;

/// 沿对齐轴的锚点类型：min（left/top）、center（centerX/centerY）、max（right/bottom）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorKind {
    Min,
    Center,
    Max,
}

/// 取 rect 在对齐轴上的三个锚点 [(值, 类型); 3] 与垂直于对齐轴的跨度（lo, hi）。
fn axis_parts(r: &CanvasRect, axis: GuideAxis) -> ([(f32, AnchorKind); 3], (f32, f32)) {
    let (lo, hi) = match axis {
        GuideAxis::Vertical => (r.min_x(), r.max_x()),
        GuideAxis::Horizontal => (r.min_y(), r.max_y()),
    };
    let anchors = [
        (lo, AnchorKind::Min),
        ((lo + hi) * 0.5, AnchorKind::Center),
        (hi, AnchorKind::Max),
    ];
    let span = match axis {
        GuideAxis::Vertical => (r.min_y(), r.max_y()),
        GuideAxis::Horizontal => (r.min_x(), r.max_x()),
    };
    (anchors, span)
}

/// 单轴最小吸附修正：在阈值内找 |diff| 最小的锚点对；并列时同锚点类型
/// （min↔min / center↔center / max↔max）优先，再按遍历先后。
/// `moving_anchors` 为发出吸附的锚点集合（移动时三个锚点全参与，缩放时只有被拖边）。
pub fn best_anchor_delta(
    moving_anchors: &[(f32, AnchorKind)],
    others: &[CanvasRect],
    threshold: f32,
    axis: GuideAxis,
) -> Option<f32> {
    if threshold < 0.0 {
        return None;
    }
    let mut best: Option<(f32, f32, u8)> = None; // (diff, |diff|, rank)
    for r in others {
        let (o_anchors, _) = axis_parts(r, axis);
        for (ma, mk) in moving_anchors {
            for (oa, ok) in &o_anchors {
                let diff = oa - ma;
                let abs = diff.abs();
                if abs > threshold {
                    continue;
                }
                let rank = if mk == ok { 0 } else { 1 };
                let better = match best {
                    None => true,
                    Some((_, b_abs, b_rank)) => {
                        abs < b_abs - EPS || ((abs - b_abs).abs() <= EPS && rank < b_rank)
                    }
                };
                if better {
                    best = Some((diff, abs, rank));
                }
            }
        }
    }
    best.map(|(diff, _, _)| diff)
}

/// 给定（吸附后的）移动 AABB 与要检查的锚点值，收集该轴上精确对齐的参考线，
/// 同一坐标的多条参考线合并跨度。
pub fn collect_anchor_guides(
    moving: CanvasRect,
    moving_anchors: &[f32],
    others: &[CanvasRect],
    axis: GuideAxis,
) -> Vec<AlignGuide> {
    let (_, (m_lo, m_hi)) = axis_parts(&moving, axis);
    let mut guides: Vec<AlignGuide> = Vec::new();
    for r in others {
        let (o_anchors, (o_lo, o_hi)) = axis_parts(r, axis);
        for ma in moving_anchors {
            for (oa, _) in &o_anchors {
                if (oa - ma).abs() > EPS {
                    continue;
                }
                let guide = AlignGuide {
                    axis,
                    pos: *oa,
                    start: m_lo.min(o_lo),
                    end: m_hi.max(o_hi),
                };
                if let Some(existing) = guides
                    .iter_mut()
                    .find(|g| g.axis == guide.axis && (g.pos - guide.pos).abs() <= EPS)
                {
                    existing.start = existing.start.min(guide.start);
                    existing.end = existing.end.max(guide.end);
                } else {
                    guides.push(guide);
                }
            }
        }
    }
    guides
}

/// 规划移动吸附：`moving` 为移动组 AABB（已应用拖拽位移、未吸附），`others`
/// 为其它候选 AABB，`threshold` 为画布空间容差（屏幕阈值 / zoom）。
/// `snap_x` / `snap_y` 控制启用哪些轴（Shift 轴约束时只吸附未锁定的那一轴）。
/// 两轴都没有匹配时返回 `None`；命中但修正量为 0（本来就对齐）也返回 `Some`，
/// 以便显示参考线。
pub fn plan_move_snap(
    moving: CanvasRect,
    others: &[CanvasRect],
    threshold: f32,
    snap_x: bool,
    snap_y: bool,
) -> Option<AlignSnap> {
    if others.is_empty() || threshold < 0.0 || (!snap_x && !snap_y) {
        return None;
    }
    let (m_x, _) = axis_parts(&moving, GuideAxis::Vertical);
    let (m_y, _) = axis_parts(&moving, GuideAxis::Horizontal);
    let dx = if snap_x {
        best_anchor_delta(&m_x, others, threshold, GuideAxis::Vertical)
    } else {
        None
    };
    let dy = if snap_y {
        best_anchor_delta(&m_y, others, threshold, GuideAxis::Horizontal)
    } else {
        None
    };
    if dx.is_none() && dy.is_none() {
        return None;
    }
    let delta = CanvasVector::new(dx.unwrap_or(0.0), dy.unwrap_or(0.0));
    let snapped = CanvasRect::new(
        CanvasPoint::new(moving.min_x() + delta.x, moving.min_y() + delta.y),
        CanvasSize::new(moving.width(), moving.height()),
    );
    let (s_x, _) = axis_parts(&snapped, GuideAxis::Vertical);
    let (s_y, _) = axis_parts(&snapped, GuideAxis::Horizontal);
    let x_vals: Vec<f32> = s_x.iter().map(|(v, _)| *v).collect();
    let y_vals: Vec<f32> = s_y.iter().map(|(v, _)| *v).collect();
    let mut guides = Vec::new();
    if dx.is_some() {
        guides.extend(collect_anchor_guides(
            snapped,
            &x_vals,
            others,
            GuideAxis::Vertical,
        ));
    }
    if dy.is_some() {
        guides.extend(collect_anchor_guides(
            snapped,
            &y_vals,
            others,
            GuideAxis::Horizontal,
        ));
    }
    Some(AlignSnap { delta, guides })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> CanvasRect {
        CanvasRect::new(CanvasPoint::new(x, y), CanvasSize::new(w, h))
    }

    #[test]
    fn snaps_left_edge_to_nearest_edge_within_threshold() {
        let moving = rect(100.0, 0.0, 50.0, 50.0);
        let other = rect(104.0, 200.0, 50.0, 50.0);
        let snap = plan_move_snap(moving, &[other], 6.0, true, true).expect("应吸附");
        assert!((snap.delta.x - 4.0).abs() < 1e-4, "dx={}", snap.delta.x);
        assert!(snap.delta.y.abs() < 1e-4, "dy={}", snap.delta.y);
        // 吸附后三条锚点都对齐（left/center/right 同宽），同一竖直坐标合并跨度
        let vertical: Vec<&AlignGuide> = snap
            .guides
            .iter()
            .filter(|g| g.axis == GuideAxis::Vertical)
            .collect();
        assert_eq!(vertical.len(), 3);
        assert!(vertical.iter().any(|g| (g.pos - 104.0).abs() < 1e-3));
        let left = vertical
            .iter()
            .find(|g| (g.pos - 104.0).abs() < 1e-3)
            .unwrap();
        assert!((left.start - 0.0).abs() < 1e-4);
        assert!((left.end - 250.0).abs() < 1e-4);
        assert!(
            snap.guides.iter().all(|g| g.axis == GuideAxis::Vertical),
            "另一轴不应有匹配"
        );
    }

    #[test]
    fn snaps_cross_anchor_center_to_edge() {
        // moving centerX = 50 与 other left = 46 相差 -4，小于其它锚点组合
        let moving = rect(0.0, 0.0, 100.0, 20.0);
        let other = rect(46.0, 100.0, 100.0, 20.0);
        let snap = plan_move_snap(moving, &[other], 6.0, true, false).expect("应吸附");
        assert!((snap.delta.x + 4.0).abs() < 1e-4, "dx={}", snap.delta.x);
        assert!(snap
            .guides
            .iter()
            .any(|g| g.axis == GuideAxis::Vertical && (g.pos - 46.0).abs() < 1e-3));
    }

    #[test]
    fn prefers_same_anchor_kind_on_tie() {
        // moving 锚点 [0,50,100]，other 锚点 [25,75,125]：±25 多组并列最小，
        // 同锚点类型优先 → 取 +25（left↔left）而非 -25（center↔left）。
        let moving = rect(0.0, 0.0, 100.0, 20.0);
        let other = rect(25.0, 0.0, 100.0, 20.0);
        let snap = plan_move_snap(moving, &[other], 30.0, true, false).expect("应吸附");
        assert!((snap.delta.x - 25.0).abs() < 1e-4, "dx={}", snap.delta.x);
    }

    #[test]
    fn threshold_rejects_far_rects() {
        let moving = rect(0.0, 0.0, 30.0, 30.0);
        let other = rect(7.0, 100.0, 30.0, 30.0);
        assert!(plan_move_snap(moving, &[other], 6.0, true, true).is_none());
    }

    #[test]
    fn snapped_axes_are_independent() {
        let moving = rect(0.0, 0.0, 50.0, 50.0);
        let other = rect(3.0, 4.0, 80.0, 70.0);
        let both = plan_move_snap(moving, &[other], 6.0, true, true).unwrap();
        assert!((both.delta.x - 3.0).abs() < 1e-4);
        assert!((both.delta.y - 4.0).abs() < 1e-4);
        assert!(both.guides.iter().any(|g| g.axis == GuideAxis::Vertical));
        assert!(both.guides.iter().any(|g| g.axis == GuideAxis::Horizontal));

        // 只允许 x 轴（模拟 Shift 锁定水平移动）：y 不修正也不出水平参考线
        let x_only = plan_move_snap(moving, &[other], 6.0, true, false).unwrap();
        assert!((x_only.delta.x - 3.0).abs() < 1e-4);
        assert!(x_only.delta.y.abs() < 1e-4);
        assert!(x_only.guides.iter().all(|g| g.axis == GuideAxis::Vertical));
    }

    #[test]
    fn exact_alignment_reports_zero_delta_guide() {
        let moving = rect(10.0, 10.0, 40.0, 20.0);
        let other = rect(10.0, 100.0, 80.0, 30.0);
        let snap = plan_move_snap(moving, &[other], 6.0, true, true).expect("已对齐也应有参考线");
        assert!(snap.delta.x.abs() < 1e-4);
        assert!(snap.delta.y.abs() < 1e-4);
        let v: Vec<&AlignGuide> = snap
            .guides
            .iter()
            .filter(|g| g.axis == GuideAxis::Vertical)
            .collect();
        // left(10) 与 other 的 right(90) 不重合；left 对齐 left=10，center? moving center=30
        // 与 other center=50 不重合；same-width 不同宽，只 left 对齐。
        assert!(v.iter().any(|g| (g.pos - 10.0).abs() < 1e-3));
    }

    #[test]
    fn guides_merge_spans_for_multiple_rects_on_same_line() {
        let moving = rect(100.0, 500.0, 50.0, 50.0);
        let a = rect(103.0, 0.0, 50.0, 20.0);
        let b = rect(103.0, 700.0, 50.0, 20.0);
        let snap = plan_move_snap(moving, &[a, b], 6.0, true, false).expect("应吸附");
        assert!((snap.delta.x - 3.0).abs() < 1e-4);
        let left = snap
            .guides
            .iter()
            .filter(|g| g.axis == GuideAxis::Vertical)
            .find(|g| (g.pos - 103.0).abs() < 1e-3)
            .unwrap();
        assert!((left.start - 0.0).abs() < 1e-4);
        assert!((left.end - 720.0).abs() < 1e-4);
    }

    #[test]
    fn resize_edge_snaps_to_nearest_other_anchor() {
        // 拖右边：当前 right=100，other 的 right=104（另两个锚点更远）→ 修正 +4
        let other = rect(50.0, 200.0, 54.0, 50.0);
        let dx = best_anchor_delta(
            &[(100.0, AnchorKind::Max)],
            &[other],
            6.0,
            GuideAxis::Vertical,
        )
        .expect("应吸附");
        assert!((dx - 4.0).abs() < 1e-4, "dx={dx}");
    }

    #[test]
    fn resize_edge_prefers_same_kind_on_tie() {
        // 被拖右边(100, Max) 与 other 的 right(125) 差 +25、center(75) 差 -25；
        // 同锚点类型 Max↔Max 优先 → +25。
        let other = rect(25.0, 0.0, 100.0, 20.0);
        let dx = best_anchor_delta(
            &[(100.0, AnchorKind::Max)],
            &[other],
            30.0,
            GuideAxis::Vertical,
        )
        .expect("应吸附");
        assert!((dx - 25.0).abs() < 1e-4, "dx={dx}");
    }

    #[test]
    fn resize_guides_only_match_dragged_edge() {
        let snapped = rect(0.0, 0.0, 104.0, 50.0);
        let other = rect(50.0, 200.0, 54.0, 50.0);
        let guides = collect_anchor_guides(snapped, &[104.0], &[other], GuideAxis::Vertical);
        assert_eq!(guides.len(), 1);
        assert!((guides[0].pos - 104.0).abs() < 1e-3);
        assert!((guides[0].start - 0.0).abs() < 1e-4);
        assert!((guides[0].end - 250.0).abs() < 1e-4);
        // 只给被拖边：没对齐的边（左边 0）不产生参考线
        let none = collect_anchor_guides(snapped, &[0.0], &[other], GuideAxis::Vertical);
        assert!(none.is_empty());
    }

    #[test]
    fn no_candidates_or_disabled_axes_returns_none() {
        let moving = rect(0.0, 0.0, 10.0, 10.0);
        assert!(plan_move_snap(moving, &[], 6.0, true, true).is_none());
        let other = rect(0.0, 0.0, 10.0, 10.0);
        assert!(plan_move_snap(moving, &[other], 6.0, false, false).is_none());
    }
}
