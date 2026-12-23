use crate::item::{Item, ItemId};
use crate::scene::Scene;
use crate::spaces::{CanvasPoint, CanvasRect, CanvasVector};
use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ArrangeMode {
    Linear,
    Optimal,
    Grid,
}

/// 一次移动：`(item_id, old_pos, new_pos)`。
type ItemMove = (ItemId, CanvasVector, CanvasVector);

/// 位置容差（画布单位）：小于此值的位移视为「无需移动」，不产生 undo 条目。
const MOVE_EPSILON: f32 = 1e-4;

/// 多元素对齐方式（6 向）。
///
/// 参考系为**选中项整体包围盒**（`plan.md` #6 决策点）：所有参与项贴向同一个框的
/// 对应边/中线，而不是各自贴向不同的锚。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignMode {
    /// 左对齐：各元素 AABB 左边界对齐到选区框左边界。
    Left,
    /// 水平居中：各元素 AABB 水平中心对齐到选区框水平中心。
    HCenter,
    /// 右对齐。
    Right,
    /// 顶对齐。
    Top,
    /// 垂直居中。
    VCenter,
    /// 底对齐。
    Bottom,
}

/// 多元素分布的轴向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistributeAxis {
    Horizontal,
    Vertical,
}

/// 多元素分布的基准（`plan.md` #6 决策点：两种都做）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistributeMode {
    /// 等间距：相邻元素的**边界空隙**相等（首尾元素不动）。
    /// Excalidraw / PowerPoint「横向分布」同款，元素大小不一时视觉最自然。
    Gap,
    /// 等中心距：相邻元素的**中心点**间距相等（首尾元素不动）。
    /// 元素大小差异大时中心节奏均匀，但视觉空隙不均。
    Centers,
}

/// 一次排列产生的移动列表 `(item_id, old_pos, new_pos)`。
/// UI 层应将其包装为 [`crate::commands::ArrangeItems`] 命令 push 到 undo 栈，
/// 而不是直接改 item.transform.pos（AGENTS.md: "All item mutations go through
/// the undo stack"）。
///
/// 结果以参与项的**当前包围盒左上角**为锚点（排列后整体留在原处，不会跳到画布原点）；
/// 需要指定锚点用 [`plan_arrange_anchored`]。绑定文本一律排除（位置由容器决定）。
/// 少于 1 项时返回空。
pub fn plan_arrange(
    scene: &Scene,
    mode: ArrangeMode,
    spacing: f32,
) -> Vec<(ItemId, CanvasVector, CanvasVector)> {
    plan_arrange_anchored(scene, mode, spacing, None)
}

/// 同 [`plan_arrange`]，但可指定布局左上角的画布锚点：
/// - `anchor = None`：保持参与项当前包围盒左上角位置不变；
/// - `anchor = Some(p)`：把布局结果的左上角放到画布点 `p`。
///
/// 所有布局模式都按**实际 AABB**（应用 scale/rotation/flip 后）计算占位，
/// 并按「AABB 左上角 → item 原点」的偏移还原 `transform.pos`，因此旋转过的
/// 元素也不会错位或重叠。
pub fn plan_arrange_anchored(
    scene: &Scene,
    mode: ArrangeMode,
    spacing: f32,
    anchor: Option<CanvasPoint>,
) -> Vec<(ItemId, CanvasVector, CanvasVector)> {
    let spacing = spacing.max(0.0);
    // 按 z 序排列，保证顺序稳定；绑定文本不参与（不可独立移动）
    let entries: Vec<LayoutEntry> = scene
        .items_by_z_order()
        .into_iter()
        .filter(|it| !scene.is_bound_text(it))
        .map(|it| {
            let r = it.bounding_rect();
            LayoutEntry {
                item: it,
                origin: CanvasVector::new(r.min_x(), r.min_y()),
                size: CanvasVector::new(r.width(), r.height()),
            }
        })
        .collect();
    if entries.is_empty() {
        return Vec::new();
    }

    let anchor = match anchor {
        Some(p) => p.to_vector(),
        None => {
            let min_x = entries
                .iter()
                .map(|e| e.origin.x)
                .fold(f32::INFINITY, f32::min);
            let min_y = entries
                .iter()
                .map(|e| e.origin.y)
                .fold(f32::INFINITY, f32::min);
            CanvasVector::new(min_x, min_y)
        }
    };

    let slots = match mode {
        ArrangeMode::Linear => arrange_linear(&entries, spacing),
        ArrangeMode::Optimal => arrange_optimal(&entries, spacing),
        ArrangeMode::Grid => arrange_grid(&entries, spacing),
    };

    entries
        .iter()
        .zip(slots)
        .map(|(e, slot)| {
            // new_pos = old_pos + (目标 AABB 左上角 - 当前 AABB 左上角)
            let new_pos = e.item.transform.pos + (anchor + slot - e.origin);
            (e.item.id, e.item.transform.pos, new_pos)
        })
        .collect()
}

/// 排列计算的输入项：实际 AABB 左上角 `origin` 与尺寸 `size`（均含 rotation/scale/flip）。
struct LayoutEntry<'a> {
    item: &'a Item,
    origin: CanvasVector,
    size: CanvasVector,
}

/// 浮点几何比较容差（画布像素），用于 MaxRects 的空闲矩形判定与切分。
const GEOM_EPSILON: f32 = 1e-4;

// ─────────────────────────── 对齐 / 分布 ───────────────────────────

/// 规划一次多元素**对齐**（`plan.md` #6）。
///
/// 参考系 = 参与项 AABB 的并集（选区包围盒）；`mode` 决定贴向哪条边/中线。
/// 返回 `(id, old_pos, new_pos)`，UI 层应包成
/// [`crate::commands::ArrangeItems`] 入 undo 栈。
///
/// 少于 2 个可对齐项时返回空（1 个元素对齐没有意义，不该产生 undo 条目）。
pub fn plan_align(scene: &Scene, ids: &[ItemId], mode: AlignMode) -> Vec<ItemMove> {
    let entries = alignable_entries(scene, ids);
    if entries.len() < 2 {
        return Vec::new();
    }
    let rects: Vec<CanvasRect> = entries.iter().map(|(_, r)| *r).collect();
    let Some(bounds) = union_rects(&rects) else {
        return Vec::new();
    };

    let mut moves = Vec::with_capacity(entries.len());
    for (item, r) in entries {
        let delta = match mode {
            AlignMode::Left => CanvasVector::new(bounds.min_x() - r.min_x(), 0.0),
            AlignMode::HCenter => CanvasVector::new(bounds.center().x - r.center().x, 0.0),
            AlignMode::Right => CanvasVector::new(bounds.max_x() - r.max_x(), 0.0),
            AlignMode::Top => CanvasVector::new(0.0, bounds.min_y() - r.min_y()),
            AlignMode::VCenter => CanvasVector::new(0.0, bounds.center().y - r.center().y),
            AlignMode::Bottom => CanvasVector::new(0.0, bounds.max_y() - r.max_y()),
        };
        push_move(&mut moves, item, delta);
    }
    moves
}

/// 规划一次多元素**分布**（`plan.md` #6）。
///
/// - `Gap`：首尾外边界之间等分空隙（相邻边界间隙相等）；
/// - `Centers`：首尾中心之间等分中心距。
///
/// 两种模式都**保持首尾元素不动**，仅调整中间项，符合 Excalidraw 行为。
/// 少于 3 个可分布项时返回空（2 个元素无需"分布"）。
pub fn plan_distribute(
    scene: &Scene,
    ids: &[ItemId],
    axis: DistributeAxis,
    mode: DistributeMode,
) -> Vec<ItemMove> {
    let mut entries = alignable_entries(scene, ids);
    if entries.len() < 3 {
        return Vec::new();
    }
    // 沿轴向按起点排序，确定谁是"首"、谁是"尾"
    entries.sort_by(|a, b| {
        let (ka, kb) = (axis_min(a.1, axis), axis_min(b.1, axis));
        ka.partial_cmp(&kb).unwrap_or(Ordering::Equal)
    });

    let n = entries.len();
    let mut moves = Vec::with_capacity(n);
    match mode {
        DistributeMode::Gap => {
            // 首尾外边界固定，中间按 (span - Σ尺寸) / (n-1) 的间隙铺开
            let start = axis_min(entries[0].1, axis);
            let end = axis_max(entries[n - 1].1, axis);
            let sum_size: f32 = entries.iter().map(|(_, r)| axis_size(*r, axis)).sum();
            let gap = (end - start - sum_size) / (n - 1) as f32;
            let mut cursor = start;
            for (item, r) in entries {
                let delta = axis_delta(axis, axis_min(r, axis) - cursor);
                push_move(&mut moves, item, delta);
                cursor += axis_size(r, axis) + gap;
            }
        }
        DistributeMode::Centers => {
            // 首尾中心固定，中心距等分
            let c0 = axis_center(entries[0].1, axis);
            let c1 = axis_center(entries[n - 1].1, axis);
            let step = (c1 - c0) / (n - 1) as f32;
            for (i, (item, r)) in entries.iter().enumerate() {
                let target = c0 + step * i as f32;
                let delta = axis_delta(axis, axis_center(*r, axis) - target);
                push_move(&mut moves, item, delta);
            }
        }
    }
    moves
}

/// 参与对齐/分布的项：`ids` 中真实存在、且**不是绑定文本**的 item。
///
/// 绑定文本（容器封闭 Shape 上的文字）位置由容器实时决定，独立平移会与容器错位
/// （Phase C 语义：不可独立选中/移动），因此一律排除——包括不参与包围盒计算。
fn alignable_entries<'a>(scene: &'a Scene, ids: &[ItemId]) -> Vec<(&'a Item, CanvasRect)> {
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(item) = scene.get_item(id) {
            if scene.is_bound_text(item) {
                continue;
            }
            out.push((item, item.bounding_rect()));
        }
    }
    out
}

fn union_rects(rects: &[CanvasRect]) -> Option<CanvasRect> {
    let mut acc: Option<CanvasRect> = None;
    for r in rects {
        acc = Some(match acc {
            Some(b) => b.union(r),
            None => *r,
        });
    }
    acc
}

fn axis_min(r: CanvasRect, axis: DistributeAxis) -> f32 {
    match axis {
        DistributeAxis::Horizontal => r.min_x(),
        DistributeAxis::Vertical => r.min_y(),
    }
}

fn axis_max(r: CanvasRect, axis: DistributeAxis) -> f32 {
    match axis {
        DistributeAxis::Horizontal => r.max_x(),
        DistributeAxis::Vertical => r.max_y(),
    }
}

fn axis_size(r: CanvasRect, axis: DistributeAxis) -> f32 {
    match axis {
        DistributeAxis::Horizontal => r.width(),
        DistributeAxis::Vertical => r.height(),
    }
}

fn axis_center(r: CanvasRect, axis: DistributeAxis) -> f32 {
    match axis {
        DistributeAxis::Horizontal => r.center().x,
        DistributeAxis::Vertical => r.center().y,
    }
}

/// 把「沿轴向的偏差量」转成带符号位移：`offset` 为 当前值 - 目标值。
fn axis_delta(axis: DistributeAxis, offset: f32) -> CanvasVector {
    match axis {
        DistributeAxis::Horizontal => CanvasVector::new(-offset, 0.0),
        DistributeAxis::Vertical => CanvasVector::new(0.0, -offset),
    }
}

/// 位移超过容差才记录，避免给"已经在位"的元素塞无意义 undo 条目。
fn push_move(moves: &mut Vec<ItemMove>, item: &Item, delta: CanvasVector) {
    if delta.length() <= MOVE_EPSILON {
        return;
    }
    moves.push((item.id, item.transform.pos, item.transform.pos + delta));
}

/// 单行横排：按 z 序从左到右，AABB 顶边对齐到布局顶边，项间空隙 = spacing。
fn arrange_linear(entries: &[LayoutEntry], spacing: f32) -> Vec<CanvasVector> {
    let mut x = 0.0_f32;
    let mut out = Vec::with_capacity(entries.len());
    for e in entries {
        out.push(CanvasVector::new(x, 0.0));
        x += e.size.x + spacing;
    }
    out
}

/// MaxRects 装箱（spec §2.2 批量操作：最优排列）。
///
/// 装箱结果高度依赖容器宽度：容器太窄会退化成单列长条（横图尤其明显），
/// 太宽又拉成单行。因此先按候选宽度集合各跑一遍 MaxRects，再按「包围盒
/// 周长最小（接近方形）、其次面积最小」挑出最紧凑的一版。
///
/// 单次装箱流程：容器高取「所有 item 高度之和 + spacing」（单列竖排的保守
/// 上界，保证一定装得下），空闲矩形列表 + BSSF（Best Short Side Fit）选落点，
/// 四向切分并裁剪被包含的冗余矩形；按面积降序放置（先大后小）。**不做自动
/// 旋转**——排列不应悄悄改元素的旋转角。
///
/// 注意：结果只由**各项尺寸、spacing 和选区左上角锚点**决定，与各项当前
/// 所在位置/相互距离无关，所以重复点击或先拖动再点击都会回到同一布局。
///
/// 参考：Jukka Jylänki, "A Thousand Ways to Pack the Bin" (2009)。
fn arrange_optimal(entries: &[LayoutEntry], spacing: f32) -> Vec<CanvasVector> {
    let n = entries.len();
    if n == 0 {
        return Vec::new();
    }

    let footprint = |e: &LayoutEntry| (e.size.x + spacing, e.size.y + spacing);
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| {
        let (aw, ah) = footprint(&entries[a]);
        let (bw, bh) = footprint(&entries[b]);
        (bw * bh)
            .partial_cmp(&(aw * ah))
            .unwrap_or(Ordering::Equal)
            .then(a.cmp(&b))
    });

    let total_area: f32 = entries
        .iter()
        .map(|e| {
            let (w, h) = footprint(e);
            w * h
        })
        .sum();
    let max_w = entries.iter().map(|e| e.size.x).fold(0.0_f32, f32::max);
    let min_w = (max_w + spacing).max(1.0);
    let avg_w = entries.iter().map(|e| e.size.x).sum::<f32>() / n as f32 + spacing;

    // 候选宽度：√总面积附近的比例尺（覆盖各种长宽比）+ 按平均/最大宽度的整数倍
    // 列数（对等宽/近似等宽的图片集合能精确命中 2 列、3 列…）。
    let mut candidates: Vec<f32> = Vec::new();
    for f in [0.5_f32, 0.7, 0.85, 1.0, 1.2, 1.5, 2.0] {
        candidates.push(total_area.sqrt() * f);
    }
    for k in 1..=n.min(8) {
        candidates.push(avg_w * k as f32);
        candidates.push(min_w * k as f32);
    }

    let mut best: Option<(Vec<CanvasVector>, f32, f32)> = None;
    for cw in candidates {
        let slots = pack_optimal_with_width(entries, spacing, cw.max(min_w), &order);
        let mut bbox_w = 0.0_f32;
        let mut bbox_h = 0.0_f32;
        for (i, slot) in slots.iter().enumerate() {
            bbox_w = bbox_w.max(slot.x + entries[i].size.x);
            bbox_h = bbox_h.max(slot.y + entries[i].size.y);
        }
        let perimeter = bbox_w + bbox_h;
        let area = bbox_w * bbox_h;
        // 选周长最短（接近方形），周长打平再比面积。
        let better = match &best {
            None => true,
            Some((_, best_p, best_a)) => {
                perimeter < *best_p - 1e-3
                    || ((perimeter - *best_p).abs() <= 1e-3 && area < *best_a)
            }
        };
        if better {
            best = Some((slots, perimeter, area));
        }
    }
    best.map(|(slots, _, _)| slots).unwrap_or_default()
}

/// 以固定容器宽 `container_w` 跑一遍 MaxRects，返回按 `entries` 索引的槽位坐标。
fn pack_optimal_with_width(
    entries: &[LayoutEntry],
    spacing: f32,
    container_w: f32,
    order: &[usize],
) -> Vec<CanvasVector> {
    let mut out = vec![CanvasVector::zero(); entries.len()];
    let container_h: f32 = entries.iter().map(|e| e.size.y + spacing).sum();
    let mut free_rects = vec![FreeRect {
        x: 0.0,
        y: 0.0,
        w: container_w,
        h: container_h,
    }];
    // 已放置项的最低边：空闲矩形碎片化到装不下时在此开新行兜底。
    let mut placed_bottom = 0.0_f32;

    for &idx in order {
        let pw = entries[idx].size.x + spacing;
        let ph = entries[idx].size.y + spacing;
        let (x, y) = choose_best_free_rect(&free_rects, pw, ph)
            .map(|fr| (fr.x, fr.y))
            .unwrap_or((0.0, placed_bottom));
        out[idx] = CanvasVector::new(x, y);
        let placed = PlacedRect { x, y, w: pw, h: ph };
        placed_bottom = placed_bottom.max(placed.y + placed.h);
        split_free_rects(&mut free_rects, &placed);
    }

    out
}

/// 用新放置的矩形切分所有与之相交的空闲矩形（MaxRects split），并裁剪冗余项。
fn split_free_rects(free_rects: &mut Vec<FreeRect>, placed: &PlacedRect) {
    let mut next: Vec<FreeRect> = Vec::new();
    for fr in free_rects.iter().copied() {
        if !rects_intersect(&fr, placed) {
            if fr.w > GEOM_EPSILON && fr.h > GEOM_EPSILON {
                next.push(fr);
            }
            continue;
        }
        // 左 / 右（保留整高）
        if placed.x - fr.x > GEOM_EPSILON {
            next.push(FreeRect {
                x: fr.x,
                y: fr.y,
                w: placed.x - fr.x,
                h: fr.h,
            });
        }
        let right_x = placed.x + placed.w;
        if fr.x + fr.w - right_x > GEOM_EPSILON {
            next.push(FreeRect {
                x: right_x,
                y: fr.y,
                w: fr.x + fr.w - right_x,
                h: fr.h,
            });
        }
        // 上 / 下（保留整宽）
        if placed.y - fr.y > GEOM_EPSILON {
            next.push(FreeRect {
                x: fr.x,
                y: fr.y,
                w: fr.w,
                h: placed.y - fr.y,
            });
        }
        let bottom_y = placed.y + placed.h;
        if fr.y + fr.h - bottom_y > GEOM_EPSILON {
            next.push(FreeRect {
                x: fr.x,
                y: bottom_y,
                w: fr.w,
                h: fr.y + fr.h - bottom_y,
            });
        }
    }
    prune_contained(&mut next);
    *free_rects = next;
}

/// 删除被其他空闲矩形包含的矩形（MaxRects prune 步骤）。
/// 相等矩形只保留索引较小者（否则两两互含会把两者一起删掉，丢掉可用空间）。
fn prune_contained(rects: &mut Vec<FreeRect>) {
    let n = rects.len();
    let mut remove = vec![false; n];
    for i in 0..n {
        for j in 0..n {
            if i == j || remove[i] {
                continue;
            }
            let a = rects[i];
            let b = rects[j];
            let b_contains_a = b.x <= a.x + GEOM_EPSILON
                && b.y <= a.y + GEOM_EPSILON
                && b.x + b.w >= a.x + a.w - GEOM_EPSILON
                && b.y + b.h >= a.y + a.h - GEOM_EPSILON;
            if !b_contains_a {
                continue;
            }
            let same = (a.x - b.x).abs() <= GEOM_EPSILON
                && (a.y - b.y).abs() <= GEOM_EPSILON
                && (a.w - b.w).abs() <= GEOM_EPSILON
                && (a.h - b.h).abs() <= GEOM_EPSILON;
            if !same || j < i {
                remove[i] = true;
                break;
            }
        }
    }
    let mut idx = 0;
    rects.retain(|_| {
        let keep = !remove[idx];
        idx += 1;
        keep
    });
}

#[derive(Debug, Clone, Copy)]
struct FreeRect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Debug, Clone, Copy)]
struct PlacedRect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

fn rects_intersect(fr: &FreeRect, pr: &PlacedRect) -> bool {
    fr.x < pr.x + pr.w - GEOM_EPSILON
        && fr.x + fr.w > pr.x + GEOM_EPSILON
        && fr.y < pr.y + pr.h - GEOM_EPSILON
        && fr.y + fr.h > pr.y + GEOM_EPSILON
}

/// BSSF（Best Short Side Fit）：在所有空闲矩形中找最适合放置
/// `pw × ph`（已含 spacing 占位）的那个：放完后剩余短边最小，短边相同比长边。
/// **不允许旋转**（排列不改元素朝向）。
fn choose_best_free_rect(free_rects: &[FreeRect], pw: f32, ph: f32) -> Option<FreeRect> {
    let mut best: Option<(FreeRect, f32, f32)> = None;
    for fr in free_rects {
        if fr.w + GEOM_EPSILON < pw || fr.h + GEOM_EPSILON < ph {
            continue;
        }
        let leftover_w = (fr.w - pw).max(0.0);
        let leftover_h = (fr.h - ph).max(0.0);
        let short = leftover_w.min(leftover_h);
        let long = leftover_w.max(leftover_h);
        let better = match best {
            None => true,
            Some((_, best_short, best_long)) => (short, long) < (best_short, best_long),
        };
        if better {
            best = Some((*fr, short, long));
        }
    }
    best.map(|(fr, _, _)| fr)
}

/// 网格：`cols = ceil(√n)`，逐列取该列最宽项、逐行取该行最高项作为列宽/行高，
/// 保证列左对齐、行顶对齐、行列间距恒为 spacing，不同尺寸项互不重叠。
fn arrange_grid(entries: &[LayoutEntry], spacing: f32) -> Vec<CanvasVector> {
    let n = entries.len();
    let mut out = vec![CanvasVector::zero(); n];
    if n == 0 {
        return out;
    }
    let cols = (n as f32).sqrt().ceil() as usize;
    let rows = n.div_ceil(cols);
    let mut col_w = vec![0.0_f32; cols];
    let mut row_h = vec![0.0_f32; rows];
    for (i, e) in entries.iter().enumerate() {
        let c = i % cols;
        let r = i / cols;
        col_w[c] = col_w[c].max(e.size.x);
        row_h[r] = row_h[r].max(e.size.y);
    }
    let mut col_x = vec![0.0_f32; cols];
    for c in 1..cols {
        col_x[c] = col_x[c - 1] + col_w[c - 1] + spacing;
    }
    let mut row_y = vec![0.0_f32; rows];
    for r in 1..rows {
        row_y[r] = row_y[r - 1] + row_h[r - 1] + spacing;
    }
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = CanvasVector::new(col_x[i % cols], row_y[i / cols]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;
    use crate::scene::Scene;

    fn make_pixmap_item(w: u32, h: u32, pos_x: f32, pos_y: f32) -> Item {
        Item::new_pixmap(1, None, (w, h), pos_x, pos_y, 1.0, 1.0)
    }

    #[test]
    fn linear_arrange_layouts_horizontally() {
        let mut scene = Scene::new();
        scene.add_item(make_pixmap_item(100, 80, 0.0, 0.0));
        scene.add_item(make_pixmap_item(50, 60, 0.0, 0.0));
        let moves = plan_arrange(&scene, ArrangeMode::Linear, 10.0);
        assert_eq!(moves.len(), 2);
        // 第一项 x=0
        assert_eq_float(moves[0].2.x, 0.0);
        // 第二项 x = 100 + 10 = 110
        assert_eq_float(moves[1].2.x, 110.0);
    }

    #[test]
    fn optimal_arrange_uses_maxrects() {
        let mut scene = Scene::new();
        // 3 个不同尺寸 item
        scene.add_item(make_pixmap_item(100, 100, 5.0, 5.0));
        scene.add_item(make_pixmap_item(50, 50, 10.0, 10.0));
        scene.add_item(make_pixmap_item(80, 30, 20.0, 20.0));
        let moves = plan_arrange(&scene, ArrangeMode::Optimal, 8.0);
        assert_eq!(moves.len(), 3);
        // 所有新位置应在第一象限（>=0）
        for (_, _, new) in &moves {
            assert!(new.x >= 0.0 && new.y >= 0.0, "new_pos 应为非负: {:?}", new);
        }
        // 不应重叠（每个 item 占用 w+spacing × h+spacing 的格子）
        let items: Vec<&Item> = scene.items_by_z_order();
        let mut placed: Vec<(f32, f32, f32, f32)> = Vec::new();
        for (id, _, new) in &moves {
            let item = items.iter().find(|i| i.id == *id).unwrap();
            let s = item.base_size();
            let r = (new.x, new.y, new.x + s.x + 8.0, new.y + s.y + 8.0);
            for p in &placed {
                let overlap = r.0 < p.2 && r.2 > p.0 && r.1 < p.3 && r.3 > p.1;
                assert!(!overlap, "排列后不应重叠: {:?} vs {:?}", r, p);
            }
            placed.push(r);
        }
    }

    /// 验证：缩放过的 item 装箱按实际占用尺寸（scale 后），而非原始尺寸。
    /// 否则缩小到 0.1x 的 item 仍按原尺寸 1000×800 装箱，会留出大量空隙。
    #[test]
    fn arrange_uses_scaled_size_not_original() {
        let mut scene = Scene::new();
        // 1000×800 的图，缩放到 0.1x → 实际 100×80
        let mut a = Item::new_pixmap(1, None, (1000, 800), 0.0, 0.0, 1.0, 1.0);
        a.transform.scale = crate::spaces::CanvasVector::new(0.1, 0.1);
        scene.add_item(a);
        let mut b = Item::new_pixmap(2, None, (1000, 800), 0.0, 0.0, 1.0, 1.0);
        b.transform.scale = crate::spaces::CanvasVector::new(0.1, 0.1);
        scene.add_item(b);

        let moves = plan_arrange(&scene, ArrangeMode::Linear, 8.0);
        assert_eq!(moves.len(), 2);
        // 第一项 x=0；第二项 x = 100（实际宽度）+ 8（spacing）= 108
        // 若错误使用 base_size（1000），第二项 x 会是 1008
        assert_eq_float(moves[0].2.x, 0.0);
        assert_eq_float(moves[1].2.x, 108.0);
    }

    fn assert_eq_float(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-5, "float mismatch: {} vs {}", a, b);
    }

    // ── 对齐 / 分布（plan #6）──

    fn apply_moves(scene: &mut Scene, moves: &[ItemMove]) {
        for (id, _old, new) in moves {
            if let Some(it) = scene.get_item_mut(id) {
                it.transform.pos = *new;
            }
        }
    }

    fn sorted_edges(scene: &Scene, ids: &[ItemId], axis: DistributeAxis) -> Vec<(f32, f32)> {
        let mut v: Vec<(f32, f32)> = ids
            .iter()
            .filter_map(|id| scene.get_item(id))
            .map(|it| {
                let r = it.bounding_rect();
                match axis {
                    DistributeAxis::Horizontal => (r.min_x(), r.max_x()),
                    DistributeAxis::Vertical => (r.min_y(), r.max_y()),
                }
            })
            .collect();
        v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        v
    }

    /// 三个不同宽度的 item 横向排开（起点 x = 0 / 30 / 200），用于验证分布。
    fn distribute_fixture() -> (Scene, Vec<ItemId>) {
        let mut scene = Scene::new();
        let a = make_pixmap_item(20, 20, 0.0, 0.0);
        let b = make_pixmap_item(60, 20, 30.0, 0.0);
        let c = make_pixmap_item(20, 20, 200.0, 0.0);
        let ids = vec![a.id, b.id, c.id];
        scene.add_item(a);
        scene.add_item(b);
        scene.add_item(c);
        (scene, ids)
    }

    #[test]
    fn align_left_moves_items_to_selection_left_edge() {
        let mut scene = Scene::new();
        let a = make_pixmap_item(100, 80, 0.0, 0.0);
        let b = make_pixmap_item(40, 40, 50.0, 10.0);
        let (a_id, b_id) = (a.id, b.id);
        scene.add_item(a);
        scene.add_item(b);

        let moves = plan_align(&scene, &[a_id, b_id], AlignMode::Left);
        // 只有 b 需要移动（a 已在选区左边界上）
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].0, b_id);
        assert_eq_float(moves[0].1.x, 50.0);
        assert_eq_float(moves[0].2.x, 0.0);
        // 纵向不动
        assert_eq_float(moves[0].2.y, 10.0);
    }

    #[test]
    fn align_right_and_hcenter_align_opposite_edges() {
        let mut scene = Scene::new();
        let a = make_pixmap_item(100, 80, 0.0, 0.0); // 右边界 100，中心 50
        let b = make_pixmap_item(40, 40, 50.0, 0.0); // 右边界 90，中心 70
        let (a_id, b_id) = (a.id, b.id);
        scene.add_item(a);
        scene.add_item(b);

        // 右对齐：选区右边界 100 → b 右移 10
        let moves = plan_align(&scene, &[a_id, b_id], AlignMode::Right);
        assert_eq!(moves.len(), 1);
        assert_eq_float(moves[0].2.x, 60.0);

        // 水平居中：选区中心 50 → b 中心 70 需左移 20
        let moves = plan_align(&scene, &[a_id, b_id], AlignMode::HCenter);
        assert_eq!(moves.len(), 1);
        assert_eq_float(moves[0].2.x, 30.0);
    }

    #[test]
    fn align_vcenter_uses_vertical_axis_only() {
        let mut scene = Scene::new();
        let a = make_pixmap_item(100, 80, 0.0, 0.0); // 纵向中心 40
        let b = make_pixmap_item(40, 40, 0.0, 100.0); // 纵向中心 120
        let (a_id, b_id) = (a.id, b.id);
        scene.add_item(a);
        scene.add_item(b);

        // 选区纵向 0..140 → 中心 70：a（中心 40）下移 30，b（中心 120）上移 50
        let moves = plan_align(&scene, &[a_id, b_id], AlignMode::VCenter);
        assert_eq!(moves.len(), 2);
        let new_a = moves.iter().find(|(id, _, _)| *id == a_id).unwrap().2;
        let new_b = moves.iter().find(|(id, _, _)| *id == b_id).unwrap().2;
        assert_eq_float(new_a.y, 30.0);
        assert_eq_float(new_b.y, 50.0);
        // 横向完全不动
        assert_eq_float(new_a.x, 0.0);
        assert_eq_float(new_b.x, 0.0);
    }

    #[test]
    fn align_requires_two_items() {
        let mut scene = Scene::new();
        let a = make_pixmap_item(100, 80, 7.0, 3.0);
        let a_id = a.id;
        scene.add_item(a);
        assert!(plan_align(&scene, &[a_id], AlignMode::Left).is_empty());
    }

    #[test]
    fn align_skips_bound_text() {
        use crate::shape::ShapeType;
        let mut scene = Scene::new();
        let container = Item::new_shape(
            ShapeType::Rectangle,
            (100.0, 60.0),
            0.0,
            0.0,
            crate::shape::StrokeStyle::default(),
            None,
        );
        let c_id = container.id;
        let text = Item::new_text_in("hi".into(), 10.0, 10.0, 20.0, [255; 4], c_id);
        let t_id = text.id;
        let other = make_pixmap_item(50, 50, 80.0, 0.0);
        let o_id = other.id;
        scene.add_item(container);
        scene.add_item(text);
        scene.add_item(other);

        let moves = plan_align(&scene, &[c_id, t_id, o_id], AlignMode::Top);
        assert!(
            !moves.iter().any(|(id, _, _)| *id == t_id),
            "绑定文本不参与对齐：其位置由容器决定"
        );
    }

    #[test]
    fn distribute_gap_equalizes_boundary_gaps_and_keeps_ends() {
        let (mut scene, ids) = distribute_fixture();
        let before = sorted_edges(&scene, &ids, DistributeAxis::Horizontal);
        assert_eq_float(before[0].0, 0.0);
        assert_eq_float(before[2].1, 220.0);

        let moves = plan_distribute(
            &scene,
            &ids,
            DistributeAxis::Horizontal,
            DistributeMode::Gap,
        );
        apply_moves(&mut scene, &moves);

        let after = sorted_edges(&scene, &ids, DistributeAxis::Horizontal);
        // 首尾不动
        assert_eq_float(after[0].0, 0.0);
        assert_eq_float(after[2].1, 220.0);
        // 中间空隙相等：(220 - 0 - (20+60+20)) / 2 = 60
        let gap0 = after[1].0 - after[0].1;
        let gap1 = after[2].0 - after[1].1;
        assert_eq_float(gap0, 60.0);
        assert_eq_float(gap1, 60.0);
    }

    #[test]
    fn distribute_centers_equalizes_center_spacing() {
        let (mut scene, ids) = distribute_fixture();
        let moves = plan_distribute(
            &scene,
            &ids,
            DistributeAxis::Horizontal,
            DistributeMode::Centers,
        );
        apply_moves(&mut scene, &moves);

        let mut centers: Vec<f32> = ids
            .iter()
            .filter_map(|id| scene.get_item(id))
            .map(|it| it.bounding_rect().center().x)
            .collect();
        centers.sort_by(|a, b| a.partial_cmp(b).unwrap());
        // 首尾中心 10 / 210 → 等分步长 100
        assert_eq_float(centers[0], 10.0);
        assert_eq_float(centers[1] - centers[0], 100.0);
        assert_eq_float(centers[2] - centers[1], 100.0);
    }

    #[test]
    fn distribute_vertical_axis_moves_y_only() {
        let mut scene = Scene::new();
        let a = make_pixmap_item(20, 20, 0.0, 0.0);
        let b = make_pixmap_item(20, 60, 0.0, 30.0);
        let c = make_pixmap_item(20, 20, 0.0, 200.0);
        let ids = vec![a.id, b.id, c.id];
        scene.add_item(a);
        scene.add_item(b);
        scene.add_item(c);

        let moves = plan_distribute(&scene, &ids, DistributeAxis::Vertical, DistributeMode::Gap);
        apply_moves(&mut scene, &moves);
        let after = sorted_edges(&scene, &ids, DistributeAxis::Vertical);
        let gap0 = after[1].0 - after[0].1;
        let gap1 = after[2].0 - after[1].1;
        assert_eq_float(gap0, gap1);
        // 横向完全没动
        for id in &ids {
            assert_eq_float(scene.get_item(id).unwrap().bounding_rect().min_x(), 0.0);
        }
    }

    #[test]
    fn distribute_requires_three_items() {
        let (scene, ids) = distribute_fixture();
        let two = &ids[..2];
        assert!(
            plan_distribute(&scene, two, DistributeAxis::Horizontal, DistributeMode::Gap)
                .is_empty()
        );
        assert!(plan_distribute(
            &scene,
            two,
            DistributeAxis::Vertical,
            DistributeMode::Centers
        )
        .is_empty());
    }

    // ── 排列回归：原地锚定 / 网格列宽 / 旋转 AABB 偏移 / 绑定文本排除 ──

    fn assert_no_overlap(scene: &Scene, ids: &[ItemId]) {
        let rects: Vec<(ItemId, CanvasRect)> = ids
            .iter()
            .filter_map(|id| scene.get_item(id).map(|it| (*id, it.bounding_rect())))
            .collect();
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let (a, b) = (rects[i].1, rects[j].1);
                let overlap_x = a.max_x() - b.min_x() > 1e-3 && b.max_x() - a.min_x() > 1e-3;
                let overlap_y = a.max_y() - b.min_y() > 1e-3 && b.max_y() - a.min_y() > 1e-3;
                assert!(
                    !(overlap_x && overlap_y),
                    "items {:?} / {:?} overlap: {:?} vs {:?}",
                    rects[i].0,
                    rects[j].0,
                    a,
                    b
                );
            }
        }
    }

    /// 回归：排列必须留在选区当前左上角，不能把元素搬到画布原点（视口不在原点时
    /// 看起来就像"元素消失了"）。
    #[test]
    fn arrange_linear_preserves_selection_top_left() {
        let mut scene = Scene::new();
        let a = make_pixmap_item(100, 80, 500.0, 300.0);
        let b = make_pixmap_item(50, 60, 100.0, 900.0);
        let (a_id, b_id) = (a.id, b.id);
        scene.add_item(a);
        scene.add_item(b);

        let moves = plan_arrange(&scene, ArrangeMode::Linear, 10.0);
        apply_moves(&mut scene, &moves);
        let ra = scene.get_item(&a_id).unwrap().bounding_rect();
        let rb = scene.get_item(&b_id).unwrap().bounding_rect();
        assert_eq_float(ra.min_x(), 100.0);
        assert_eq_float(ra.min_y(), 300.0);
        assert_eq_float(rb.min_x(), 210.0);
        assert_eq_float(rb.min_y(), 300.0);
    }

    #[test]
    fn arrange_grid_aligns_columns_and_rows_without_overlap() {
        let mut scene = Scene::new();
        let items = [
            make_pixmap_item(100, 30, 10.0, 20.0),
            make_pixmap_item(20, 80, 300.0, 400.0),
            make_pixmap_item(60, 20, 700.0, 50.0),
            make_pixmap_item(10, 10, 200.0, 600.0),
        ];
        let ids: Vec<ItemId> = items.iter().map(|it| it.id).collect();
        for it in items {
            scene.add_item(it);
        }

        let moves = plan_arrange(&scene, ArrangeMode::Grid, 5.0);
        apply_moves(&mut scene, &moves);
        assert_no_overlap(&scene, &ids);

        let rect = |id: &ItemId| scene.get_item(id).unwrap().bounding_rect();
        // cols=2（行优先）：col0 = items[0,2] 宽 100，col1 = items[1,3] 宽 20
        // row0 = items[0,1] 高 80，row1 = items[2,3] 高 20
        assert_eq_float(rect(&ids[0]).min_x(), 10.0);
        assert_eq_float(rect(&ids[1]).min_x(), 115.0);
        assert_eq_float(rect(&ids[2]).min_x(), 10.0);
        assert_eq_float(rect(&ids[3]).min_x(), 115.0);
        assert_eq_float(rect(&ids[0]).min_y(), 20.0);
        assert_eq_float(rect(&ids[1]).min_y(), 20.0);
        assert_eq_float(rect(&ids[2]).min_y(), 105.0);
        assert_eq_float(rect(&ids[3]).min_y(), 105.0);
    }

    #[test]
    fn arrange_optimal_packs_without_overlap_and_keeps_anchor() {
        let mut scene = Scene::new();
        let specs = [
            (220, 140),
            (90, 200),
            (160, 60),
            (60, 60),
            (300, 40),
            (120, 120),
            (40, 180),
            (80, 80),
        ];
        let mut ids = Vec::new();
        for (i, (w, h)) in specs.into_iter().enumerate() {
            let mut it = make_pixmap_item(w, h, 1000.0 + i as f32 * 37.0, -400.0 + i as f32 * 23.0);
            if i == 1 {
                it.transform.rotation = std::f32::consts::FRAC_PI_2;
            }
            ids.push(it.id);
            scene.add_item(it);
        }
        let min_of = |scene: &Scene, pick: fn(CanvasRect) -> f32| {
            ids.iter()
                .map(|id| pick(scene.get_item(id).unwrap().bounding_rect()))
                .fold(f32::INFINITY, f32::min)
        };
        let before_min_x = min_of(&scene, |r| r.min_x());
        let before_min_y = min_of(&scene, |r| r.min_y());

        let moves = plan_arrange(&scene, ArrangeMode::Optimal, 8.0);
        assert_eq!(moves.len(), ids.len());
        apply_moves(&mut scene, &moves);

        assert_no_overlap(&scene, &ids);
        assert_eq_float(min_of(&scene, |r| r.min_x()), before_min_x);
        assert_eq_float(min_of(&scene, |r| r.min_y()), before_min_y);
    }

    /// 回归：旋转元素的 AABB 原点不在 `transform.pos`，定位必须用 AABB 偏移补偿。
    #[test]
    fn arrange_linear_accounts_for_rotated_aabb_offset() {
        let mut scene = Scene::new();
        let mut rot = make_pixmap_item(100, 20, 0.0, 0.0);
        rot.transform.rotation = std::f32::consts::FRAC_PI_2;
        let plain = make_pixmap_item(50, 50, 200.0, 0.0);
        let (r_id, p_id) = (rot.id, plain.id);
        scene.add_item(rot);
        scene.add_item(plain);

        let moves = plan_arrange(&scene, ArrangeMode::Linear, 10.0);
        apply_moves(&mut scene, &moves);
        let rr = scene.get_item(&r_id).unwrap().bounding_rect();
        let pr = scene.get_item(&p_id).unwrap().bounding_rect();
        // 旋转 90° 后 AABB = [-20, 0] × [0, 100]；保持原位，第二项紧贴其右侧 10px
        assert_eq_float(rr.min_x(), -20.0);
        assert_eq_float(rr.min_y(), 0.0);
        assert_eq_float(pr.min_x(), 10.0);
        assert_eq_float(pr.min_y(), 0.0);
    }

    #[test]
    fn arrange_anchored_places_layout_at_requested_origin() {
        let mut scene = Scene::new();
        scene.add_item(make_pixmap_item(60, 40, 500.0, 300.0));
        scene.add_item(make_pixmap_item(20, 30, -100.0, -200.0));
        let moves = plan_arrange_anchored(
            &scene,
            ArrangeMode::Linear,
            10.0,
            Some(CanvasPoint::new(100.0, 50.0)),
        );
        apply_moves(&mut scene, &moves);
        let items = scene.items_by_z_order();
        assert_eq_float(items[0].bounding_rect().min_x(), 100.0);
        assert_eq_float(items[0].bounding_rect().min_y(), 50.0);
        assert_eq_float(items[1].bounding_rect().min_x(), 170.0);
        assert_eq_float(items[1].bounding_rect().min_y(), 50.0);
    }

    #[test]
    fn arrange_skips_bound_text() {
        use crate::shape::ShapeType;
        let mut scene = Scene::new();
        let container = Item::new_shape(
            ShapeType::Rectangle,
            (100.0, 60.0),
            100.0,
            100.0,
            crate::shape::StrokeStyle::default(),
            None,
        );
        let c_id = container.id;
        let text = Item::new_text_in("hi".into(), 10.0, 10.0, 20.0, [255; 4], c_id);
        let t_id = text.id;
        let other = make_pixmap_item(50, 50, 400.0, 400.0);
        let o_id = other.id;
        scene.add_item(container);
        scene.add_item(text);
        scene.add_item(other);

        let moves = plan_arrange(&scene, ArrangeMode::Grid, 10.0);
        assert!(
            !moves.iter().any(|(id, _, _)| *id == t_id),
            "绑定文本不参与排列"
        );
        assert_eq!(moves.len(), 2);
        assert!(moves.iter().any(|(id, _, _)| *id == c_id));
        assert!(moves.iter().any(|(id, _, _)| *id == o_id));
    }

    /// 回归：等宽横图集合不能因容器宽度启发式退化成单列长条（看起来像没排列）。
    #[test]
    fn arrange_optimal_balances_columns_for_equal_landscape_items() {
        let mut scene = Scene::new();
        let mut ids = Vec::new();
        for i in 0..4 {
            let it = make_pixmap_item(1920, 1080, 100.0 + i as f32 * 300.0, 100.0);
            ids.push(it.id);
            scene.add_item(it);
        }
        let moves = plan_arrange(&scene, ArrangeMode::Optimal, 16.0);
        apply_moves(&mut scene, &moves);
        assert_no_overlap(&scene, &ids);

        let min_x = ids
            .iter()
            .map(|id| scene.get_item(id).unwrap().bounding_rect().min_x())
            .fold(f32::INFINITY, f32::min);
        let min_y = ids
            .iter()
            .map(|id| scene.get_item(id).unwrap().bounding_rect().min_y())
            .fold(f32::INFINITY, f32::min);
        let max_x = ids
            .iter()
            .map(|id| scene.get_item(id).unwrap().bounding_rect().max_x())
            .fold(f32::NEG_INFINITY, f32::max);
        let max_y = ids
            .iter()
            .map(|id| scene.get_item(id).unwrap().bounding_rect().max_y())
            .fold(f32::NEG_INFINITY, f32::max);
        assert_eq_float(min_x, 100.0);
        assert_eq_float(min_y, 100.0);
        // 4 张 16:9 横图 → 2×2
        assert_eq_float(max_x - min_x, 2.0 * 1920.0 + 16.0);
        assert_eq_float(max_y - min_y, 2.0 * 1080.0 + 16.0);
    }
}
