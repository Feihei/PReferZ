//! export_dialog — 导出选区对话框（plan：Excalidraw 同款 `Ctrl+Shift+E`）。
//!
//! 流程：快捷键捕获选区 id → 弹窗实时预览（临时视口 + 复用 `draw_item_visual`）
//! → 透明背景开关 → 导出 PNG（离屏栅格化，后台线程）/ SVG（矢量生成，同步）/
//! 复制到剪贴板（光栅化后 UI 线程写 arboard）。无选中时快捷键只弹提示不弹窗。

use super::*;
use preferz_core::rpc::{ExportKind, ExportReply, ExportRequest};
use preferz_core::spaces::{ScreenPoint, ScreenRect};
use std::path::PathBuf;

/// 合成图导出倍率选项（输出像素 = 画布尺寸 × 倍率；默认 2x，对齐 Excalidraw 选区导出）。
const EXPORT_SCALES: [f32; 4] = [1.0, 1.5, 2.0, 3.0];
/// 默认导出倍率。
const DEFAULT_EXPORT_SCALE: f32 = 2.0;
/// 预览区最大尺寸（屏幕像素）。
const PREVIEW_MAX_W: f32 = 480.0;
const PREVIEW_MAX_H: f32 = 320.0;
/// 预览棋盘格底纹的格子边长（屏幕像素）。
const CHECKER_CELL: f32 = 8.0;

/// 后台光栅化 → 剪贴板位图（UI 线程收货后写 arboard，见 poll_background）。
pub(crate) struct ClipboardImageOutcome {
    pub(crate) result: Result<(Vec<u8>, u32, u32), String>,
}

/// 导出选区对话框状态。
pub(crate) struct ExportDialogState {
    /// 对话框是否打开。
    pub(crate) open: bool,
    /// 背景透明（默认关 = 不透明画布底色）。
    pub(crate) transparent: bool,
    /// 导出倍率（1 / 1.5 / 2 / 3，默认 2；会话内记忆）。
    pub(crate) scale: f32,
    /// 打开对话框时捕获的选中项 id（渲染/导出按这些 id 过滤，之后改选不影响）。
    pub(crate) item_ids: Vec<ItemId>,
    /// 预览区透明底纹（懒生成）。
    checker: Option<egui::TextureHandle>,
}

impl Default for ExportDialogState {
    fn default() -> Self {
        Self {
            open: false,
            transparent: false,
            scale: DEFAULT_EXPORT_SCALE,
            item_ids: Vec::new(),
            checker: None,
        }
    }
}

impl ExportDialogState {
    /// 打开对话框并快照导出项：有选中按选区（含绑定文本双向联动），
    /// 无选中 = 整张画布全部元素（与旧 PNG/JPG (All) 语义一致）。
    pub(crate) fn open_with(&mut self, scene: &Scene) {
        self.item_ids = if scene.selection.is_empty() {
            scene.items.iter().map(|it| it.id).collect()
        } else {
            expanded_export_ids(scene)
        };
        self.open = true;
    }
}

/// 目录导出的图片范围。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExportScope {
    /// 全部 Pixmap。
    All,
    /// 仅选中的 Pixmap（选区里没有 Pixmap 时提示无选中图片）。
    Selection,
    /// 当前视口可见区域内的 Pixmap（包围盒与可见画布矩形相交，允许部分可见）。
    View,
}

/// 「导出图片到目录…」小窗状态：先选范围与格式（PNG/JPG/WebP/原格式）再选目录。
pub(crate) struct ExportImagesDialogState {
    pub(crate) scope: ExportScope,
    pub(crate) format: DirExportFormat,
}

/// 选区 → 导出集合：容器与绑定文本**双向联动**（同 delete/duplicate 的
/// `texts_bound_to` 语义）。绑定文本不进 `scene.selection`（它随容器联动，
/// 见 drag.rs 框选注释），直接快照 selection 会把图形上的文字漏在导出外。
///
/// - 正向：选中的封闭形状 → 带上其绑定文本（修「导出图形时绑定文字不可见」）；
/// - 反向：选中的绑定文本 → 带上其容器（Excalidraw 语义：标签随元素导出）。
pub(crate) fn expanded_export_ids(scene: &Scene) -> Vec<ItemId> {
    let base: Vec<ItemId> = scene.selection.iter().copied().collect();
    scene.expand_export_ids(&base)
}

impl PReferZApp {
    /// 打开导出选区对话框（快捷键入口；调用方已保证选区非空）。
    pub(crate) fn open_export_selection_dialog(&mut self) {
        self.export_dialog.open_with(&self.session.scene);
    }

    /// 当前仍存在的待导出项（Z 序，底层在前）。
    fn export_selection_items(&self) -> Vec<Item> {
        self.session
            .scene
            .items_by_z_order()
            .into_iter()
            .filter(|it| self.export_dialog.item_ids.contains(&it.id))
            .cloned()
            .collect()
    }

    /// 选区画布包围盒（含边距；与 MCP `export` 共用 `preferz_core::scene::export_region`）。
    fn selection_region_for(items: &[Item]) -> Option<CanvasRect> {
        preferz_core::scene::export_region(items)
    }

    /// 渲染导出选区对话框（每帧调用）。
    pub(crate) fn render_export_selection_dialog(&mut self, ctx: &egui::Context) {
        if !self.export_dialog.open {
            return;
        }
        let items = self.export_selection_items();
        if items.is_empty() {
            self.export_dialog.open = false;
            return;
        }
        let Some(region) = Self::selection_region_for(&items) else {
            self.export_dialog.open = false;
            return;
        };

        let lang = self.lang;
        let transparent = self.export_dialog.transparent;
        let scale = self.export_dialog.scale;
        let mut open = self.export_dialog.open;
        egui::Window::new(t(lang, T::ExportSelectionDialog))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                // ── 预览区 ──
                let fit = (PREVIEW_MAX_W / region.width())
                    .min(PREVIEW_MAX_H / region.height())
                    .clamp(0.01, 8.0);
                let size = egui::vec2(region.width() * fit, region.height() * fit);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                if transparent {
                    self.draw_checkerboard(ui, rect);
                } else {
                    // 导出跟随当前主题：不透明底用当前主题画布底色（与元素滤镜同源）。
                    let [r, g, b] = self.theme.canvas_bg(ctx);
                    ui.painter()
                        .rect_filled(rect, 0.0, egui::Color32::from_rgb(r, g, b));
                }
                self.draw_preview_items(ctx, ui, rect, &items, region, fit);

                // ── 尺寸信息 ──
                let w = region.width().max(1.0).floor() as i64;
                let h = region.height().max(1.0).floor() as i64;
                ui.label(fill(
                    t(lang, T::ExportSizeLabel),
                    &[
                        w.to_string(),
                        h.to_string(),
                        ((w as f32 * scale) as i64).to_string(),
                        ((h as f32 * scale) as i64).to_string(),
                    ],
                ));

                // 选项统一用 selectable_label 按钮样式（与属性栏/设置/目录导出
                // 弹窗的选项一致）
                ui.horizontal(|ui| {
                    ui.label(t(lang, T::ExportScaleLabel));
                    for s in EXPORT_SCALES {
                        if ui
                            .selectable_label((scale - s).abs() < f32::EPSILON, format!("{s}×"))
                            .clicked()
                        {
                            self.export_dialog.scale = s;
                        }
                    }
                });
                if ui
                    .selectable_label(transparent, t(lang, T::ExportTransparentBg))
                    .clicked()
                {
                    self.export_dialog.transparent = !transparent;
                }

                // ── 操作按钮：PNG / JPG / WebP(无损) / SVG / 复制到剪贴板 ──
                ui.horizontal(|ui| {
                    if ui.button(t(lang, T::ExportToPng)).clicked() {
                        self.pick_and_export_selection(ctx, ExportFormat::Png);
                    }
                    // JPEG 不支持 alpha：透明底勾选时不可用（需先取消透明底）
                    if ui
                        .add_enabled(!transparent, egui::Button::new(t(lang, T::ExportToJpg)))
                        .clicked()
                    {
                        self.pick_and_export_selection(ctx, ExportFormat::Jpeg);
                    }
                    if ui.button(t(lang, T::ExportToWebP)).clicked() {
                        self.pick_and_export_selection(ctx, ExportFormat::WebP);
                    }
                    if ui.button(t(lang, T::ExportToSvg)).clicked() {
                        let picked = rfd::FileDialog::new()
                            .add_filter("SVG", &["svg"])
                            .set_file_name("selection.svg")
                            .save_file();
                        if let Some(mut path) = picked {
                            path.set_extension("svg");
                            self.export_selection_svg(ctx, path);
                        }
                    }
                    if ui.button(t(lang, T::ExportCopyToClipboard)).clicked() {
                        self.start_selection_raster_export(ctx, None, ExportFormat::Png);
                    }
                });
            });
        self.export_dialog.open = open;
    }

    /// 预览绘制：临时视口把选区映射到预览矩形，复用 `draw_item_visual`。
    fn draw_preview_items(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        items: &[Item],
        region: CanvasRect,
        fit: f32,
    ) {
        self.ensure_pixmap_textures(ctx);
        self.ensure_grayscale_textures(ctx);

        let mut vp = ViewportState::default();
        vp.zoom = fit;
        vp.pan = region.center().to_vector();
        vp.set_screen_rect(ScreenRect::new(
            ScreenPoint::new(rect.min.x, rect.min.y),
            euclid::Size2D::new(rect.width(), rect.height()),
        ));
        let old = std::mem::replace(&mut self.session.viewport, vp);
        let mut child = ui.new_child(egui::UiBuilder {
            max_rect: Some(rect),
            ..egui::UiBuilder::default()
        });
        child.set_clip_rect(rect);
        for item in items {
            self.draw_item_visual(&mut child, item, None);
        }
        self.session.viewport = old;
    }

    /// 透明底纹：8px 白/浅灰棋盘格（纹理懒生成，mesh 平铺）。
    fn draw_checkerboard(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let tex = self.export_dialog.checker.get_or_insert_with(|| {
            let cell = CHECKER_CELL as usize;
            let side = cell * 2;
            let mut px = Vec::with_capacity(side * side * 4);
            for y in 0..side {
                for x in 0..side {
                    let v = if ((x / cell) + (y / cell)).is_multiple_of(2) {
                        255
                    } else {
                        204
                    };
                    px.extend([v, v, v, 255]);
                }
            }
            let img = egui::ColorImage::from_rgba_unmultiplied([side, side], &px);
            ui.ctx()
                .load_texture("export_checker", img, egui::TextureOptions::default())
        });
        // 每格一个 quad（2×2 格纹理平铺）
        let cols = (rect.width() / (CHECKER_CELL * 2.0)).ceil().max(1.0) as i32;
        let rows = (rect.height() / (CHECKER_CELL * 2.0)).ceil().max(1.0) as i32;
        let mut mesh = egui::epaint::Mesh {
            texture_id: tex.id(),
            ..Default::default()
        };
        for iy in 0..rows {
            for ix in 0..cols {
                let x0 = rect.min.x + ix as f32 * CHECKER_CELL * 2.0;
                let y0 = rect.min.y + iy as f32 * CHECKER_CELL * 2.0;
                let x1 = (x0 + CHECKER_CELL * 2.0).min(rect.max.x);
                let y1 = (y0 + CHECKER_CELL * 2.0).min(rect.max.y);
                if x1 <= x0 || y1 <= y0 {
                    continue;
                }
                let uv0 = egui::pos2(0.0, 0.0);
                let uv1 = egui::pos2(1.0, 1.0);
                let white = egui::Color32::WHITE;
                let i = mesh.vertices.len() as u32;
                mesh.vertices.extend([
                    egui::epaint::Vertex {
                        pos: egui::pos2(x0, y0),
                        uv: uv0,
                        color: white,
                    },
                    egui::epaint::Vertex {
                        pos: egui::pos2(x1, y0),
                        uv: egui::pos2(uv1.x, uv0.y),
                        color: white,
                    },
                    egui::epaint::Vertex {
                        pos: egui::pos2(x1, y1),
                        uv: uv1,
                        color: white,
                    },
                    egui::epaint::Vertex {
                        pos: egui::pos2(x0, y1),
                        uv: egui::pos2(uv0.x, uv1.y),
                        color: white,
                    },
                ]);
                mesh.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
            }
        }
        ui.painter().add(egui::Shape::mesh(mesh));
    }

    /// 弹保存对话框并按所选光栅格式导出选区/整页合成图。
    fn pick_and_export_selection(&mut self, ctx: &egui::Context, format: ExportFormat) {
        let ext = format.extension();
        let picked = rfd::FileDialog::new()
            .add_filter(format.display_name(), &[ext])
            .set_file_name(format!("selection.{ext}"))
            .save_file();
        if let Some(mut path) = picked {
            if !super::file_io::has_extension(&path, ext) {
                path.set_extension(ext);
            }
            self.start_selection_raster_export(ctx, Some(path), format);
        }
    }

    /// 离屏收集 + tessellate + 后台光栅化。
    ///
    /// `Some(path)` → 按 `format` 编码写文件（复用 ExportOutcome 通道）；
    /// `None` → 光栅结果送回 UI 线程写系统剪贴板（`clipboard_rx`，剪贴板只有
    /// 原始 RGBA 位图，无容器格式）。
    fn start_selection_raster_export(
        &mut self,
        ctx: &egui::Context,
        target: Option<PathBuf>,
        format: ExportFormat,
    ) {
        let items = self.export_selection_items();
        let Some(region) = Self::selection_region_for(&items) else {
            return;
        };
        let ids = self.export_dialog.item_ids.clone();
        let scale = self.export_dialog.scale;
        let transparent = self.export_dialog.transparent;
        let (prims, textures, out_w, out_h, export_bg) =
            self.prepare_selection_raster(ctx, &ids, region, scale, transparent);
        let lang = self.lang;

        match target {
            Some(path) => {
                let (tx, rx) = mpsc::channel();
                self.bg_ops.export_rx = Some(rx);
                self.bg_ops.pending += 1;
                self.bg_ops.msg = Some(format!(
                    "{}: {}",
                    t(lang, T::FlashExportProgress),
                    path.display()
                ));
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let result = rasterize_primitives(&prims, &textures, out_w, out_h, export_bg)
                        .and_then(|rgba| {
                            encode_rgba_to_bytes(&rgba, out_w as u32, out_h as u32, format)
                        })
                        .and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| e.to_string()))
                        .map(|_| String::new());
                    let _ = tx.send(ExportOutcome { path, result });
                    ctx2.request_repaint();
                });
            }
            None => {
                let (tx, rx) = mpsc::channel();
                self.bg_ops.clipboard_rx = Some(rx);
                self.bg_ops.pending += 1;
                self.bg_ops.msg = Some(t(lang, T::FlashProcessing).to_string());
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let result = rasterize_primitives(&prims, &textures, out_w, out_h, export_bg)
                        .map(|rgba| (rgba, out_w as u32, out_h as u32));
                    let _ = tx.send(ClipboardImageOutcome { result });
                    ctx2.request_repaint();
                });
            }
        }
    }

    /// 选区光栅化输入：离屏收集 + 字体图集 + tessellate。返回
    /// `(primitives, textures, out_w, out_h, background)`；`transparent = false`
    /// 时背景取当前主题画布底色。GUI 对话框导出与 MCP `export` 共用。
    fn prepare_selection_raster(
        &mut self,
        ctx: &egui::Context,
        ids: &[ItemId],
        region: CanvasRect,
        scale: f32,
        transparent: bool,
    ) -> (
        Vec<egui::epaint::ClippedPrimitive>,
        super::offscreen::TexturePixels,
        usize,
        usize,
        Option<[u8; 3]>,
    ) {
        let background = if transparent {
            None
        } else {
            Some(self.theme.canvas_bg(ctx))
        };
        let mut scene = self.collect_offscreen_scene(ctx, ids, region, scale);
        Self::attach_font_atlas(&mut scene);
        let out_w = scene.rect.width().ceil() as usize;
        let out_h = scene.rect.height().ceil() as usize;
        let prims = scene.ctx.tessellate(scene.flat_shapes(), 1.0);
        (prims, scene.textures, out_w, out_h, background)
    }

    /// 生成选区 SVG 文本（矢量导出；zoom 恒 1，Pixmap 内嵌原始字节）。
    /// GUI 对话框导出与 MCP `export` 共用。
    fn build_selection_svg(
        &mut self,
        ctx: &egui::Context,
        ids: &[ItemId],
        region: CanvasRect,
        transparent: bool,
    ) -> String {
        let scene = self.collect_offscreen_scene(ctx, ids, region, 1.0);
        let mut image_bytes: HashMap<u64, Vec<u8>> = HashMap::new();
        for item in &scene.items {
            if let ItemKind::Pixmap { texture_id, .. } = &item.kind {
                if let Some(bytes) = self.image_bytes(*texture_id) {
                    image_bytes.insert(*texture_id, bytes.as_ref().clone());
                }
            }
        }
        let background = if transparent {
            None
        } else {
            Some(self.theme.canvas_bg(ctx))
        };
        svg_export::build_selection_svg(&scene, &scene.items, region, background, &image_bytes)
    }

    /// X1 `export` op 的 GUI 宿主实现：按请求离屏渲染并写文件（PNG / SVG）。
    ///
    /// 与 Ctrl+Shift+E 对话框共用离屏管线与当前主题底色；不改文档、不入 undo。
    /// PNG 同步光栅化（UI 线程，像素上限由 core op 预检同 `MAX_EXPORT_PIXELS`）。
    pub(crate) fn export_image_to_file(
        &mut self,
        ctx: &egui::Context,
        req: &ExportRequest,
    ) -> Result<ExportReply, String> {
        let (bytes, width, height) = match req.kind {
            ExportKind::Png => {
                let (prims, textures, out_w, out_h, background) = self.prepare_selection_raster(
                    ctx,
                    &req.ids,
                    req.region,
                    req.scale,
                    req.transparent,
                );
                let rgba = rasterize_primitives(&prims, &textures, out_w, out_h, background)?;
                let bytes =
                    encode_rgba_to_bytes(&rgba, out_w as u32, out_h as u32, ExportFormat::Png)?;
                (bytes, out_w as u32, out_h as u32)
            }
            ExportKind::Svg => {
                let svg = self.build_selection_svg(ctx, &req.ids, req.region, req.transparent);
                let width = req.region.width().ceil().max(1.0) as u32;
                let height = req.region.height().ceil().max(1.0) as u32;
                (svg.into_bytes(), width, height)
            }
        };
        std::fs::write(&req.path, &bytes)
            .map_err(|e| format!("write {} failed: {e}", req.path.display()))?;
        Ok(ExportReply {
            width,
            height,
            bytes: bytes.len(),
        })
    }

    /// 渲染「导出选中图片到目录…」小窗：先选格式（PNG / JPG / WebP / 原格式）
    /// 再选目录，随后走后台批量导出。
    pub(crate) fn render_export_images_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.export_images_dialog.take() else {
            return;
        };
        let lang = self.lang;
        let mut window_open = true;
        let mut keep_open = true;
        let mut pick_dir = false;
        egui::Window::new(t(lang, T::ExportImagesDialogTitle))
            .open(&mut window_open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (scope, key) in [
                        (ExportScope::All, T::ExportImagesScopeAll),
                        (ExportScope::Selection, T::ExportImagesScopeSelected),
                        (ExportScope::View, T::ExportImagesScopeView),
                    ] {
                        if ui
                            .selectable_label(state.scope == scope, t(lang, key))
                            .clicked()
                        {
                            state.scope = scope;
                        }
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    for (format, label) in [
                        (DirExportFormat::Png, "PNG"),
                        (DirExportFormat::Jpeg, "JPG"),
                        (DirExportFormat::WebP, "WebP"),
                        (DirExportFormat::Original, t(lang, T::ExportFormatOriginal)),
                    ] {
                        if ui.selectable_label(state.format == format, label).clicked() {
                            state.format = format;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(t(lang, T::ExportImagesChooseDir)).clicked() {
                        pick_dir = true;
                    }
                    if ui.button(t(lang, T::ExportImagesCancel)).clicked() {
                        keep_open = false;
                    }
                });
            });
        if !window_open || !keep_open {
            return;
        }
        if pick_dir {
            let Some(dir) = rfd::FileDialog::new().pick_folder() else {
                self.export_images_dialog = Some(state);
                return;
            };
            self.start_export_images_to_dir(ctx, dir, state.scope, state.format);
        } else {
            self.export_images_dialog = Some(state);
        }
    }

    /// 生成选区 SVG 并写文件（同步：形状收集 + 字符串拼接均为毫秒级）。
    fn export_selection_svg(&mut self, ctx: &egui::Context, path: PathBuf) {
        let items = self.export_selection_items();
        let Some(region) = Self::selection_region_for(&items) else {
            return;
        };
        let ids = self.export_dialog.item_ids.clone();
        let svg = self.build_selection_svg(ctx, &ids, region, self.export_dialog.transparent);
        match std::fs::write(&path, svg) {
            Ok(()) => self.flash(fill(
                t(self.lang, T::FlashExportedTo),
                &[path.display().to_string()],
            )),
            Err(e) => self.flash(format!("{}: {}", t(self.lang, T::FlashExportFailed), e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use preferz_core::shape::DashStyle;

    fn shape_at(x: f32, y: f32) -> Item {
        Item::new_shape(
            ShapeType::Rectangle,
            (100.0, 60.0),
            x,
            y,
            StrokeStyle {
                color: [30, 30, 30, 255],
                width: 2.0,
                dash: DashStyle::Solid,
            },
            None,
        )
    }

    /// 选区 → 导出集合必须双向联动：选中形状带上绑定文本、选中绑定文本带上容器。
    /// 绑定文本不进 scene.selection（随容器联动），直接快照 selection 会漏文字。
    #[test]
    fn export_ids_expand_bound_text_both_directions() {
        let shape = shape_at(0.0, 0.0);
        let shape_id = shape.id;
        let text = Item::new_text_in("标签".into(), 50.0, 30.0, 16.0, [0, 0, 0, 255], shape_id);
        let text_id = text.id;
        let free = Item::new_text("自由".into(), 200.0, 200.0, 16.0, [0, 0, 0, 255]);
        let free_id = free.id;
        let mut scene = Scene::new();
        scene.add_item(shape);
        scene.add_item(text);
        scene.add_item(free);

        // 选中形状 → 绑定文本随行，自由文本不受牵连
        scene.selection.insert(shape_id);
        let ids = expanded_export_ids(&scene);
        assert!(ids.contains(&shape_id));
        assert!(ids.contains(&text_id), "选中形状应连带绑定文本");
        assert!(!ids.contains(&free_id));

        // 选中绑定文本 → 容器随行
        scene.selection.clear();
        scene.selection.insert(text_id);
        let ids = expanded_export_ids(&scene);
        assert!(ids.contains(&text_id));
        assert!(ids.contains(&shape_id), "选中绑定文本应连带其容器");

        // 选中自由文本 → 不联动任何 item
        scene.selection.clear();
        scene.selection.insert(free_id);
        let ids = expanded_export_ids(&scene);
        assert_eq!(ids, vec![free_id]);
    }
    fn temp_export_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "preferz_export_{}_{}_{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// X1：`export_image_to_file` 写出 PNG / SVG，取景与导出对话框同源（8px 边距 +
    /// 倍率）；透明底与主题底色、写失败路径均校验。
    #[test]
    fn export_image_to_file_writes_png_and_svg() {
        let mut app = PReferZApp::new();
        app.theme = crate::theme::ThemeMode::Light;
        let mut shape = shape_at(0.0, 0.0);
        let id = shape.id;
        if let ItemKind::Shape {
            fill,
            fill_follow_stroke,
            ..
        } = &mut shape.kind
        {
            *fill = Some([220, 30, 30, 255]);
            *fill_follow_stroke = false;
        }
        app.session.scene.add_item(shape);
        let region = preferz_core::scene::export_region(&app.session.scene.items).expect("region");
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.0);
        let dir = temp_export_dir("api");

        // PNG（2x，透明底）：116x76 → 232x152
        let png_path = dir.join("out.png");
        let reply = app
            .export_image_to_file(
                &ctx,
                &ExportRequest {
                    kind: ExportKind::Png,
                    path: png_path.clone(),
                    ids: vec![id],
                    region,
                    scale: 2.0,
                    transparent: true,
                },
            )
            .expect("png export");
        assert_eq!((reply.width, reply.height), (232, 152));
        let bytes = std::fs::read(&png_path).unwrap();
        assert_eq!(reply.bytes, bytes.len());
        let img = image::load_from_memory(&bytes)
            .expect("decode png")
            .to_rgba8();
        assert_eq!(img.dimensions(), (232, 152));
        assert_eq!(img.get_pixel(0, 0)[3], 0, "透明底四角应 alpha=0");
        let center = img.get_pixel(116, 76);
        assert!(
            center[0] > 150 && center[1] < 100 && center[2] < 100 && center[3] == 255,
            "形状中心应为填充红，实际 {center:?}"
        );

        // PNG（1x，主题底色）：116x76，边角不透明且为画布底色
        let bg_path = dir.join("bg.png");
        let reply = app
            .export_image_to_file(
                &ctx,
                &ExportRequest {
                    kind: ExportKind::Png,
                    path: bg_path.clone(),
                    ids: vec![id],
                    region,
                    scale: 1.0,
                    transparent: false,
                },
            )
            .expect("opaque png export");
        assert_eq!((reply.width, reply.height), (116, 76));
        let img = image::load_from_memory(&std::fs::read(&bg_path).unwrap())
            .expect("decode png")
            .to_rgba8();
        let [r, g, b] = app.theme.canvas_bg(&ctx);
        let corner = img.get_pixel(0, 0);
        assert_eq!([corner[0], corner[1], corner[2], corner[3]], [r, g, b, 255]);

        // SVG（透明底）：viewBox 1:1 画布 px，无背景矩形
        let svg_path = dir.join("out.svg");
        let reply = app
            .export_image_to_file(
                &ctx,
                &ExportRequest {
                    kind: ExportKind::Svg,
                    path: svg_path.clone(),
                    ids: vec![id],
                    region,
                    scale: 1.0,
                    transparent: true,
                },
            )
            .expect("svg export");
        assert_eq!((reply.width, reply.height), (116, 76));
        let svg = std::fs::read_to_string(&svg_path).unwrap();
        assert!(svg.contains(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"116\" height=\"76\" viewBox=\"0 0 116 76\">"
        ));
        assert!(
            !svg.contains("<rect width=\"116\" height=\"76\" fill=\""),
            "透明 SVG 不应有底色矩形"
        );

        // SVG（主题底色）：背景矩形取当前主题画布底色
        let svg_bg_path = dir.join("bg.svg");
        app.export_image_to_file(
            &ctx,
            &ExportRequest {
                kind: ExportKind::Svg,
                path: svg_bg_path.clone(),
                ids: vec![id],
                region,
                scale: 1.0,
                transparent: false,
            },
        )
        .expect("svg bg export");
        let svg = std::fs::read_to_string(&svg_bg_path).unwrap();
        assert!(svg.contains(&format!(
            "<rect width=\"116\" height=\"76\" fill=\"#{r:02x}{g:02x}{b:02x}\"/>"
        )));

        // 写失败（父目录不存在）→ Err，不产生文件
        let missing = dir.join("no_such_dir").join("x.png");
        let err = app
            .export_image_to_file(
                &ctx,
                &ExportRequest {
                    kind: ExportKind::Png,
                    path: missing.clone(),
                    ids: vec![id],
                    region,
                    scale: 1.0,
                    transparent: true,
                },
            )
            .unwrap_err();
        assert!(err.contains("write "), "{err}");
        assert!(!missing.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
