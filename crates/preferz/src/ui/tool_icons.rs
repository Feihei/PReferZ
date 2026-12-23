//! 工具栏手绘图标：全部工具图标统一用 painter 在 24×24 网格上绘制，
//! 保证笔画粗细、几何比例与视觉风格一致（嵌入字体的 □◇◯╱〰 字形粗细/大小
//! 不受控，且 Unicode 没有滴管 emoji，内嵌字体也无对应字形）。

use egui::epaint::{PathShape, PathStroke};
use egui::{vec2, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};

/// 图标描边粗细（px）：24×24 网格上的统一线宽。
const ICON_STROKE: f32 = 1.5;

/// 工具栏按钮图标（全部手绘）。
pub enum ToolIcon {
    /// 选择工具：鼠标光标箭头。
    SelectCursor,
    /// 矩形工具。
    Rectangle,
    /// 菱形工具。
    Diamond,
    /// 椭圆工具。
    Ellipse,
    /// 直线工具。
    Linear,
    /// 徒手绘制：一条波浪线。
    Freehand,
    /// 文字工具：大写 T。
    Text,
    /// 画框工具：四角取景框。
    Frame,
    /// elbow 工具：单线九十度拐弯加箭头。
    ElbowArrow,
    /// 取色器：滴管（胶头 + 卡箍 + 渐细管身 + 尖嘴）。
    Eyedropper,
}

/// 在按钮 rect 上绘制图标。
pub fn draw(painter: &Painter, rect: Rect, icon: &ToolIcon, color: Color32) {
    match icon {
        ToolIcon::SelectCursor => select_cursor(painter, rect, color),
        ToolIcon::Rectangle => rectangle(painter, rect, color),
        ToolIcon::Diamond => diamond(painter, rect, color),
        ToolIcon::Ellipse => ellipse(painter, rect, color),
        ToolIcon::Linear => linear(painter, rect, color),
        ToolIcon::Freehand => freehand(painter, rect, color),
        ToolIcon::Text => text_t(painter, rect, color),
        ToolIcon::Frame => frame(painter, rect, color),
        ToolIcon::ElbowArrow => elbow_arrow(painter, rect, color),
        ToolIcon::Eyedropper => eyedropper(painter, rect, color),
    }
}

/// 把 24×24 设计网格坐标映射到按钮 rect 内（居中，四周留 4px 余量）。
fn grid(rect: Rect) -> impl Fn(f32, f32) -> Pos2 {
    let o = rect.center() - vec2(12.0, 12.0);
    move |x: f32, y: f32| o + vec2(x, y)
}

/// 选择工具：经典鼠标光标箭头。轮廓的鳍是凹的，走 epaint 的 PathShape
/// （耳切三角化）填充——`Shape::convex_polygon` 只适配凸形。
fn select_cursor(painter: &Painter, rect: Rect, color: Color32) {
    select_cursor_at(painter, rect.center(), color, 1.0);
}

/// 在任意中心点按比例绘制选择光标箭头（供 HUD 小图标复用，1.0 为工具栏尺寸）。
pub fn select_cursor_at(painter: &Painter, center: Pos2, color: Color32, scale: f32) {
    let o = Pos2::new(center.x - 4.8 * scale, center.y - 8.5 * scale);
    let pts: Vec<Pos2> = [
        (0.0, 0.0),
        (0.0, 14.0),
        (3.6, 10.8),
        (5.8, 17.0),
        (7.6, 16.1),
        (5.6, 10.0),
        (9.6, 10.0),
    ]
    .into_iter()
    .map(|(dx, dy)| o + vec2(dx * scale, dy * scale))
    .collect();
    painter.add(Shape::Path(PathShape {
        points: pts,
        closed: true,
        fill: color,
        stroke: PathStroke::NONE,
    }));
}

/// 矩形工具：圆角矩形轮廓。
fn rectangle(painter: &Painter, rect: Rect, color: Color32) {
    let q = grid(rect);
    let r = Rect::from_min_max(q(5.0, 7.0), q(19.0, 17.0));
    painter.rect_stroke(
        r,
        CornerRadius::same(1),
        Stroke::new(ICON_STROKE, color),
        StrokeKind::Middle,
    );
}

/// 菱形工具：旋转 45° 的正方形轮廓。
fn diamond(painter: &Painter, rect: Rect, color: Color32) {
    let q = grid(rect);
    let pts = vec![q(12.0, 4.5), q(19.5, 12.0), q(12.0, 19.5), q(4.5, 12.0)];
    painter.add(Shape::closed_line(pts, Stroke::new(ICON_STROKE, color)));
}

/// 椭圆工具：横向略扁的椭圆轮廓。
fn ellipse(painter: &Painter, rect: Rect, color: Color32) {
    let q = grid(rect);
    let (rx, ry) = (7.6_f32, 6.3_f32);
    let pts: Vec<Pos2> = (0..40)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / 40.0;
            q(12.0 + rx * a.cos(), 12.0 + ry * a.sin())
        })
        .collect();
    painter.add(Shape::closed_line(pts, Stroke::new(ICON_STROKE, color)));
}

/// 直线工具：左下到右上的对角直线。
fn linear(painter: &Painter, rect: Rect, color: Color32) {
    let q = grid(rect);
    painter.line_segment(
        [q(6.0, 18.0), q(18.0, 6.0)],
        Stroke::new(ICON_STROKE, color),
    );
}

/// 徒手绘制：一条正弦波浪线。
fn freehand(painter: &Painter, rect: Rect, color: Color32) {
    let q = grid(rect);
    let pts: Vec<Pos2> = (0..=28)
        .map(|i| {
            let t = i as f32 / 28.0;
            let x = 4.5 + 15.0 * t;
            let y = 12.0 - 3.1 * (t * std::f32::consts::TAU).sin();
            q(x, y)
        })
        .collect();
    painter.add(Shape::line(pts, Stroke::new(ICON_STROKE, color)));
}

/// 文字工具：大写 T（顶横 + 竖干）。
fn text_t(painter: &Painter, rect: Rect, color: Color32) {
    let q = grid(rect);
    let stroke = Stroke::new(1.7, color);
    painter.line_segment([q(6.5, 6.5), q(17.5, 6.5)], stroke);
    painter.line_segment([q(12.0, 6.5), q(12.0, 18.0)], stroke);
}

/// 画框工具：四角取景框（区别于矩形工具的实线轮廓）。
fn frame(painter: &Painter, rect: Rect, color: Color32) {
    let q = grid(rect);
    let stroke = Stroke::new(ICON_STROKE, color);
    let (l, t, r, b) = (5.0, 6.0, 19.0, 18.0);
    let arm = 4.5;
    for (x, y, dx, dy) in [
        (l, t, 1.0, 1.0),
        (r, t, -1.0, 1.0),
        (l, b, 1.0, -1.0),
        (r, b, -1.0, -1.0),
    ] {
        painter.line_segment([q(x, y), q(x + dx * arm, y)], stroke);
        painter.line_segment([q(x, y), q(x, y + dy * arm)], stroke);
    }
}

/// elbow 工具：一条正交折线（先横后竖的九十度拐弯）加终点箭头头部，
/// 端头规格与画布箭头一致（半张角 30°，头长按图标比例取 6px）。
fn elbow_arrow(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let start = Pos2::new(c.x - 8.0, c.y - 7.0);
    let corner = Pos2::new(c.x + 4.0, c.y - 7.0);
    let tip = Pos2::new(c.x + 4.0, c.y + 7.0);
    let stroke = Stroke::new(ICON_STROKE, color);
    painter.line_segment([start, corner], stroke);
    painter.line_segment([corner, tip], stroke);
    let head_len = 6.0;
    let (sin, cos) = std::f32::consts::FRAC_PI_6.sin_cos();
    let b1 = tip - vec2(head_len * sin, head_len * cos);
    let b2 = tip - vec2(-head_len * sin, head_len * cos);
    painter.line_segment([tip, b1], stroke);
    painter.line_segment([tip, b2], stroke);
}

/// 取色器：45° 斜向滴管。右上为实心胶头，中段卡箍，双线管身渐收，
/// 左下尖嘴为实心三角——经典滴管轮廓，比之前的细线草图更易辨认。
fn eyedropper(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = std::f32::consts::FRAC_1_SQRT_2;
    let u = vec2(-s, s); // 胶头 → 尖嘴方向
    let v = vec2(s, s); // 垂直管身方向
    let bulb = c + vec2(4.8, -4.8);
    let p = |t: f32| bulb + u * t;
    let half = 1.55;
    // 胶头（实心圆）
    painter.circle_filled(p(0.0), 2.7, color);
    // 管身双线
    let body = Stroke::new(1.4, color);
    painter.line_segment([p(2.2) + v * half, p(13.4) + v * half], body);
    painter.line_segment([p(2.2) - v * half, p(13.4) - v * half], body);
    // 卡箍
    painter.line_segment(
        [p(3.2) - v * 2.5, p(3.2) + v * 2.5],
        Stroke::new(1.9, color),
    );
    // 尖嘴（实心三角）
    painter.add(Shape::convex_polygon(
        vec![p(13.4) + v * half, p(13.4) - v * half, p(18.4)],
        color,
        Stroke::NONE,
    ));
}
