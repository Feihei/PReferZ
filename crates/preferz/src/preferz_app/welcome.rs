//! welcome — 空场景欢迎页（只读手绘示意稿 + 最近文件列表）。
//!
//! `assets/welcome.prz`（中文）/ `assets/welcome-en.prz`（英文）由 build.rs
//! deflate 嵌入，首次空场景帧按界面语言懒加载为只读 [`WelcomeDoc`]。它不是
//! 画布文档：不进入 `Session`/`Scene`、不占撤销栈、不改窗口标题，添加元素或
//! 打开文件后场景非空即自然让位回正常画布。
//!
//! 示意稿按 1920×1040 基准屏幕绘制（文件里保存的是画布坐标 + 基准视口 pan，
//! 见 [`WelcomeDoc::load`]），运行时按区域锚定到实际窗口，而不是整幅缩放：
//!
//! - **左栏注记**（主菜单 / 工具 / 开关 / 帮助 / 视图控制）：锁左上；窗口高度
//!   不够时整栏（含箭头、文字）等比缩小，底边始终留在左下 HUD 之上。
//! - **右栏虚线框**（属性面板占位）：锁右缘，宽度保底避让中央提示，高度随
//!   窗口拉伸；框内说明文字按框宽自动换行并居中。
//! - **中央 logo / 标题 / 手绘提示**：水平居中，纵向保持相对窗口中心的手绘
//!   偏移（顶部留最小边距）；最近文件列表接在手绘提示下方。
//!
//! 示意稿里的 pixmap 只是画稿占位：运行时一律替换为内嵌 `assets/icon.png`
//! 的实时 logo 纹理，换图标不需要重新导出欢迎稿。

use super::render::{layout_text, text_layout_params};
use super::*;

/// 示意稿绘制基准屏幕尺寸（与 `assets/welcome*.prz` 的保存视口对应）。
const BASE_SCREEN_W: f32 = 1920.0;
const BASE_SCREEN_H: f32 = 1040.0;
/// 左栏缩放后底边与窗口底边的留白（给左下缩放 HUD 让位）。
const LEFT_BOTTOM_MARGIN: f32 = 44.0;
/// 中央集群距窗口顶边的最小留白（矮窗口下防止 logo 被裁掉）。
const CENTER_TOP_MIN: f32 = 16.0;
/// 最近文件列表距中央手绘提示底边的间距。
const RECENT_GAP: f32 = 24.0;
/// 最近文件列表最大宽度与最多显示条数（沿用旧欢迎页行为）。
const RECENT_MAX_W: f32 = 420.0;
const RECENT_MAX_ROWS: usize = 8;
/// 中央集群与右栏虚线框之间的最小水平间隔。
const CENTER_RIGHT_GAP: f32 = 12.0;

/// 示意稿元素所属的屏幕锚定区域。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum WelcomeRegion {
    /// 左侧手绘注记栏（箭头 + 文字）。
    Left,
    /// 中央 logo / 标题 / 手绘提示。
    Center,
    /// 右侧属性面板占位（虚线框 + 说明文字）。
    Right,
}

/// 已加载的只读欢迎页示意稿（按界面语言缓存于 `PReferZApp::welcome_doc`）。
pub(crate) struct WelcomeDoc {
    /// 加载时对应的界面语言；切换语言后需重新加载另一份资源。
    lang: Lang,
    /// 示意稿场景（z 序已排好，仅用于绘制）。
    scene: Scene,
    /// 示意稿保存时的视口中心（画布坐标）；基准屏幕坐标 =
    /// `canvas - base_pan + (BASE_SCREEN_W/2, BASE_SCREEN_H/2)`。
    base_pan: CanvasVector,
    /// 每个元素对应的锚定区域（与 `scene.items` 同序）。
    regions: Vec<WelcomeRegion>,
    /// 左栏非文字元素（箭头）在基准屏幕下的并集包围盒：决定缩放锚点与比例。
    left_bbox: egui::Rect,
    /// 中央集群 logo 顶边在基准屏幕下相对屏幕中心 y 的偏移（负值 = 在上方）。
    center_top_offset: f32,
    /// 中央集群顶边在基准屏幕下的 y 坐标（用于推导各元素相对偏移）。
    center_base_top: f32,
    /// 右栏虚线框在基准屏幕下的矩形。
    right_box: egui::Rect,
}

/// 示意图绘制的返回值：供最近文件列表排版使用。
struct WelcomeLayout {
    /// 中央手绘提示的底边 y（窗口坐标）。
    hint_bottom: f32,
    /// 右栏虚线框左边 x（窗口坐标）；最近文件列表宽度据此收窄避让。
    right_box_left: f32,
}

/// 中央集群绘制结果。
struct CenterLayout {
    bottom: f32,
    half_w: f32,
}

impl WelcomeDoc {
    /// 从内嵌资源按语言加载。结构不符合示意稿布局约定（缺 pixmap / 右栏框 /
    /// 左栏箭头）时返回 `None`，由调用方走纯文字兜底。
    fn load(lang: Lang) -> Option<Self> {
        let bytes = crate::welcome_doc_prz_bytes(lang);
        let prz = match PrzFile::from_bytes(bytes) {
            Ok(p) => p,
            Err(e) => {
                log::error!("内嵌欢迎页解析失败：{e}");
                return None;
            }
        };
        let (mut scene, _images, vp_meta) = match prz.load_scene() {
            Ok(v) => v,
            Err(e) => {
                log::error!("内嵌欢迎页加载失败：{e}");
                return None;
            }
        };
        scene.items.sort_by_key(|i| i.z);
        let base_pan = CanvasVector::new(vp_meta.pan_x, vp_meta.pan_y);
        let regions: Vec<WelcomeRegion> = scene
            .items
            .iter()
            .map(|item| classify(item, base_pan))
            .collect();

        let mut left_bbox: Option<egui::Rect> = None;
        let mut right_box: Option<egui::Rect> = None;
        let mut center_top: Option<f32> = None;
        for (item, region) in scene.items.iter().zip(&regions) {
            let bbox = base_screen_rect(item, base_pan);
            match region {
                WelcomeRegion::Left if !matches!(item.kind, ItemKind::Text { .. }) => {
                    left_bbox = Some(union_rect(left_bbox, bbox));
                }
                WelcomeRegion::Right if matches!(item.kind, ItemKind::Shape { .. }) => {
                    right_box = Some(union_rect(right_box, bbox));
                }
                WelcomeRegion::Center if matches!(item.kind, ItemKind::Pixmap { .. }) => {
                    center_top = Some(center_top.map_or(bbox.top(), |t| t.min(bbox.top())));
                }
                _ => {}
            }
        }
        let left_bbox = left_bbox?;
        let right_box = right_box?;
        let center_base_top = center_top?;
        Some(Self {
            lang,
            scene,
            base_pan,
            regions,
            left_bbox,
            center_top_offset: center_base_top - BASE_SCREEN_H * 0.5,
            center_base_top,
            right_box,
        })
    }
}

fn union_rect(acc: Option<egui::Rect>, r: egui::Rect) -> egui::Rect {
    match acc {
        Some(a) => a.union(r),
        None => r,
    }
}

/// 基准屏幕坐标：画布坐标经示意稿保存的 pan 映射到 1920×1040 参考屏。
fn base_screen_pos(pan: CanvasVector, p: CanvasPoint) -> egui::Pos2 {
    egui::pos2(
        p.x - pan.x + BASE_SCREEN_W * 0.5,
        p.y - pan.y + BASE_SCREEN_H * 0.5,
    )
}

fn base_screen_rect(item: &Item, pan: CanvasVector) -> egui::Rect {
    let b = item.bounding_rect();
    egui::Rect::from_min_max(base_screen_pos(pan, b.min()), base_screen_pos(pan, b.max()))
}

/// 元素在基准屏幕下的定位点（非文字取包围盒左上角；文字取排版原点）。
fn base_anchor(item: &Item, pan: CanvasVector) -> egui::Pos2 {
    match &item.kind {
        ItemKind::Text { .. } => base_screen_pos(
            pan,
            CanvasPoint::new(item.transform.pos.x, item.transform.pos.y),
        ),
        _ => base_screen_pos(pan, item.bounding_rect().min()),
    }
}

/// 按基准屏幕几何划分锚定区域：
/// 中央带（x ≥ 1/4 基准宽）是 logo/标题/提示；右半区（x ≥ 1/2 基准宽）与
/// 矩形框归右栏；其余为左栏注记。手绘稿即按此构图，不依赖元素 id。
fn classify(item: &Item, pan: CanvasVector) -> WelcomeRegion {
    let p = base_anchor(item, pan);
    if matches!(item.kind, ItemKind::Shape { .. }) || p.x >= BASE_SCREEN_W * 0.5 {
        WelcomeRegion::Right
    } else if matches!(item.kind, ItemKind::Pixmap { .. }) || p.x >= BASE_SCREEN_W * 0.25 {
        WelcomeRegion::Center
    } else {
        WelcomeRegion::Left
    }
}

/// 构造仅用于欢迎稿映射的临时视口：`screen = canvas * zoom + offset`。
fn affine_viewport(screen_rect: &egui::Rect, zoom: f32, offset: egui::Vec2) -> ViewportState {
    let mut vp = ViewportState::default();
    vp.set_screen_rect_egui(*screen_rect);
    let c = screen_rect.center();
    vp.zoom = zoom;
    vp.pan = CanvasVector::new((c.x - offset.x) / zoom, (c.y - offset.y) / zoom);
    vp
}

fn themed_color(color: [u8; 4], dark: bool) -> egui::Color32 {
    let [r, g, b, a] = preferz_core::color_space::themed_rgba(color, dark);
    egui::Color32::from_rgba_premultiplied(r, g, b, a)
}

impl PReferZApp {
    /// 渲染空场景欢迎页：手绘示意稿（只读）+ 其下的最近文件列表。
    pub(crate) fn render_welcome_page(&mut self, ui: &mut egui::Ui, screen_rect: &egui::Rect) {
        let need_load = self
            .welcome_doc
            .as_ref()
            .is_none_or(|d| d.lang != self.lang);
        if need_load {
            self.welcome_doc = WelcomeDoc::load(self.lang);
        }
        // 先确保 logo 纹理就位，再借用 welcome_doc 绘制（避免 &mut self 冲突）。
        let logo_id = self.ensure_logo_texture(ui.ctx()).id();

        let layout = match self.welcome_doc.as_ref() {
            Some(doc) => render_welcome_scene(ui, screen_rect, doc, logo_id),
            None => render_welcome_fallback(ui, screen_rect, logo_id, self.lang),
        };
        self.render_welcome_recent(ui, screen_rect, &layout);
    }

    /// 欢迎页 logo 纹理（懒加载，复用内嵌 `assets/icon.png`）。
    fn ensure_logo_texture(&mut self, ctx: &egui::Context) -> &egui::TextureHandle {
        self.logo_texture.get_or_insert_with(|| {
            let bytes = include_bytes!("../../../../assets/icon.png");
            match image::load_from_memory(bytes) {
                Ok(img) => {
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    let raw = rgba.into_raw();
                    ctx.load_texture(
                        "welcome-logo",
                        egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &raw),
                        egui::TextureOptions::LINEAR,
                    )
                }
                Err(_) => ctx.load_texture(
                    "welcome-logo-fallback",
                    egui::ColorImage::new([1, 1], vec![egui::Color32::TRANSPARENT]),
                    egui::TextureOptions::LINEAR,
                ),
            }
        })
    }

    /// 最近文件列表：接在中央手绘提示下方，宽度自适应避让右栏虚线框。
    fn render_welcome_recent(
        &mut self,
        ui: &mut egui::Ui,
        screen_rect: &egui::Rect,
        layout: &WelcomeLayout,
    ) {
        if self.recent_files.is_empty() {
            return;
        }
        let ctx = ui.ctx().clone();
        let center_x = screen_rect.center().x;
        let avail_half = (layout.right_box_left - 16.0 - center_x).max(120.0);
        let panel_w = RECENT_MAX_W.min(2.0 * avail_half);
        let panel_x = center_x - panel_w / 2.0;
        let mut y = layout.hint_bottom + RECENT_GAP;

        ui.painter().text(
            egui::pos2(center_x, y),
            egui::Align2::CENTER_CENTER,
            t(self.lang, T::WelcomeRecentFiles),
            egui::FontId::proportional(14.0),
            self.theme.text_secondary(&ctx),
        );
        y += 22.0;

        let recent: Vec<PathBuf> = self
            .recent_files
            .iter()
            .take(RECENT_MAX_ROWS)
            .cloned()
            .collect();
        for path in recent {
            if y + 26.0 > screen_rect.bottom() - 12.0 {
                break;
            }
            let row_rect =
                egui::Rect::from_min_size(egui::pos2(panel_x, y), egui::vec2(panel_w, 26.0));
            let clicked = ui
                .scope_builder(egui::UiBuilder::new().max_rect(row_rect), |ui| {
                    let btn = egui::Button::new(path.to_string_lossy())
                        .min_size(egui::vec2(panel_w, 0.0));
                    ui.add(btn).clicked()
                })
                .inner;
            if clicked {
                self.pending_open_recent = Some(path);
            }
            y += 30.0;
        }
    }
}

/// 绘制手绘示意稿并返回最近文件列表所需的布局信息。
fn render_welcome_scene(
    ui: &mut egui::Ui,
    screen_rect: &egui::Rect,
    doc: &WelcomeDoc,
    logo_id: egui::TextureId,
) -> WelcomeLayout {
    let dark = ui.visuals().dark_mode;
    let ctx = ui.ctx().clone();
    render_left_group(ui.painter(), &ctx, screen_rect, doc, dark);
    let center = render_center_group(ui.painter(), &ctx, screen_rect, doc, dark, logo_id);
    let right_box_left =
        render_right_group(ui.painter(), &ctx, screen_rect, doc, dark, center.half_w);
    WelcomeLayout {
        hint_bottom: center.bottom,
        right_box_left,
    }
}

/// 左栏注记：锁左上，必要时整体等比缩小（箭头与文字一起缩，底边留在 HUD 上）。
fn render_left_group(
    painter: &egui::Painter,
    ctx: &egui::Context,
    screen_rect: &egui::Rect,
    doc: &WelcomeDoc,
    dark: bool,
) {
    let anchor = doc.left_bbox.min;
    let base_h = doc.left_bbox.height().max(1.0);
    let avail = (screen_rect.height() - anchor.y - LEFT_BOTTOM_MARGIN).max(1.0);
    let s = (avail / base_h).min(1.0);
    // 基准屏幕偏移（canvas → base screen）的前半段：base = canvas + off0
    let off0 = egui::vec2(
        BASE_SCREEN_W * 0.5 - doc.base_pan.x,
        BASE_SCREEN_H * 0.5 - doc.base_pan.y,
    );
    // 输出 = anchor + (base - anchor) * s = canvas*s + s*off0 + anchor*(1-s)
    let offset = egui::vec2(
        s * off0.x + anchor.x * (1.0 - s),
        s * off0.y + anchor.y * (1.0 - s),
    );
    let vp = affine_viewport(screen_rect, s, offset);
    for (item, region) in doc.scene.items.iter().zip(&doc.regions) {
        if *region != WelcomeRegion::Left {
            continue;
        }
        match &item.kind {
            ItemKind::Freedraw { .. } => {
                let to_screen = item_local_to_screen(item, &vp);
                let shapes = build_freedraw_visuals(&item.kind, &to_screen, dark);
                painter.extend(shapes);
            }
            ItemKind::Text {
                content,
                font_size,
                font_family,
                color,
                ..
            } => {
                let c = themed_color(*color, dark);
                let params = text_layout_params(*font_size, *font_family, s, None);
                let galley = layout_text(ctx, content, &params, c);
                let pos =
                    vp.canvas_to_pos2(CanvasPoint::new(item.transform.pos.x, item.transform.pos.y));
                painter.galley(pos, galley, c);
            }
            ItemKind::Shape { .. } => {
                let to_screen = item_local_to_screen(item, &vp);
                let shapes = build_shape_visuals(&item.kind, &[], &to_screen, s, dark);
                painter.extend(shapes);
            }
            _ => {}
        }
    }
}

/// 中央集群：水平居中每个元素，纵向沿用画稿相对偏移；logo 用实时纹理替换。
fn render_center_group(
    painter: &egui::Painter,
    ctx: &egui::Context,
    screen_rect: &egui::Rect,
    doc: &WelcomeDoc,
    dark: bool,
    logo_id: egui::TextureId,
) -> CenterLayout {
    let cx = screen_rect.center().x;
    let top =
        (screen_rect.center().y + doc.center_top_offset).max(screen_rect.top() + CENTER_TOP_MIN);
    let mut bottom = top;
    let mut half_w: f32 = 0.0;

    for (item, region) in doc.scene.items.iter().zip(&doc.regions) {
        if *region != WelcomeRegion::Center {
            continue;
        }
        let base_y = base_anchor(item, doc.base_pan).y;
        let y = top + (base_y - doc.center_base_top);
        match &item.kind {
            ItemKind::Pixmap { opacity, .. } => {
                let b = item.bounding_rect();
                let size = egui::vec2(b.width(), b.height());
                let rect = egui::Rect::from_min_size(egui::pos2(cx - size.x * 0.5, y), size);
                let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
                painter.image(
                    logo_id,
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    pixmap_tint(alpha),
                );
                half_w = half_w.max(size.x * 0.5);
                bottom = bottom.max(rect.bottom());
            }
            ItemKind::Text {
                content,
                font_size,
                font_family,
                color,
                ..
            } => {
                let c = themed_color(*color, dark);
                let params = text_layout_params(*font_size, *font_family, 1.0, None);
                let galley = layout_text(ctx, content, &params, c);
                let size = galley.size();
                let pos = egui::pos2(cx - size.x * 0.5, y);
                painter.galley(pos, galley, c);
                half_w = half_w.max(size.x * 0.5);
                bottom = bottom.max(y + size.y);
            }
            _ => {}
        }
    }
    CenterLayout { bottom, half_w }
}

/// 右栏占位：虚线框锁右缘并随窗口拉伸高度，说明文字在框内居中换行。
fn render_right_group(
    painter: &egui::Painter,
    ctx: &egui::Context,
    screen_rect: &egui::Rect,
    doc: &WelcomeDoc,
    dark: bool,
    center_half_w: f32,
) -> f32 {
    let base = doc.right_box;
    let right_margin = (BASE_SCREEN_W - base.max.x).max(0.0);
    let top_margin = base.min.y.max(0.0);
    let bottom_margin = (BASE_SCREEN_H - base.max.y).max(0.0);
    let base_w = base.width().max(1.0);
    let ideal_left = screen_rect.right() - right_margin - base_w;
    let min_left = screen_rect.center().x + center_half_w + CENTER_RIGHT_GAP;
    // 极端窄窗口下至少给框留 140px 宽，避免被压成一条线。
    let max_left = (screen_rect.right() - right_margin - 140.0).max(screen_rect.left() + 8.0);
    let box_left = ideal_left.max(min_left).min(max_left);
    let box_w = (screen_rect.right() - right_margin - box_left).max(60.0);
    let box_h = (screen_rect.height() - top_margin - bottom_margin).max(120.0);
    let box_top = screen_rect.top() + top_margin;

    // 框体：克隆画稿里的虚线矩形，按目标尺寸重算 transform.scale（局部 0..base_size）。
    let off0 = egui::vec2(
        BASE_SCREEN_W * 0.5 - doc.base_pan.x,
        BASE_SCREEN_H * 0.5 - doc.base_pan.y,
    );
    let dx = box_left - base.min.x;
    let vp = affine_viewport(screen_rect, 1.0, egui::vec2(off0.x + dx, off0.y));
    for (item, region) in doc.scene.items.iter().zip(&doc.regions) {
        if *region != WelcomeRegion::Right {
            continue;
        }
        match &item.kind {
            ItemKind::Shape { base_size, .. } => {
                let mut shape = item.clone();
                shape.transform.scale =
                    CanvasVector::new(box_w / base_size.0.max(1e-3), box_h / base_size.1.max(1e-3));
                let to_screen = item_local_to_screen(&shape, &vp);
                let shapes = build_shape_visuals(&shape.kind, &[], &to_screen, 1.0, dark);
                painter.extend(shapes);
            }
            ItemKind::Text {
                content,
                font_size,
                font_family,
                color,
                ..
            } => {
                let c = themed_color(*color, dark);
                let pad = 14.0;
                let wrap_w = (box_w - 2.0 * pad).max(20.0);
                // text_layout_params 的 wrap = cw - 12；换算回实际换行宽。
                let params = text_layout_params(*font_size, *font_family, 1.0, Some(wrap_w + 12.0));
                let galley = layout_text(ctx, content, &params, c);
                let size = galley.size();
                let pos = egui::pos2(
                    box_left + (box_w - size.x) * 0.5,
                    box_top + (box_h - size.y) * 0.5,
                );
                painter.galley(pos, galley, c);
            }
            _ => {}
        }
    }
    box_left
}

/// 内嵌欢迎稿异常时的纯文字兜底：图标 + 标题，最近文件列表接在下方。
fn render_welcome_fallback(
    ui: &mut egui::Ui,
    screen_rect: &egui::Rect,
    logo_id: egui::TextureId,
    lang: Lang,
) -> WelcomeLayout {
    let center = screen_rect.center();
    let icon_size = 64.0;
    let icon_rect = egui::Rect::from_min_size(
        egui::pos2(center.x - icon_size * 0.5, center.y - 140.0),
        egui::vec2(icon_size, icon_size),
    );
    ui.painter().image(
        logo_id,
        icon_rect,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
    let title_color = ui.visuals().text_color();
    let title = ui.painter().layout_no_wrap(
        t(lang, T::WelcomeTitle).to_owned(),
        egui::FontId::proportional(42.0),
        title_color,
    );
    let title_pos = egui::pos2(center.x - title.size().x * 0.5, center.y - 56.0);
    let title_bottom = title_pos.y + title.size().y;
    ui.painter().galley(title_pos, title, title_color);
    WelcomeLayout {
        hint_bottom: title_bottom,
        right_box_left: screen_rect.right() - 15.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::App as _;

    fn run_frame(app: &mut PReferZApp, ctx: &egui::Context, w: f32, h: f32) -> Vec<egui::Shape> {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let mut out = ctx.run_ui(
            egui::RawInput {
                time: Some(0.0),
                screen_rect: Some(screen),
                ..egui::RawInput::default()
            },
            |ui| {
                let mut frame = eframe::Frame::_new_kittest();
                app.ui(ui, &mut frame);
            },
        );
        out.textures_delta.clear();
        fn flatten(shape: egui::Shape, out: &mut Vec<egui::Shape>) {
            match shape {
                egui::Shape::Vec(v) => v.into_iter().for_each(|s| flatten(s, out)),
                other => out.push(other),
            }
        }
        let mut shapes = Vec::new();
        for clipped in out.shapes {
            flatten(clipped.shape, &mut shapes);
        }
        shapes
    }

    fn text_rect(shapes: &[egui::Shape], content: &str) -> egui::Rect {
        shapes
            .iter()
            .find_map(|s| match s {
                egui::Shape::Text(ts) if ts.galley.text() == content => {
                    Some(egui::Rect::from_min_size(ts.pos, ts.galley.size()))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("未找到文字 {content:?}"))
    }

    #[test]
    fn welcome_docs_embed_layout_convention_for_both_languages() {
        for lang in [Lang::Zh, Lang::En] {
            let doc = WelcomeDoc::load(lang).expect("内嵌欢迎稿应可加载");
            let count = |r: WelcomeRegion| doc.regions.iter().filter(|x| **x == r).count();
            // 10 左栏（5 箭头 + 5 标签）、3 中央（logo + 标题 + 提示）、2 右栏（框 + 说明）
            assert_eq!(count(WelcomeRegion::Left), 10, "{lang:?}");
            assert_eq!(count(WelcomeRegion::Center), 3, "{lang:?}");
            assert_eq!(count(WelcomeRegion::Right), 2, "{lang:?}");
            assert!((doc.left_bbox.min.x - 58.0).abs() < 0.5);
            assert!((doc.left_bbox.min.y - 31.35).abs() < 0.5);
            assert!((doc.center_top_offset + 301.0).abs() < 0.5);
            assert!((doc.right_box.right() - 1905.0).abs() < 0.5);
        }
        let zh_texts: Vec<String> = WelcomeDoc::load(Lang::Zh)
            .unwrap()
            .scene
            .items
            .iter()
            .filter_map(|i| match &i.kind {
                ItemKind::Text { content, .. } => Some(content.clone()),
                _ => None,
            })
            .collect();
        for label in [
            "主菜单",
            "工具",
            "开关",
            "帮助",
            "视图控制",
            "在此粘贴或拖入图片",
        ] {
            assert!(zh_texts.iter().any(|t| t == label), "中文稿缺 {label}");
        }
        let en_texts: Vec<String> = WelcomeDoc::load(Lang::En)
            .unwrap()
            .scene
            .items
            .iter()
            .filter_map(|i| match &i.kind {
                ItemKind::Text { content, .. } => Some(content.clone()),
                _ => None,
            })
            .collect();
        assert!(en_texts
            .iter()
            .any(|t| t == "selected item properties will pop here"));
        assert!(!en_texts.iter().any(|t| t.contains("seleted")));
    }

    #[test]
    fn welcome_renders_anchored_without_overlap() {
        let labels: [&[&str]; 2] = [
            &["主菜单", "工具", "开关", "帮助", "视图控制"],
            &["Main menu", "Tools", "Toggles", "Help", "View Controls"],
        ];
        for (lang, lang_labels) in [(Lang::Zh, labels[0]), (Lang::En, labels[1])] {
            for (w, h) in [(800.0, 600.0), (1200.0, 800.0), (1920.0, 1040.0)] {
                let mut app = PReferZApp::new();
                app.lang = lang;
                app.recent_files = vec![PathBuf::from("C:/demo/one.prz")];
                let ctx = egui::Context::default();
                ctx.set_fonts(crate::app_font_definitions());
                let shapes = run_frame(&mut app, &ctx, w, h);

                // 欢迎稿是只读启动画面，不进真实场景。
                assert!(app.session.scene.items.is_empty());

                // 左栏注记全部在窗口内且互不相交（窗口变矮时整体等比缩小）。
                let mut rects: Vec<egui::Rect> =
                    lang_labels.iter().map(|l| text_rect(&shapes, l)).collect();
                for r in &rects {
                    assert!(
                        r.min.x >= 0.0 && r.min.y >= 0.0 && r.max.x <= w && r.max.y <= h,
                        "{lang:?} {w}x{h} 左栏标签越界：{r:?}"
                    );
                }
                rects.sort_by(|a, b| a.top().total_cmp(&b.top()));
                for pair in rects.windows(2) {
                    assert!(
                        !pair[0].intersects(pair[1]),
                        "{lang:?} {w}x{h} 左栏标签重叠：{:?} vs {:?}",
                        pair[0],
                        pair[1]
                    );
                }

                // 中央集群：logo 在标题上方，二者水平居中；最近文件标题在手绘提示下方。
                let logo_id = app.logo_texture.as_ref().expect("logo 纹理已加载").id();
                let logo = shapes
                    .iter()
                    .find_map(|s| match s {
                        egui::Shape::Mesh(m) if m.texture_id == logo_id => Some(m.calc_bounds()),
                        _ => None,
                    })
                    .expect("欢迎页 logo mesh");
                let title = text_rect(&shapes, "PReferZ");
                assert!((logo.center().x - w * 0.5).abs() < 1.0, "{lang:?} {w}x{h}");
                assert!((title.center().x - w * 0.5).abs() < 1.0, "{lang:?} {w}x{h}");
                assert!(logo.max.y <= title.min.y, "{lang:?} {w}x{h} logo 压标题");

                let hint_label = if lang == Lang::Zh {
                    "在此粘贴或拖入图片"
                } else {
                    "Paste or drag images here"
                };
                let hint = text_rect(&shapes, hint_label);
                let recent_label = if lang == Lang::Zh {
                    "最近文件"
                } else {
                    "Recent Files"
                };
                let recent = text_rect(&shapes, recent_label);
                assert!(
                    recent.min.y > hint.max.y,
                    "{lang:?} {w}x{h} 最近文件未接在提示下方"
                );
                assert!(recent.min.y < h, "{lang:?} {w}x{h} 最近文件标题越界");

                // 右栏说明在窗口内、纵向居中；框体贴右缘不超出窗口。
                let right_label = if lang == Lang::Zh {
                    "选中元素后，其属性会显示在这里"
                } else {
                    "selected item properties will pop here"
                };
                let right = text_rect(&shapes, right_label);
                assert!((right.center().y - h * 0.5).abs() < 2.0, "{lang:?} {w}x{h}");
                assert!(
                    right.max.x <= w - 15.0,
                    "{lang:?} {w}x{h} 右栏文字越界：{right:?}"
                );
                assert!(
                    right.min.x >= w * 0.6,
                    "{lang:?} {w}x{h} 右栏文字压进中央：{right:?}"
                );
            }
        }
    }
}
