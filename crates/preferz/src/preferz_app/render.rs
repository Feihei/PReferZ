//! render — 从 preferz_app 拆出的视图/交互方法段（架构整固 Step 3b）。
//! 方法体逐字搬迁；`use super::*;` 取 mod.rs 的模块级词汇与私有项（子模块可访问父模块私有）。
use super::*;

/// 把绘制字号吸附到 1% 对数栅格。
///
/// egui 0.37 的文字整形（harfrust）对**新字号**是全量成本：滚轮平滑缩放会把
/// 一格滚轮摊到多帧、每帧字号都略有不同，于是每帧都要把所有可见文本重排一遍
/// （实测 release 下 help 文档 ~7 ms/帧，同字号缓存命中仅 ~0.02 ms）。量化后
/// 相邻帧大多复用同一字号，重排次数降到每 ~5 帧一次；相对误差 ≤0.5%，视觉不可见。
fn quantized_font_size(size: f32) -> f32 {
    const BASE: f32 = 16.0;
    const RATIO: f32 = 1.01;
    if !(size.is_finite() && size > 0.0) {
        return size;
    }
    BASE * RATIO.powf((size / BASE).log(RATIO).round())
}

/// 文字排版的唯一参数推导入口（P0）：边框测量（`update_text_measured_sizes`）
/// 与渲染（`draw_text_item`）都从这里取字号与换行宽，**禁止各自推导**——
/// 历史 bug 正是两条链路各自演化（测量按 canvas 字号、渲染按屏幕量化字号），
/// 且缓存靠手工失效，导致自由文本边框停在创建时的尺寸。
pub(crate) struct TextLayoutParams {
    /// 已按字体族选好、并做 1% 对数栅格量化的 FontId（屏幕像素字号）。
    pub font_id: egui::FontId,
    /// `Some(px)` = 绑定文本按容器宽换行；`None` = 自由文本不换行。
    pub wrap: Option<f32>,
}

/// 由 item 字段 + 容器屏幕宽推导排版参数。
///
/// - `container_screen_width`：绑定文本传容器屏幕矩形宽（换行宽 = 宽 - 12，下限 20）；
///   自由文本（或容器已丢失）传 `None`。
/// - 字号只来自 `font_size`（P2 单一真相源）：绑定文本 `font_size × zoom`（容器
///   缩放仅重排，不放大字号）；自由文本同样只是 `font_size × zoom`——文字不再有
///   `transform.scale` 这一维（缩放通过改字号完成）。
pub(crate) fn text_layout_params(
    font_size: f32,
    font_family: FontFamily,
    zoom: f32,
    container_screen_width: Option<f32>,
) -> TextLayoutParams {
    match container_screen_width {
        Some(cw) => TextLayoutParams {
            font_id: text_font_id(font_family, font_size * zoom),
            wrap: Some((cw - 12.0).max(20.0)),
        },
        None => TextLayoutParams {
            font_id: text_font_id(font_family, font_size * zoom),
            wrap: None,
        },
    }
}

/// 字体族 + 屏幕字号 → 量化后的 FontId：Handwriting 用内嵌 851 手写体，
/// Normal 用 Proportional（思源黑体）。
fn text_font_id(font_family: FontFamily, screen_size: f32) -> egui::FontId {
    let size = quantized_font_size(screen_size);
    if font_family == FontFamily::Handwriting {
        egui::FontId::new(size, egui::FontFamily::Name(HANDWRITING_FONT_FAMILY.into()))
    } else {
        egui::FontId::proportional(size)
    }
}

/// 按 [`TextLayoutParams`] 布局一段文字（测量与渲染共用同一 job 构造，返回同一 galley）。
pub(crate) fn layout_text(
    ctx: &egui::Context,
    content: &str,
    params: &TextLayoutParams,
    color: egui::Color32,
) -> std::sync::Arc<egui::Galley> {
    match params.wrap {
        Some(wrap) => ctx.fonts_mut(|f| {
            f.layout_job(egui::text::LayoutJob::simple(
                content.to_owned(),
                params.font_id.clone(),
                color,
                wrap,
            ))
        }),
        None => {
            ctx.fonts_mut(|f| f.layout_no_wrap(content.to_owned(), params.font_id.clone(), color))
        }
    }
}

impl PReferZApp {
    /// 绘制 Text item：可选背景色 + 文字。Edit 与 Present 两条渲染路径共用。
    ///
    /// **背景默认全透明**：只有 item 显式设置了 `ItemKind::Text::background` 才画底色
    /// （为将来侧栏"文字背景"开关预留）。背景矩形取自**本次实际排版结果**——
    /// 自由文本跟随自身 transform，绑定文本跟随容器矩形，
    /// 故容器移动 / 缩放 / 换行时背景与文字始终同步，不会各自错位。
    pub(crate) fn draw_text_item(
        &self,
        ui: &mut egui::Ui,
        item: &Item,
        editing_id: Option<ItemId>,
    ) {
        let ItemKind::Text {
            content,
            font_size,
            color,
            container_id,
            background,
            align_h,
            align_v,
            font_family,
            ..
        } = &item.kind
        else {
            return;
        };
        // 编辑期间内容由 overlay 的 TextEdit 接管，此处不画，避免原文字与编辑框重影
        if editing_id == Some(item.id) {
            return;
        }

        // 元素颜色存基色空间，绘制时按当前主题套滤镜（图片不套）。
        let dark = ui.visuals().dark_mode;
        let [tr, tg, tb, ta] = preferz_core::color_space::themed_rgba(*color, dark);
        let text_color = egui::Color32::from_rgba_premultiplied(tr, tg, tb, ta);
        let zoom = self.session.viewport.zoom;
        // 排版参数（字号量化 / 字体族 / 换行宽）统一由 `text_layout_params` 推导，
        // 与边框测量同源（P0）。
        let container_screen_rect = container_id
            .filter(|cid| self.session.scene.get_item(cid).is_some())
            .map(|cid| {
                let container = self
                    .session
                    .scene
                    .get_item(&cid)
                    .expect("filter 已保证存在");
                self.session
                    .viewport
                    .canvas_rect_to_egui(container.bounding_rect())
            });
        let layout_params = text_layout_params(
            *font_size,
            *font_family,
            zoom,
            container_screen_rect.map(|r| r.width()),
        );

        // 统一产出 (字形 galley, 屏幕原点, 顺时针旋转弧度) 列表 + 文字内容包围矩形。
        // 旋转只作用于自由文本；绑定文本随容器轴对齐排版，角度恒 0。
        let (pieces, content_rect, text_angle) = match container_screen_rect {
            // 绑定文本：换行到容器宽度，按对齐枚举定位（plan #1；默认居中 = 历史行为）
            Some(cr) => {
                let pad = 6.0 * zoom;
                let galley = layout_text(ui.ctx(), content, &layout_params, text_color);
                let size = galley.size();
                let dx = match align_h {
                    TextAlignH::Left => pad,
                    TextAlignH::Center => (cr.width() - size.x) * 0.5,
                    TextAlignH::Right => cr.width() - size.x - pad,
                };
                let dy = match align_v {
                    TextAlignV::Top => pad,
                    TextAlignV::Middle => (cr.height() - size.y) * 0.5,
                    TextAlignV::Bottom => cr.height() - size.y - pad,
                };
                let top_left = cr.min + egui::vec2(dx, dy);
                (
                    vec![(galley, top_left, 0.0)],
                    egui::Rect::from_min_size(top_left, size),
                    0.0,
                )
            }
            // 自由文本（或容器已丢失）：按自身 transform 定位（字号已由
            // text_layout_params 乘入 zoom，P2 起字号即全部大小）；对齐枚举不生效
            //（单行无框，恒 top-left）。
            //
            // 旋转（P1）：`local_to_canvas` 的顺序是 flip/scale（绕局部中点）→ 旋转
            // （绕局部原点）→ 平移到 `transform.pos`，所以字形的局部原点 (0,0) 落在
            // `transform.pos`，绕该点顺时针旋转 `rotation` 即与命中/手柄/边框同一变换。
            // Text 的 scale/flip 已由 P2 不变量固定为 (1,1)/false，无镜像角问题。
            None => {
                let origin = self
                    .session
                    .viewport
                    .canvas_to_pos2(CanvasPoint::new(item.transform.pos.x, item.transform.pos.y));
                let angle = item.transform.rotation;
                let galley = layout_text(ui.ctx(), content, &layout_params, text_color);
                let size = galley.size();
                (
                    vec![(galley, origin, angle)],
                    egui::Rect::from_min_size(origin, size),
                    angle,
                )
            }
        };

        if let Some(bg) = background {
            let pad = 4.0 * zoom;
            let [br, bgc, bb, ba] = preferz_core::color_space::themed_rgba(*bg, dark);
            let fill = egui::Color32::from_rgba_unmultiplied(br, bgc, bb, ba);
            let bg_rect = content_rect.expand(pad);
            if text_angle == 0.0 {
                ui.painter()
                    .rect_filled(bg_rect, egui::CornerRadius::same(2), fill);
            } else {
                // 旋转文本的背景：绕文字原点（content_rect.min）旋转四角，与字形同向
                let rot = egui::emath::Rot2::from_angle(text_angle);
                let pivot = content_rect.min;
                let corners = [
                    bg_rect.left_top(),
                    bg_rect.right_top(),
                    bg_rect.right_bottom(),
                    bg_rect.left_bottom(),
                ]
                .iter()
                .map(|p| pivot + rot * (*p - pivot))
                .collect();
                ui.painter().add(egui::Shape::convex_polygon(
                    corners,
                    fill,
                    egui::Stroke::NONE,
                ));
            }
        }
        for (galley, pos, angle) in pieces {
            if angle == 0.0 {
                ui.painter().galley(pos, galley, text_color);
            } else if !galley.is_empty() {
                // TextShape::angle 为顺时针弧度、枢轴 = pos（文字左上角），
                // 与 euclid Rotation2D 在 y 向下坐标系的手性一致（与 core 同向）。
                ui.painter().add(egui::Shape::Text(
                    egui::epaint::TextShape::new(pos, galley, text_color).with_angle(angle),
                ));
            }
        }
    }

    /// 绘制单个 item 的视觉内容（不含选中手柄 / 多选外框 / 裁剪 overlay）。
    /// Edit 与 Present 模式共用的渲染原语，保证两处观感一致。
    pub(crate) fn draw_item_visual(
        &self,
        ui: &mut egui::Ui,
        item: &Item,
        editing_id: Option<ItemId>,
    ) {
        let canvas_bbox = item.bounding_rect();
        let item_screen_rect = self.session.viewport.canvas_rect_to_egui(canvas_bbox);
        let corners = item.canvas_corners();
        let screen_corners = [
            self.session.viewport.canvas_to_pos2(corners[0]),
            self.session.viewport.canvas_to_pos2(corners[1]),
            self.session.viewport.canvas_to_pos2(corners[2]),
            self.session.viewport.canvas_to_pos2(corners[3]),
        ];
        match &item.kind {
            ItemKind::Pixmap {
                texture_id,
                opacity,
                grayscale,
                crop,
                ..
            } => {
                let tex_id = *texture_id;
                let handle = if *grayscale {
                    self.grayscale_texture_cache
                        .get(&tex_id)
                        .or_else(|| self.texture_cache.get(&tex_id))
                } else {
                    self.display_texture_for_pixmap(tex_id)
                };
                if let Some(handle) = handle {
                    let (u_min, u_max, v_min, v_max) = if let Some(c) = crop {
                        let base_w = item.base_size().x.max(1.0);
                        let base_h = item.base_size().y.max(1.0);
                        let cx0 = (c.x / base_w).clamp(0.0, 1.0);
                        let cx1 = ((c.x + c.width) / base_w).clamp(0.0, 1.0);
                        let cy0 = (c.y / base_h).clamp(0.0, 1.0);
                        let cy1 = ((c.y + c.height) / base_h).clamp(0.0, 1.0);
                        (cx0, cx1, cy0, cy1)
                    } else {
                        (0.0, 1.0, 0.0, 1.0)
                    };
                    let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
                    let tint = pixmap_tint(alpha);
                    let [tl, tr, bl, br] = screen_corners;
                    let verts = [
                        ([tl.x, tl.y], [u_min, v_min]),
                        ([tr.x, tr.y], [u_max, v_min]),
                        ([br.x, br.y], [u_max, v_max]),
                        ([bl.x, bl.y], [u_min, v_max]),
                    ];
                    let mut mesh = egui::epaint::Mesh {
                        texture_id: handle.id(),
                        ..Default::default()
                    };
                    for ([px, py], [u, v]) in verts {
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: [px, py].into(),
                            uv: [u, v].into(),
                            color: tint,
                        });
                    }
                    mesh.indices = vec![0, 1, 2, 0, 2, 3];
                    ui.painter().add(egui::epaint::Shape::mesh(mesh));
                } else {
                    ui.painter().rect_filled(
                        item_screen_rect,
                        egui::CornerRadius::same(0),
                        egui::Color32::from_rgb(70, 70, 70),
                    );
                }
            }
            // 文字：可选背景 + 排版绘制，两处渲染路径共用 draw_text_item
            ItemKind::Text { .. } => self.draw_text_item(ui, item, editing_id),
            // 风格器分发（CleanStyler / RoughStyler）在 build_shape_visuals 内按 sloppiness 档位决定。
            ItemKind::Shape { .. } => {
                let to_screen = item_local_to_screen(item, &self.session.viewport);
                // elbow 路由由 Scene 派生（阶段 C 同源；非 elbow 返回空）。
                let route = self.session.scene.elbow_route_local(item);
                let shapes = build_shape_visuals(
                    &item.kind,
                    &route,
                    &to_screen,
                    self.session.viewport.zoom,
                    ui.visuals().dark_mode,
                );
                ui.painter().extend(shapes);
                self.draw_edge_label(ui, item);
            }
            // 墨迹（plan #10）：速度锥形 ribbon 填充轮廓。
            ItemKind::Freedraw { .. } => {
                let to_screen = item_local_to_screen(item, &self.session.viewport);
                let shapes = build_freedraw_visuals(&item.kind, &to_screen, ui.visuals().dark_mode);
                ui.painter().extend(shapes);
            }
            ItemKind::Frame { .. } => {
                let sr = self
                    .session
                    .viewport
                    .canvas_rect_to_egui(item.bounding_rect());
                let border = egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(90, 90, 95));
                ui.painter()
                    .rect_stroke(sr, 0.0, border, egui::StrokeKind::Middle);
            }
            // 图表（plan #8）：矢量逐段绘制（坐标轴 + 柱/折线 + 文字标签）
            ItemKind::Chart { .. } => self.draw_chart_item(ui, item),
        }
    }
    // ─────────────────────────── 渲染 ───────────────────────────
    /// 图表（plan #8）矢量渲染：横向网格 + 数值刻度 + 左/下坐标轴 + 柱或
    /// 折线 + 底部类别标签。几何经 `to_screen` 变换（支持移动/缩放/旋转；
    /// 文字不随 item 旋转——首轮取舍，标签保持水平可读）。支持负值：
    /// 零线随数据范围浮动，柱从零线画到数值处。
    ///
    /// 手绘风（2026-10-15）：`sloppiness != Off` 时网格/轴线走
    /// `rough_line_segments` 双笔抖动、柱体 hachure 斜线填充 + 抖动描边、
    /// 折线走抖动折线（端点钉死，数据点不漂移）；文字标签保持普通渲染。
    fn draw_chart_item(&self, ui: &mut egui::Ui, item: &Item) {
        let ItemKind::Chart {
            chart_type,
            labels,
            values,
            color,
            stroke_width,
            sloppiness,
            seed,
            ..
        } = &item.kind
        else {
            return;
        };
        let n = values.len();
        if n == 0 {
            return;
        }
        let to_screen = item_local_to_screen(item, &self.session.viewport);
        // 屏幕像素 / 局部单位（含 item scale + 视口 zoom），用于线宽与字号。
        let unit =
            to_screen.transform_vector(euclid::Vector2D::<f32, ItemLocalSpace>::new(1.0, 0.0));
        let scale = unit.length().max(1e-4);

        let dark = ui.visuals().dark_mode;
        let axis_col = if dark {
            egui::Color32::from_rgb(0x9a, 0x9a, 0x9a)
        } else {
            egui::Color32::from_rgb(0x33, 0x33, 0x33)
        };
        let grid_col = if dark {
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 28)
        } else {
            egui::Color32::from_rgba_unmultiplied(0, 0, 0, 28)
        };
        let label_col = if dark {
            egui::Color32::from_rgb(0xaa, 0xaa, 0xaa)
        } else {
            egui::Color32::from_rgb(0x44, 0x44, 0x44)
        };
        // 系列色存基色，暗色主题按 Excalidraw 滤镜提亮（与其它元素同源）。
        let [sr, sg, sb, sa] = preferz_core::color_space::themed_rgba(*color, dark);
        let series = egui::Color32::from_rgba_unmultiplied(sr, sg, sb, sa);
        let rough = *sloppiness != Sloppiness::Off;
        let amp = sloppiness.amp_scale();
        // 抖动幅度公式里的 zoom 取 item 局部→屏幕 scale（含 item scale + 视口 zoom）
        let zoom = scale;
        // 图表文字字体跟随手绘档：手绘观感 → 851 手写体（与文字元素 Handwriting
        // 族一致，子集缺字回落思源黑体）；Off → 思源黑体（Excalidraw 同规则）。
        let chart_font = |size: f32| {
            if rough {
                egui::FontId::new(size, egui::FontFamily::Name(HANDWRITING_FONT_FAMILY.into()))
            } else {
                egui::FontId::proportional(size)
            }
        };

        let painter = ui.painter();
        // 局部 → 屏幕点
        let p = |x: f32, y: f32| -> egui::Pos2 {
            let q = to_screen.transform_point(euclid::point2(x, y));
            egui::Pos2::new(q.x, q.y)
        };

        let size = item.base_size();
        // 内边距（局部单位）：左侧留给数值刻度、底部留给类别标签。
        let (ml, mr, mt, mb) = (48.0_f32, 12.0_f32, 12.0_f32, 28.0_f32);
        let plot_x0 = ml;
        let plot_y0 = mt;
        let plot_x1 = (size.x - mr).max(ml + 1.0);
        let plot_y1 = (size.y - mb).max(mt + 1.0);
        let plot_w = plot_x1 - plot_x0;
        let plot_h = plot_y1 - plot_y0;

        let vmax = values.iter().cloned().fold(0.0_f32, f32::max);
        let vmin = values.iter().cloned().fold(0.0_f32, f32::min);
        let (lo, hi) = if (vmax - vmin).abs() < f32::EPSILON {
            (-1.0, 1.0)
        } else {
            (vmin, vmax)
        };
        let y_of = |val: f32| plot_y1 - (val - lo) / (hi - lo) * plot_h;

        // 横向网格线 + 左侧数值刻度（4 等分；网格先画，垫在柱/折线之下）
        let grid_segs: Vec<(egui::Pos2, egui::Pos2)> = (0..=4)
            .map(|k| {
                let t = k as f32 / 4.0;
                let ly = plot_y1 - t * plot_h;
                (p(plot_x0, ly), p(plot_x1, ly))
            })
            .collect();
        if rough {
            painter.extend(rough_line_segments(
                seed ^ 0x6B1D_C0DE,
                &grid_segs,
                scale,
                grid_col,
                amp,
                zoom,
            ));
        } else {
            for (a, b) in &grid_segs {
                painter.line_segment([*a, *b], egui::Stroke::new(scale, grid_col));
            }
        }
        for k in 0..=4 {
            let t = k as f32 / 4.0;
            let val = hi - t * (hi - lo);
            let ly = plot_y1 - t * plot_h;
            let tick = if (val.fract()).abs() < 1e-6 {
                format!("{}", val as i64)
            } else {
                format!("{val:.1}")
            };
            let galley = painter.layout_no_wrap(tick, chart_font(10.0 * scale), label_col);
            let pos = p(plot_x0 - 6.0, ly) - egui::vec2(galley.size().x, galley.size().y * 0.5);
            painter.galley(pos, galley, label_col);
        }

        // 坐标轴（左 + 下）
        let axis_segs = [
            (p(plot_x0, plot_y0), p(plot_x0, plot_y1)),
            (p(plot_x0, plot_y1), p(plot_x1, plot_y1)),
        ];
        if rough {
            painter.extend(rough_line_segments(
                seed ^ 0xA15_15A,
                &axis_segs,
                1.2 * scale,
                axis_col,
                amp,
                zoom,
            ));
        } else {
            for (a, b) in &axis_segs {
                painter.line_segment([*a, *b], egui::Stroke::new(1.2 * scale, axis_col));
            }
        }

        let slot_w = plot_w / n as f32;
        let center_x = |i: usize| plot_x0 + (i as f32 + 0.5) * slot_w;

        // 底部类别标签（居中于各槽；空标签跳过）
        for (i, lb) in labels.iter().take(n).enumerate() {
            if lb.is_empty() {
                continue;
            }
            let galley = painter.layout_no_wrap(lb.clone(), chart_font(11.0 * scale), label_col);
            let pos = p(center_x(i), plot_y1 + 6.0) - egui::vec2(galley.size().x * 0.5, 0.0);
            painter.galley(pos, galley, label_col);
        }

        let zero_y = y_of(0.0);
        match chart_type {
            preferz_core::ChartType::Bar => {
                let bar_w = slot_w * 0.6;
                for (i, val) in values.iter().enumerate() {
                    if *val == 0.0 {
                        continue;
                    }
                    let cx = center_x(i);
                    let yv = y_of(*val);
                    let corners = [
                        p(cx - bar_w * 0.5, zero_y),
                        p(cx + bar_w * 0.5, zero_y),
                        p(cx + bar_w * 0.5, yv),
                        p(cx - bar_w * 0.5, yv),
                    ];
                    if rough {
                        // 手绘柱：hachure 斜线填充 + 4 边抖动描边（端点钉死，角相接）
                        painter.extend(rough_polygon_hachure_fill(
                            seed ^ (0xB4B1_0000 + i as u64),
                            &corners,
                            *stroke_width,
                            series,
                            amp,
                            zoom,
                        ));
                        let outline: Vec<(egui::Pos2, egui::Pos2)> =
                            (0..4).map(|k| (corners[k], corners[(k + 1) % 4])).collect();
                        painter.extend(rough_line_segments(
                            seed ^ (0x0FBA_0000 + i as u64),
                            &outline,
                            *stroke_width * scale,
                            series,
                            amp,
                            zoom,
                        ));
                    } else {
                        painter.add(egui::Shape::convex_polygon(
                            corners.to_vec(),
                            series,
                            egui::Stroke::NONE,
                        ));
                    }
                }
            }
            preferz_core::ChartType::Line => {
                let pts: Vec<egui::Pos2> =
                    (0..n).map(|i| p(center_x(i), y_of(values[i]))).collect();
                if rough {
                    // 手绘折线：相邻数据点两两抖动连线（端点钉死在数据点上）
                    let segs: Vec<(egui::Pos2, egui::Pos2)> =
                        pts.windows(2).map(|w| (w[0], w[1])).collect();
                    painter.extend(rough_line_segments(
                        seed ^ 0x1C_11_1E,
                        &segs,
                        stroke_width * scale,
                        series,
                        amp,
                        zoom,
                    ));
                } else if pts.len() >= 2 {
                    painter.add(egui::Shape::line(
                        pts.clone(),
                        egui::Stroke::new(stroke_width * scale, series),
                    ));
                }
                let r = (stroke_width * scale * 1.5).max(1.5);
                for pt in &pts {
                    painter.circle_filled(*pt, r, series);
                }
            }
        }
    }

    /// 线性对象边标签（plan #17 DP2）：把 mermaid `-->|文本|` / `-- 文本 -->` 生成的
    /// 连线文字画在当前线段中点的屏幕位置，随端点重路由自动跟随。带 `label` 的
    /// Polyline / Elbow 生效（mermaid 边为两点 Elbow 连接器，故中点 = 包围盒中心；
    /// 路由改道后标签仍落在原包围盒中心，属可接受的小偏差）。
    fn draw_edge_label(&self, ui: &egui::Ui, item: &Item) {
        let ItemKind::Shape {
            shape_type, label, ..
        } = &item.kind
        else {
            return;
        };
        if !matches!(shape_type, ShapeType::Polyline | ShapeType::Elbow) {
            return;
        }
        let Some(text) = label else { return };
        if text.is_empty() {
            return;
        }
        let to_screen = item_local_to_screen(item, &self.session.viewport);
        let scale = to_screen
            .transform_vector(euclid::Vector2D::<f32, ItemLocalSpace>::new(1.0, 0.0))
            .length()
            .max(1e-4);
        let center = self
            .session
            .viewport
            .canvas_to_pos2(item.bounding_rect().center());
        let text_col = ui.visuals().text_color();
        let galley = ui.painter().layout_no_wrap(
            text.clone(),
            egui::FontId::proportional(15.0 * scale),
            text_col,
        );
        let pos = center - galley.size() * 0.5;
        ui.painter().galley(pos, galley, text_col);
    }

    pub(crate) fn render_scene(&mut self, ui: &mut egui::Ui) {
        let screen_rect = ui.max_rect();
        // 画布叠加层配色（选中框/手柄/对齐参考线）随明暗主题切换。
        let overlay = theme::overlay_palette(ui.visuals().dark_mode);
        // 链接 badge 矩形表每帧重建（plan #6）：供按下守卫与光标形态使用。
        // 空场景 / 欢迎页提前返回也不留陈值。
        self.link_badge_rects.clear();

        // 空场景：渲染欢迎页（spec §2.3 欢迎页 + 最近文件列表）
        if self.session.scene.items.is_empty() {
            self.render_welcome_page(ui, &screen_rect);
            return;
        }

        // 先测量所有 Text item 的实际尺寸，更新 measured_size（修 B6：边框与渲染一致）。
        // measured_size 为 None（新建/编辑/undo/redo 后）才重新测量，避免每帧重复计算。
        self.update_text_measured_sizes(ui.ctx());

        // 预生成所grayscale=true Pixmap 灰度纹理（避免渲染循环里 &mut self &self.session.scene 冲突
        self.ensure_grayscale_textures(ui.ctx());

        // Z 序渲染（W9）：底层先画，顶层后
        let items: Vec<&Item> = self.session.scene.items_by_z_order();
        let selection_count = self.session.scene.selection.len();
        let editing_id = self.editing_text.as_ref().and_then(|e| e.editing_item_id);
        let crop_item_id = self.crop_mode.as_ref().map(|c| c.item_id);
        for item in items {
            // 视口剔除（修 S9/M11）：用画AABB 转屏幕矩形，不相交则跳过
            let canvas_bbox = item.bounding_rect();
            let item_screen_rect = self.session.viewport.canvas_rect_to_egui(canvas_bbox);
            if !screen_rect.intersects(item_screen_rect) {
                continue;
            }

            let corners = item.canvas_corners();
            let screen_corners = [
                self.session.viewport.canvas_to_pos2(corners[0]),
                self.session.viewport.canvas_to_pos2(corners[1]),
                self.session.viewport.canvas_to_pos2(corners[2]),
                self.session.viewport.canvas_to_pos2(corners[3]),
            ];

            let is_selected = self.session.scene.selection_contains(&item.id);

            match &item.kind {
                ItemKind::Pixmap {
                    texture_id,
                    opacity,
                    grayscale,
                    crop,
                    ..
                } => {
                    let tex_id = *texture_id;
                    let opacity = *opacity;
                    let grayscale = *grayscale;
                    // 灰度选用灰度纹理，否则原纹理
                    let handle_opt = if grayscale {
                        self.grayscale_texture_cache
                            .get(&tex_id)
                            .or_else(|| self.texture_cache.get(&tex_id))
                    } else {
                        self.display_texture_for_pixmap(tex_id)
                    };
                    if let Some(handle) = handle_opt {
                        // UV 计算说明                        // - flip local_to_canvas 的几何翻转实现（canvas_corners flip 后位置交换）                        //   因此 mesh quad screen_corners 即可呈现镜像，UV 不再翻转                        //   否则会与几何翻转抵消，导flip 后图片看起来不变                        // - crop 通过 UV 子矩形采样（item 局部空间，未应flip），
                        //   crop 区域的画布位置由 transform.scale 同步保证边框对齐
                        let (u_min, u_max, v_min, v_max) = if let Some(c) = crop {
                            let base_w = item.base_size().x.max(1.0);
                            let base_h = item.base_size().y.max(1.0);
                            let cx0 = (c.x / base_w).clamp(0.0, 1.0);
                            let cx1 = ((c.x + c.width) / base_w).clamp(0.0, 1.0);
                            let cy0 = (c.y / base_h).clamp(0.0, 1.0);
                            let cy1 = ((c.y + c.height) / base_h).clamp(0.0, 1.0);
                            (cx0, cx1, cy0, cy1)
                        } else {
                            (0.0, 1.0, 0.0, 1.0)
                        };
                        // 透明度：tint_color alpha = opacity（spec §2.2 透明度）
                        let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
                        let tint = pixmap_tint(alpha);
                        // mesh quad 渲染，让图片真正跟着旋转/flip（screen_corners 已包含全部几何变换）
                        // screen_corners 顺序：[TL, TR, BL, BR]，重排为 [TL, TR, BR, BL] 顺时
                        let [tl, tr, bl, br] = screen_corners;
                        let verts = [
                            ([tl.x, tl.y], [u_min, v_min]),
                            ([tr.x, tr.y], [u_max, v_min]),
                            ([br.x, br.y], [u_max, v_max]),
                            ([bl.x, bl.y], [u_min, v_max]),
                        ];
                        let mut mesh = egui::epaint::Mesh {
                            texture_id: handle.id(),
                            ..Default::default()
                        };
                        for ([px, py], [u, v]) in verts {
                            mesh.vertices.push(egui::epaint::Vertex {
                                pos: [px, py].into(),
                                uv: [u, v].into(),
                                color: tint,
                            });
                        }
                        mesh.indices = vec![0, 1, 2, 0, 2, 3];
                        ui.painter().add(egui::epaint::Shape::mesh(mesh));
                    } else {
                        ui.painter().rect_filled(
                            item_screen_rect,
                            egui::CornerRadius::same(0),
                            if is_selected {
                                egui::Color32::from_rgb(80, 80, 40)
                            } else {
                                egui::Color32::from_rgb(70, 70, 70)
                            },
                        );
                    }
                }
                // 文字：可选背景 + 排版绘制，两处渲染路径共用 draw_text_item
                ItemKind::Text { .. } => self.draw_text_item(ui, item, editing_id),
                // Shape：风格器分发同 render_scene，sloppiness 档位决定 Clean 或手绘。
                ItemKind::Shape { .. } => {
                    let to_screen = item_local_to_screen(item, &self.session.viewport);
                    // elbow 路由由 Scene 派生（阶段 C 同源；非 elbow 返回空）。
                    let route = self.session.scene.elbow_route_local(item);
                    let shapes = build_shape_visuals(
                        &item.kind,
                        &route,
                        &to_screen,
                        self.session.viewport.zoom,
                        ui.visuals().dark_mode,
                    );
                    ui.painter().extend(shapes);
                    self.draw_edge_label(ui, item);
                }
                // 墨迹（plan #10）：速度锥形 ribbon 填充轮廓。
                ItemKind::Freedraw { .. } => {
                    let to_screen = item_local_to_screen(item, &self.session.viewport);
                    let shapes =
                        build_freedraw_visuals(&item.kind, &to_screen, ui.visuals().dark_mode);
                    ui.painter().extend(shapes);
                }
                // 图表（plan #8）：矢量逐段绘制（坐标轴 + 柱/折线 + 文字标签）
                ItemKind::Chart { .. } => self.draw_chart_item(ui, item),
                // Frame：虚线边框 + 左上角编号角标 + 名称。不裁剪内容，仅作底框。
                ItemKind::Frame { number, name, .. } => {
                    // 边框矩形（画布 AABB 转屏幕：frame 不旋转，直接用 bounding_rect）。
                    let fc = item.bounding_rect();
                    let sr = self.session.viewport.canvas_rect_to_egui(fc);
                    let border = egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(90, 90, 95));
                    ui.painter()
                        .rect_stroke(sr, 0.0, border, egui::StrokeKind::Middle);
                    // 编号角标（左上角）
                    let label = format!("#{}", number);
                    let galley = ui.painter().layout_no_wrap(
                        label,
                        egui::FontId::proportional(10.0),
                        egui::Color32::WHITE,
                    );
                    let badge_size = galley.size() + egui::vec2(8.0, 4.0);
                    let badge_rect = egui::Rect::from_min_size(sr.min, badge_size);
                    ui.painter().rect_filled(
                        badge_rect,
                        egui::CornerRadius::same(3),
                        egui::Color32::from_rgba_unmultiplied(70, 110, 200, 255),
                    );
                    ui.painter().galley(
                        badge_rect.min + egui::vec2(4.0, 2.0),
                        galley,
                        egui::Color32::WHITE,
                    );
                    // 点击角标 → 进入编号编辑（Phase D：编号冲突自动顺移）。
                    let badge_id = egui::Id::unique(("frame_badge", item.id));
                    if ui
                        .interact(badge_rect, badge_id, egui::Sense::click())
                        .clicked()
                        && self.editing_frame_number != Some(item.id)
                    {
                        self.editing_frame_number = Some(item.id);
                        self.frame_number_buf = number.to_string();
                    }
                    // 名称（角标右侧）
                    if let Some(nm) = name {
                        if !nm.is_empty() {
                            let ng = ui.painter().layout_no_wrap(
                                nm.clone(),
                                egui::FontId::proportional(12.0),
                                egui::Color32::from_rgb(160, 170, 180),
                            );
                            ui.painter().galley(
                                egui::pos2(sr.min.x + badge_size.x + 6.0, sr.min.y + 2.0),
                                ng,
                                egui::Color32::from_rgb(160, 170, 180),
                            );
                        }
                    }
                }
            }

            // 元素超链接 badge（plan #6，Excalidraw 同款）：有链接且未选中时
            // 画在屏幕 AABB 右上角（选中态让位给 ne 缩放手柄），屏幕恒定尺寸，
            // 可点击打开，悬停显示链接内容。文本用内嵌字体自带的 ↗（U+2197，cmap 已核验）。
            if let Some(link) = item.link.as_deref().filter(|_| !is_selected) {
                const BADGE_FONT: f32 = 10.0;
                let galley = ui.painter().layout_no_wrap(
                    "\u{2197}".to_string(),
                    egui::FontId::proportional(BADGE_FONT),
                    egui::Color32::WHITE,
                );
                let badge_size = galley.size() + egui::vec2(8.0, 4.0);
                let badge_rect = egui::Rect::from_min_size(
                    egui::pos2(
                        item_screen_rect.right() - badge_size.x - 2.0,
                        item_screen_rect.top() + 2.0,
                    ),
                    badge_size,
                );
                ui.painter().rect_filled(
                    badge_rect,
                    egui::CornerRadius::same(3),
                    egui::Color32::from_rgba_unmultiplied(70, 110, 200, 230),
                );
                ui.painter().galley(
                    badge_rect.min + egui::vec2(4.0, 2.0),
                    galley,
                    egui::Color32::WHITE,
                );
                self.link_badge_rects.push((item.id, badge_rect));
                // 点击 badge → 登记待打开（ui() 输入段统一执行，press 已被守卫让开拖拽）
                // 悬停 → tooltip 显示链接内容（URL / 本地路径）
                let badge_id = egui::Id::unique(("link_badge", item.id));
                let badge_resp = ui
                    .interact(badge_rect, badge_id, egui::Sense::click())
                    .on_hover_text(link);
                if badge_resp.clicked() {
                    self.pending_link_open = Some(item.id);
                }
            }

            // 选中+ 手柄：单选时画单独手柄；多选时画统一外框（循环后            // 裁剪模式下手柄隐藏（避免与裁剪框冲突
            if is_selected && selection_count == 1 && crop_item_id != Some(item.id) {
                let route = self.session.scene.elbow_route_local(item);
                self.transform_handles.render(
                    item,
                    &route,
                    ui.painter(),
                    &self.session.viewport,
                    overlay,
                );
            }
        }

        // 多选统一群组框（spec L241；2026-12-31 起带 4 角缩放手柄 + 旋转手柄，
        // 框恒轴对齐 AABB；选区含 Frame 时无旋转手柄——Frame 不参与旋转）。
        // 布局/命中/光标共用 `group_handle_layout` / `group_handle_hit_test`。
        if selection_count > 1 {
            if let Some(bbox) = self.session.scene.selection_bounding_rect() {
                let screen_bbox = self.session.viewport.canvas_rect_to_egui(bbox);
                let layout = group_handle_layout(screen_bbox);
                let stroke = egui::Stroke::new(1.5_f32, overlay.selection);
                ui.painter()
                    .rect_stroke(screen_bbox, 0.0, stroke, egui::StrokeKind::Middle);
                let handle_size = TransformHandles::handle_size();
                let fill = overlay.selection;
                for p in layout.corners {
                    let r = egui::Rect::from_center_size(p, egui::Vec2::splat(handle_size));
                    ui.painter()
                        .rect_filled(r, egui::CornerRadius::same(1), fill);
                }
                let selected: Vec<Item> = self
                    .session
                    .scene
                    .selection
                    .iter()
                    .filter_map(|id| self.session.scene.get_item(id).cloned())
                    .collect();
                if group_can_rotate(&selected) {
                    let top_mid = egui::pos2(
                        (layout.corners[0].x + layout.corners[1].x) * 0.5,
                        layout.corners[0].y,
                    );
                    ui.painter().line_segment([top_mid, layout.rotate], stroke);
                    ui.painter()
                        .circle_filled(layout.rotate, handle_size / 2.0, fill);
                }
            }
        }

        // E7 拖拽对齐参考线：移动/缩放时与其它项对齐，画 1px 冷灰虚线提示。
        // 只在拖拽预览期间显示（Esc 等直接清 drag 的路径也不会残留）。
        if !self.align_guides.is_empty()
            && matches!(
                self.drag,
                DragState::MoveItems { .. } | DragState::HandleTransform { .. }
            )
        {
            let stroke = egui::Stroke::new(1.0_f32, overlay.align_guide);
            for g in &self.align_guides {
                let (a, b) = match g.axis {
                    preferz_core::align::GuideAxis::Vertical => (
                        CanvasPoint::new(g.pos, g.start),
                        CanvasPoint::new(g.pos, g.end),
                    ),
                    preferz_core::align::GuideAxis::Horizontal => (
                        CanvasPoint::new(g.start, g.pos),
                        CanvasPoint::new(g.end, g.pos),
                    ),
                };
                let pa = self.session.viewport.canvas_to_pos2(a);
                let pb = self.session.viewport.canvas_to_pos2(b);
                ui.painter()
                    .extend(egui::Shape::dashed_line(&[pa, pb], stroke, 4.0, 3.0));
            }
        }

        // 端点吸附高亮（plan #5）：拖动线端点靠近某形状轮廓时，高亮该形状轮廓。
        // 仅在拖拽预览期间由 update_drag / update_drag_preview 设置，end_drag 时清空。
        if let Some(bid) = self.snap_highlight {
            if let Some(item) = self.session.scene.get_item(&bid) {
                let segs = snap::outline_segments(item);
                let stroke = egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(255, 170, 40));
                for (a, b) in segs {
                    let sa = self.session.viewport.canvas_to_pos2(a);
                    let sb = self.session.viewport.canvas_to_pos2(b);
                    ui.painter().line_segment([sa, sb], stroke);
                }
            }
        }

        // 裁剪模式 overlay（spec §2.2 裁剪
        self.render_crop_overlay(ui);
    }

    /// 懒生成所grayscale=true Pixmap 灰度纹理（spec §2.2 灰度）    /// 使用 ITU-R BT.601 亮度系数：Y = 0.299R + 0.587G + 0.114B（不引入 palette crate）
    pub(crate) fn ensure_grayscale_textures(&mut self, ctx: &egui::Context) {
        // 收集需要生成的 (texture_id, 原图尺寸) 列表（尺寸以像素缓冲缓存为准）
        let mut to_generate: Vec<(u64, (u32, u32))> = Vec::new();
        for item in &self.session.scene.items {
            if let ItemKind::Pixmap {
                texture_id,
                grayscale,
                ..
            } = &item.kind
            {
                if *grayscale && !self.grayscale_texture_cache.contains_key(texture_id) {
                    if let Some(dims) = self.rgba_size_cache.get(texture_id).copied() {
                        to_generate.push((*texture_id, dims));
                    }
                }
            }
        }
        for (tex_id, (w, h)) in to_generate {
            // 先克隆 Arc（零拷贝）再只读借用降采样到预览尺寸，避免克隆全尺寸 Vec 再算灰度
            let Some(rgba) = self.rgba_pixel_cache.get(&tex_id).cloned() else {
                continue;
            };
            let (nw, nh, gray) =
                super::grayscale_preview_rgba(rgba.as_slice(), w, h, MAX_DISPLAY_TEXTURE_DIM);
            let ci = egui::ColorImage::from_rgba_unmultiplied([nw as usize, nh as usize], &gray);
            let handle = ctx.load_texture(format!("img_gray_{}", tex_id), ci, Default::default());
            self.grayscale_texture_cache.insert(tex_id, handle);
        }
    }

    /// 懒重建缺失的 Pixmap 纹理（修 .issues #1 灰方块）。
    ///
    /// 删除 Pixmap 时只驱逐 GPU 纹理句柄、保留 RGBA 像素缓存（见 `delete_selected`）：
    /// undo 恢复 item 后此处按缓存重新上传纹理；共享同一 texture_id 的副本/原件
    /// 也不会因为一次删除而集体变灰。每帧调用，缺纹理的场景通常为空，开销可忽略。
    pub(crate) fn ensure_pixmap_textures(&mut self, ctx: &egui::Context) {
        let missing: Vec<u64> = self
            .session
            .scene
            .items
            .iter()
            .filter_map(|it| match &it.kind {
                ItemKind::Pixmap { texture_id, .. } => Some(*texture_id),
                _ => None,
            })
            .filter(|tid| !self.texture_cache.contains_key(tid))
            .collect();
        for tid in missing {
            let Some(rgba) = self.rgba_pixel_cache.get(&tid).cloned() else {
                continue;
            };
            let Some((w, h)) = self.rgba_size_cache.get(&tid).copied() else {
                continue;
            };
            let handle = display_texture_handle(
                ctx,
                format!("img_{}", tid),
                &rgba,
                w,
                h,
                MAX_DISPLAY_TEXTURE_DIM,
            );
            self.texture_cache.insert(tid, handle);
        }
    }

    /// 渲染裁剪模式 overlay：在裁剪 item 上画可拖拽的裁剪矩形 + 4 角手+ 遮罩
    pub(crate) fn render_crop_overlay(&mut self, ui: &mut egui::Ui) {
        let crop_state = match self.crop_mode.as_ref() {
            Some(c) => c.clone(),
            None => return,
        };
        let item_id = crop_state.item_id;
        let item = match self.session.scene.get_item(&item_id) {
            Some(i) => i.clone(),
            None => {
                self.crop_mode = None;
                return;
            }
        };
        // Pixmap 支持裁剪
        let (texture_id, original_size) = match &item.kind {
            ItemKind::Pixmap {
                texture_id,
                original_size,
                ..
            } => (*texture_id, *original_size),
            _ => {
                self.crop_mode = None;
                return;
            }
        };
        let _ = (texture_id, original_size);

        // item 与 crop 的 4 角（屏幕空间，环形顺序 TL -> TR -> BR -> BL）。
        // 两者都完整走 item 的 local_to_canvas（含 flip/scale/rotate），因此旋转下
        // 裁剪框会跟随图片一起旋转。不能用画布 AABB 做线性插值定位——AABB 在旋转下
        // 会膨胀且不含旋转，裁剪框与图片会错位。
        let item_quad = item
            .canvas_corners_ring()
            .map(|p| self.session.viewport.canvas_to_pos2(p));
        let crop_quad = match item.crop_corners(crop_state.rect) {
            Some(q) => q.map(|p| self.session.viewport.canvas_to_pos2(p)),
            None => return,
        };

        // 遮罩（修旋转图闪烁黑影）：
        // 旧实现把「图片边→裁剪边」拆成 4 条梯形，每条边随裁剪框拖动而重排；
        // 旋转下这些对角线经 egui 抗锯齿后缝隙逐帧变化 → 影像周围闪黑。
        // 改为：① 单个凸多边形把整张图片压暗，外缘 = item_quad（拖拽时图片不动，
        //   遮罩外缘稳定不闪）；② 再把裁剪框内的图片以原始亮度重绘到 crop_quad 之上。
        // 裁剪框描边压住内部接缝，重绘的亮图与底层像素一致（同纹理同 UV），不引入新闪烁。
        let mask_color = egui::Color32::from_rgba_premultiplied(0, 0, 0, 120);
        ui.painter().add(egui::Shape::convex_polygon(
            item_quad.to_vec(),
            mask_color,
            egui::Stroke::NONE,
        ));

        // 裁剪框内图片以原始亮度重绘（需纹理句柄；缺失时退化为仅压暗整图）。
        let tex_handle = match &item.kind {
            ItemKind::Pixmap {
                texture_id,
                grayscale,
                ..
            } => {
                let tid = *texture_id;
                if *grayscale {
                    self.grayscale_texture_cache
                        .get(&tid)
                        .or_else(|| self.texture_cache.get(&tid))
                } else {
                    self.texture_cache.get(&tid)
                }
            }
            _ => None,
        };
        if let Some(handle) = tex_handle {
            // UV 必须与 crop_corners 的归一化基准（current_crop）一致，
            // 而非 base_size——否则已在裁剪过的图片会二次偏移。
            let base = item
                .current_crop()
                .unwrap_or(CropRect::new(0.0, 0.0, 1.0, 1.0));
            let r = crop_state.rect;
            let (u0, u1, v0, v1) = (
                ((r.x - base.x) / base.width).clamp(0.0, 1.0),
                ((r.x + r.width - base.x) / base.width).clamp(0.0, 1.0),
                ((r.y - base.y) / base.height).clamp(0.0, 1.0),
                ((r.y + r.height - base.y) / base.height).clamp(0.0, 1.0),
            );
            let opacity = match &item.kind {
                ItemKind::Pixmap { opacity, .. } => *opacity,
                _ => 1.0,
            };
            let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
            let tint = pixmap_tint(alpha);
            let [tl, tr, br, bl] = crop_quad;
            let verts = [
                ([tl.x, tl.y], [u0, v0]),
                ([tr.x, tr.y], [u1, v0]),
                ([br.x, br.y], [u1, v1]),
                ([bl.x, bl.y], [u0, v1]),
            ];
            let mut mesh = egui::epaint::Mesh {
                texture_id: handle.id(),
                ..Default::default()
            };
            for ([px, py], [u, v]) in verts {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: [px, py].into(),
                    uv: [u, v].into(),
                    color: tint,
                });
            }
            mesh.indices = vec![0, 1, 2, 0, 2, 3];
            ui.painter().add(egui::epaint::Shape::mesh(mesh));
        }
        // 裁剪框：旋转四边形，用闭合折线描边而非轴对齐矩形
        let stroke = egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(100, 200, 255));
        ui.painter()
            .add(egui::Shape::closed_line(crop_quad.to_vec(), stroke));
        // 4 角手柄（落在旋转后的裁剪框角点上）
        let handle_size = TransformHandles::handle_size();
        let fill = egui::Color32::from_rgb(100, 200, 255);
        for p in crop_quad {
            let r = egui::Rect::from_center_size(p, egui::Vec2::splat(handle_size));
            ui.painter()
                .rect_filled(r, egui::CornerRadius::same(1), fill);
        }

        // 提示文字：挂在 item 屏幕包围盒左上角上方
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        for p in item_quad {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
        }
        ui.painter().text(
            egui::pos2(min_x, min_y) + egui::vec2(0.0, -18.0),
            egui::Align2::LEFT_BOTTOM,
            "裁剪模式：拖拽角点调整 · Enter 应用 · Esc 取消",
            egui::FontId::proportional(12.0),
            egui::Color32::from_rgb(100, 200, 255),
        );
    }
}

#[cfg(test)]
mod chart_render_tests {
    use super::*;

    #[test]
    fn chart_series_color_unchanged_in_light_theme() {
        let c = [0x19, 0x71, 0xc2, 255];
        assert_eq!(preferz_core::color_space::themed_rgba(c, false), c);
    }

    #[test]
    fn chart_series_black_lifts_in_dark_theme() {
        let [r, g, b, a] = preferz_core::color_space::themed_rgba([0, 0, 0, 255], true);
        assert!(
            r > 200 && g > 200 && b > 200,
            "暗色下纯黑系列应被滤镜提亮: {r},{g},{b}"
        );
        assert_eq!(a, 255);
    }

    #[test]
    fn quantized_font_size_snaps_to_lattice_within_half_percent() {
        assert_eq!(quantized_font_size(16.0), 16.0);
        for size in [7.0f32, 14.0, 20.0, 42.0, 120.0] {
            let q = quantized_font_size(size);
            assert!((q / size - 1.0).abs() <= 0.005 + 1e-4, "{size} → {q}");
        }
    }

    #[test]
    fn quantized_font_size_reuses_size_across_zoom_frames() {
        // 滚轮平滑缩放相邻帧约 0.2%：40 帧内应只有少数几个不同字号
        let mut sizes = std::collections::BTreeSet::new();
        let mut zoom = 1.0f32;
        for _ in 0..40 {
            zoom *= 1.002;
            sizes.insert(quantized_font_size(20.0 * zoom).to_bits());
        }
        assert!(sizes.len() <= 12, "不同字号 {} 过多", sizes.len());
    }
}

#[cfg(test)]
mod text_render_tests {
    use super::*;

    fn ctx_with_fonts() -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::app_font_definitions());
        ctx
    }

    fn raw_input() -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        }
    }

    fn test_app() -> PReferZApp {
        let mut app = PReferZApp::new();
        app.session
            .viewport
            .set_screen_rect_egui(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            ));
        app
    }

    /// 跑一帧 `draw_text_item`，收集输出里的文字 Shape（TextShape 携带角度）。
    fn draw_and_collect(
        app: &PReferZApp,
        item: &Item,
        ctx: &egui::Context,
    ) -> Vec<egui::epaint::TextShape> {
        let mut out = ctx.run_ui(raw_input(), |ui| {
            app.draw_text_item(ui, item, None);
        });
        // 无渲染器：字体图集等纹理增量无法上 GPU，显式清掉避免 Drop panic
        out.textures_delta.clear();
        out.shapes
            .into_iter()
            .filter_map(|cs| match cs.shape {
                egui::Shape::Text(t) => Some(t),
                _ => None,
            })
            .collect()
    }

    /// P1 回归：自由文本按 `transform.rotation` 旋转绘制，枢轴为局部原点
    /// （`transform.pos`）。同时验证旋转方向/枢轴与 core `local_to_canvas`
    /// 完全一致：文字框右上角经 TextShape 旋转后应落在 item 的同一局部角点上。
    #[test]
    fn free_text_renders_with_rotation_matching_core_geometry() {
        let ctx = ctx_with_fonts();
        let app = test_app();
        let mut item = Item::new_text(
            "Rotated 文字".to_string(),
            120.0,
            80.0,
            24.0,
            [20, 20, 20, 255],
        );
        let angle = 0.6_f32;
        item.transform.rotation = angle;

        let texts = draw_and_collect(&app, &item, &ctx);
        assert_eq!(texts.len(), 1, "应产出恰好一个文字 Shape");
        let t = &texts[0];
        assert!(
            (t.angle - angle).abs() < 1e-5,
            "TextShape 角度应等于 transform.rotation: {} vs {angle}",
            t.angle
        );
        let expected_origin = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(item.transform.pos.x, item.transform.pos.y));
        assert!(
            (t.pos - expected_origin).length() < 0.01,
            "字形原点应是局部原点 (0,0) 的屏幕位置: {:?} vs {:?}",
            t.pos,
            expected_origin
        );

        // 手性/枢轴校验：屏幕旋转后的右上角 == core 局部 (w,0) 的屏幕位置
        let w = t.galley.size().x;
        let rot = egui::emath::Rot2::from_angle(t.angle);
        let glyph_tr = t.pos + rot * egui::vec2(w, 0.0);
        let core_tr = app
            .session
            .viewport
            .canvas_to_pos2(item.local_point_to_canvas((w, 0.0)));
        assert!(
            (glyph_tr - core_tr).length() < 0.5,
            "旋转后的字形右上角应与 core local_to_canvas 一致: {glyph_tr:?} vs {core_tr:?}"
        );
    }

    /// 未旋转自由文本保持 0 角度（与历史轴对齐绘制一致）。
    #[test]
    fn unrotated_free_text_renders_with_zero_angle() {
        let ctx = ctx_with_fonts();
        let app = test_app();
        let item = Item::new_text("Plain".to_string(), 120.0, 80.0, 24.0, [20, 20, 20, 255]);
        let texts = draw_and_collect(&app, &item, &ctx);
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0].angle, 0.0);
    }

    /// 绑定文字忽略自身 rotation：按容器轴对齐排版，角度恒 0。
    #[test]
    fn bound_text_ignores_own_rotation() {
        let ctx = ctx_with_fonts();
        let mut app = test_app();
        let container = Item::new_shape(
            ShapeType::Rectangle,
            (200.0, 100.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let cid = container.id;
        app.session.scene.add_item(container);
        let mut text = Item::new_text_in(
            "bound text".to_string(),
            100.0,
            50.0,
            18.0,
            [20, 20, 20, 255],
            cid,
        );
        text.transform.rotation = 0.6;

        let texts = draw_and_collect(&app, &text, &ctx);
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0].angle, 0.0, "绑定文字不随自身 rotation 旋转");
    }
}
