use crate::i18n::{t, Lang, T};
use crate::interaction;
use crate::keymap::{Action, BindKey, KeyBind, Keymap, KeymapMap, PasteTrigger};
use crate::theme::{self, ThemeMode};
use crate::ui::chrome;
use crate::ui::stylers::{
    build_freedraw_visuals, build_shape_visuals, freedraw_stroke_shapes, item_local_to_screen,
    rough_line_segments, rough_polygon_hachure_fill,
};
use crate::ui::tool_icons;
use crate::ui::widgets::palette;
use crate::ui::widgets::stepper::stepper;
use crate::ui::widgets::transform_handles::{
    group_can_rotate, group_handle_hit_test, group_handle_layout, is_elbow_line, should_show_flip,
    should_show_rotate, Handle, TransformHandles,
};
use crate::viewport::{ViewportEgui, ViewportState};
use crate::HANDWRITING_FONT_FAMILY;
use eframe::egui;
use image::GenericImageView;
use preferz_core::align::{self, AlignGuide, AnchorKind, GuideAxis};
use preferz_core::arrange::{
    plan_align, plan_arrange, plan_distribute, AlignMode, ArrangeMode, DistributeAxis,
    DistributeMode,
};
use preferz_core::commands::{
    AddItem, AddItems, ArrangeItems, ArrowHeads, ConvertElbowToPolyline, CropItems, DeleteItems,
    EditShapePoints, EditTextContent, FillChange, FillState, FlipItems, FrameGeom, FreedrawStyle,
    MoveItems, MultiCommand, NormalizeItems, RenumberFrame, ReorderItems, ReorderRelative,
    SetArrowHeads, SetClosed, SetCurveType, SetElbowFixedSegments, SetFrameFollowGlobal,
    SetFrameNumber, SetFrameSize, SetFreedrawStyle, SetGroup, SetLink, SetPixmapProps,
    SetPixmapStyle, SetRoundness, SetShapeFill, SetSloppiness, SetStrokeStyle, SetTextStyle,
    TransformItem,
};
use preferz_core::flowchart;
use preferz_core::mermaid::{
    build_flowchart_items, layout_flowchart, parse_mermaid_flowchart, FlowchartStyle,
};
use preferz_core::shape::{
    ArrowHeadStyle, CurveType, DashStyle, ElbowAxis, FillStyle, FontFamily, PixmapStyle, ShapeType,
    Sloppiness, StrokeStyle, TextAlignH, TextAlignV, TextStyle,
};
use preferz_core::snap;
use preferz_core::spaces::{CanvasPoint, CanvasRect, CanvasSize, CanvasVector};
use preferz_core::{
    parse_two_column_data, BoxSelectMode, ChartType, Command, CropRect, ElbowFixedSegment,
    EndpointBinding, Item, ItemId, ItemKind, Scene, Session,
};
// draw_chart_item 的局部坐标变换与图表默认尺寸常量（core 仅在 item 模块导出）。
use preferz_core::item::{
    classify_link, constrain_drag_to_ratio, elbow_axis_from_anchor, frame_geom_for_ratio,
    sanitize_link, ItemLocalSpace, LinkTarget, CHART_DEFAULT_SIZE, TEXT_FONT_SIZE_MAX,
    TEXT_FONT_SIZE_MIN,
};
use preferz_fileio::{DocLock, DocLockError, LockOwner, PrzFile, ViewportMeta};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self};
use std::sync::Arc;
// —— Step 3：从 preferz_app 拆出的子模块（见 core-sink 计划）——
mod background_ops;
mod config;
mod export;
pub(crate) use background_ops::{BackgroundOps, ExportOutcome, ImportOutcome, LoadOutcome};
pub(crate) use config::{
    add_recent_file, load_config, load_recent_files, normalize_autosave_interval, save_config,
    UserConfig, AUTOSAVE_INTERVAL_PRESETS_MIN,
};
pub(crate) use export::{
    encode_rgba_to_bytes, export_pixmaps_to_dir, ColorSample, DirExportFormat, DirPixmapEntry,
    ExportFormat,
};
mod actions;
mod context_menu;
mod doc_sync;
mod drag;
mod export_dialog;
mod file_io;
mod link;
mod lod;
mod mcp_serve;
mod offscreen;
mod pixmap_convert;
mod present;
mod props;
mod readonly;
mod render;
mod settings;
mod svg_export;
mod text_edit;
mod update_check;
pub(crate) use doc_sync::DocSyncState;
pub(crate) use readonly::{
    acquire_lock_state, disk_changed_since, document_busy_error, document_changed_error, DiskSig,
    ReadOnlyPrompt,
};
pub(crate) use update_check::UpdateStatus;

/// 画布压力测试（手动 `--ignored` 运行，只测 CPU 两段：run_ui + tessellate）。
#[cfg(test)]
mod perf_stress;
pub(crate) use export_dialog::{
    ClipboardImageOutcome, ExportDialogState, ExportImagesDialogState, ExportScope,
};
pub(crate) use offscreen::{rasterize_primitives, OffscreenScene};

// Undo 栈已下沉到 preferz-core（`session::UndoStack`），与无头 `Session` 一起
// 供 UI 与 CLI 共享。`push` 读 `Command::skip_first_redo()` 的语义见 core 文档。

/// 当前激活工具。Select = 现有选择/框选行为。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    Select,
    Shape(ShapeType),
    /// 直线工具（plan #24 DP-1）：两点式创建 Polyline（多段线）。箭头不再是独立
    /// 工具——线性对象想要箭头走样式面板起/终点开关（Excalidraw 同款语义分离）。
    Linear,
    /// elbow 连接器（plan #24 DP-1，取代旧 Arrow 工具）：两点式创建
    /// `ShapeType::Elbow`，默认终点箭头；正交路由由 elbow_route 从两端点推导。
    Elbow,
    /// 幻灯片画框（Phase D）。
    Frame,
    /// 多边形（Phase I）：点击加点、双击/Enter 闭合、Esc 取消。
    /// 存为 `closed: true` 的 Polyline，不新增 ShapeType。
    Polygon,
    /// 徒手绘制（plan #10）：按住连续采样，释放定型为一条 `ItemKind::Freedraw` 墨迹。
    /// 对齐 Excalidraw freedraw（裸 P + 本项目 Num7）。
    Freehand,
    /// 文字（plan #22）：点画布即在落点起一段自由文本，起完即回 Select。
    /// 取代旧的「双击空白/线 → 新建文本便签」（双击手势留给元素编辑）。
    Text,
}

/// 画框比例 / 纸张预设（plan #3）。
///
/// - [`FramePreset::Ratio`]：纯演示比例——套用后保持画框当前**有效长边**长度不变，
///   只把短边调成目标比例（缩放观感稳定，不涉及 DPI）。
/// - [`FramePreset::Paper`]：纸张尺寸——固定像素绝对值（A4 按 **96 DPI** 换算：
///   210×297mm → 794×1123px）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum FramePreset {
    Ratio { w: f32, h: f32, label: T },
    Paper { w: f32, h: f32, label: T },
}

impl FramePreset {
    fn label(self) -> T {
        match self {
            FramePreset::Ratio { label, .. } | FramePreset::Paper { label, .. } => label,
        }
    }
}

/// 预设清单：5 个演示比例 + A4 竖/横两种纸张。
const FRAME_PRESETS: [FramePreset; 7] = [
    FramePreset::Ratio {
        w: 16.0,
        h: 9.0,
        label: T::Preset16x9,
    },
    FramePreset::Ratio {
        w: 16.0,
        h: 10.0,
        label: T::Preset16x10,
    },
    FramePreset::Ratio {
        w: 4.0,
        h: 3.0,
        label: T::Preset4x3,
    },
    FramePreset::Ratio {
        w: 3.0,
        h: 2.0,
        label: T::Preset3x2,
    },
    FramePreset::Ratio {
        w: 1.0,
        h: 1.0,
        label: T::Preset1x1,
    },
    FramePreset::Paper {
        w: 794.0,
        h: 1123.0,
        label: T::PresetA4Portrait,
    },
    FramePreset::Paper {
        w: 1123.0,
        h: 794.0,
        label: T::PresetA4Landscape,
    },
];

/// 全局画框比例预设（w:h 整数比，设置面板下拉用）。
/// 不含纸张预设——A4 是绝对像素尺寸，无法作为拖拽创建时的比例约束。
const FRAME_RATIO_PRESETS: [(u32, u32); 5] = [(16, 9), (16, 10), (4, 3), (3, 2), (1, 1)];

/// 应用运行模式。Present 为全屏幻灯片演示（Phase E）。
enum AppMode {
    Edit,
    Present {
        /// 按 number 排序、尺寸达标的画框 id 快照（进入时固化，退出前不刷新）。
        slides: Vec<ItemId>,
        /// 每个 slide 的成员快照（与 slides 等长，进入时预计算，翻页不重算）。
        members: Vec<Vec<ItemId>>,
        index: usize,
        /// 退出 Present 时恢复的进入前视口。
        saved_pan: CanvasVector,
        saved_zoom: f32,
    },
}

/// 拖拽状态机。
enum DragState {
    Idle,
    HandleTransform {
        item_id: ItemId,
        handle: Handle,
        start_screen: egui::Pos2,
        start_transform: preferz_core::Transform,
        start_corners: [CanvasPoint; 4],
        /// 自由文字拖缩放手柄时 = 起始 `font_size`（P2：文字缩放改字号而非
        /// `transform.scale`，需要它才能算出新字号）；非文字 / 绑定文字 / 旋转 = None。
        start_font_size: Option<f32>,
    },
    /// 多选群组统一缩放 / 旋转（用户拍板 2026-12-31）。
    ///
    /// 群组框恒为选区轴对齐 AABB；角手柄等比缩放（`plan_group_scale` 以对角点为
    /// 不动点），旋转手柄绕群组框中心旋转（`plan_group_rotate`，Ctrl 吸附 45°）。
    /// 选区含 Frame 时不显示旋转手柄（Frame 不参与旋转）。预览每帧先写回起始快照
    /// 再按当前指针重算（不累加），释放打包成一条 MultiCommand。
    GroupTransform {
        handle: Handle,
        start_screen: egui::Pos2,
        /// 参与项起始 transform（选区快照；绑定文字不在选区，随容器排版）。
        start_transforms: Vec<(ItemId, preferz_core::Transform)>,
        /// 参与自由文字起始字号（缩放改字号而非 transform.scale）。
        start_font_sizes: Vec<(ItemId, f32)>,
        /// 参与项起始 AABB 并集（缩放锚点 / 旋转中心由它推导）。
        start_bounds: CanvasRect,
    },
    MoveItems {
        start_canvas: CanvasPoint,
        start_transforms: Vec<(ItemId, preferz_core::Transform)>,
        /// 移动组内的线类快照（plan #14）：预览阶段对每条 Polyline 两端做吸附，
        /// 命中则贴边 + 绑定（直改），未命中则端点随线自由移动 + 解绑；
        /// 释放时把 points/binding 变更与 MoveItems 打包成一条 undo 记录。
        line_snaps: Vec<LineSnapState>,
        /// Ctrl+拖动复制：本次拖拽新建的副本 id。释放时按**最终位置**入 undo，
        /// 一次撤销即可撤掉整个「复制 + 移动」（plan.md 快赢项 #11）。
        duplicate_ids: Option<Vec<ItemId>>,
        /// 复制前的原选区（仅 `duplicate_ids = Some` 时有意义）。用于 Ctrl+点击
        /// 未移动时回滚选区——副本与原件重叠，应删掉副本并恢复原件选中。
        original_ids: Vec<ItemId>,
        /// Shift+按在**已选中**的 item 上：按下时先不取消选中，留给 `end_drag`
        /// 判定——没拖动就当作点击、取消选中；拖动了则是轴约束移动。
        /// 否则 Shift+拖动会被原有 toggle 逻辑直接取消选中，约束移动永远用不上。
        pending_deselect: Option<ItemId>,
    },
    /// 框选（spec L240）。空白处左键拖拽成矩形，Shift 加选。
    BoxSelect {
        start_canvas: CanvasPoint,
        current_canvas: CanvasPoint,
        additive: bool,
    },
    /// 用绘制工具拖拽创建 shape（两点式：start → current）。
    CreatingShape {
        shape_type: ShapeType,
        /// 线性对象工具的默认终点箭头（矩形族忽略）。
        end_arrow: Option<ArrowHeadStyle>,
        start: CanvasPoint,
        current: CanvasPoint,
        /// Shift 锁正方形/45° 方向。
        shift: bool,
        /// Ctrl 解锁椭圆（自由宽高比）；默认椭圆为正圆，与变换框行为一致。
        ctrl: bool,
    },
    /// 拖拽线性对象顶点控制点（Polyline 的 points 下标），预览直接改 points。
    LineEndpoint {
        item_id: ItemId,
        /// points 下标（任意顶点，开放折线/闭合多边形共用）。
        endpoint: usize,
        start_canvas: CanvasPoint,
        /// 拖拽开始前的点集快照：普通顶点拖拽 = 拖拽前 points（兼作 undo orig）；
        /// 段中点加点拖拽 = **插入前**的点集（undo 时恢复即移除新顶点）。
        start_points: Vec<(f32, f32)>,
        /// 被拖顶点在拖拽开始时的位置（加点拖拽时即段中点）。
        base_pos: (f32, f32),
        /// plan #4：Alt+按在**真实端点**（0/末点）上进入"延伸"模式——预览越过
        /// 触发阈值时在该端外侧插入一个复制顶点（原端点变成中间顶点），随后拖的
        /// 是新点；未越阈值就释放 = Alt+单击 → 删除所点顶点。
        alt_extend: bool,
        /// elbow 取向滞回状态的拖拽前快照（plan #21 DP-B）：仅 `ShapeType::Elbow`
        /// 端点拖拽预览会解析并写回新取向，释放时经
        /// `EditShapePoints::with_elbow_axis_change` 随点集同占一条 undo；非
        /// elbow 拖拽恒 `None`（无变更）。
        start_axis: Option<ElbowAxis>,
    },
    /// 拖拽 elbow 中间段（plan #24 阶段 D）：预览把该段临时固化进
    /// `fixed_segments`（路由绕其重算），释放入 `SetElbowFixedSegments`
    /// （skip_first_redo）。拖已固定段 = 更新其坐标；拖自由段 = 新增固定；
    /// 位移过小释放 = 还原无操作。段沿自身轴平移（垂直滑移），端点不动。
    ElbowSegment {
        item_id: ItemId,
        start_canvas: CanvasPoint,
        /// 被拖段拖拽开始时的两端点（item 局部坐标）。
        orig_start: (f32, f32),
        orig_end: (f32, f32),
        /// 该段拖拽开始时是否已是固定段。
        was_fixed: bool,
        /// 拖拽前完整固定段列表（undo old / 预览复位基准）。
        orig_fixed: Vec<ElbowFixedSegment>,
    },
    /// 用 Frame 工具拖拽创建画框（两点式：start → current）。
    CreatingFrame {
        start: CanvasPoint,
        current: CanvasPoint,
        /// Shift 临时解除全局比例锁定（拖拽中实时采样）。
        shift: bool,
    },
    /// 用多边形工具逐点点击创建（Phase I）。
    ///
    /// 与两点式工具不同：这是**多拍**交互——每次 pointer down 落一个顶点，
    /// 双击 / Enter 闭合收尾，Esc 取消。释放（pointer released）不结束，
    /// 否则点一下就断了。
    CreatingPolygon {
        /// 已落定的顶点（画布坐标）。
        points: Vec<CanvasPoint>,
        /// 当前指针位置（预览线段的浮动端点）。
        current: CanvasPoint,
        /// Shift 锁 45° 方向（作用于"上一个顶点 → current"这段）。
        shift: bool,
    },
    /// 徒手绘制（plan #10）：按住左键连续采样的原始画布点（含首点）。
    /// 释放时按速度→笔宽定锥形成 `ItemKind::Freedraw` 并 `AddItem` 入 undo。
    Drawing {
        /// 采样中心线点（画布坐标，按屏幕最小间距过滤）。
        raw: Vec<CanvasPoint>,
    },
}

/// 文本便签编辑状态（spec L243 P2-5）
/// `editing_item_id = None` 表示创建新文本（提交push `AddItem`）；
/// `Some(id)` 表示编辑现有 item（提交时 push `EditTextContent`）
/// Enter/失焦时提交，空内容在创建模式下丢弃，在编辑模式下不修改原 item
struct EditingText {
    editing_item_id: Option<ItemId>,
    canvas_pos: CanvasPoint,
    buffer: String,
    font_size: f32,
    color: [u8; 4],
    first_frame: bool,
    /// 绑定文本所属容器 id（None = 自由文本）。新创建绑定时在提交时写入。
    container_id: Option<ItemId>,
    /// 字体族（决定编辑 overlay 的 FontId）。
    font_family: FontFamily,
}

/// 端点吸附阈值（屏幕像素）。画布阈值 = `SNAP_THRESHOLD_PX / zoom`，随缩放保持手感一致。
const SNAP_THRESHOLD_PX: f32 = 10.0;

/// E7 对齐参考线吸附阈值（屏幕像素）。画布阈值 = `ALIGN_GUIDE_THRESHOLD_PX / zoom`，
/// 与端点吸附的 10px 相比略收紧，避免拖动时被过远的参考线拽走。
const ALIGN_GUIDE_THRESHOLD_PX: f32 = 6.0;

/// 拖拽位移超过该屏幕像素后才做对齐吸附（避免单击/微抖时闪现参考线）。
const ALIGN_GUIDE_MIN_MOVE_PX: f32 = 2.0;

/// HUD「+ / −」按钮每次点击的缩放倍率（以视口中心为锚点，乘法步进，与滚轮的
/// 相对手感一致）。1.1 → 每击 ±10%，从 100% 到 200% 约 8 击。
const ZOOM_BTN_FACTOR: f32 = 1.1;

/// 主菜单 ☰ 与下方工具栏之间的垂直间距（px）。
const MAIN_MENU_TOOLBAR_GAP: f32 = 6.0;

/// 右键菜单上下文类型（P0）：右键命中元素 = Element，命中空白 = Canvas。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextMenuKind {
    Canvas,
    Element,
}

/// 图片字节存储的共享句柄（app 缓存与格式转换 undo 命令共享同一份）。
pub(crate) type ImageBytesStore = Arc<std::sync::Mutex<HashMap<u64, Arc<Vec<u8>>>>>;

pub struct PReferZApp {
    /// 无头文档会话（Scene + ViewportState + UndoStack），定义在 preferz-core，
    /// UI 与 CLI 共享同一份领域状态与撤销语义。
    session: Session,
    /// 双击图片「适应视口」前的视口快照（zoom, pan）。
    /// 再次双击同一图片（已处于适配视图）时恢复到此视图（.issues #2）。
    view_fit_prev: Option<(f32, CanvasVector)>,
    /// 临时状态消息（已导），会在若干帧后清空，避免覆盖持续状态（B5）
    flash_status: Option<(String, std::time::Instant)>,
    /// HUD 缩放百分比输入框本帧是否持有键盘焦点。为真时 `handle_shortcuts` 直接
    /// 返回，避免回车提交缩放的同时被 `EditText`/`Confirm` 抢占（同 `editing_text` 守卫）。
    zoom_hud_focused: bool,
    /// HUD 缩放百分比是否处于输入态（右键点击数字进入，Enter/失焦提交，Esc 取消）。
    /// 平时显示为可左右拖动的数值标签。
    zoom_input_editing: bool,
    /// `flash()` 调用计数。用作 toast `Area` 的 Id 后缀，让每条新提示都重新走
    /// 一次 egui sizing pass（详见 `render_flash_toast`）。
    flash_seq: u64,
    context_menu_open: bool,
    context_menu_pos: egui::Pos2,
    /// 右键菜单上下文类型（P0）：右键命中元素 = Element，命中空白 = Canvas。
    context_menu_kind: ContextMenuKind,
    texture_cache: HashMap<u64, egui::TextureHandle>,
    /// 灰度纹理缓存（懒生成）。grayscale=true Pixmap 渲染时用此处的纹理
    grayscale_texture_cache: HashMap<u64, egui::TextureHandle>,
    /// G3 高清纹理 LOD 状态（放大超预览分辨率时后台重采样高清句柄，不改动 `texture_cache` 预览句柄）
    lod: lod::DisplayLodState,
    /// 原始图片字节缓存（texture_id 原始文件字节），保存时写 sqlar。
    /// `Arc<Mutex<..>>` 共享：保存时不再逐张 clone 图片字节进后台线程，
    /// 且批量格式转换命令（undo 栈内）可原地替换/恢复字节。
    image_data_cache: ImageBytesStore,
    /// 自上次保存以来新增/改写的图片 texture_id（只存在于内存，不持久化）。
    /// 普通保存只把这些脏条目写入 sqlar；另存为 / autosave 仍全量写入。
    dirty_images: HashSet<u64>,
    /// 最近一次普通保存快照的图片 id（成功落盘后从 `dirty_images` 移除；
    /// 保存途中新变脏的图保留）。
    pending_saved_images: HashSet<u64>,
    /// 解码后的 RGBA 像素缓存（texture_id → Arc 共享字节，副本零拷贝共用），用于懒生成灰度纹理 + 颜色采样
    rgba_pixel_cache: HashMap<u64, std::sync::Arc<Vec<u8>>>,
    /// RGBA 像素尺寸（texture_id (w, h)），用于灰度生成和颜色采样
    rgba_size_cache: HashMap<u64, (u32, u32)>,
    next_texture_id: u64,
    pending_import: Vec<PathBuf>,
    transform_handles: TransformHandles,
    /// 当前激活工具。
    tool: Tool,
    /// 绘制形状默认描边样式（样式面板 A8 可调）。
    default_stroke: StrokeStyle,
    /// 绘制形状默认填充色（`None` = 跟随描边色；默认样式侧栏可调）。
    default_fill: Option<[u8; 4]>,
    /// 绘制形状默认填充样式（`None` = 无填充；Excalidraw 四态默认，默认样式侧栏可调）。
    default_fill_style: Option<FillStyle>,
    /// 新建形状默认手绘风抖动档位（plan #3；默认样式侧栏可调）。
    default_sloppiness: Sloppiness,
    /// 默认风格总开关（草绘/规整），切换时一键覆盖上述两个默认档；
    /// 持久化到 config.json，启动时按预设推导初始档位。
    default_style: DefaultStylePreset,
    /// 新建文本默认字体族（默认风格总开关控制；选中项仍可在属性面板单独改）。
    default_font_family: FontFamily,
    drag: DragState,
    /// 端点拖拽中暂存的绑定目标（plan #5）：拖到形状轮廓上则记 `(端点下标, 形状id)`，
    /// 释放时写入 item 的 `start_binding`/`end_binding`；拖离则记 `None`（解绑）。
    /// 三元组：`(端点索引, 目标 id, 锚点)`——锚点为贴合点在目标局部系的坐标，
    /// 移动目标时端点按锚点重算，钉在同一表面点（Excalidraw 语义）。
    pending_endpoint_binding: Option<PendingEndpointBinding>,
    /// 端点吸附高亮：当前吸附到的形状 id（拖拽预览时实时更新），用于渲染高亮描边。
    snap_highlight: Option<ItemId>,
    /// E7 拖拽对齐参考线：当前吸附命中的参考线（拖拽预览时实时更新，释放清空）。
    align_guides: Vec<AlignGuide>,
    /// 文本便签编辑状态（None = 无编辑）
    editing_text: Option<EditingText>,
    /// 画框编号编辑状态（Phase D）：Some(frame_id) 时显示左上角小输入框。
    editing_frame_number: Option<ItemId>,
    /// 画框编号编辑输入缓冲区。
    frame_number_buf: String,
    /// 运行模式：编辑 / 全屏幻灯片演示（Phase E）。
    app_mode: AppMode,
    /// Present 翻页过渡目标视口（zoom, pan），Some 时逐帧指数插值。
    present_anim: Option<(f32, CanvasVector)>,
    /// 当前打开的文件路径（保存时若 None 则弹出对话框）
    current_file: Option<PathBuf>,
    /// 帮助实例标记（`--help-doc` 启动，见 `new_help_doc`）：窗口标题固定为
    /// "PReferZ Help"，不因 `current_file` 恒为 None 显示成「未命名」。
    is_help_doc: bool,
    /// 最近一次下发给窗口的标题：仅当按当前状态算出的标题与它不同才发
    /// `ViewportCommand::Title`（避免每帧触发 winit `set_title`）。
    last_window_title: String,
    /// 当前磁盘文档的跨进程写锁状态（ADR-0009 / T1）：生命周期跟随
    /// `current_file`——打开/切换文档时经 `acquire_doc_lock` 获取；新建画布
    /// 释放；窗口关闭随 App Drop 自动释放。只读态 UI 与保存拦截见 T2。
    doc_lock: DocLockState,
    /// 应用内剪贴板缓冲（Ctrl+C / Ctrl+X 存选中项快照）。单张图片时同时写系统
    /// 剪贴板；粘贴优先级由 CB1 变更序号仲裁（外部没动系统剪贴板 → 本缓冲优先，
    /// 外部改过 → 系统剪贴板优先，系统无可粘贴内容再回退本缓冲）。
    /// 存原位置快照，粘贴时分配新 id 并重定位到鼠标处。
    clipboard_items: Vec<Item>,
    /// `copy_selected` 完成写入后的系统剪贴板变更令牌（CB1：序列号 + WM_CLIPBOARDUPDATE
    /// 计数）。外部改写系统剪贴板（含 Win+V 延迟渲染）后令牌变化，与本字段不等即说明内部缓冲已过期。
    clipboard_token_at_copy: Option<crate::clipboard_token::ClipboardToken>,
    /// `Ctrl+V` 本次手势是否已在按下沿触发过（CB3 防双粘 / 防连发）；松开 V 时清零。
    paste_press_consumed: bool,
    /// 待粘贴的图表数据（plan #8）：系统剪贴板文本解析为 2 列数值后暂存，
    /// 等用户在「柱状/折线/取消」选择浮层里拍板；`None` = 无待决数据。
    pending_chart: Option<PendingChartData>,
    /// mermaid 输入弹窗是否打开（plan #9）。
    mermaid_open: bool,
    /// mermaid 输入弹窗的文本缓冲。
    mermaid_buf: String,
    /// 自动保存开关（plan #5，config.json 持久化，默认开）。
    autosave_enabled: bool,
    /// 自动保存 debounce 间隔秒数（plan #5，整分钟秒数，默认 60，最小 60）。
    autosave_interval: u32,
    /// 自动保存 debounce 计时起点（plan #5）：最近一次变更的时刻；
    /// `None` = 无待备份变更（刚备份过 / 刚保存过 / 尚未变更过）。
    autosave_dirty_since: Option<std::time::Instant>,
    /// 待提示恢复的自动保存文件（plan #5）：打开 `.prz` 时检测到较新的
    /// `.prz.autosave` 则暂存其路径，弹「恢复/忽略」。
    pending_autosave_restore: Option<PathBuf>,
    /// 正在从 `.autosave` 恢复（plan #5）：Some(原 `.prz` 路径)。加载完成后
    /// current_file 仍指向原文件、内容视作未保存（dirty）。
    restoring_from_autosave: Option<PathBuf>,
    /// 只读态弹窗（ADR-0009 / T2）：Notice / SaveBlocked / UpgradeConflict。
    readonly_prompt: ReadOnlyPrompt,
    /// 已对哪个路径弹过只读「一次性提示」：同一文档重载/重复 finish_load 不重弹。
    readonly_notice_seen: Option<PathBuf>,
    /// 打开文档完成时记录的磁盘签名（mtime + len + SQLite change counter）：
    /// 重新检测升级可写时据此判断只读期间磁盘是否被改过；T3 跟随同步以它为
    /// 「已加载基线」比对磁盘变化。
    doc_disk_sig: Option<DiskSig>,
    /// 只读窗口跟随同步运行态（ADR-0009 / T3）：轮询节流、防抖候选、稍后忽略、
    /// 失败退避、忙时暂存的待应用结果。
    doc_sync: DocSyncState,
    /// 后台任务（导入解/ 文件加载 / 文件保存）
    bg_ops: BackgroundOps,
    /// 颜色采样模式（spec §2.2 颜色采样）。true 时鼠标在 Pixmap 上读取像RGB 显示
    color_picker_active: bool,
    /// 最近一次采样的颜色结果（取色器模式下持续更新）
    color_sample: Option<ColorSample>,
    /// 裁剪模式（spec §2.2 裁剪）。Some(item_id) 时该 item 进入裁剪交互模式
    crop_mode: Option<CropMode>,
    /// 设置面板是否打开（Phase 6 §2.3，简化版：仅排列间距 + 主题切换）
    settings_open: bool,
    /// 「关于」窗口开关（菜单项打开，显示当前版本）。
    about_open: bool,
    /// 「关于」窗口检查更新状态（手动触发，不自动联网）。
    update_status: UpdateStatus,
    /// 检查更新后台通道（结果回包后置空）。
    update_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// 左侧工具栏是否可见（Blender 同款 `T` 切换）。
    toolbar_visible: bool,
    /// 右侧属性栏是否可见（Blender 同款 `N` 切换）。
    props_visible: bool,
    /// 工具栏滑入滑出动画进度（0=完全隐藏，1=完全显示）。每帧向
    /// `toolbar_visible` 缓动，渲染时用 smoothstep 缓动偏移量。
    toolbar_anim: f32,
    /// 属性栏滑入滑出动画进度（同 `toolbar_anim`）。
    props_anim: f32,
    /// 排列间距（设置面板可调）
    arrange_spacing: f32,
    /// 全局画框比例（w:h 整数比，设置面板可调，config.json 持久化）。
    /// `None` = 自由（不锁定，行为同旧版）。新建画框拖拽时按此锁定比例；
    /// 「跟随全局」的画框在全局比例变更时联动重算尺寸（一条 undo）。
    frame_ratio: Option<(u32, u32)>,
    /// 画布是否有未保存修改（用于关闭/新建时提示保存）。
    dirty: bool,
    /// 待处理的关闭/新建请求（弹保存确认对话框）。
    /// `Close` = 关闭窗口，`NewCanvas` = 新建画布
    pending_save_prompt: Option<SavePromptAction>,
    /// 窗口置顶开关（Phase 6 §2.3 始终置顶）。
    always_on_top: bool,
    /// 窗口无边框开关（Phase 6 §2.3 无边框悬浮模式）。
    frameless: bool,
    /// 画布背景不透明度（0.1~1.0）。配透明窗口实现悬浮看图效果。
    bg_alpha: f32,
    /// 纯净视图（隐藏主菜单/工具栏/属性栏/HUD；会话态，不持久化、不进 undo）。
    pure_view: bool,
    /// 纯净视图进入时刻（用于底部 3 秒短暂退出提示）。
    pure_view_entered_at: Option<std::time::Instant>,
    /// 系统全屏本地回退跟踪（`i.viewport().fullscreen` 为 None 的平台用）。
    fullscreen_local: bool,
    /// 编辑画布自定义纯色底色（None = 跟随主题，config.json 全局持久化）。
    canvas_bg_custom: Option<[u8; 3]>,
    /// 编辑画布透明棋盘格开关（config.json 全局持久化）。
    canvas_checkerboard: bool,
    /// 棋盘格平铺纹理（Repeat 寻址 16×16，单 quad 绘制，避免数千矩形形参）。
    canvas_checker_tex: Option<egui::TextureHandle>,
    /// 取色器最近一次成功写入系统剪贴板的色值 HEX 与写入后的剪贴板令牌（E5 防误粘文本便签）。
    last_copied_color_hex: Option<(String, crate::clipboard_token::ClipboardToken)>,
    /// 画布级防误触锁（会话态；不写 .prz / config，不进 undo）。开启时清空选区、
    /// 左键拖动画布平移视图，编辑类快捷键与鼠标手势全部拦截。
    canvas_locked: bool,
    /// UI 语言（默认英文，设置面板可切换中文，持久化到 config.json）。
    lang: Lang,
    /// 键盘快捷键映射（可在设置面板重绑定，持久化到 config.json）。
    keymap: Keymap,
    /// 明暗主题（Light/Dark/Auto），持久化到 config.json（Phase G）。
    theme: ThemeMode,
    /// 最近文件列表（Phase 6 §2.3 欢迎页）。
    recent_files: Vec<PathBuf>,
    /// 欢迎页点击的最近文件路径（待处理）。
    pending_open_recent: Option<PathBuf>,
    /// 欢迎页 logo 纹理（懒加载，复用 assets/icon.png）。
    logo_texture: Option<egui::TextureHandle>,
    /// 属性侧栏里进行中的连续编辑（滑块/取色器拖动中的旧值快照，Phase H）。
    /// `Some` 表示有一段尚未入栈的连续改动，见 [`PropEdit`]。
    prop_edit_pending: Option<PropEdit>,
    /// 文字测量缓存键（P0）：`update_text_measured_sizes` 每帧与当前排版输入比较，
    /// 相等才跳过重排。键控取代"写入路径手工清 measured_size"（见 `text_edit.rs`）。
    text_measure_cache: HashMap<ItemId, text_edit::TextMeasureKey>,
    /// 本帧是否有属性控件在变更（Phase H）。面板末尾据此决定是否提交
    /// 待合并的连续编辑——必须整帧没人变才提交，否则同一帧内后一个
    /// 未变化的控件会把前一个控件的编辑提前结算掉。
    prop_changed_this_frame: bool,
    /// 目录导出格式选择小窗（导出选中图片到目录…）：无选中=全部图片。
    export_images_dialog: Option<ExportImagesDialogState>,
    /// 「粘贴为」小窗是否打开（Ctrl+Alt+C）。
    paste_as_open: bool,
    /// 最近一次「粘贴为」选择的格式（会话内记忆）。
    last_paste_format: ExportFormat,
    /// 导出选区对话框（Ctrl+Shift+E）：状态 + 透明背景开关 + 打开时捕获的选区。
    export_dialog: ExportDialogState,
    /// 离屏导出用的字体定义缓存（首次打开对话框时解压构建，约 27MB）。
    export_fonts: Option<egui::FontDefinitions>,
    /// 元素超链接 badge 的屏幕矩形（plan #6）：render_scene 每帧重建，
    /// 供按下守卫（点击 badge 不启动拖拽）与光标形态（PointingHand）使用。
    link_badge_rects: Vec<(ItemId, egui::Rect)>,
    /// badge 点击待处理的 item id（render 中点击、ui 末尾统一打开）。
    pending_link_open: Option<ItemId>,
    /// 属性面板链接输入框是否持焦（防按键派发抢键，同 zoom_hud_focused）。
    link_input_focused: bool,
    /// GUI 内嵌 MCP 监听（`preferz-cli --mcp` 代理桥的目标端）：
    /// agent 客户端的工具调用实时操作本窗口的画布。
    /// `None` = config 关闭或启动失败（端口/握手文件）。
    mcp: Option<mcp_serve::McpServe>,
    /// MCP 截图等待队列：`poll_mcp` 截获 screenshot 请求后调
    /// `Context::request_screenshot` 挂一次性回调，eframe 在下一帧渲染完成后
    /// 回调它并直接回包；本队列只用于超时兜底（见 `mcp_serve::PendingScreenshot`）。
    mcp_pending_shots: Vec<mcp_serve::PendingScreenshot>,
}

/// 保存提示对话框的触发场景#[derive(Clone, Copy, PartialEq)]
enum SavePromptAction {
    /// 用户点了窗口关闭按钮
    Close,
    /// 用户点了新建画布（Ctrl+N）
    NewCanvas,
}

/// 当前磁盘文档的跨进程写锁状态（ADR-0009 / T1）。
#[derive(Debug)]
pub(crate) enum DocLockState {
    /// 当前没有指向磁盘文档（欢迎页 / 新建空白 / 内嵌帮助）
    NoDocument,
    /// 本窗口持有排他写锁（写权）
    Writable(DocLock),
    /// 写锁被另一进程持有：只读态（T2 接只读横幅、保存拦截与升级可写）
    ReadOnly { holder: Option<LockOwner> },
    /// 锁文件无法打开/创建（IO 错误）：降级为不加锁可写（保持旧行为）
    Unavailable,
}

/// 自动保存文件后缀（plan #5）：`foo.prz` → `foo.prz.autosave`。
const AUTOSAVE_SUFFIX: &str = ".autosave";

/// `.prz` 路径 → 对应自动保存路径（原路径追加 `.autosave`）。
pub(crate) fn autosave_path_for(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(AUTOSAVE_SUFFIX);
    PathBuf::from(s)
}

/// 只读窗口本地草稿自动保存标记（ADR-0009 / T2）：
/// `foo.prz` → `foo.prz.ro-autosave-<pid>`，与写作窗口的规范 `.autosave`
/// 互不覆盖；`newer_autosave_for` 只扫规范 `.autosave`，不认这种草稿。
const READONLY_AUTOSAVE_MARK: &str = ".ro-autosave-";

/// `.prz` 路径 → 只读窗口本地草稿路径（追加 `.ro-autosave-<pid>`）。
pub(crate) fn readonly_autosave_path_for(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(READONLY_AUTOSAVE_MARK);
    s.push(std::process::id().to_string());
    PathBuf::from(s)
}

/// 是否自动保存类后台备份路径：规范 `.prz.autosave` 或只读窗口草稿
/// `.prz.ro-autosave-<pid>`。保存结果据此分流（静默、不改 current_file）。
pub(crate) fn is_autosave_like_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    if s.ends_with(AUTOSAVE_SUFFIX) {
        return true;
    }
    s.rsplit_once(READONLY_AUTOSAVE_MARK)
        .is_some_and(|(_, tail)| !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()))
}

/// 手动保存成功后清理过期的备份旁车（plan #5 后续）：原文件已落盘，
/// 备份不再有意义。规范 `.autosave` 与本窗口的只读草稿都清；文件不存在
/// 或删除失败均静默忽略。
fn remove_stale_autosave(path: &Path) {
    let _ = std::fs::remove_file(autosave_path_for(path));
    let _ = std::fs::remove_file(readonly_autosave_path_for(path));
}

/// 找 `path` 的**较新**自动保存备份：`.autosave` 存在且 mtime 晚于原文件时
/// 返回其路径；原文件 mtime 不可得时只要有备份就提示；否则 None。
pub(crate) fn newer_autosave_for(path: &Path) -> Option<PathBuf> {
    let auto = autosave_path_for(path);
    let auto_mtime = std::fs::metadata(&auto).and_then(|m| m.modified()).ok()?;
    match std::fs::metadata(path).and_then(|m| m.modified()) {
        Ok(orig_mtime) if auto_mtime > orig_mtime => Some(auto),
        Ok(_) => None,
        Err(_) => Some(auto),
    }
}

/// 端点拖拽中暂存的绑定：`(端点索引, 目标 id, 锚点)`。
type PendingEndpointBinding = (usize, ItemId, Option<(f32, f32)>);

/// 待粘贴的图表数据（plan #8）：`parse_two_column_data` 解析成功后的暂存，
/// 选择浮层拍板柱状/折线后才生成 item，取消则丢弃。
struct PendingChartData {
    labels: Vec<String>,
    values: Vec<f32>,
}
/// 端点吸附命中时的换算结果：`(目标 id, 线局部坐标)`。
type SnapHitLocal = (ItemId, (f32, f32));

/// 移动整条线时的吸附快照（plan #14）：begin_drag 时对移动组内的每条
/// Polyline 记下初始 points 与绑定，供预览复位与释放时生成 EditShapePoints。
/// elbow 另记取向快照（plan #21 DP-B）：预览刷新取向后随点集入同一条 undo。
#[derive(Clone)]
struct LineSnapState {
    line_id: ItemId,
    start_points: Vec<(f32, f32)>,
    start_start_binding: Option<EndpointBinding>,
    start_end_binding: Option<EndpointBinding>,
    start_axis: Option<ElbowAxis>,
}

/// 裁剪模式状态（spec §2.2 裁剪）。
#[derive(Clone)]
struct CropMode {
    item_id: ItemId,
    /// 当前正在编辑的裁剪矩形（item 局部空间像素坐标）
    rect: CropRect,
    /// 拖拽中的角点（None = 未拖拽）
    dragging: Option<CropHandle>,
    /// 进入裁剪模式前的原始 crop（Esc 取消时恢复）
    original: Option<CropRect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CropHandle {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// 默认风格总开关（2026-09-28，Excalidraw 出厂观感对齐）。
///
/// 只约束**新建元素**的默认档，不影响已有元素；切换时一键覆盖
/// `default_sloppiness` 与 `default_font_family`，会话内仍可在
/// 「新建元素默认样式」侧栏微调 sloppiness。持久化到 config.json。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub(crate) enum DefaultStylePreset {
    /// 规整：精确线条（sloppiness Off）+ 黑体（思源黑体）。
    Clean,
    /// 草绘（出厂默认）：中等手绘抖动（Artist）+ 手写体（851远星夜行）。
    #[default]
    Sketch,
}

impl DefaultStylePreset {
    /// 该预设对应的默认手绘风档位。
    pub(crate) fn sloppiness(self) -> Sloppiness {
        match self {
            DefaultStylePreset::Clean => Sloppiness::Off,
            DefaultStylePreset::Sketch => Sloppiness::Artist,
        }
    }

    /// 该预设对应的默认文字字体族。
    pub(crate) fn font_family(self) -> FontFamily {
        match self {
            DefaultStylePreset::Clean => FontFamily::Normal,
            DefaultStylePreset::Sketch => FontFamily::Handwriting,
        }
    }

    /// 应用预设：覆盖当前的新建默认档（设置面板一键切换入口）。
    pub(crate) fn apply_to(&self, sloppiness: &mut Sloppiness, font_family: &mut FontFamily) {
        *sloppiness = self.sloppiness();
        *font_family = self.font_family();
    }
}

// ─────────────────────────── 属性侧栏（Phase H） ───────────────────────────

/// 多选属性的取值结果（D3）。
///
/// Excalidraw 同款语义：所有选中项一致则显示该值；不一致时仍显示一个代表值
/// （首个持有该属性的 item 的值），但修改会**批量应用到所有选中项**，
/// 而不是禁用控件——禁用会让"统一改成同一个值"这件最常见的事做不了。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prop<T> {
    /// 所有选中项一致。
    Same(T),
    /// 值不一致；携带首个持有该属性的 item 的值，仅供显示。
    Mixed(T),
}

impl<T: Copy> Prop<T> {
    fn value(self) -> T {
        match self {
            Prop::Same(v) | Prop::Mixed(v) => v,
        }
    }

    fn is_mixed(self) -> bool {
        matches!(self, Prop::Mixed(_))
    }
}

/// 取选中项某属性的交集：`read` 返回 `None` 表示该 item 没有这个属性（跳过）。
/// 没有任何选中项持有该属性时返回 `None`，调用方据此隐藏该控件。
fn prop<T: PartialEq + Copy>(
    scene: &Scene,
    ids: &[ItemId],
    read: impl Fn(&Item) -> Option<T>,
) -> Option<Prop<T>> {
    let mut first: Option<T> = None;
    let mut mixed = false;
    for id in ids {
        let Some(item) = scene.get_item(id) else {
            continue;
        };
        let Some(v) = read(item) else { continue };
        match first {
            None => first = Some(v),
            Some(f) if f == v => {}
            Some(_) => mixed = true,
        }
    }
    first.map(|f| if mixed { Prop::Mixed(f) } else { Prop::Same(f) })
}

/// 待合并成一条 undo 命令的连续编辑（Phase H）。
///
/// egui 的滑块 / 取色器在拖动期间**每帧**都报 `changed()`，逐帧入栈会把 undo 历史冲垮。
/// 故变更期间直接改 item（不入栈）并记下起始快照，变更停止后的第一帧
/// 用「变更前 → 当前」合成**一条**批量命令——整段拖动一次 undo。
struct PropEdit {
    kind: PropKind,
    items: Vec<(ItemId, PropValue)>,
}

/// 连续编辑涉及的属性种类；决定合成哪条批量命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PropKind {
    /// 描边（颜色 / 线宽 / 线型任一变化都整份快照）。
    Stroke,
    /// 填充色。
    Fill,
    /// 矩形圆角比例。
    Roundness,
    /// 文字样式（字号 / 颜色 / 背景整份快照）。
    TextStyle,
    /// 图片样式（不透明度 / 灰度整份快照）。
    Pixmap,
    /// 墨迹样式（plan #10：颜色 / 基准笔宽整份快照）。
    Freedraw,
}

/// 属性值的统一载体：让 [`PropEdit`] 不必为每种属性各写一个类型。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PropValue {
    Float(f32),
    Stroke(StrokeStyle),
    Fill(FillState),
    Text(TextStyle),
    Pixmap(PixmapStyle),
    Freedraw(FreedrawStyle),
}

/// 用「变更前快照 + 当前 scene 值」合成一条批量命令。
///
/// 返回 `None` 表示没有有效条目（item 已被删除、或快照与 item 当前类型对不上），
/// 此时不入栈，免得 undo 历史里塞进一条什么都没做的记录。
fn prop_cmd(pending: PropEdit, scene: &Scene) -> Option<Box<dyn Command>> {
    match pending.kind {
        PropKind::Stroke => {
            // 分流：各类样式快照（描边 / 墨迹 / 文字 / 联动填充）混在同一 pending 里，
            // 按值类型拆成各自的批量命令，最后打包成一条 MultiCommand
            // （改描边色 → 填充色 / 绑定文字色联动；跨类型公共属性编辑同走此路，
            // 形状+墨迹+文字一次改色整批一条 undo）。
            let mut strokes = Vec::new();
            let mut freedraws = Vec::new();
            let mut texts = Vec::new();
            let mut fills = Vec::new();
            for (id, old) in &pending.items {
                let Some(item) = scene.get_item(id) else {
                    continue;
                };
                match (old, &item.kind) {
                    (PropValue::Stroke(old), ItemKind::Shape { stroke, .. }) => {
                        strokes.push((*id, *old, *stroke));
                    }
                    (
                        PropValue::Freedraw(old),
                        ItemKind::Freedraw {
                            color,
                            stroke_width,
                            ..
                        },
                    ) => {
                        freedraws.push((
                            *id,
                            *old,
                            FreedrawStyle {
                                color: *color,
                                stroke_width: *stroke_width,
                            },
                        ));
                    }
                    (PropValue::Text(old), ItemKind::Text { .. }) => {
                        if let Some(cur) = item.kind.text_style() {
                            texts.push((*id, *old, cur));
                        }
                    }
                    (
                        PropValue::Fill(old),
                        ItemKind::Shape {
                            fill,
                            fill_style,
                            fill_follow_stroke,
                            ..
                        },
                    ) => {
                        fills.push((
                            *id,
                            *old,
                            FillState {
                                color: *fill,
                                style: *fill_style,
                                follow_stroke: *fill_follow_stroke,
                            },
                        ));
                    }
                    _ => {}
                }
            }
            let mut cmds: Vec<Box<dyn Command>> = Vec::new();
            if !strokes.is_empty() {
                cmds.push(Box::new(
                    SetStrokeStyle::new_batch(strokes).with_preview_applied(true),
                ));
            }
            if !freedraws.is_empty() {
                cmds.push(Box::new(
                    SetFreedrawStyle::new_batch(freedraws).with_preview_applied(true),
                ));
            }
            if !texts.is_empty() {
                cmds.push(Box::new(
                    SetTextStyle::new_batch(texts).with_preview_applied(true),
                ));
            }
            if !fills.is_empty() {
                cmds.push(Box::new(
                    SetShapeFill::new_batch(fills).with_preview_applied(true),
                ));
            }
            match cmds.len() {
                0 => None,
                1 => Some(cmds.pop().expect("len == 1")),
                _ => Some(Box::new(MultiCommand::new(cmds))),
            }
        }
        PropKind::Fill => {
            let items: Vec<FillChange> = pending
                .items
                .iter()
                .filter_map(|(id, old)| match (old, scene.get_item(id)) {
                    (PropValue::Fill(old), Some(item)) => match &item.kind {
                        ItemKind::Shape {
                            fill,
                            fill_style,
                            fill_follow_stroke,
                            ..
                        } => Some((
                            *id,
                            *old,
                            FillState {
                                color: *fill,
                                style: *fill_style,
                                follow_stroke: *fill_follow_stroke,
                            },
                        )),
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            (!items.is_empty()).then(|| {
                Box::new(SetShapeFill::new_batch(items).with_preview_applied(true))
                    as Box<dyn Command>
            })
        }
        PropKind::Roundness => {
            let items: Vec<(ItemId, f32, f32)> = pending
                .items
                .iter()
                .filter_map(|(id, old)| match (old, scene.get_item(id)) {
                    (PropValue::Float(old), Some(item)) => match &item.kind {
                        ItemKind::Shape { roundness, .. } => Some((*id, *old, *roundness)),
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            (!items.is_empty()).then(|| {
                Box::new(SetRoundness::new_batch(items).with_preview_applied(true))
                    as Box<dyn Command>
            })
        }
        PropKind::TextStyle => {
            let items: Vec<(ItemId, TextStyle, TextStyle)> = pending
                .items
                .iter()
                .filter_map(|(id, old)| match (old, scene.get_item(id)) {
                    (PropValue::Text(old), Some(item)) => {
                        item.kind.text_style().map(|new| (*id, *old, new))
                    }
                    _ => None,
                })
                .collect();
            (!items.is_empty()).then(|| {
                Box::new(SetTextStyle::new_batch(items).with_preview_applied(true))
                    as Box<dyn Command>
            })
        }
        PropKind::Pixmap => {
            let items: Vec<(ItemId, PixmapStyle, PixmapStyle)> = pending
                .items
                .iter()
                .filter_map(|(id, old)| match (old, scene.get_item(id)) {
                    (PropValue::Pixmap(old), Some(item)) => match &item.kind {
                        ItemKind::Pixmap {
                            opacity, grayscale, ..
                        } => Some((
                            *id,
                            *old,
                            PixmapStyle {
                                opacity: *opacity,
                                grayscale: *grayscale,
                            },
                        )),
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            (!items.is_empty()).then(|| {
                Box::new(SetPixmapStyle::new_batch(items).with_preview_applied(true))
                    as Box<dyn Command>
            })
        }
        PropKind::Freedraw => {
            let items: Vec<(ItemId, FreedrawStyle, FreedrawStyle)> = pending
                .items
                .iter()
                .filter_map(|(id, old)| match (old, scene.get_item(id)) {
                    (PropValue::Freedraw(old), Some(item)) => match &item.kind {
                        ItemKind::Freedraw {
                            stroke_width,
                            color,
                            ..
                        } => Some((
                            *id,
                            *old,
                            FreedrawStyle {
                                color: *color,
                                stroke_width: *stroke_width,
                            },
                        )),
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            (!items.is_empty()).then(|| {
                Box::new(SetFreedrawStyle::new_batch(items).with_preview_applied(true))
                    as Box<dyn Command>
            })
        }
    }
}

impl PReferZApp {
    pub fn new() -> Self {
        // 只加载一次：lang 与 keymap 同源
        let cfg = load_config();
        Self {
            session: Session::new(),
            view_fit_prev: None,
            flash_status: None,
            zoom_hud_focused: false,
            zoom_input_editing: false,
            flash_seq: 0,
            context_menu_open: false,
            context_menu_kind: ContextMenuKind::Canvas,
            pending_endpoint_binding: None,
            snap_highlight: None,
            align_guides: Vec::new(),
            context_menu_pos: egui::Pos2::ZERO,
            texture_cache: HashMap::new(),
            grayscale_texture_cache: HashMap::new(),
            lod: lod::DisplayLodState::default(),
            image_data_cache: Arc::new(std::sync::Mutex::new(HashMap::new())),
            dirty_images: HashSet::new(),
            pending_saved_images: HashSet::new(),
            rgba_pixel_cache: HashMap::new(),
            rgba_size_cache: HashMap::new(),
            next_texture_id: 1,
            pending_import: Vec::new(),
            transform_handles: TransformHandles::new(),
            tool: Tool::Select,
            default_stroke: {
                // 元素颜色存基色空间，暗色渲染时才套滤镜（color_space）；
                // 因此默认墨色不随主题翻转。
                StrokeStyle {
                    color: preferz_core::color_space::DEFAULT_INK_RGBA,
                    ..Default::default()
                }
            },
            default_fill: None,
            default_fill_style: None,
            // 默认风格总开关（2026-09-28）：出厂默认草绘，与 Excalidraw 观感一致。
            // 会话内可在默认样式侧栏微调 sloppiness，但启动档位始终由预设推导。
            default_style: cfg.default_style,
            default_sloppiness: cfg.default_style.sloppiness(),
            default_font_family: cfg.default_style.font_family(),
            drag: DragState::Idle,
            editing_text: None,
            editing_frame_number: None,
            frame_number_buf: String::new(),
            app_mode: AppMode::Edit,
            present_anim: None,
            current_file: None,
            is_help_doc: false,
            last_window_title: String::new(),
            doc_lock: DocLockState::NoDocument,
            clipboard_items: Vec::new(),
            clipboard_token_at_copy: None,
            paste_press_consumed: false,
            pending_chart: None,
            mermaid_open: false,
            mermaid_buf: String::new(),
            autosave_enabled: cfg.autosave_enabled,
            autosave_interval: normalize_autosave_interval(cfg.autosave_interval),
            autosave_dirty_since: None,
            pending_autosave_restore: None,
            restoring_from_autosave: None,
            readonly_prompt: ReadOnlyPrompt::None,
            readonly_notice_seen: None,
            doc_disk_sig: None,
            doc_sync: DocSyncState::default(),
            bg_ops: BackgroundOps::default(),
            color_picker_active: false,
            color_sample: None,
            crop_mode: None,
            settings_open: false,
            about_open: false,
            update_status: UpdateStatus::Idle,
            update_rx: None,
            toolbar_visible: true,
            props_visible: true,
            toolbar_anim: 1.0,
            props_anim: 1.0,
            arrange_spacing: 16.0,
            frame_ratio: cfg.frame_ratio,
            dirty: false,
            pending_save_prompt: None,
            always_on_top: false,
            frameless: false,
            bg_alpha: 1.0,
            pure_view: false,
            pure_view_entered_at: None,
            fullscreen_local: false,
            canvas_bg_custom: cfg.canvas_bg_custom,
            canvas_checkerboard: cfg.canvas_checkerboard,
            canvas_checker_tex: None,
            last_copied_color_hex: None,
            canvas_locked: false,
            lang: cfg.lang,
            // 恒用出厂默认（Phase K 数字快捷键修复）：D6 移除改绑入口后，持久化的
            // keymap 只可能是旧版本的过期默认表——`from_partial` 只补缺失动作，
            // 老配置里全量存在（如 ToolRect 只有 R 没有 Num2），会把新默认值永久
            // 挡在门外。字段仍保留在 Config 里以便兼容解析，但不再消费。
            keymap: Keymap::new(),
            theme: cfg.theme,
            recent_files: load_recent_files(),
            pending_open_recent: None,
            logo_texture: None,
            prop_edit_pending: None,
            prop_changed_this_frame: false,
            text_measure_cache: HashMap::new(),
            export_dialog: ExportDialogState::default(),
            export_images_dialog: None,
            paste_as_open: false,
            last_paste_format: ExportFormat::Png,
            export_fonts: None,
            link_badge_rects: Vec::new(),
            pending_link_open: None,
            link_input_focused: false,
            // 单测不启动内嵌监听：一个测试进程里会有几十个 App 实例同时存在，
            // 它们会互相争抢同一个握手文件（真机上是「多窗口」语义，在这里只会
            // 让实例们互相把对方判成「他人活跃」而默认关闭 MCP）。MCP 的状态机与
            // 连接处理由 `mcp_serve` 单测直接驱动，不依赖 `new()` 这条入口。
            mcp: if cfg.mcp_listen && !cfg!(test) {
                let serve = mcp_serve::McpServe::start();
                if serve.is_none() {
                    log::warn!("内嵌 MCP 监听启动失败（端口或握手文件不可写）");
                }
                serve
            } else {
                None
            },
            mcp_pending_shots: Vec::new(),
        }
    }

    /// 帮助文档实例构造（plan #25）：`--help-doc` 启动时加载内嵌 help.prz。
    ///
    /// 与 [`Self::new`] 唯一差异是初始场景来自内嵌字节，且 `current_file`
    /// 保持 None——这是沙箱语义的支点：修改只活在内存（下次打开还原），
    /// Ctrl+S 经既有 fallthrough 自然落到「另存为」，recent/autosave 全部
    /// 天然不触发，无需任何门禁。加载失败仅记日志并留空画布（不 flash：
    /// 首帧即弹提示观感差）。
    pub fn new_help_doc(ctx: &egui::Context) -> Self {
        let mut app = Self::new();
        // 标题固定为 "PReferZ Help"（见 `window_title`）：帮助实例不走文件路径。
        app.is_help_doc = true;
        app.load_embedded_help(ctx);
        app
    }

    /// 位置参数启动（plan #6 / H2）：`preferz [path.prz]`——链接 badge 新窗口
    /// spawn 自身 exe 时携带目标路径。加载复用 pending_open_recent 的首帧
    /// 流程（后台加载 + recent 记录 + 失败 flash + autosave 恢复检测全复用）。
    pub fn new_with_file(path: PathBuf) -> Self {
        let mut app = Self::new();
        app.pending_open_recent = Some(path);
        app
    }

    /// 从内嵌字节装载帮助场景：解压 → 内存库直载 → 纹理上传 + 视口还原。
    /// 版本按当前界面语言选择（帮助实例的 config 与主窗口共享，语言切换
    /// 即时落盘，故子进程启动时读到的即是用户所选语言）。
    fn load_embedded_help(&mut self, ctx: &egui::Context) {
        let result = PrzFile::from_bytes(crate::help_doc_prz_bytes(self.lang))
            .and_then(|prz| prz.load_scene());
        match result {
            Ok((mut scene, images, viewport_meta)) => {
                let mut decoded = HashMap::new();
                self.install_loaded_assets(ctx, &mut scene, &images, &mut decoded);
                // 视口元数据防御性还原（与 finish_load 同策）。
                self.session.viewport.pan =
                    CanvasVector::new(viewport_meta.pan_x, viewport_meta.pan_y);
                self.session.viewport.zoom =
                    if viewport_meta.zoom.is_finite() && viewport_meta.zoom > 0.0 {
                        viewport_meta.zoom
                    } else {
                        1.0
                    };
                self.session.scene = scene;
                self.session.scene.cleanup_orphan_containers();
            }
            Err(e) => {
                log::error!("加载内嵌帮助文档失败: {e}");
            }
        }
    }

    /// spawn 独立帮助实例（plan #25）：新进程运行自身 `--help-doc`。
    /// 帮助实例里再次点击照常递归（同 PureData 帮助补丁——帮助文件即
    /// 原生格式，理应能再开帮助）。spawn 是异步的，新窗口稍后弹出。
    fn spawn_help_instance(&mut self) {
        let result = spawn_self(&[std::ffi::OsStr::new("--help-doc")]).map(|_| ());
        if let Err(e) = result {
            self.flash(fill(
                t(self.lang, T::FlashHelpSpawnFailed),
                &[e.to_string()],
            ));
        }
    }

    fn flash(&mut self, msg: impl Into<String>) {
        self.flash_status = Some((msg.into(), std::time::Instant::now()));
        self.flash_seq = self.flash_seq.wrapping_add(1);
    }

    /// push undo command 并标记画布为 dirty（有未保存修改）
    fn push_cmd(&mut self, cmd: Box<dyn Command>) {
        self.session.push(cmd);
        self.mark_dirty();
    }

    /// 设置画布锁开关（`true` = 开启锁定）。返回是否成功变更（已在目标态视为成功）。
    /// 开启时若正在文字编辑或裁剪中则拒绝并 Flash 提示，绝不丢弃未确认输入。
    pub(crate) fn set_canvas_locked(&mut self, on: bool) -> bool {
        if self.canvas_locked == on {
            return true;
        }
        if on {
            if !canvas_lock_can_engage(self.editing_text.is_some(), self.crop_mode.is_some()) {
                self.flash(t(self.lang, T::FlashLockBlockedEditing).to_string());
                return false;
            }
            self.session.scene.deselect_all();
            self.tool = Tool::Select;
            self.drag = DragState::Idle;
            self.context_menu_open = false;
            self.settings_open = false;
            self.color_picker_active = false;
            self.zoom_input_editing = false;
            self.transform_handles.hover_handle = Handle::None;
            self.canvas_locked = true;
            self.flash(t(self.lang, T::FlashCanvasLockedHint).to_string());
        } else {
            self.canvas_locked = false;
        }
        true
    }

    /// 切换画布锁（菜单 / HUD 锁按钮 / `Ctrl+Shift+L`）。
    pub(crate) fn toggle_canvas_lock(&mut self) {
        let next = !self.canvas_locked;
        self.set_canvas_locked(next);
    }

    /// 画布锁定态下的精简快捷键处理：只放行视图导航 / 面板显隐 / 纯复制；
    /// 其余编辑类按键给一次性轻量提示。Esc 在无弹窗/菜单可关时直接解锁画布。
    fn handle_canvas_locked_shortcuts(&mut self, ctx: &egui::Context) {
        if self.cancel_pressed(ctx) {
            if self.context_menu_open {
                self.context_menu_open = false;
            } else if self.export_dialog.open {
                self.export_dialog.open = false;
            } else if self.settings_open {
                self.settings_open = false;
            } else if self.about_open {
                self.about_open = false;
            } else if self.color_picker_active {
                self.color_picker_active = false;
            } else {
                self.set_canvas_locked(false);
            }
            return;
        }

        // 白名单驱动放行：只允许 canvas_lock_allows_action 通过的 Action 被消费
        if canvas_lock_allows_action(Action::FitToScreen)
            && self.keymap.pressed(Action::FitToScreen, ctx)
        {
            self.fit_to_screen();
        }
        if canvas_lock_allows_action(Action::Zoom100) && self.keymap.pressed(Action::Zoom100, ctx) {
            self.session.viewport.zoom = 1.0;
            self.flash(t(self.lang, T::FlashZoom100).to_string());
        }
        if canvas_lock_allows_action(Action::ToggleToolbar)
            && self.keymap.pressed(Action::ToggleToolbar, ctx)
        {
            self.toolbar_visible = !self.toolbar_visible;
        }
        if canvas_lock_allows_action(Action::TogglePropsPanel)
            && self.keymap.pressed(Action::TogglePropsPanel, ctx)
        {
            self.props_visible = !self.props_visible;
        }
        if canvas_lock_allows_action(Action::Copy) && self.keymap.pressed(Action::Copy, ctx) {
            self.copy_selected();
        }

        // 轻量反馈：只在按键命中时触发一次 flash，不会每帧刷屏
        if self.keymap.pressed(Action::DeleteSelected, ctx)
            || self.keymap.pressed(Action::Paste, ctx)
            || self.keymap.pressed(Action::Undo, ctx)
            || self.keymap.pressed(Action::Redo, ctx)
            || self.tool_switch_shortcut(ctx).is_some()
        {
            self.flash(t(self.lang, T::FlashCanvasLocked).to_string());
        }
    }

    /// 切换系统全屏（`F11` / `Action::ToggleFullscreen`）。
    pub(crate) fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        let cur = ctx
            .input(|i| i.viewport().fullscreen)
            .unwrap_or(self.fullscreen_local);
        let next = !cur;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(next));
        self.fullscreen_local = next;
    }

    /// 开关纯净视图（`Tab` / `Action::TogglePureView`）：隐藏所有浮动 chrome。
    /// 进入时关闭右键菜单/设置窗口并复位 HUD 缩放框焦点标记，避免跳过 `render_hud`
    /// 后焦点标记卡在 true 导致快捷键派发死锁。
    pub(crate) fn set_pure_view(&mut self, on: bool) {
        self.pure_view = on;
        if on {
            self.pure_view_entered_at = Some(std::time::Instant::now());
            self.context_menu_open = false;
            self.settings_open = false;
            self.zoom_hud_focused = false;
        } else {
            self.pure_view_entered_at = None;
        }
    }

    /// 编辑画布透明棋盘格底纹：16×16 Repeat 纹理 + 单 quad UV 平铺（1 次 draw call），
    /// 格宽 12 屏幕像素，tint alpha 叠加 `bg_alpha_u8` 与纯色底规则一致。
    fn paint_canvas_checkerboard(
        &mut self,
        ui: &egui::Ui,
        draw_rect: egui::Rect,
        bg_alpha_u8: u8,
        ctx: &egui::Context,
    ) {
        const CELL: f32 = 12.0;
        if self.canvas_checker_tex.is_none() {
            let mut px = Vec::with_capacity(16 * 16 * 4);
            for y in 0..16 {
                for x in 0..16 {
                    let v = if ((x / 8) + (y / 8)) % 2 == 0 {
                        255
                    } else {
                        190
                    };
                    px.extend_from_slice(&[v, v, v, 255]);
                }
            }
            let opts = egui::TextureOptions {
                wrap_mode: egui::TextureWrapMode::Repeat,
                magnification: egui::TextureFilter::Nearest,
                minification: egui::TextureFilter::Nearest,
                ..Default::default()
            };
            self.canvas_checker_tex = Some(ctx.load_texture(
                "canvas_checker_bg",
                egui::ColorImage::from_rgba_unmultiplied([16, 16], &px),
                opts,
            ));
        }
        if let Some(tex) = &self.canvas_checker_tex {
            let uv = egui::Rect::from_min_max(
                egui::pos2(0.0, 0.0),
                egui::pos2(
                    draw_rect.width() / (CELL * 2.0),
                    draw_rect.height() / (CELL * 2.0),
                ),
            );
            ui.painter().image(
                tex.id(),
                draw_rect,
                uv,
                egui::Color32::from_rgba_unmultiplied(255, 255, 255, bg_alpha_u8),
            );
        }
    }

    /// 纯净视图底部短暂（前 3 秒）或鼠标悬停底部中央时的退出提示（独立绘制，
    /// 不依赖被隐藏的 `render_hud`）。
    fn render_pure_view_hint(&self, ctx: &egui::Context) {
        let vp = ctx.input(|i| i.viewport_rect());
        let center_x = vp.center().x;
        let bottom = vp.bottom();
        let pointer_near = ctx
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|p| p.y >= bottom - 44.0 && (p.x - center_x).abs() < 260.0);
        let recent = self
            .pure_view_entered_at
            .is_some_and(|t| t.elapsed().as_secs_f32() < 3.0);
        if !recent && !pointer_near {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        egui::Area::new(egui::Id::unique("pure_view_hint"))
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -12.0))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(t(self.lang, T::PureViewExitHint)).small());
                    });
            });
    }

    /// 读取某张图片的当前存储字节（`Arc` 共享，不拷贝）。
    pub(crate) fn image_bytes(&self, texture_id: u64) -> Option<Arc<Vec<u8>>> {
        self.image_data_cache
            .lock()
            .unwrap()
            .get(&texture_id)
            .cloned()
    }

    /// 写入/替换某张图片的存储字节。
    pub(crate) fn store_image_bytes(&self, texture_id: u64, bytes: Arc<Vec<u8>>) {
        self.image_data_cache
            .lock()
            .unwrap()
            .insert(texture_id, bytes);
    }

    /// 清空全部图片字节缓存。
    pub(crate) fn clear_image_bytes(&self) {
        self.image_data_cache.lock().unwrap().clear();
    }

    /// 标记画布为 dirty，并重置自动保存 debounce 计时（plan #5：
    /// 「变更后 N 秒无操作」——每次变更都重置计时起点）。
    fn mark_dirty(&mut self) {
        self.dirty = true;
        self.autosave_dirty_since = Some(std::time::Instant::now());
    }

    /// 自动保存计时（plan #5）：变更后 `autosave_interval` 秒无操作且当前
    /// 打开着 `.prz` 文件 → 后台写 `.prz.autosave`。不进 undo、不改变文档的
    /// 未保存状态（原文件 Ctrl+S 语义不变）；保存进行中（手动 Ctrl+S 或
    /// 上一次自动保存未完成）跳过本轮。
    fn tick_autosave(&mut self, ctx: &egui::Context) {
        if !self.autosave_enabled || !self.dirty {
            return;
        }
        if self.current_file.is_none() || self.bg_ops.save_rx.is_some() {
            return;
        }
        let Some(since) = self.autosave_dirty_since else {
            return;
        };
        if since.elapsed() < std::time::Duration::from_secs(self.autosave_interval as u64) {
            return;
        }
        let base = self.current_file.as_deref().expect("已检查 Some");
        // 只读窗口的本地草稿写 pid 区分的边车，不撞写作窗口的规范 `.autosave`
        let path = if self.is_read_only() {
            readonly_autosave_path_for(base)
        } else {
            autosave_path_for(base)
        };
        // 计时清零：本轮备份已启动；下次变更重新计时
        self.autosave_dirty_since = None;
        self.start_autosave(ctx, path);
    }

    /// 执行 undo：成功则标记 dirty
    fn perform_undo(&mut self) -> bool {
        if self.session.undo() {
            self.mark_dirty();
            self.mark_all_pixmaps_dirty();
            true
        } else {
            false
        }
    }

    /// 入栈 AddItem 并**选中新 item**（Excalidraw 语义）。
    ///
    /// 画完立即选中，才能接着按 Enter 加文字 / 调侧栏属性，不必再点一下。
    /// 选中态不进 undo 栈（与 Scene 的既有约定一致）。
    fn push_new_item(&mut self, cmd: AddItem) {
        let id = cmd.item_id();
        self.push_cmd(Box::new(cmd));
        self.session.scene.deselect_all();
        self.session.scene.select(id);
    }

    /// 执行 redo：成功则标记 dirty
    fn perform_redo(&mut self) -> bool {
        if self.session.redo() {
            self.mark_dirty();
            self.mark_all_pixmaps_dirty();
            true
        } else {
            false
        }
    }

    /// poll 后台任务通道，分发到 finish_import / finish_load / 保存结果处理
    fn poll_background(&mut self, ctx: &egui::Context) {
        // 检查更新（「关于」窗口手动触发）
        let update_result = self.update_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(result) = update_result {
            self.update_rx = None;
            self.update_status = match result {
                Ok(tag) => match update_check::is_newer(&tag, env!("CARGO_PKG_VERSION")) {
                    Some(true) => UpdateStatus::Available(tag),
                    Some(false) => UpdateStatus::UpToDate(tag),
                    None => UpdateStatus::Failed(format!("unexpected version tag: {tag}")),
                },
                Err(e) => UpdateStatus::Failed(e),
            };
        }
        // 导入
        if let Some(outcome) = self.bg_ops.take_import() {
            self.finish_import(ctx, outcome);
        }
        // 批量格式转换（后台重编码）
        if let Some(outcome) = self.bg_ops.take_convert() {
            self.finish_convert(outcome);
        }
        // 加载
        if let Some(outcome) = self.bg_ops.take_load() {
            self.finish_load(ctx, outcome);
        }
        // 跟随同步重载（只读窗口镜像磁盘，ADR-0009 / T3）
        if let Some(outcome) = self.bg_ops.take_sync_load() {
            self.finish_sync_reload(ctx, outcome);
        }
        // 保存
        if let Some(outcome) = self.bg_ops.take_save() {
            // 自动保存（plan #5）/ 只读窗口本地草稿（ADR-0009 / T2）：静默
            // 完成，不改 current_file / 不清 dirty / 不执行 pending 关闭/新建
            // 动作；失败才提示（原文件的 Ctrl+S 语义不变）。
            if is_autosave_like_path(&outcome.path) {
                if let Err(e) = outcome.result {
                    self.flash(fill(t(self.lang, T::FlashAutosaveFailed), &[e]));
                } else if !self.dirty {
                    // 竞态兜底：备份写盘期间用户已手动保存（dirty 被清）。
                    // 这份备份内容已过时且 mtime 晚于新存的 .prz，留着会在
                    // 下次打开该文件时误弹恢复提示 → 直接清掉。
                    // 注意 outcome.path 本身已是 `.autosave` 路径，直接删。
                    let _ = std::fs::remove_file(&outcome.path);
                }
            } else {
                match outcome.result {
                    Ok(()) => {
                        // 只把本次实际写入的图片标为干净；保存途中新增/改写的保留脏标记
                        let saved = std::mem::take(&mut self.pending_saved_images);
                        for id in saved {
                            self.dirty_images.remove(&id);
                        }
                        self.flash(fill(
                            t(self.lang, T::FlashSaved),
                            &[outcome.path.display().to_string()],
                        ));
                        let prev_current = self.current_file.clone();
                        self.current_file = Some(outcome.path.clone());
                        self.dirty = false;
                        self.autosave_dirty_since = None;
                        // 写锁跟随当前文档（ADR-0009 / T1）：同路径且已持锁则
                        // 保持原句柄；另存为到新路径则切换锁（旧锁随之释放）。
                        if !self.holds_write_lock_for(&outcome.path) {
                            self.acquire_doc_lock(&outcome.path);
                        }
                        // 保存落盘后当前文档为写作态（不再是只读镜像），复位同步态
                        self.doc_sync.reset();
                        // 保存成功：磁盘签名基线推进到刚写入的文件（T6 兜底校验）
                        self.doc_disk_sig = DiskSig::of(&outcome.path);
                        // 保存成功，原文件已落盘：清掉过期的备份旁车
                        remove_stale_autosave(&outcome.path);
                        // 另存为换了路径：旧文档的本窗口只读草稿不再有意义
                        // （只删自己的 ro 草稿，不碰规范的 `.autosave`）
                        if let Some(prev) = prev_current
                            .as_deref()
                            .filter(|p| *p != outcome.path.as_path())
                        {
                            let _ = std::fs::remove_file(readonly_autosave_path_for(prev));
                        }
                        // 若有 pending 关闭/新建请求，现在保存完成可以执行了
                        if let Some(action) = self.pending_save_prompt.take() {
                            match action {
                                SavePromptAction::Close => {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                                SavePromptAction::NewCanvas => {
                                    self.reset_canvas(ctx);
                                }
                            }
                        }
                    }
                    Err(e) => {
                        self.flash(fill(
                            t(self.lang, T::FlashSaveFailed),
                            std::slice::from_ref(&e),
                        ));
                        // 保存失败：取消 pending，让用户自行决定
                        self.pending_save_prompt = None;
                    }
                }
            }
        }
        // 导出
        if let Some(outcome) = self.bg_ops.take_export() {
            match outcome.result {
                Ok(msg) => self.flash(if msg.is_empty() {
                    format!(
                        "{}: {}",
                        t(self.lang, T::FlashExportedTo),
                        outcome.path.display()
                    )
                } else {
                    msg
                }),
                Err(e) => self.flash(format!("{}: {}", t(self.lang, T::FlashExportFailed), e)),
            }
        }
        // 导出选区 → 剪贴板（后台光栅化完成后由 UI 线程写 arboard）
        if let Some(outcome) = self.bg_ops.take_clipboard() {
            match outcome.result {
                Ok((rgba, w, h)) => match arboard::Clipboard::new() {
                    Ok(mut clipboard) => {
                        let data = arboard::ImageData {
                            width: w as usize,
                            height: h as usize,
                            bytes: std::borrow::Cow::Owned(rgba),
                        };
                        match clipboard.set_image(data) {
                            Ok(()) => {
                                self.flash(t(self.lang, T::FlashCopiedToClipboard).to_string())
                            }
                            Err(e) => self.flash(format!(
                                "{}: {}",
                                t(self.lang, T::FlashClipboardFailed),
                                e
                            )),
                        }
                    }
                    Err(e) => {
                        self.flash(format!("{}: {}", t(self.lang, T::FlashClipboardFailed), e))
                    }
                },
                Err(e) => self.flash(format!("{}: {}", t(self.lang, T::FlashExportFailed), e)),
            }
        }
    }

    /// 选中 item 的快照（Z 序倒序，顶层在前）
    fn selected_items_snapshot(&self) -> Vec<Item> {
        let mut items: Vec<Item> = self
            .session
            .scene
            .selection
            .iter()
            .filter_map(|id| self.session.scene.get_item(id).cloned())
            .collect();
        items.sort_by_key(|b| std::cmp::Reverse(b.z));
        items
    }
}

/// 显示纹理最大边长：超过则降采样生成预览纹理（导出/取色/灰度仍用全尺寸
/// RGBA 缓存）。大图（4K+ 截图）在拖拽/缩放时拖的是这张预览纹理，降低显存
/// 与采样压力。
pub(crate) const MAX_DISPLAY_TEXTURE_DIM: u32 = 2048;

/// 生成显示纹理：小图直传，超大图先做面积平均降采样到 `max_dim` 以内。
/// `name` 仅作调试/纹理标识用。
pub(crate) fn display_texture_handle(
    ctx: &egui::Context,
    name: String,
    rgba: &[u8],
    w: u32,
    h: u32,
    max_dim: u32,
) -> egui::TextureHandle {
    let expected = (w as usize) * (h as usize) * 4;
    if w == 0 || h == 0 || rgba.len() < expected {
        let px = [0u8; 4];
        let ci = egui::ColorImage::from_rgba_unmultiplied([1, 1], &px);
        return ctx.load_texture(name, ci, Default::default());
    }
    if w <= max_dim && h <= max_dim {
        let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba);
        return ctx.load_texture(name, ci, Default::default());
    }
    let (nw, nh, px) = downsample_rgba(rgba, w, h, max_dim);
    let ci = egui::ColorImage::from_rgba_unmultiplied([nw as usize, nh as usize], &px);
    ctx.load_texture(name, ci, Default::default())
}

/// 预览纹理目标尺寸：最长边缩到 `max_dim`（小图保持原尺寸），与 `downsample_rgba` 输出一致。
pub(crate) fn preview_dims(w: u32, h: u32, max_dim: u32) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (w, h);
    }
    let scale = max_dim as f64 / w.max(h) as f64;
    let nw = ((w as f64 * scale).round() as u32).clamp(1, w);
    let nh = ((h as f64 * scale).round() as u32).clamp(1, h);
    (nw, nh)
}

/// G4 灰度预览缓冲：先面积平均降采样到预览尺寸，再原地转 BT.601 灰度。
/// 输出尺寸与彩色预览纹理一致，像素处理量降至全尺寸 `(max_dim/max(w,h))²`。
pub(crate) fn grayscale_preview_rgba(
    rgba: &[u8],
    w: u32,
    h: u32,
    max_dim: u32,
) -> (u32, u32, Vec<u8>) {
    let (nw, nh, mut px) = downsample_rgba(rgba, w, h, max_dim);
    offscreen::grayscale_rgba(&mut px);
    (nw, nh, px)
}

/// 面积平均降采样（BT.601 无关，直通 RGBA 四通道均值）。输出尺寸按最长边
/// 缩到 `max_dim`，源像素恰好各被访问一次。
pub(crate) fn downsample_rgba(rgba: &[u8], w: u32, h: u32, max_dim: u32) -> (u32, u32, Vec<u8>) {
    let (nw, nh) = preview_dims(w, h, max_dim);
    let mut out = vec![0u8; (nw as usize) * (nh as usize) * 4];
    for dy in 0..nh {
        let y0 = (dy as u64 * h as u64 / nh as u64) as usize;
        let y1 = (((dy as u64 + 1) * h as u64 / nh as u64)
            .max(y0 as u64 + 1)
            .min(h as u64)) as usize;
        for dx in 0..nw {
            let x0 = (dx as u64 * w as u64 / nw as u64) as usize;
            let x1 = (((dx as u64 + 1) * w as u64 / nw as u64)
                .max(x0 as u64 + 1)
                .min(w as u64)) as usize;
            let mut acc = [0u64; 4];
            let mut count = 0u64;
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * (w as usize) + x) * 4;
                    acc[0] += rgba[i] as u64;
                    acc[1] += rgba[i + 1] as u64;
                    acc[2] += rgba[i + 2] as u64;
                    acc[3] += rgba[i + 3] as u64;
                    count += 1;
                }
            }
            let o = (dy as usize * (nw as usize) + dx as usize) * 4;
            for k in 0..4 {
                out[o + k] = (acc[k] / count.max(1)) as u8;
            }
        }
    }
    (nw, nh, out)
}

impl Default for PReferZApp {
    fn default() -> Self {
        Self::new()
    }
}

const FLASH_DURATION_MS: u128 = 2500;

/// flash toast 距屏幕左右两边的留白（px）。排版上限宽度 = 屏宽 − 2×该值，
/// 见 `render_flash_toast`。
const FLASH_TOAST_SIDE_MARGIN: f32 = 24.0;

/// 线性对象自动闭合的模糊距离（画布像素）：终点回到起点该距离内即判定为闭合图形。
/// 与 Excalidraw 的吸附闭合一致；多段线阶段起作用，两点式下仅覆盖短拖拽。
const POLYLINE_CLOSE_DISTANCE: f32 = 8.0;

/// plan #4：Alt+拖端点进入"延伸"的移动触发阈值（屏幕像素）。越过前按普通端点
/// 拖拽处理；越阈瞬间在该端外侧插入复制顶点。取小值避免与 Alt+单击删除（=删除
/// 顶点手势）互相误触。
const EXTEND_TRIGGER_PX: f32 = 4.0;

/// plan #10：徒手绘制采样的屏幕最小间距（像素）——只做去抖/去重合，阈值取小，
/// 保留「快→点稀、慢→点密」的间距速度信号（`freedraw::widths_from_spacing` 依赖它）。
/// 画布阈值 = 此值 / zoom，缩放不改手感。
const FREEDRAW_MIN_SPACING_PX: f32 = 2.0;

/// 首尾点的**屏幕距离**（画布距离 × zoom；闭合/开放阈值均按屏幕像素计，缩放不
/// 改手感）。点数 <2 返回 0。
fn first_last_screen_dist(points: &[(f32, f32)], zoom: f32) -> f32 {
    let last = match points.len().checked_sub(1) {
        Some(l) if l >= 1 => l,
        _ => return 0.0,
    };
    let dx = points[0].0 - points[last].0;
    let dy = points[0].1 - points[last].1;
    (dx * dx + dy * dy).sqrt() * zoom
}

/// plan #4：端点拖拽释放时是否自动闭合成多边形。判定与 Excalidraw `isPathALoop`
/// 同式：≥3 顶点、被拖的是**真实端点**（0/末点）、首尾屏幕距离 ≤
/// [`POLYLINE_CLOSE_DISTANCE`]。开放态专用；是否 `closed` 由调用方判断。
fn should_auto_close(points: &[(f32, f32)], endpoint: usize, zoom: f32) -> bool {
    let last = match points.len().checked_sub(1) {
        Some(l) if points.len() >= 3 => l,
        _ => return false,
    };
    if endpoint != 0 && endpoint != last {
        return false;
    }
    first_last_screen_dist(points, zoom) <= POLYLINE_CLOSE_DISTANCE
}

/// plan #7：流程图创建/导航的方向（方向键语义）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlowDir {
    Up,
    Right,
    Down,
    Left,
}

impl FlowDir {
    fn opposite(self) -> Self {
        match self {
            FlowDir::Up => FlowDir::Down,
            FlowDir::Down => FlowDir::Up,
            FlowDir::Left => FlowDir::Right,
            FlowDir::Right => FlowDir::Left,
        }
    }

    /// 从**实际命中**的绑定取方向（plan #7 两动作各共用一个 Action、四方向键
    /// 多绑定）。改绑到非方向键时无方向可解释 → `None`（调用方静默忽略）。
    fn from_bind(bind: &KeyBind) -> Option<Self> {
        Some(match bind.key {
            BindKey::ArrowUp => Self::Up,
            BindKey::ArrowDown => Self::Down,
            BindKey::ArrowLeft => Self::Left,
            BindKey::ArrowRight => Self::Right,
            _ => return None,
        })
    }
}

/// plan #7：流程图主轴间距（新节点边到源边，画布 px）。对齐 Excalidraw
/// `VERTICAL_OFFSET`/`HORIZONTAL_OFFSET` = 100。
const FLOWCHART_GAP: f32 = 100.0;

/// 包围盒（w×h，局部坐标）朝向 `dir` 的**边中点**——同时用作端点绑定锚点
/// （目标局部系）与连接箭头端点的局部位置。
/// E2-Lite 画布锁开启前置条件（纯函数）：文字编辑或裁剪进行中拒绝加锁，防误丢未确认输入。
pub(crate) fn canvas_lock_can_engage(editing_text: bool, in_crop_mode: bool) -> bool {
    !editing_text && !in_crop_mode
}

/// E2-Lite 画布锁下允许执行的 Action 白名单（纯函数，文档化 `handle_canvas_locked_shortcuts`
/// 与前置视图开关的放行范围；所有修改画布/撤销栈/新增内容的 Action 均不在列）。
pub(crate) fn canvas_lock_allows_action(action: Action) -> bool {
    matches!(
        action,
        Action::ToggleCanvasLock
            | Action::ToggleFullscreen
            | Action::TogglePureView
            | Action::TogglePresent
            | Action::ToggleToolbar
            | Action::TogglePropsPanel
            | Action::FitToScreen
            | Action::Zoom100
            | Action::Cancel
            | Action::Copy
            | Action::Quit
            | Action::CloseWindow
    )
}

fn edge_anchor_local(dir: FlowDir, w: f32, h: f32) -> (f32, f32) {
    match dir {
        FlowDir::Right => (w, h / 2.0),
        FlowDir::Left => (0.0, h / 2.0),
        FlowDir::Down => (w / 2.0, h),
        FlowDir::Up => (w / 2.0, 0.0),
    }
}

/// 按当前文档状态拼窗口标题：`[* ]{文件名|未命名} — [{目录} — ]PReferZ[ 只读标记]`；
/// 帮助实例固定 `PReferZ Help`。目录省略时（相对路径/根下无父目录）只剩文件名。
/// 纯函数便于单测；调用点见 [`PReferZApp::sync_window_title`]。
fn window_title(
    current_file: Option<&Path>,
    dirty: bool,
    read_only: bool,
    is_help_doc: bool,
    lang: Lang,
) -> String {
    if is_help_doc {
        return "PReferZ Help".to_string();
    }
    let star = if dirty { "* " } else { "" };
    let base = match current_file {
        Some(path) => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            match path.parent().filter(|p| !p.as_os_str().is_empty()) {
                Some(dir) => format!("{star}{name} — {} — PReferZ", dir.display()),
                None => format!("{star}{name} — PReferZ"),
            }
        }
        None => format!("{star}{} — PReferZ", t(lang, T::WindowTitleUntitled)),
    };
    if read_only {
        format!("{base} {}", t(lang, T::WindowTitleReadOnly))
    } else {
        base
    }
}

/// 「复制诊断信息」文本：版本、OS（架构）、界面语言。给反馈 issue 贴环境用；
/// 纯函数便于单测。调用点见 [`PReferZApp::render_about_window`]。
fn diagnostics_info(lang: Lang) -> String {
    format!(
        "PReferZ {}\nOS: {} ({})\nLanguage: {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        match lang {
            Lang::En => "en",
            Lang::Zh => "zh-CN",
        }
    )
}

impl PReferZApp {
    /// 窗口标题跟随当前文档（文件名 + 所在目录 + 未保存 `*` / 未命名 / 只读标记）：
    /// 每帧在 `ui()` 开头调用；只有算出标题与上次不同才发 `ViewportCommand::Title`，
    /// 避免每帧触发 winit `set_title`。打开/另存为/新建/MCP 改文档等所有改
    /// `current_file` 的路径都由这一处兜住，不用逐个挂点。
    fn sync_window_title(&mut self, ctx: &egui::Context) {
        let title = window_title(
            self.current_file.as_deref(),
            self.dirty,
            self.is_read_only(),
            self.is_help_doc,
            self.lang,
        );
        if title != self.last_window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_window_title = title;
        }
    }
}

impl eframe::App for PReferZApp {
    /// 隐藏/最小化窗口时的逻辑钩子（eframe 0.36）：UI pass 完全不跑，但
    /// `logic` 仍会被调用（任何线程的 `request_repaint` 都能唤醒）。
    /// MCP 请求处理放在这里，agent 在窗口最小化时也能继续操作画布，
    /// 请求不再滞留 mpsc 队列到窗口恢复。可见时 `logic` 在 `ui` 之前
    /// 每帧调用一次，语义与原来放 `ui()` 开头等价。
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_mcp(ctx);
    }

    /// 透明窗口底色：完全透明。
    ///
    /// eframe 默认 `clear_color` 是固定的半透明 `(12,12,12,180)`（alpha≈0.706），会给
    /// 透明窗口叠一层「最低 70% 不透明」的下駄——无论 `bg_alpha` 拖到多低都透不出去，
    /// 且与各面板/画布的 bg_alpha 叠加后映射严重非线性（用户反馈「50% 几乎不透明、
    /// 10% 才半透明」）。此处返回全透明清屏色，未绘制区域直接透出桌面，使背景不透明度
    /// 由面板/画布那一层 bg_alpha 单层决定，从而与滑块线性对应。
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // 0.36 的 App::ui 只给 `&mut Ui`。下面整段函数体沿用 `ctx`（含 `.show(ctx, ..)`、
        // 各 `self.render_*(ctx)`、以及后台线程 `ctx.clone()`），故从 ui 取一份独立所有权的
        // Context 克隆（egui::Context 是 Arc 承载，clone 廉价），再绑定为 `&Context`——既保持
        // 函数体里 `ctx` 的原有类型零改动，又不会让 `ui` 被不可变借用而挡住后续 `&mut ui` 使用。
        let ctx_owned = ui.ctx().clone();
        let ctx = &ctx_owned;

        // 窗口标题跟随当前文档（文件名 + 目录 + 未保存 `*` / 未命名 / 只读标记）；状态不变不下发。
        self.sync_window_title(ctx);

        // 每帧重置连续编辑标记；本帧结束时据此决定是否结算待合并的拖拽编辑（Phase H）。
        self.prop_changed_this_frame = false;
        // 链接输入框持焦标记同样每帧重置（props 面板渲染时按实际状态置回，
        // plan #6：选区清空后不再误屏蔽快捷键派发）。
        self.link_input_focused = false;

        // 主题 + 背景透明度：按当前主题构造 Visuals，并把 bg_alpha 施加到 chrome 填充色
        // （panel/window/faint），使透明窗口效果在明暗两套主题下都生效。
        {
            let visuals = theme::build_visuals(self.theme, self.bg_alpha, ctx);
            ctx.set_visuals(visuals);
        }

        // 窗口关闭请求检测：dirty 且无 pending 提示时弹保存提示并取消本次关闭。
        // 用户在对话框中选「保存/放弃/取消」后由 render_save_prompt 处理后续动作。
        if self.pending_save_prompt.is_none()
            && self.dirty
            && ctx.input(|i| i.viewport().close_requested())
        {
            self.pending_save_prompt = Some(SavePromptAction::Close);
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }

        // 拖放导入（spec L228，P3-1）prz 加载项目文件；其图片导入
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_owned())
                .collect()
        });
        for path in dropped {
            if is_project_file(&path) {
                self.bg_ops.start_load(ctx, path, self.lang);
            } else {
                self.pending_import.push(path);
            }
        }

        // 处理待导入：启动后台解码（不阻塞 UI
        while let Some(path) = self.pending_import.pop() {
            if self.canvas_locked {
                self.flash(t(self.lang, T::FlashCanvasLocked).to_string());
            } else {
                self.bg_ops.start_import(ctx, path, self.lang);
            }
        }

        // poll 后台任务结果（导入/加载/保存/导出）。
        self.poll_background(ctx);

        // 只读窗口跟随同步（ADR-0009 / T3）：轮询磁盘变化，干净自动重载 / dirty 提示
        self.tick_doc_sync(ctx);

        // 自动保存计时（plan #5）：变更后 N 秒无操作写 .prz.autosave
        self.tick_autosave(ctx);

        // 懒重建缺失纹理：undo 恢复 / 共享纹理删除后兜底（修 .issues #1 灰方块）。
        self.ensure_pixmap_textures(ctx);
        // G3 高清纹理 LOD：缩放静止后按需后台重采样、低倍率回退预览、显存预算淘汰。
        self.tick_display_texture_lod(ctx);

        // 处理欢迎页最近文件点击
        if let Some(path) = self.pending_open_recent.take() {
            self.add_recent_and_load(ctx, path);
        }

        // 清理过期flash 状
        if let Some((_, t)) = self.flash_status {
            if t.elapsed().as_millis() > FLASH_DURATION_MS {
                self.flash_status = None;
            }
        }

        // Present 演示模式：纯展示态，跳过所有编辑界面，进入独立渲染与导航。
        if matches!(self.app_mode, AppMode::Present { .. }) {
            self.handle_present_input(ctx);
            self.render_present(ui);
            return;
        }

        // 工具栏 / 属性栏已改为悬浮 Area（Excalidraw 风格固定位置浮层 + 圆角倒角），
        // 在 CentralPanel 之后绘制以盖在画布之上（见 render_toolbar / render_props_panel）。

        // 注：底部状态栏已移除，缩放百分数 / 语言切换 / flash 提示改由画布之上的
        // 悬浮 HUD 承载（`render_hud`），在 CentralPanel 之后调用。

        // Debug 面板（仅 debug 构建显示，release 自动隐藏）
        if cfg!(debug_assertions) && !self.pure_view {
            self.render_debug_panel(ctx);
        }

        // 中央画布
        //
        // 透明映射修复：默认 `CentralPanel::default()` 的 frame 会用 panel_fill
        // （已含 alpha=bg_alpha）铺满面板，随后这里又用同一 bg_alpha 叠画一层画布底色——
        // 两层同色透明叠加导致中央区二次合成（50% 实测≈75% 不透明）。改为「单张半透明底」：
        // 保留默认 frame 的 inner_margin（视口交互矩形 / 元素坐标不变）但把 fill 置为透明，
        // 使面板本身不再贡献 alpha；背景只由下面这一张铺满整个面板（把内缩的 max_rect 按
        // inner_margin 外扩回面板外沿，消除 8px 接缝）的 rect 决定，窗口 alpha 即线性等于 bg_alpha。
        let central_frame =
            egui::Frame::central_panel(&ctx.global_style()).fill(egui::Color32::TRANSPARENT);
        let central_margin = central_frame.inner_margin;
        let central_panel = egui::CentralPanel::default().frame(central_frame);
        central_panel.show(ui, |ui| {
            let rect = ui.max_rect();
            self.session.viewport.set_screen_rect_egui(rect);

            let response = ui.interact(
                rect,
                egui::Id::unique("canvas"),
                egui::Sense::click_and_drag(),
            );

            // 画布背景：自定义底色或随主题翻转（D2），并应用 bg_alpha（单张半透明底）。
            // 透明棋盘格只作用于编辑画布，Present 与导出背景规则保持不变。
            let bg_alpha_u8 = (self.bg_alpha * 255.0).round() as u8;
            if self.canvas_checkerboard {
                self.paint_canvas_checkerboard(ui, rect + central_margin, bg_alpha_u8, ctx);
            } else {
                let [cb_r, cb_g, cb_b] = self.theme.effective_canvas_bg(self.canvas_bg_custom, ctx);
                ui.painter().rect_filled(
                    rect + central_margin,
                    egui::CornerRadius::same(0),
                    egui::Color32::from_rgba_unmultiplied(cb_r, cb_g, cb_b, bg_alpha_u8),
                );
            }

            // 渲染场景（含视口剔除 + Z + 复用 self.transform_handles
            self.render_scene(ui);

            // 框选矩形（spec L240；CAD 语义：左→右窗口蓝实线，右→左交叉绿虚线）
            if let DragState::BoxSelect {
                start_canvas,
                current_canvas,
                ..
            } = &self.drag
            {
                let a = self.session.viewport.canvas_to_pos2(*start_canvas);
                let b = self.session.viewport.canvas_to_pos2(*current_canvas);
                let rect = egui::Rect::from_two_pos(a, b);
                let mode = BoxSelectMode::from_drag(*start_canvas, *current_canvas);
                let (fill_rgb, stroke_rgb) = match mode {
                    BoxSelectMode::Window => ((100, 200, 255), (100, 200, 255)),
                    BoxSelectMode::Crossing => ((110, 220, 130), (110, 220, 130)),
                };
                ui.painter().rect_filled(
                    rect,
                    0.0,
                    egui::Color32::from_rgba_unmultiplied(fill_rgb.0, fill_rgb.1, fill_rgb.2, 30),
                );
                let stroke = egui::Stroke::new(
                    1.0_f32,
                    egui::Color32::from_rgb(stroke_rgb.0, stroke_rgb.1, stroke_rgb.2),
                );
                match mode {
                    BoxSelectMode::Window => {
                        ui.painter()
                            .rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Middle);
                    }
                    BoxSelectMode::Crossing => {
                        // 虚线：闭合四边的点列喂给 Shape::dashed_line（egui 0.36
                        // PathStroke 不直接支持 dash，只能拆成线段）。
                        let pts = [
                            rect.left_top(),
                            rect.right_top(),
                            rect.right_bottom(),
                            rect.left_bottom(),
                            rect.left_top(),
                        ];
                        for shape in egui::Shape::dashed_line(&pts, stroke, 6.0, 4.0) {
                            ui.painter().add(shape);
                        }
                    }
                }
            }

            // 绘制工具拖拽预览（两点式：start → current）
            if let DragState::CreatingShape {
                shape_type,
                end_arrow,
                start,
                current,
                ctrl,
                ..
            } = &self.drag
            {
                let min_x = start.x.min(current.x);
                let min_y = start.y.min(current.y);
                let w = (current.x - start.x).abs();
                let h = (current.y - start.y).abs();
                let min_canvas = CanvasPoint::new(min_x, min_y);
                let rect_canvas = CanvasRect::new(min_canvas, CanvasSize::new(w, h));
                let screen_rect = self.session.viewport.canvas_rect_to_egui(rect_canvas);
                let stroke = egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(100, 200, 255));
                match shape_type {
                    ShapeType::Rectangle => {
                        ui.painter().rect_stroke(
                            screen_rect,
                            0.0,
                            stroke,
                            egui::StrokeKind::Middle,
                        );
                    }
                    ShapeType::Diamond => {
                        // 绘制实际菱形轮廓：四个顶点坐标
                        let cx = min_x + w / 2.0;
                        let cy = min_y + h / 2.0;
                        let corners_canvas = [
                            CanvasPoint::new(cx, min_y),
                            CanvasPoint::new(min_x + w, cy),
                            CanvasPoint::new(cx, min_y + h),
                            CanvasPoint::new(min_x, cy),
                        ];
                        let corners_screen: Vec<egui::Pos2> = corners_canvas
                            .iter()
                            .map(|p| self.session.viewport.canvas_to_pos2(*p))
                            .collect();
                        ui.painter().add(egui::Shape::convex_polygon(
                            corners_screen,
                            egui::Color32::TRANSPARENT,
                            stroke,
                        ));
                    }
                    ShapeType::Ellipse => {
                        // 绘制精确椭圆：多边形近似（64段，与 CleanStyler 渲染一致）
                        // 默认正圆（未按 Ctrl）；Ctrl 按下为自由椭圆，与变换框行为一致
                        let (rw, rh) = if !ctrl {
                            let side = w.max(h);
                            (side, side)
                        } else {
                            (w, h)
                        };
                        let cx_canvas = min_x + rw / 2.0;
                        let cy_canvas = min_y + rh / 2.0;
                        let rx_canvas = rw / 2.0;
                        let ry_canvas = rh / 2.0;
                        let segments = 64usize;
                        let mut pts: Vec<egui::Pos2> = (0..segments)
                            .map(|i| {
                                let a = i as f32 / segments as f32 * std::f32::consts::TAU;
                                let px = cx_canvas + rx_canvas * a.cos();
                                let py = cy_canvas + ry_canvas * a.sin();
                                self.session
                                    .viewport
                                    .canvas_to_pos2(CanvasPoint::new(px, py))
                            })
                            .collect();
                        pts.push(pts[0]); // 闭合路径
                        ui.painter().add(egui::Shape::line(pts, stroke));
                    }
                    // 线性对象：画 start → current 线段；箭头另画头部（与 CleanStyler 一致）。
                    // elbow 连接器（plan #24）创建预览同款——正交路由在定型后由
                    // elbow_route 从两端点推导。
                    ShapeType::Polyline | ShapeType::Elbow => {
                        let s0 = self.session.viewport.canvas_to_pos2(*start);
                        let s1 = self.session.viewport.canvas_to_pos2(*current);
                        ui.painter().line_segment([s0, s1], stroke);
                        if let Some(ArrowHeadStyle::Arrow) = end_arrow {
                            let dir = s1 - s0;
                            let len = dir.length();
                            if len > 1e-3 {
                                let dir = dir / len;
                                let head_len = 12.0;
                                let half = std::f32::consts::FRAC_PI_2 * (5.0 / 9.0); // ≈50°
                                let (s, c) = half.sin_cos();
                                let a1 = egui::vec2(dir.x * c - dir.y * s, dir.x * s + dir.y * c);
                                let a2 = egui::vec2(dir.x * c + dir.y * s, -dir.x * s + dir.y * c);
                                ui.painter().line_segment([s1, s1 - a1 * head_len], stroke);
                                ui.painter().line_segment([s1, s1 - a2 * head_len], stroke);
                            }
                        }
                    }
                }
            }

            // Frame 工具拖拽预览：虚线矩形框（current 已按全局比例钳制，见 update_drag_preview）
            if let DragState::CreatingFrame { start, current, .. } = &self.drag {
                let min_x = start.x.min(current.x);
                let min_y = start.y.min(current.y);
                let w = (current.x - start.x).abs();
                let h = (current.y - start.y).abs();
                let rect_canvas =
                    CanvasRect::new(CanvasPoint::new(min_x, min_y), CanvasSize::new(w, h));
                let screen_rect = self.session.viewport.canvas_rect_to_egui(rect_canvas);
                let stroke = egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(100, 200, 255));
                ui.painter()
                    .rect_stroke(screen_rect, 0.0, stroke, egui::StrokeKind::Middle);
            }

            // 指针状态：多边形预览要用到，故提到绘制预览之前声明
            let pointer_pos = ctx.input(|i| i.pointer.latest_pos());

            // 多边形工具预览（Phase I）：已落定顶点 + 到指针的"橡皮筋"线段 + 闭合虚线提示。
            // 未按下时也要跟随指针（两点式工具的预览只在按住时更新），故在此同步 current。
            if let DragState::CreatingPolygon { current, .. } = &mut self.drag {
                if let Some(pos) = pointer_pos {
                    *current = self.session.viewport.pos2_to_canvas(pos);
                }
            }
            let polygon_preview = match &self.drag {
                DragState::CreatingPolygon {
                    points,
                    current,
                    shift,
                } => {
                    let tip = points
                        .last()
                        .map(|last| snap::snap_polygon_point(*last, *current, *shift))
                        .unwrap_or(*current);
                    Some((points.clone(), tip))
                }
                _ => None,
            };
            if let Some((points, tip)) = polygon_preview {
                let stroke = egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(100, 200, 255));
                let mut screen_pts: Vec<egui::Pos2> = points
                    .iter()
                    .map(|p| self.session.viewport.canvas_to_pos2(*p))
                    .collect();
                screen_pts.push(self.session.viewport.canvas_to_pos2(tip));
                if screen_pts.len() >= 2 {
                    ui.painter().add(egui::Shape::line(screen_pts, stroke));
                }
                // ≥3 个顶点时才提示"再确认一下就闭合成面"：两点连不出面
                if points.len() >= 3 {
                    let a = self.session.viewport.canvas_to_pos2(tip);
                    let b = self.session.viewport.canvas_to_pos2(points[0]);
                    const CLOSE_HINT_DASHES: usize = 10;
                    for i in 0..CLOSE_HINT_DASHES {
                        let t0 = i as f32 / CLOSE_HINT_DASHES as f32;
                        let t1 = (i as f32 + 0.5) / CLOSE_HINT_DASHES as f32;
                        ui.painter()
                            .line_segment([a.lerp(b, t0), a.lerp(b, t1)], stroke);
                    }
                }
                // 顶点小方块：让"点了几个点"一眼可数
                for p in points.iter() {
                    let s = self.session.viewport.canvas_to_pos2(*p);
                    ui.painter().rect_filled(
                        egui::Rect::from_center_size(s, egui::vec2(6.0, 6.0)),
                        egui::CornerRadius::ZERO,
                        egui::Color32::from_rgb(100, 200, 255),
                    );
                }
            }

            // 徒手绘制实时预览（plan #10）：与终稿同款——Catmull-Rom 平滑中心线 +
            // 逐段描边（笔宽随 zoom），所见即所得，且不会是填充区域。
            if let DragState::Drawing { raw } = &self.drag {
                let raw_pts: Vec<(f32, f32)> = raw.iter().map(|p| (p.x, p.y)).collect();
                if raw_pts.len() >= 2 {
                    let raw_pressures = preferz_core::freedraw::pressures_from_spacing(
                        &raw_pts,
                        self.session.viewport.zoom,
                    );
                    let (pts, pressures) = preferz_core::freedraw::smooth_centerline(
                        &raw_pts,
                        &raw_pressures,
                        preferz_core::freedraw::SMOOTH_SAMPLES,
                    );
                    let screen_pts: Vec<egui::Pos2> = pts
                        .iter()
                        .map(|&(x, y)| self.session.viewport.canvas_to_pos2(CanvasPoint::new(x, y)))
                        .collect();
                    let sw = self.default_stroke.width * self.session.viewport.zoom;
                    let screen_widths: Vec<f32> = pressures.iter().map(|pr| sw * pr).collect();
                    let c = preferz_core::color_space::themed_rgba(
                        self.default_stroke.color,
                        ui.visuals().dark_mode,
                    );
                    let color = egui::Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
                    ui.painter()
                        .extend(freedraw_stroke_shapes(&screen_pts, &screen_widths, color));
                }
            }

            // 鼠标中键拖拽平移
            if response.dragged_by(egui::PointerButton::Middle) {
                self.session
                    .viewport
                    .pan_by_screen_egui(response.drag_delta());
            }

            // 触控板捏合 / ⌘+滚轮 缩放，触控板双指滚动平移，鼠标滚轮缩放。
            // egui 把捏合与 ⌘+滚轮统一成 `zoom_delta`（乘法倍率），其余滚动落在
            // `smooth_scroll_delta`；两者互斥，同帧不会都非零。
            // SCROLL_ZOOM_SENSITIVITY：换 glow 后端后 smooth_scroll_delta 每格增量
            // 比原后端大，乘系数放慢，手感对齐旧后端。
            // pointer_on_canvas 守卫：指针在悬浮工具栏/侧栏上时滚轮不透传到视口
            //（response.hovered() 经 egui hit_test 自动排除被上层 Area 覆盖的区域）。
            const SCROLL_ZOOM_SENSITIVITY: f32 = 0.5;
            let pointer_on_canvas = response.hovered();
            let (zoom_factor, scroll, scroll_intent, pointer) = ctx.input(|i| {
                (
                    i.zoom_delta(),
                    i.smooth_scroll_delta,
                    crate::scroll::scroll_intent(&i.events),
                    i.pointer.latest_pos(),
                )
            });
            if pointer_on_canvas {
                if let Some(pos) = pointer {
                    if (zoom_factor - 1.0).abs() > 1e-4 {
                        self.session
                            .viewport
                            .zoom_by_factor_at_egui(zoom_factor, pos);
                    } else if scroll != egui::Vec2::ZERO {
                        match scroll_intent {
                            // 双指滑动：内容跟着手指走，与中键拖拽同向
                            crate::scroll::ScrollIntent::Pan => {
                                self.session.viewport.pan_by_screen_egui(scroll);
                            }
                            crate::scroll::ScrollIntent::Zoom => {
                                self.session
                                    .viewport
                                    .zoom_at_egui(scroll.y * SCROLL_ZOOM_SENSITIVITY, pos);
                            }
                        }
                    }
                }
            }

            if self.canvas_locked {
                // 画布锁：左键（点在图或空白一致）拖拽只平移画布，绝不选择/框选/移动/绘制。
                self.transform_handles.hover_handle = Handle::None;
                self.pending_link_open = None;
                if response.dragged_by(egui::PointerButton::Primary) {
                    self.session
                        .viewport
                        .pan_by_screen_egui(response.drag_delta());
                    ctx.output_mut(|o| o.cursor_icon = egui::CursorIcon::Grabbing);
                    ctx.request_repaint();
                } else if pointer_on_canvas {
                    ctx.output_mut(|o| o.cursor_icon = egui::CursorIcon::Grab);
                }
                if response.clicked_by(egui::PointerButton::Secondary) {
                    if let Some(pos) = response.hover_pos() {
                        self.open_context_menu_at(pos);
                    }
                }
            } else {
                // 双击：Text item / 封闭 Shape → 编辑其文本；Pixmap → 视口适应该图片
                // （.issues #2，Excalidraw 同款）。「双击空白建文本便签」于 plan #22 移除
                // ——新建文本改由文字工具（Num8）承担，双击手势整体留给元素编辑。
                // （elbow 双击段插入顶点已随 plan #24 独立类型化移除——中间几何由路由
                // 推导，不再有可插入的用户顶点。）
                // response.double_clicked() 已自动考虑上层 Window 遮挡
                if response.double_clicked() && self.editing_text.is_none() {
                    if matches!(self.drag, DragState::CreatingPolygon { .. }) {
                        // 多边形绘制中：双击 = 收尾闭合，优先于文本便签（绘制工具下不该建文本）
                        self.finish_create_polygon();
                    } else if let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) {
                        // 双击旋转手柄 → 复位旋转（优先于下层元素的文本编辑/适配视口；
                        // 第二次按下沿已进入 HandleTransform 拖拽，需顺手清掉手柄状态）。
                        if self.reset_rotation_at_handle(pos) {
                            self.drag = DragState::Idle;
                            self.transform_handles.end_drag();
                        } else {
                            // 一次性取全命中信息（id + 是否图片 + 包围盒），避免借用冲突
                            let hit = interaction::get_item_at(
                                pos,
                                &self.session.scene,
                                &self.session.viewport,
                            )
                            .map(|item| {
                                (
                                    item.id,
                                    matches!(item.kind, ItemKind::Pixmap { .. }),
                                    item.bounding_rect(),
                                )
                            });
                            match hit {
                                // 双击图片：已处于该图片的适配视图 → 回到上一视图；否则适配视口。
                                Some((_, true, rect)) => {
                                    let (target_zoom, target_pan) = self.compute_fit(rect);
                                    let already_fit = (self.session.viewport.zoom - target_zoom)
                                        .abs()
                                        < 1e-3
                                        && (self.session.viewport.pan - target_pan).length() < 1e-2;
                                    if already_fit {
                                        if let Some((z, p)) = self.view_fit_prev.take() {
                                            self.session.viewport.zoom = z;
                                            self.session.viewport.pan = p;
                                            self.flash(
                                                t(self.lang, T::FlashFitRestore).to_string(),
                                            );
                                        }
                                    } else {
                                        self.view_fit_prev = Some((
                                            self.session.viewport.zoom,
                                            self.session.viewport.pan,
                                        ));
                                        self.session.viewport.fit_to_content(rect);
                                        self.flash(t(self.lang, T::FlashFitToCanvas).to_string());
                                    }
                                }
                                // 命中可承载文本的 item → 编辑/新建其绑定文本
                                Some((id, false, _)) if self.start_text_edit(id) => {}
                                // 其余（线/箭头/空白）→ 无事发生：plan #22 起双击不再建
                                // 自由文本（改由文字工具 Num8），双击留给元素编辑
                                _ => {}
                            }
                            self.drag = DragState::Idle;
                        }
                    }
                }

                let primary_pressed = ctx.input(|i| i.pointer.primary_pressed());
                let primary_down = ctx.input(|i| i.pointer.primary_down());
                let primary_released = ctx.input(|i| i.pointer.primary_released());
                // pointer_on_canvas 已在上方滚轮缩放处计算（滚轮守卫与点击守卫共用）：
                // response.hovered() 经 egui hit_test 自动排除被上层 layer 覆盖的区域，
                // 用于守卫 primary_pressed 等全局 PointerState 信号，避免穿透到画布。

                // 更新 hover + 光标
                // 链接 badge 命中（plan #6）：render_scene 本帧刚重建的矩形表，
                // 命中时光标为手型，且点击不启动 item 拖拽（Excalidraw 同款语义）。
                let over_link_badge = pointer_pos
                    .is_some_and(|p| self.link_badge_rects.iter().any(|(_, r)| r.contains(p)));
                if pointer_on_canvas {
                    if let Some(pos) = pointer_pos {
                        let selected = self.selected_items_snapshot();
                        // 裁剪模式下变换手柄隐藏（见 render_scene），不更新 hover，改由
                        // crop_hover_cursor 负责裁剪角点的缩放光标。
                        // 单选：items 各自的变换手柄；多选：群组框（轴对齐 AABB）的
                        // 4 角缩放手柄 + 旋转手柄（含 Frame 时整组无旋转）。
                        if self.crop_mode.is_none() {
                            if selected.len() == 1 {
                                self.transform_handles.update_hover(
                                    pos,
                                    &self.session.scene,
                                    &selected,
                                    &self.session.viewport,
                                );
                            } else if selected.len() > 1 {
                                let show_rotate = group_can_rotate(&selected);
                                let h = self
                                    .session
                                    .scene
                                    .selection_bounding_rect()
                                    .map(|bbox| {
                                        let sb = self.session.viewport.canvas_rect_to_egui(bbox);
                                        group_handle_hit_test(pos, sb, show_rotate)
                                    })
                                    .unwrap_or(Handle::None);
                                self.transform_handles.hover_handle = h;
                            } else {
                                self.transform_handles.hover_handle = Handle::None;
                            }
                        } else {
                            self.transform_handles.hover_handle = Handle::None;
                        }
                        let crop_cursor = self.crop_hover_cursor(pos);
                        let cursor = if over_link_badge {
                            egui::CursorIcon::PointingHand
                        } else if let Some(c) = crop_cursor {
                            c
                        } else {
                            match self.transform_handles.hover_handle {
                                Handle::ResizeTopLeft
                                | Handle::ResizeTopRight
                                | Handle::ResizeBottomLeft
                                | Handle::ResizeBottomRight => {
                                    if selected.len() > 1 {
                                        // 多选群组框（轴对齐 AABB）的角点缩放光标
                                        match self.session.scene.selection_bounding_rect() {
                                            Some(bbox) => group_resize_cursor(
                                                bbox,
                                                self.transform_handles.hover_handle,
                                                &self.session.viewport,
                                            ),
                                            None => egui::CursorIcon::Default,
                                        }
                                    } else {
                                        match selected.first() {
                                            Some(item) => resize_handle_cursor(
                                                item,
                                                self.transform_handles.hover_handle,
                                                &self.session.viewport,
                                            ),
                                            None => egui::CursorIcon::Default,
                                        }
                                    }
                                }
                                Handle::Rotate => egui::CursorIcon::Grab,
                                Handle::Endpoint(_) | Handle::SegmentMid(_) => {
                                    egui::CursorIcon::Grab
                                }
                                Handle::ElbowSegment(_) => egui::CursorIcon::Grab,
                                Handle::FlipH => egui::CursorIcon::ResizeHorizontal,
                                Handle::FlipV => egui::CursorIcon::ResizeVertical,
                                Handle::None => {
                                    // 在 item 上时显示移动光标
                                    if interaction::get_item_at(
                                        pos,
                                        &self.session.scene,
                                        &self.session.viewport,
                                    )
                                    .is_some()
                                    {
                                        egui::CursorIcon::Move
                                    } else {
                                        egui::CursorIcon::Default
                                    }
                                }
                            }
                        };
                        ctx.output_mut(|o| o.cursor_icon = cursor);
                    }
                } else {
                    self.transform_handles.hover_handle = Handle::None;
                }

                // 拖拽中：更新预览（含裁剪模式拖拽，crop_mode.dragging 不在 DragState 内）
                // 仅当画布起源的拖拽进行中才更新；从 Window 起源的 drag 不会进入此分支
                // （因为 begin_drag 有 pointer_on_canvas 守卫，Window 点击不会启动画布 drag）。
                let crop_dragging = self
                    .crop_mode
                    .as_ref()
                    .is_some_and(|c| c.dragging.is_some());
                let drag_in_progress = !matches!(self.drag, DragState::Idle) || crop_dragging;
                if primary_down && drag_in_progress {
                    if let Some(pos) = pointer_pos {
                        let free_scale = ctx.input(|i| i.modifiers.ctrl);
                        let axis_lock = ctx.input(|i| i.modifiers.shift);
                        self.update_drag_preview(pos, free_scale, axis_lock);
                        ctx.request_repaint();
                    }
                }

                // 按下：开始拖拽（手柄优先，否则移动）。
                // pointer_on_canvas 守卫确保只有 pointer 在画布上且未被遮挡时才开始拖拽，
                // 避免点击设置/Debug 窗口时穿透触发画布 drag。
                // 菜单打开时也不启动拖拽（render_context_menu 负责检测点击外部并关闭菜单）。
                // 按在链接 badge 上时不启动拖拽（plan #6）：badge 的 interact 会在
                // 释放沿登记 pending_link_open，这里只须把拖拽让开。
                if primary_pressed
                    && !over_link_badge
                    && !self.context_menu_open
                    && pointer_on_canvas
                {
                    if let Some(pos) = pointer_pos {
                        let additive = ctx.input(|i| i.modifiers.shift);
                        let free_scale = ctx.input(|i| i.modifiers.ctrl);
                        let alt = ctx.input(|i| i.modifiers.alt);
                        self.begin_drag(pos, additive, free_scale, alt);
                    }
                }

                // 释放：固化到 undo 栈
                if primary_released {
                    self.end_drag();
                }

                // 链接 badge 点击（plan #6）：render 阶段登记，这里统一打开。
                // 放在 end_drag 之后：点击 badge 时 press 被守卫跳过，drag 恒 Idle。
                if primary_released {
                    if let Some(id) = self.pending_link_open.take() {
                        self.open_item_link(id);
                    }
                }

                // 右键菜单
                if response.clicked_by(egui::PointerButton::Secondary) {
                    if let Some(pos) = response.hover_pos() {
                        self.open_context_menu_at(pos);
                    }
                }
            }
        });

        // 面板滑入滑出动画（Blender T/N 切换）：固定步长推进（不依赖 stable_dt，
        // 避免空闲后首帧 dt 偏大导致 anim 一步跳过大部分进度→"突然出现"）；
        // 到阈值 snap 到目标（避免指数缓动渐近线尾部 anim→0 永不到 0→边缘卡顿）。
        const ANIM_RATE: f32 = 0.25;
        let toolbar_target = self.toolbar_visible as i32 as f32;
        let props_target = self.props_visible as i32 as f32;
        self.toolbar_anim += (toolbar_target - self.toolbar_anim) * ANIM_RATE;
        self.props_anim += (props_target - self.props_anim) * ANIM_RATE;
        if (self.toolbar_anim - toolbar_target).abs() < 0.01 {
            self.toolbar_anim = toolbar_target;
        }
        if (self.props_anim - props_target).abs() < 0.01 {
            self.props_anim = props_target;
        }
        if (self.toolbar_anim - toolbar_target).abs() > 1e-3
            || (self.props_anim - props_target).abs() > 1e-3
        {
            ctx.request_repaint();
        }

        // 悬浮工具栏 / 属性栏 / HUD：纯净视图下全部隐藏，画布交互保持可用。
        if !self.pure_view {
            // 悬浮工具栏（左上，Excalidraw 风格固定位置浮层 + 圆角倒角）：
            // Area + Order::Foreground 悬浮在画布之上，不占位、不推挤画布。
            // 主菜单 ☰ 独立固定在更左上（工具栏隐藏时仍可用）。
            self.render_main_menu(ctx);
            self.render_toolbar(ctx);

            // 悬浮属性栏（右侧，无选中时自动隐藏或显示默认样式栏）。
            self.render_props_panel(ctx);

            // 悬浮 HUD（缩放百分数 + 语言切换 + flash toast）：
            // 必须在 CentralPanel 之后绘制，才能盖在画布之上，并让画布的
            // `response.hovered()` 自动排除 HUD 占用的区域（避免穿透触发画布拖拽）。
            self.render_hud(ctx);
        } else {
            // 跳过 render_hud 时也要保证焦点标记不残留（防 handle_shortcuts 死锁）。
            self.zoom_hud_focused = false;
            self.render_pure_view_hint(ctx);
        }

        // 文本编辑 overlay（spec L243 P2-5）
        self.render_text_editor(ctx);

        // 画框编号编辑 overlay（Phase D）
        self.render_frame_number_editor(ctx);

        // 上下文菜
        if self.context_menu_open {
            self.render_context_menu(ctx);
        }

        // 颜色采样 overlay（spec §2.2
        if self.color_picker_active {
            self.render_color_picker_overlay(ctx);
        }

        // 设置面板
        if self.settings_open {
            self.render_settings_window(ctx);
        }

        // 「关于」窗口（显示当前版本）
        if self.about_open {
            self.render_about_window(ctx);
        }

        // 图表粘贴选择浮层（plan #8）
        if self.pending_chart.is_some() {
            self.render_chart_chooser(ctx);
        }

        // mermaid 输入弹窗（plan #9）
        if self.mermaid_open {
            self.render_mermaid_window(ctx);
        }

        // 导出选区对话框（Ctrl+Shift+E）
        self.render_export_selection_dialog(ctx);
        self.render_export_images_dialog(ctx);
        self.render_paste_as_dialog(ctx);

        // 快捷键派发（改绑捕获入口已按 ADR-0007 / D6 移除，这里只保留查表派发）
        self.handle_shortcuts(ctx);

        // 保存提示对话框（关闭/新建时若 dirty 弹出
        self.render_save_prompt(ctx);

        // 只读横幅与只读态弹窗（ADR-0009 / T2）
        self.render_readonly_banner(ctx);
        self.render_readonly_prompt(ctx);

        // MCP 接管确认（仅由「用户手动点徽标开启」触发；启动不再弹窗）
        if self
            .mcp
            .as_ref()
            .is_some_and(|m| m.takeover_prompt().is_some())
        {
            self.render_mcp_takeover_prompt(ctx);
        }

        // 自动保存恢复提示（plan #5）：打开 .prz 时检测到较新备份
        if self.pending_autosave_restore.is_some() {
            self.render_autosave_restore_prompt(ctx);
        }

        // 后台任务进度条（spec L298：加保存时显示进度）
        if self.bg_ops.pending > 0 {
            egui::Window::new("background_progress")
                .title_bar(false)
                .resizable(false)
                .collapsible(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    let msg = self
                        .bg_ops
                        .msg
                        .clone()
                        .unwrap_or_else(|| t(self.lang, T::FlashProcessing).to_string());
                    // 同 flash toast：把排版上限钉死（屏宽 − 两侧留白），带长路径的
                    // 消息稳定折行留在屏内，而不是横向溢出被裁或逐帧收缩。
                    let max_w =
                        (ctx.content_rect().width() - 2.0 * FLASH_TOAST_SIDE_MARGIN).max(200.0);
                    ui.set_max_width(max_w);
                    ui.vertical_centered(|ui| {
                        ui.add_space(4.0);
                        ui.label(&msg);
                        ui.add_space(6.0);
                        ui.add(egui::Spinner::new());
                        ui.add_space(4.0);
                    });
                });
        }

        // 连续编辑结算（Phase H）：整帧无控件变化时，把待合并编辑合成为一条 undo 命令。
        // 拖动中（本帧仍有控件变更）则保留，等下一帧无变更时再结算——整段拖动一次 undo。
        if let Some(pending) = self.prop_edit_pending.take() {
            if !self.prop_changed_this_frame {
                if let Some(cmd) = prop_cmd(pending, &self.session.scene) {
                    self.push_cmd(cmd);
                }
            } else {
                self.prop_edit_pending = Some(pending);
            }
        }
    }
}

// ─────────────────────────── 渲染 ───────────────────────────

impl PReferZApp {
    // ─────────────────────────── Present（Slide 演示） ───────────────────────────

    /// 渲染欢迎页（空场景时显示）。
    /// 居中显示标题 + 提示 + 最近文件列表按钮。
    fn render_welcome_page(&mut self, ui: &mut egui::Ui, screen_rect: &egui::Rect) {
        let center = screen_rect.center();
        let panel_w = 420.0;
        let panel_x = center.x - panel_w / 2.0;
        let mut y = center.y - 140.0;

        // Icon（标题上方，64×64 居中；懒加载复用 assets/icon.png）
        let ctx = ui.ctx().clone();
        let logo_tex = self.logo_texture.get_or_insert_with(|| {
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
        });
        let icon_size = 64.0;
        let icon_rect = egui::Rect::from_min_size(
            egui::pos2(center.x - icon_size / 2.0, y - icon_size - 10.0),
            egui::vec2(icon_size, icon_size),
        );
        ui.painter().image(
            logo_tex.id(),
            icon_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );

        // 标题
        ui.painter().text(
            egui::pos2(center.x, y),
            egui::Align2::CENTER_CENTER,
            t(self.lang, T::WelcomeTitle),
            egui::FontId::proportional(42.0),
            self.theme.text_primary(&ctx),
        );
        y += 44.0;
        // 分隔线：标题与最近文件之间的居中短横线（不放 tagline 文案）
        let line_w = 220.0;
        ui.painter().line_segment(
            [
                egui::pos2(center.x - line_w / 2.0, y),
                egui::pos2(center.x + line_w / 2.0, y),
            ],
            egui::Stroke::new(1.0, self.theme.text_tertiary(&ctx)),
        );
        y += 32.0;

        // 最近文件列表
        if !self.recent_files.is_empty() {
            ui.painter().text(
                egui::pos2(center.x, y),
                egui::Align2::CENTER_CENTER,
                t(self.lang, T::WelcomeRecentFiles),
                egui::FontId::proportional(14.0),
                self.theme.text_secondary(&ctx),
            );
            y += 22.0;

            // 借用切片避免 &mut self 冲突；点击记录到 pending_open_recent
            let recent: Vec<PathBuf> = self.recent_files.iter().take(8).cloned().collect();
            for path in recent {
                let row_rect =
                    egui::Rect::from_min_size(egui::pos2(panel_x, y), egui::vec2(panel_w, 26.0));
                let resp = ui
                    .scope_builder(egui::UiBuilder::new().max_rect(row_rect), |ui| {
                        let btn = egui::Button::new(path.to_string_lossy())
                            .min_size(egui::vec2(panel_w, 0.0));
                        ui.add(btn).clicked()
                    })
                    .inner;
                if resp {
                    self.pending_open_recent = Some(path);
                }
                y += 30.0;
            }
        } else {
            ui.painter().text(
                egui::pos2(center.x, y),
                egui::Align2::CENTER_CENTER,
                t(self.lang, T::WelcomeHint),
                egui::FontId::proportional(14.0),
                self.theme.text_tertiary(&ctx),
            );
        }
    }

    /// 悬浮工具栏（左上角固定位置浮层）：9 个绘图工具 + 取色器垂直排列，圆角倒角 +
    /// 柔和阴影；其下分隔线接入全局开关组（语言/明暗/默认风格/MCP，2026-10-29 自左下
    /// HUD 移入）与帮助按钮。缩放仍留在左下 HUD（见 `render_hud`）。
    ///
    /// Excalidraw 风格：`Area` + `Order::Foreground` 悬浮在画布之上，不占位、不推挤
    /// 画布；`interactable(true)` 让按钮可点，画布 `pointer_on_canvas` 守卫自动排除
    /// 被工具栏遮挡的区域（与 HUD 同模式）。未选中工具按钮透明填充（让 bar 底色透出，
    /// hover 时 egui 自动高亮），选中态实心填充 `selection.bg_fill`。
    fn render_toolbar(&mut self, ctx: &egui::Context) {
        // 始终渲染 Area（避免首次 show 时 egui 布局首帧在默认位置闪现）；
        // anim=0 时偏移到屏幕左外完全不可见，屏外 Area 不拦截鼠标事件。
        // anim 直接映射偏移：anim=1 正常位置，anim=0 滑出屏幕左外。
        // 滑出距离需覆盖 Area 实际宽度（内容 + 两侧 inner_margin + stroke + 余量），
        // 否则 anim=0 时面板边缘残留在屏内。
        let width = chrome::TOOL_BTN_SIZE + 2.0 * chrome::BAR_INNER_MARGIN as f32;
        let slide_dist = width + chrome::BAR_MARGIN + 16.0;
        let offset_x = chrome::BAR_MARGIN - (1.0 - self.toolbar_anim) * slide_dist;
        // 主菜单 ☰ 占左上角一行（独立 Area），工具栏整体下移避让。
        let toolbar_top = chrome::BAR_MARGIN
            + chrome::TOOL_BTN_SIZE
            + 2.0 * chrome::BAR_INNER_MARGIN as f32
            + MAIN_MENU_TOOLBAR_GAP;
        egui::Area::new(egui::Id::unique("toolbar"))
            .anchor(egui::Align2::LEFT_TOP, egui::vec2(offset_x, toolbar_top))
            .order(egui::Order::Foreground)
            .constrain(false)
            .interactable(true)
            .show(ctx, |ui| {
                chrome::floating_bar_frame(ui.style()).show(ui, |ui| {
                    // 悬浮层 hover 统一为「底色变化、无描边」（工具/开关/帮助）：
                    // egui 默认的 bg_stroke 白边在透明浮层上像多画一圈框。
                    chrome::use_tint_hover(ui);
                    // 紧凑行距：按钮之间只留 TOOL_BTN_GAP（egui 默认 item_spacing 会
                    // 再叠加一层，导致工具组比下方开关组松散）。
                    ui.spacing_mut().item_spacing.y = chrome::TOOL_BTN_GAP;
                    // 图标全部 painter 手绘（见 ui/tool_icons.rs），统一 24×24 网格与
                    // 线宽；嵌入字体字形粗细/大小不可控，Unicode 也没有滴管 emoji。
                    // 第四项为快捷键角标（数字键优先，无数字键的工具显示主字母键），
                    // 对应 keymap.rs 绑定：1=Select 2=Rect 3=Diamond 4=Ellipse
                    // 5=Elbow 6=Line 7=Freehand；Frame=F 无数字键。多边形工具
                    // 不在工具栏（直线可转多边形，Shift+P 键位仍有效）。
                    let tools: [(Tool, tool_icons::ToolIcon, T, &str); 9] = [
                        (
                            Tool::Select,
                            tool_icons::ToolIcon::SelectCursor,
                            T::ToolSelect,
                            "1",
                        ),
                        (
                            Tool::Shape(ShapeType::Rectangle),
                            tool_icons::ToolIcon::Rectangle,
                            T::ToolRectangle,
                            "2",
                        ),
                        (
                            Tool::Shape(ShapeType::Diamond),
                            tool_icons::ToolIcon::Diamond,
                            T::ToolDiamond,
                            "3",
                        ),
                        (
                            Tool::Shape(ShapeType::Ellipse),
                            tool_icons::ToolIcon::Ellipse,
                            T::ToolEllipse,
                            "4",
                        ),
                        (
                            Tool::Elbow,
                            tool_icons::ToolIcon::ElbowArrow,
                            T::ToolElbow,
                            "5",
                        ),
                        (Tool::Linear, tool_icons::ToolIcon::Linear, T::ToolLine, "6"),
                        (
                            Tool::Freehand,
                            tool_icons::ToolIcon::Freehand,
                            T::ToolFreehand,
                            "7",
                        ),
                        (Tool::Text, tool_icons::ToolIcon::Text, T::ToolText, "8"),
                        (Tool::Frame, tool_icons::ToolIcon::Frame, T::ToolFrame, "F"),
                    ];
                    for (tool, icon, key, badge) in tools {
                        let is_active = self.tool == tool;
                        // 未选中时不显式 fill：让 `use_tint_hover` 的 hover 底色
                        // 透出（Button::fill 会覆盖三态背景）。选中态用 selection
                        // 实心填充，hover 时保持选中色不变。
                        let mut btn = egui::Button::new("")
                            .min_size(egui::vec2(chrome::TOOL_BTN_SIZE, chrome::TOOL_BTN_SIZE));
                        if is_active {
                            btn = btn.fill(ui.visuals().selection.bg_fill);
                        }
                        let resp = ui.add(btn);
                        // 手绘图标用 interact 态文字色：hover/active 时随 egui 变色，
                        // 选中态用 strong 文字色保证在实心填充上可读。
                        let fg = if is_active {
                            ui.visuals().strong_text_color()
                        } else {
                            ui.style().interact(&resp).text_color()
                        };
                        tool_icons::draw(ui.painter(), resp.rect, &icon, fg);
                        // 右下角快捷键角标（Excalidraw 风格）：小号淡色数字/字母，
                        // 选中态用 strong text color 保证在实心填充上可读。
                        let badge_color = if is_active {
                            ui.visuals().strong_text_color()
                        } else {
                            ui.visuals().weak_text_color()
                        };
                        ui.painter().text(
                            resp.rect.right_bottom() - egui::vec2(3.0, 2.0),
                            egui::Align2::RIGHT_BOTTOM,
                            badge,
                            egui::FontId::proportional(9.0),
                            badge_color,
                        );
                        if resp.on_hover_text(t(self.lang, key)).clicked() {
                            self.tool = tool;
                            self.drag = DragState::Idle;
                        }
                    }
                    // 取色器（与绘图工具同组、同尺寸）：激活时与选中工具一样实心填充，
                    // 右下角快捷键角标与工具一致；图标用 painter 手绘滴管（Unicode 没有
                    // 滴管 emoji，内嵌字体也无对应字形）。
                    self.render_color_picker_tool_button(ui);
                    // —— 全局开关组（2026-10-29 自左下 HUD 移入，置于帮助按钮之上）：
                    // 语言 / 明暗 / 默认风格 / MCP 桥接。四项与工具按钮同列竖排，
                    // 分隔线区隔工具组；文字说明全部交给悬停提示。
                    ui.separator();
                    self.render_lang_switch(ui);
                    self.render_theme_switch(ui, ctx);
                    self.render_style_switch(ui);
                    self.render_mcp_switch(ui);
                    // 帮助按钮（plan #25，自右下角 HUD 移入工具栏最下方）：
                    // 与工具按钮同风格，分隔线区隔；spawn 独立实例打开内嵌
                    // help.prz——真 App 全功能（可编辑），但改动不回存。
                    // 问号用 painter 画在按钮正中：egui Button 的文本布局对
                    // "?" 这类单字符会偏上/偏右，CENTER_CENTER 强制居中；
                    // 字号取 Body 与字形图标一致。
                    ui.separator();
                    let help_resp = ui
                        .add(
                            egui::Button::new("")
                                .min_size(egui::vec2(chrome::TOOL_BTN_SIZE, chrome::TOOL_BTN_SIZE)),
                        )
                        .on_hover_text(t(self.lang, T::OpenHelp));
                    ui.painter().text(
                        help_resp.rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "?",
                        egui::TextStyle::Body.resolve(ui.style()),
                        ui.style().interact(&help_resp).text_color(),
                    );
                    if help_resp.clicked() {
                        self.spawn_help_instance();
                    }
                });
            });
    }

    /// 侧栏开关按钮骨架：固定 28×28 命中区 + hover 底色 + 悬停提示。
    /// 返回 `Response` 供调用方处理点击；`paint` 收到 (painter, rect, 前景色,
    /// 底色)——底色在 hover 时是混合高亮色，主题月牙要靠它"挖除"出弧口。
    fn sidebar_switch_button(
        &self,
        ui: &mut egui::Ui,
        hint: String,
        paint: impl FnOnce(&egui::Painter, egui::Rect, egui::Color32, egui::Color32),
    ) -> egui::Response {
        // 与工具按钮、主菜单、开关同尺寸（chrome::TOOL_BTN_SIZE），整列视觉统一。
        let (rect, resp) = ui.allocate_exact_size(
            egui::vec2(chrome::TOOL_BTN_SIZE, chrome::TOOL_BTN_SIZE),
            egui::Sense::click(),
        );
        let resp = resp.on_hover_text(hint);
        if ui.is_rect_visible(rect) {
            let fg = ui.style().interact(&resp).text_color();
            let bar_bg = ui.visuals().window_fill;
            let bg = if resp.hovered() {
                // 与工具栏按钮同配方（chrome::hover_tint）：浮层内一律底色高亮。
                let c = chrome::hover_tint(ui);
                ui.painter().rect_filled(rect, 4.0, c);
                c
            } else {
                bar_bg
            };
            paint(ui.painter(), rect, fg, bg);
        }
        resp
    }

    /// 语言切换（侧栏，2026-10-29 自左下 HUD 移入）：
    /// 按钮显示**切换目标**语言的短名（与 HUD 语义一致），悬停显示全名。
    fn render_lang_switch(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let resp = self.sidebar_switch_button(
            ui,
            lang.toggled().display_name().to_string(),
            |p, rect, fg, _bg| {
                p.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    lang.toggled().short_name(),
                    egui::FontId::proportional(13.0),
                    fg,
                );
            },
        );
        if resp.clicked() {
            self.lang = lang.toggled();
            self.persist_config();
        }
    }

    /// 明暗主题切换（侧栏）：light 画月牙、dark 画太阳（沿用 HUD 手绘配方，
    /// 嵌入字体无可靠月牙字形）。Auto 下按当前生效外观显示，点击显式切相反态。
    fn render_theme_switch(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let dark_now = self.theme.is_dark(ctx);
        let hint = t(self.lang, T::ThemeToggleHint).to_string();
        let resp = self.sidebar_switch_button(ui, hint, |p, rect, fg, bg| {
            let c = rect.center();
            if dark_now {
                // 太阳：实心圆 + 8 道射线
                p.circle_filled(c, 3.4, fg);
                for k in 0..8usize {
                    let a = std::f32::consts::TAU * k as f32 / 8.0;
                    let (dy, dx) = a.sin_cos();
                    p.line_segment(
                        [
                            c + egui::vec2(dx * 5.2, dy * 5.2),
                            c + egui::vec2(dx * 7.6, dy * 7.6),
                        ],
                        egui::Stroke::new(1.4_f32, fg),
                    );
                }
            } else {
                // 月牙：实心圆 + 右上偏置的底色圆挖除
                p.circle_filled(c + egui::vec2(-0.6, 0.4), 5.8, fg);
                p.circle_filled(c + egui::vec2(3.4, -2.0), 5.0, bg);
            }
        });
        if resp.clicked() {
            self.theme = if dark_now {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            };
            self.persist_config();
        }
    }

    /// 默认风格切换（侧栏）：显示**切换目标**——当前草绘→45° 直线（规整），
    /// 当前规整→铅笔（草绘）。点击逻辑与设置面板「默认风格总开关」一致：
    /// 覆盖新建默认档并持久化。
    fn render_style_switch(&mut self, ui: &mut egui::Ui) {
        let sketch_now = self.default_style == DefaultStylePreset::Sketch;
        let hint = t(
            self.lang,
            if sketch_now {
                T::StyleToggleToClean
            } else {
                T::StyleToggleToSketch
            },
        )
        .to_string();
        let resp = self.sidebar_switch_button(ui, hint, |p, rect, fg, _bg| {
            // 20×20 图标坐标系居中到按钮内
            let o = rect.center() - egui::vec2(10.0, 10.0);
            let q = |x: f32, y: f32| o + egui::vec2(x, y);
            if sketch_now {
                // 规整目标：45° 斜线 + 垂直端刻度（尺寸线样式）
                p.line_segment([q(5.0, 15.0), q(15.0, 5.0)], egui::Stroke::new(1.6_f32, fg));
                p.line_segment([q(3.4, 13.4), q(6.6, 16.6)], egui::Stroke::new(1.4_f32, fg));
                p.line_segment([q(13.4, 3.4), q(16.6, 6.6)], egui::Stroke::new(1.4_f32, fg));
            } else {
                // 草绘目标：45° 铅笔（双线笔身 + 实心笔尖三角）
                p.line_segment([q(5.0, 13.0), q(13.0, 5.0)], egui::Stroke::new(1.4_f32, fg));
                p.line_segment([q(7.2, 15.2), q(15.2, 7.2)], egui::Stroke::new(1.4_f32, fg));
                p.line_segment([q(13.0, 5.0), q(15.2, 7.2)], egui::Stroke::new(1.4_f32, fg));
                p.add(egui::Shape::convex_polygon(
                    vec![q(5.0, 13.0), q(7.2, 15.2), q(3.7, 16.5)],
                    fg,
                    egui::Stroke::NONE,
                ));
            }
        });
        if resp.clicked() {
            let preset = if sketch_now {
                DefaultStylePreset::Clean
            } else {
                DefaultStylePreset::Sketch
            };
            self.default_style = preset;
            preset.apply_to(&mut self.default_sloppiness, &mut self.default_font_family);
            self.persist_config();
        }
    }

    /// 取色器模式按钮（工具栏，与绘图工具同组）：尺寸/选中填充/快捷键角标都与
    /// 工具按钮一致；激活时图标与角标用 strong 文字色。快捷键 `I`。
    fn render_color_picker_tool_button(&mut self, ui: &mut egui::Ui) {
        let active = self.color_picker_active;
        let hint = t(
            self.lang,
            if active {
                T::ExitColorPicker
            } else {
                T::ColorPickerMode
            },
        )
        .to_string();
        let mut btn = egui::Button::new("")
            .min_size(egui::vec2(chrome::TOOL_BTN_SIZE, chrome::TOOL_BTN_SIZE));
        if active {
            btn = btn.fill(ui.visuals().selection.bg_fill);
        }
        let resp = ui.add(btn).on_hover_text(hint);
        let fg = if active {
            ui.visuals().strong_text_color()
        } else {
            ui.style().interact(&resp).text_color()
        };
        tool_icons::draw(
            ui.painter(),
            resp.rect,
            &tool_icons::ToolIcon::Eyedropper,
            fg,
        );
        // 右下角快捷键角标（与工具按钮同位置/字号）
        let badge_color = if active {
            ui.visuals().strong_text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        ui.painter().text(
            resp.rect.right_bottom() - egui::vec2(3.0, 2.0),
            egui::Align2::RIGHT_BOTTOM,
            "I",
            egui::FontId::proportional(9.0),
            badge_color,
        );
        if resp.clicked() {
            self.color_picker_active = !self.color_picker_active;
        }
    }

    /// MCP 桥接开关（侧栏，OpenCADStudio 式单一天选窗口）：右上角状态点——
    /// 绿实心=本窗口正被 agent 控制、灰实心=待命（另一窗口控制中，其退出后
    /// 本窗口 1s 内自动认领）、空心=用户已关闭。启动时若另一窗口活跃，本窗口
    /// 以空心（默认关闭）起步——不弹窗也不抢控制权，点开才申请接管。
    /// 点按切换：打开 = **申请**接管（另一存活窗口持有时先弹确认框，确认后才
    /// 切；无活实例则立即接管），关闭 = 释放。状态机见 `mcp_serve::McpServe::tick`。
    /// config 关闭 MCP 功能时 `self.mcp` 为 None，整项不渲染。
    fn render_mcp_switch(&mut self, ui: &mut egui::Ui) {
        let Some((active, disabled, port)) = self
            .mcp
            .as_ref()
            .map(|m| (m.is_active(), m.is_disabled(), m.port()))
        else {
            return;
        };
        let hint = if active {
            fill(t(self.lang, T::McpActiveHint), &[port.to_string()])
        } else if disabled {
            t(self.lang, T::McpDisabledHint).to_string()
        } else {
            t(self.lang, T::McpStandbyHint).to_string()
        };
        let resp = self.sidebar_switch_button(ui, hint, |p, rect, fg, _bg| {
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "MCP",
                egui::FontId::proportional(9.5),
                fg,
            );
            // 状态点放右上角：与工具按钮右下角的快捷键角标区分开。
            let dot = rect.right_top() + egui::vec2(-4.5, 4.5);
            if active {
                p.circle_filled(dot, 3.0, egui::Color32::from_rgb(0x3f, 0xb9, 0x50));
            } else if disabled {
                p.circle_stroke(dot, 3.0, egui::Stroke::new(1.2, fg.gamma_multiply(0.6)));
            } else {
                p.circle_filled(dot, 3.0, fg.gamma_multiply(0.45));
            }
        });
        if resp.clicked() {
            if let Some(mcp) = self.mcp.as_mut() {
                if active {
                    mcp.toggle_off();
                } else {
                    // 申请接管：另一存活窗口正被控制时只弹确认框，不静默切。
                    mcp.request_takeover();
                }
            }
        }
    }

    /// MCP 接管确认弹窗：**从存活实例手里夺控制权不静默**——只有「用户在
    /// 待命/关闭态点徽标开启」这一条入口会走到这里（启动撞上他人活跃时本窗口
    /// 默认关闭、不弹窗）。点「接管本窗口」才写文件（原 Active 下一秒 tick
    /// 让位，其已建立的 agent 连接不受影响）。「保持待命」= 什么都不动。
    fn render_mcp_takeover_prompt(&mut self, ctx: &egui::Context) {
        let Some(req) = self.mcp.as_ref().and_then(|m| m.takeover_prompt()) else {
            return;
        };
        let mut confirm = false;
        let mut decline = false;
        let port = req.port.to_string();
        egui::Window::new(t(self.lang, T::McpTakeoverTitle))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(340.0);
                ui.vertical_centered(|ui| {
                    ui.add_space(8.0);
                    ui.label(fill(t(self.lang, T::McpTakeoverPrompt), &[port]));
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(t(self.lang, T::McpTakeoverNote))
                            .small()
                            .weak(),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.button(t(self.lang, T::McpTakeoverConfirm)).clicked() {
                            confirm = true;
                        }
                        if ui.button(t(self.lang, T::McpTakeoverDecline)).clicked() {
                            decline = true;
                        }
                    });
                    ui.add_space(8.0);
                });
            });
        if let Some(mcp) = self.mcp.as_mut() {
            if confirm {
                mcp.confirm_takeover();
            } else if decline || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                // Esc 等同「保持待命」：不再给一个关不掉的弹窗。
                mcp.decline_takeover();
            }
        }
    }

    /// 替代原底部 `TopBottomPanel` 状态栏，让画布吃满窗口高度。
    /// 左下角 HUD（2026-10-08 起；2026-10-29 收缩为单个缩放胶囊）：只留
    /// − / 百分比 / +，语言、明暗、默认风格、MCP 四个开关移入左侧栏
    /// （见 `render_toolbar`，置于帮助按钮之上）。
    /// 原缩放 HUD 挂右下角，被撑满窗口的属性侧栏遮挡（Excalidraw 同样把缩放
    /// 控件放左下）。用 `egui::Area` 而非 `Window`：无标题栏、不可拖动、
    /// 不抢焦点，纯浮层。`interactable(true)` 让按钮可点；HUD 未覆盖的区域
    /// 仍透传给画布，画布的 `pointer_on_canvas` 守卫会自动排除被浮层遮挡的部分。
    fn render_hud(&mut self, ctx: &egui::Context) {
        // 每帧复位；缩放输入框若持焦会置真（供 handle_shortcuts 守卫）。
        self.zoom_hud_focused = false;
        egui::Area::new(egui::Id::unique("hud_bottom_left"))
            .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(12.0, -12.0))
            .order(egui::Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                // 行内布局 + 关闭 wrap：窄屏/缩放数值下也保持单行、宽度自适应内容。
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                // 胶囊底框（与工具栏同款 popup 外观），宽度收紧到内容。
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        // —— 缩放（− / 百分比 / +）——
                        // − / + 用与工具栏一致的 hover 底色（scope 收窄，避开
                        // 中间的 TextEdit——否则连带抹掉输入框边框）。
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;

                            // − 缩小（以视口中心为锚点，乘法步进）
                            if ui
                                .scope(|ui| {
                                    chrome::use_tint_hover(ui);
                                    ui.small_button("-")
                                })
                                .inner
                                .on_hover_text(t(self.lang, T::ZoomOut))
                                .clicked()
                            {
                                self.session.viewport.zoom_center_by(1.0 / ZOOM_BTN_FACTOR);
                            }
                            // 缩放百分比：平时是可左右拖动的数值标签（右键进入输入态）；
                            // 输入态为单行 TextEdit，Enter/失焦提交，Esc 取消。
                            let edit_id = egui::Id::unique("hud_zoom_edit");
                            let cur_pct = (self.session.viewport.zoom * 100.0).round() as i32;
                            if self.zoom_input_editing {
                                let mut buf = ui
                                    .ctx()
                                    .data(|d| d.get_temp::<String>(edit_id))
                                    .unwrap_or_else(|| cur_pct.to_string());
                                let output = egui::TextEdit::singleline(&mut buf)
                                    .id(edit_id)
                                    .desired_width(40.0)
                                    .char_limit(5)
                                    .margin(egui::vec2(2.0, 2.0))
                                    .align(egui::Align2::CENTER_TOP)
                                    .show(ui);
                                // 进入输入态首帧全选当前数值，直接打字即可替换
                                let select_key = edit_id.with("select_all");
                                let select_all = ui
                                    .ctx()
                                    .data(|d| d.get_temp::<bool>(select_key))
                                    .unwrap_or(false);
                                if select_all {
                                    let mut state = output.state;
                                    let len = buf.chars().count();
                                    state.cursor.set_char_range(Some(
                                        egui::text::CCursorRange::two(
                                            egui::text::CCursor::new(0),
                                            egui::text::CCursor::new(len),
                                        ),
                                    ));
                                    state.store(ui.ctx(), edit_id);
                                    ui.ctx().data_mut(|d| d.insert_temp(select_key, false));
                                }
                                ui.label("%");
                                let resp = (*output.response)
                                    .clone()
                                    .on_hover_text(t(self.lang, T::ZoomHint));
                                ui.ctx().data_mut(|d| d.insert_temp(edit_id, buf.clone()));
                                self.zoom_hud_focused = true;
                                if resp.lost_focus() {
                                    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                                    if !esc {
                                        let cleaned: String = buf
                                            .chars()
                                            .filter(|c| c.is_ascii_digit() || *c == '.')
                                            .collect();
                                        if let Ok(pct) = cleaned.parse::<f32>() {
                                            self.session
                                                .viewport
                                                .set_zoom_centered((pct / 100.0).max(f32::EPSILON));
                                        }
                                    }
                                    self.zoom_input_editing = false;
                                    // 提交帧保持守卫，避免同一次 Enter 被 handle_shortcuts 抢占
                                    self.zoom_hud_focused = true;
                                }
                            } else {
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(48.0, 18.0),
                                    egui::Sense::click_and_drag(),
                                );
                                let resp = resp
                                    .on_hover_text(t(self.lang, T::ZoomHint))
                                    .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                                if ui.is_rect_visible(rect) {
                                    if resp.hovered() || resp.dragged() {
                                        ui.painter().rect_filled(rect, 4.0, chrome::hover_tint(ui));
                                    }
                                    ui.painter().text(
                                        rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        format!("{cur_pct}%"),
                                        egui::TextStyle::Body.resolve(ui.style()),
                                        ui.style().interact(&resp).text_color(),
                                    );
                                }
                                // 左右拖动连续调整缩放（乘法步进，右拖放大）
                                if resp.dragged() {
                                    let dx = resp.drag_delta().x;
                                    if dx != 0.0 {
                                        self.session.viewport.zoom_center_by((dx * 0.005).exp());
                                    }
                                }
                                // 右键进入输入态
                                if resp.secondary_clicked() {
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(edit_id, cur_pct.to_string());
                                        d.insert_temp(edit_id.with("select_all"), true);
                                    });
                                    ui.ctx().memory_mut(|m| m.request_focus(edit_id));
                                    self.zoom_input_editing = true;
                                    self.zoom_hud_focused = true;
                                }
                            }
                            // + 放大
                            if ui
                                .scope(|ui| {
                                    chrome::use_tint_hover(ui);
                                    ui.small_button("+")
                                })
                                .inner
                                .on_hover_text(t(self.lang, T::ZoomIn))
                                .clicked()
                            {
                                self.session.viewport.zoom_center_by(ZOOM_BTN_FACTOR);
                            }
                            // 适应画布（Shift+1）：与 −/+ 同款小按钮；四角取景框由
                            // painter 绘制（内嵌字体无合适字形，手绘风格统一）。
                            let fit_resp = ui
                                .scope(|ui| {
                                    chrome::use_tint_hover(ui);
                                    ui.add(egui::Button::new("").min_size(egui::vec2(20.0, 18.0)))
                                })
                                .inner
                                .on_hover_text(
                                    self.shortcut_hint(T::FitToCanvas, &[Action::FitToScreen]),
                                );
                            if ui.is_rect_visible(fit_resp.rect) {
                                // 正方形图标区（按钮本身略扁，取短边保持方形观感）
                                let side = (fit_resp.rect.width().min(fit_resp.rect.height())
                                    - 8.0)
                                    .max(4.0);
                                let r = egui::Rect::from_center_size(
                                    fit_resp.rect.center(),
                                    egui::vec2(side, side),
                                );
                                let stroke = egui::Stroke::new(
                                    1.4_f32,
                                    ui.style().interact(&fit_resp).text_color(),
                                );
                                let l = 3.5_f32;
                                let p = ui.painter();
                                for (corner, sx, sy) in [
                                    (r.left_top(), 1.0_f32, 1.0_f32),
                                    (r.right_top(), -1.0, 1.0),
                                    (r.left_bottom(), 1.0, -1.0),
                                    (r.right_bottom(), -1.0, -1.0),
                                ] {
                                    p.line_segment(
                                        [corner, corner + egui::vec2(sx * l, 0.0)],
                                        stroke,
                                    );
                                    p.line_segment(
                                        [corner, corner + egui::vec2(0.0, sy * l)],
                                        stroke,
                                    );
                                }
                            }
                            if fit_resp.clicked() {
                                self.fit_to_screen();
                            }
                            // 缩放到选区（Shift+2）：选中框 + 四角手柄 + 中心点。
                            // 无选区时禁用（动作本身只 flash 提示），悬停仍显示提示。
                            let has_selection = !self.session.scene.selection.is_empty();
                            let sel_hint =
                                self.shortcut_hint(T::ZoomToSelection, &[Action::ZoomToSelection]);
                            let sel_resp = ui
                                .scope(|ui| {
                                    chrome::use_tint_hover(ui);
                                    ui.add_enabled(
                                        has_selection,
                                        egui::Button::new("").min_size(egui::vec2(20.0, 18.0)),
                                    )
                                })
                                .inner;
                            let sel_resp = if has_selection {
                                sel_resp.on_hover_text(sel_hint)
                            } else {
                                sel_resp.on_disabled_hover_text(sel_hint)
                            };
                            if ui.is_rect_visible(sel_resp.rect) {
                                let side = (sel_resp.rect.width().min(sel_resp.rect.height())
                                    - 8.0)
                                    .max(4.0);
                                let r = egui::Rect::from_center_size(
                                    sel_resp.rect.center(),
                                    egui::vec2(side, side),
                                );
                                let color = ui.style().interact(&sel_resp).text_color();
                                let p = ui.painter();
                                let stroke = egui::Stroke::new(1.4_f32, color);
                                let l = 3.0_f32;
                                for (corner, sx, sy) in [
                                    (r.left_top(), 1.0_f32, 1.0_f32),
                                    (r.right_top(), -1.0, 1.0),
                                    (r.left_bottom(), 1.0, -1.0),
                                    (r.right_bottom(), -1.0, -1.0),
                                ] {
                                    p.line_segment(
                                        [corner, corner + egui::vec2(sx * l, 0.0)],
                                        stroke,
                                    );
                                    p.line_segment(
                                        [corner, corner + egui::vec2(0.0, sy * l)],
                                        stroke,
                                    );
                                }
                                // 中间选择箭头（复用工具栏选择光标，缩至一半）
                                tool_icons::select_cursor_at(p, r.center(), color, 0.5);
                            }
                            if sel_resp.clicked() {
                                self.zoom_to_selection();
                            }

                            // 画布锁开关（painter 手绘锁钩 + 锁体，锁定时琥珀色高亮，避免字体 cmap 缺字形）
                            let lock_hint = self
                                .shortcut_hint(T::TooltipLockCanvas, &[Action::ToggleCanvasLock]);
                            let lock_resp = ui
                                .scope(|ui| {
                                    chrome::use_tint_hover(ui);
                                    ui.add(egui::Button::new("").min_size(egui::vec2(20.0, 18.0)))
                                })
                                .inner
                                .on_hover_text(lock_hint);
                            if ui.is_rect_visible(lock_resp.rect) {
                                let c = lock_resp.rect.center();
                                let color = if self.canvas_locked {
                                    egui::Color32::from_rgb(235, 175, 55)
                                } else {
                                    ui.style().interact(&lock_resp).text_color()
                                };
                                let stroke = egui::Stroke::new(1.4_f32, color);
                                let p = ui.painter();
                                let body = egui::Rect::from_min_max(
                                    c + egui::vec2(-4.0, 0.0),
                                    c + egui::vec2(4.0, 6.0),
                                );
                                p.rect_filled(body, 1.5, color);
                                let (lx, rx) = (c.x - 2.5, c.x + 2.5);
                                let (top, bot) = (c.y - 5.0, c.y + 0.5);
                                p.line_segment([egui::pos2(lx, bot), egui::pos2(lx, top)], stroke);
                                p.line_segment([egui::pos2(lx, top), egui::pos2(rx, top)], stroke);
                                if self.canvas_locked {
                                    p.line_segment(
                                        [egui::pos2(rx, top), egui::pos2(rx, bot)],
                                        stroke,
                                    );
                                }
                            }
                            if lock_resp.clicked() {
                                self.toggle_canvas_lock();
                            }
                        });
                    });
            });

        self.render_flash_toast(ctx);
    }

    /// flash 提示的悬浮 toast。原由状态栏承载，随状态栏移除后移到画布底部居中。
    /// `interactable(false)`：纯提示，不拦截画布指针事件。
    fn render_flash_toast(&self, ctx: &egui::Context) {
        let Some((msg, _)) = self.flash_status.as_ref() else {
            return;
        };
        let msg = msg.clone();
        // 与对齐参考线同色（低饱和主题灰）：亮色弹层上对比度足够，暗色弹层同样可辨。
        let flash_color = theme::overlay_palette(self.theme.is_dark(ctx)).align_guide;
        // Id 带上本次 flash 的序号：`Area` 会把内容尺寸记忆在 `AreaState` 里，
        // 下一帧以该尺寸作为 `max_rect`（见 egui `Area::end()`：
        // `state.size = Some(content_ui.min_size())`）。若沿用固定 Id，新文案会
        // 按上一条（可能已被收缩过的）宽度排版，居中位置也慢一帧。换新 Id 则走
        // 一次 sizing pass，结束时 egui 自带 `request_repaint()`，真实宽度立刻到位。
        egui::Area::new(egui::Id::unique(("flash_toast", self.flash_seq)))
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -16.0))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                // 把排版宽度钉死，不让它来自 Area 的记忆尺寸：`Area::end()` 每帧
                // 把 `state.size` 收缩成内容 `min_size()`，下一帧又拿它当 `max_rect`，
                // 而 flash 多为无 ASCII 空格的中文，默认 `Words` 模式把整句当一个
                // 超长"单词"按字符硬拆 → 可用宽度逐帧变小，最终塌成正一列（每行
                // 一个字），只在有重绘时发生所以"有时正常有时竖条"。显式 set_max_width
                // 后收缩链被切断：短文案单行，超长文案（带路径的错误）稳定折行且
                // 始终留在屏幕内（Extend 会让它横向溢出被两侧裁掉）。
                let max_w = (ctx.content_rect().width() - 2.0 * FLASH_TOAST_SIDE_MARGIN).max(200.0);
                ui.set_max_width(max_w);
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::symmetric(12, 6))
                    .show(ui, |ui| {
                        ui.colored_label(flash_color, msg);
                    });
            });
    }

    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    fn render_debug_panel(&self, ctx: &egui::Context) {
        egui::Window::new("Debug")
            .default_pos(egui::Pos2::new(10.0, 10.0))
            .default_size(egui::Vec2::new(320.0, 220.0))
            .show(ctx, |ui| {
                ui.label(format!(
                    "Pointer: {:?}",
                    ctx.input(|i| i.pointer.latest_pos())
                ));
                ui.label(format!(
                    "Hover handle: {:?}",
                    self.transform_handles.hover_handle
                ));
                ui.label(format!(
                    "Active handle: {:?}",
                    self.transform_handles.active_handle
                ));
                ui.label(format!(
                    "Is dragging: {}",
                    self.transform_handles.is_dragging
                ));
                ui.label(format!("Drag state: {}", drag_state_name(&self.drag)));
                ui.label(format!(
                    "Selection: {} items",
                    self.session.scene.selection.len()
                ));
                ui.label(format!(
                    "Pan: ({:.1}, {:.1}) Zoom: {:.3}",
                    self.session.viewport.pan.x,
                    self.session.viewport.pan.y,
                    self.session.viewport.zoom
                ));
                ui.separator();
                if let Some(id) = self.session.scene.selection.iter().next() {
                    if let Some(item) = self.session.scene.get_item(id) {
                        ui.label(format!("Selected item {}:", id));
                        ui.label(format!(
                            "  pos: ({:.1}, {:.1})",
                            item.transform.pos.x, item.transform.pos.y
                        ));
                        ui.label(format!(
                            "  scale: ({:.2}, {:.2})",
                            item.transform.scale.x, item.transform.scale.y
                        ));
                        ui.label(format!(
                            "  rotation: {:.2}°",
                            item.transform.rotation.to_degrees()
                        ));
                        ui.label(format!("  z: {}", item.z));
                    }
                }
            });
    }
}

fn drag_state_name(d: &DragState) -> &'static str {
    match d {
        DragState::Idle => "Idle",
        DragState::HandleTransform { .. } => "HandleTransform",
        DragState::GroupTransform { .. } => "GroupTransform",
        DragState::MoveItems { .. } => "MoveItems",
        DragState::BoxSelect { .. } => "BoxSelect",
        DragState::CreatingShape { .. } => "CreatingShape",
        DragState::LineEndpoint { .. } => "LineEndpoint",
        DragState::ElbowSegment { .. } => "ElbowSegment",
        DragState::CreatingFrame { .. } => "CreatingFrame",
        DragState::CreatingPolygon { .. } => "CreatingPolygon",
        DragState::Drawing { .. } => "Drawing",
    }
}

/// 是否为文本容器（封闭形状）。矩形/椭圆/菱形恒可；多段线仅闭合时可；
/// Elbow 连接器恒不可（开放线，非容器）。
fn is_text_container(kind: &ItemKind) -> bool {
    if let ItemKind::Shape {
        shape_type, closed, ..
    } = kind
    {
        matches!(
            shape_type,
            ShapeType::Rectangle | ShapeType::Ellipse | ShapeType::Diamond
        ) || (matches!(shape_type, ShapeType::Polyline) && *closed)
    } else {
        false
    }
}

/// 图片 mesh 顶点色（tint）：把「白色 × 不透明度」按 egui 的**预乘 alpha** 语义展开。
///
/// egui painter 以预乘 alpha 混合（`ONE, ONE_MINUS_SRC_ALPHA`），顶点色 RGB 必须已随
/// alpha 缩放。此前直接写 `from_rgba_premultiplied(255,255,255,alpha)`——RGB=255 > alpha
/// 是非法的过亮预乘色，与描边/填充曾出现的「设 50% 却几乎不透明」同源。白色 (255,255,255)
/// 乘 alpha/255 即 (alpha,alpha,alpha)，与 [`crate::ui::stylers`] 里填充的预乘处理一致。
fn pixmap_tint(alpha: u8) -> egui::Color32 {
    egui::Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha)
}

/// 判断路径是否PReferZ 项目文件prz）
fn is_project_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("prz"))
        .unwrap_or(false)
}

/// 以子进程方式启动自身的一个新实例（「在新窗口打开 .prz」、打开帮助文档）。
///
/// macOS 上如果自身位于 `X.app/Contents/MacOS/`，直接 exec 可执行文件会绕开
/// LaunchServices：新进程不算「由系统启动的 App」——Dock 里可能不出现独立图标、
/// 抢不到前台、也拿不到 bundle 的 Info.plist（图标/文件关联都失效）。此时改用
/// `open -n -a X.app --args …`，由系统按正常 App 启动路径拉起。
/// 开发态（`target/debug/preferz`）没有 bundle，直接 exec 即可。
fn spawn_self(args: &[&std::ffi::OsStr]) -> std::io::Result<std::process::Child> {
    let exe = std::env::current_exe()?;
    #[cfg(target_os = "macos")]
    {
        if let Some(bundle) = macos_bundle_root(&exe) {
            let mut cmd = std::process::Command::new("open");
            cmd.arg("-n").arg("-a").arg(bundle).arg("--args");
            return cmd.args(args).spawn();
        }
    }
    std::process::Command::new(exe).args(args).spawn()
}

/// 若 `exe` 位于 `X.app/Contents/MacOS/` 内，返回 `X.app` 的路径。
///
/// 只做纯路径判断（不含任何 macOS API），因此任意平台都能跑单测。
/// 三层结构固定：`…/X.app/Contents/MacOS/<binary>`，故校验 `Contents` 与 `.app`
/// 两级，避免把 `…/Contents/MacOS/…` 这种不含 bundle 的目录误判成 App。
#[cfg(any(target_os = "macos", test))]
fn macos_bundle_root(exe: &Path) -> Option<&Path> {
    let contents = exe.ancestors().nth(2)?;
    if contents.file_name() != Some(std::ffi::OsStr::new("Contents")) {
        return None;
    }
    let bundle = exe.ancestors().nth(3)?;
    let is_app = bundle
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("app"));
    is_app.then_some(bundle)
}

/// 把模板里的 `{0}`/`{1}`… 依次替换为 `parts`。
///
/// i18n 文案中内嵌了快捷键占位（如 `"Present slides ({0})"`）——快捷键可改绑后
/// 不能把 `Ctrl+V` 之类写死进翻译表。`t()` 返回 `&'static str` 不支持格式化，
/// 故在这里补一层极简替换（不引入 `formatx` / `strfmt` 之类依赖）。
fn fill(template: &str, parts: &[String]) -> String {
    let mut s = template.to_string();
    for (i, part) in parts.iter().enumerate() {
        s = s.replace(&format!("{{{i}}}"), part);
    }
    s
}

/// 缩放手柄：以拖拽角点的对角为锚点
/// 数学：见 REVIEW 报告 P0-4。设 T(p)=pos+R(rot)*(scale∘F∘p)，F=flip 矩阵
/// 对角a 和拖拽点 d
///   R(rot)*(scale'*F*(d-a)) = mouse-a  
///   scale' = R(-rot)*(mouse-a) ./ (F*(d-a))
///   pos' = a - R(rot)*(scale'*F*a)
/// B3：加flip 矩阵 F，否则翻转后缩放方向错误导致跳跃
/// B2：free_scale=false 时默认等比缩放，Ctrl 自由缩放
fn apply_scale_drag(
    item: &mut Item,
    handle: Handle,
    start_transform: preferz_core::Transform,
    start_corners: [CanvasPoint; 4],
    mouse_canvas: CanvasPoint,
    free_scale: bool,
) {
    let base = item.base_size();
    let base_w = base.x.max(1.0);
    let base_h = base.y.max(1.0);

    // corners = [TL, TR, BL, BR]，对角关系：0↔3, 1↔2
    let (anchor_idx, anchor_local, drag_local) = match handle {
        Handle::ResizeTopLeft => (
            3,
            CanvasVector::new(base_w, base_h),
            CanvasVector::new(0.0, 0.0),
        ),
        Handle::ResizeTopRight => (
            2,
            CanvasVector::new(0.0, base_h),
            CanvasVector::new(base_w, 0.0),
        ),
        Handle::ResizeBottomLeft => (
            1,
            CanvasVector::new(base_w, 0.0),
            CanvasVector::new(0.0, base_h),
        ),
        Handle::ResizeBottomRight => (
            0,
            CanvasVector::new(0.0, 0.0),
            CanvasVector::new(base_w, base_h),
        ),
        _ => return,
    };
    let anchor_canvas = start_corners[anchor_idx];
    let v = drag_local - anchor_local; // 局部空间对角向量，分量0
    let w = mouse_canvas - anchor_canvas; // 画布空间

    let rot = start_transform.rotation;
    let cos = rot.cos();
    let sin = rot.sin();
    // R(-rot) * w
    let w_local_x = cos * w.x + sin * w.y;
    let w_local_y = -sin * w.x + cos * w.y;

    // flip 因子（修 B3：缩放计算需除以 F*v 而非 v
    let fx = if start_transform.flip_h { -1.0 } else { 1.0 };
    let fy = if start_transform.flip_v { -1.0 } else { 1.0 };

    let mut new_scale_x = w_local_x / (fx * v.x);
    let mut new_scale_y = w_local_y / (fy * v.y);

    // 等比缩放（修 B2：默认保持高宽比，Ctrl 自由缩放
    if !free_scale {
        let start_sx = start_transform.scale.x.abs().max(0.05);
        let start_sy = start_transform.scale.y.abs().max(0.05);
        let ratio_x = new_scale_x / start_sx;
        let ratio_y = new_scale_y / start_sy;
        // 取变化幅度更大的方向作为统一缩放
        let uniform_ratio = if ratio_x.abs() >= ratio_y.abs() {
            ratio_x
        } else {
            ratio_y
        };
        new_scale_x = start_sx * uniform_ratio;
        new_scale_y = start_sy * uniform_ratio;
    }

    // 最小尺寸限制（避免 0 / 负值）
    let min_scale = 0.05;
    new_scale_x = new_scale_x.max(min_scale);
    new_scale_y = new_scale_y.max(min_scale);

    // pos' = anchor_canvas - R(rot) * (new_scale * (F·anchor_local + F_translation))
    // 其中 F·a + F_translation 等于 anchor 沿局部中点镜像后的位置：
    //   flip_h 时 x 分量 = base_w - anchor_local.x，否则 = anchor_local.x
    //   flip_v 时 y 分量 = base_h - anchor_local.y，否则 = anchor_local.y
    // 修 B?：之前缺失 F_translation 项，导致 flip 状态下缩放时 pos 计算错误、图片跳动。
    let fa_x = if start_transform.flip_h {
        base_w - anchor_local.x
    } else {
        anchor_local.x
    };
    let fa_y = if start_transform.flip_v {
        base_h - anchor_local.y
    } else {
        anchor_local.y
    };
    let sa_x = new_scale_x * fa_x;
    let sa_y = new_scale_y * fa_y;
    let r_x = cos * sa_x - sin * sa_y;
    let r_y = sin * sa_x + cos * sa_y;
    let new_pos = CanvasVector::new(anchor_canvas.x - r_x, anchor_canvas.y - r_y);

    item.transform.pos = new_pos;
    item.transform.scale = CanvasVector::new(new_scale_x, new_scale_y);
    // rotation / flip 不变
}

/// 自由文字缩放手柄（P2）：**不改 `transform.scale`，改 `font_size`**——字号是
/// 文字视觉大小的唯一真相源，缩放角手柄只是改字号的一种手势（对齐
/// Office / Illustrator / Excalidraw 的文本对象）。只支持等比（按对角向量投影
/// 出标量倍率；`Ctrl` 自由缩放在文字上无效，用户拍板不做拉伸），结果钳到
/// `[TEXT_FONT_SIZE_MIN, TEXT_FONT_SIZE_MAX]`。
///
/// 对角锚点保持画布位置不动：新字号下锚点的局部坐标按 `f = new_fs / start_fs`
/// 同比例缩放（文字盒尺寸随字号线性变化），再经起始旋转/平移反推补偿后的
/// `transform.pos`。旋转不变；每帧都从 `start_*` 重算，无累计漂移。
fn apply_text_scale_drag(
    item: &mut Item,
    handle: Handle,
    start_transform: preferz_core::Transform,
    start_font_size: f32,
    start_corners: [CanvasPoint; 4],
    mouse_canvas: CanvasPoint,
) {
    let ItemKind::Text { font_size, .. } = &mut item.kind else {
        return;
    };
    // 起始矩形尺寸由角点距离还原（scale 恒 1、无翻转 → 两相邻边即 base_w/h）
    let base_w = (start_corners[1] - start_corners[0]).length().max(1.0);
    let base_h = (start_corners[2] - start_corners[0]).length().max(1.0);
    // (锚点角下标, 拖拽角下标, 锚点局部坐标)——映射同 `apply_scale_drag`
    let (anchor_idx, drag_idx, ax, ay) = match handle {
        Handle::ResizeTopLeft => (3usize, 0usize, base_w, base_h),
        Handle::ResizeTopRight => (2, 1, 0.0, base_h),
        Handle::ResizeBottomLeft => (1, 2, base_w, 0.0),
        Handle::ResizeBottomRight => (0, 3, 0.0, 0.0),
        _ => return,
    };
    let anchor_canvas = start_corners[anchor_idx];
    let v = start_corners[drag_idx] - anchor_canvas; // 起始对角向量（画布空间，含旋转）
    let w = mouse_canvas - anchor_canvas;
    let vv = v.x * v.x + v.y * v.y;
    let ratio = if vv > 1e-6 {
        (w.x * v.x + w.y * v.y) / vv
    } else {
        1.0
    };
    let ratio = if ratio.is_finite() {
        ratio.max(0.05)
    } else {
        1.0
    };
    let new_fs = (start_font_size * ratio).clamp(TEXT_FONT_SIZE_MIN, TEXT_FONT_SIZE_MAX);
    if (new_fs - start_font_size).abs() < 1e-4 {
        // 未越阈 / 被钳制在边界：保持起始态，避免 pos 浮点残差
        *font_size = start_font_size;
        item.transform.pos = start_transform.pos;
        return;
    }
    *font_size = new_fs;
    // 锚点保持不动：新字号下锚点局部坐标 = (ax, ay) × f，经旋转 + 平移到画布
    let f = new_fs / start_font_size.max(1e-3);
    let (sin, cos) = start_transform.rotation.sin_cos();
    let nx = ax * f;
    let ny = ay * f;
    let r_x = cos * nx - sin * ny;
    let r_y = sin * nx + cos * ny;
    item.transform.rotation = start_transform.rotation;
    item.transform.pos = CanvasVector::new(anchor_canvas.x - r_x, anchor_canvas.y - r_y);
}

/// E7 缩放对齐的输入参数（见 [`snap_scale_drag`]）。
struct ScaleSnapInput<'a> {
    handle: Handle,
    start_corners: [CanvasPoint; 4],
    start_font_size: Option<f32>,
    others: &'a [CanvasRect],
    threshold: f32,
    free_scale: bool,
}

/// E7 缩放对齐：把角点缩放的被拖角点吸附到其它项的锚点（仅未旋转元素，调用方把关）。
///
/// - 被拖角点 `D` 与固定锚点 `A` 的对角即当前可见边；按 `D` 的 x/y 对其它项 AABB
///   的 min/center/max 锚点求最小修正（阈值见调用方）。
/// - 默认等比缩放（`free_scale=false`，以及自由文字恒等比）：只取偏差较小的那一轴，
///   按比例同步两轴；`Ctrl` 自由缩放（`free_scale=true`）时两轴独立吸附。
/// - 普通元素缩放 `transform.scale` 并绕锚点补偿 `pos`；文字改 `font_size` 并绕锚点
///   补偿 `pos`（与 `apply_text_scale_drag` 同一线性模型）。
/// - 返回吸附后命中的参考线；未吸附或结果会翻转/小于最小尺寸时返回空。
fn snap_scale_drag(item: &mut Item, input: &ScaleSnapInput) -> Vec<AlignGuide> {
    let Some((drag_idx, anchor_idx)) = (match input.handle {
        Handle::ResizeTopLeft => Some((0usize, 3usize)),
        Handle::ResizeTopRight => Some((1, 2)),
        Handle::ResizeBottomLeft => Some((2, 1)),
        Handle::ResizeBottomRight => Some((3, 0)),
        _ => None,
    }) else {
        return Vec::new();
    };
    if input.others.is_empty() {
        return Vec::new();
    }
    let anchor = input.start_corners[anchor_idx];
    let d0 = input.start_corners[drag_idx];

    // 当前预览下的被拖角点：文字受 font_size 变化驱动（measured_size 可能尚未刷新，
    // 按起始几何线性推导）；普通元素直接取当前角点。
    let dragged = if let Some(start_fs) = input.start_font_size {
        let cur_fs = match &item.kind {
            ItemKind::Text { font_size, .. } => *font_size,
            _ => return Vec::new(),
        };
        let ratio = if start_fs > 1e-4 {
            cur_fs / start_fs
        } else {
            1.0
        };
        CanvasPoint::new(
            anchor.x + (d0.x - anchor.x) * ratio,
            anchor.y + (d0.y - anchor.y) * ratio,
        )
    } else {
        item.canvas_corners()[drag_idx]
    };

    let kind = |d: f32, a: f32| {
        if d >= a {
            AnchorKind::Max
        } else {
            AnchorKind::Min
        }
    };
    let dx = align::best_anchor_delta(
        &[(dragged.x, kind(dragged.x, anchor.x))],
        input.others,
        input.threshold,
        GuideAxis::Vertical,
    );
    let dy = align::best_anchor_delta(
        &[(dragged.y, kind(dragged.y, anchor.y))],
        input.others,
        input.threshold,
        GuideAxis::Horizontal,
    );
    if dx.is_none() && dy.is_none() {
        return Vec::new();
    }
    let span_x = dragged.x - anchor.x;
    let span_y = dragged.y - anchor.y;
    let factor = |delta: Option<f32>, span: f32| -> f32 {
        match delta {
            Some(d) if span.abs() > 1e-4 => (span + d) / span,
            _ => 1.0,
        }
    };
    let independent = input.free_scale && input.start_font_size.is_none();
    let (fx, fy) = if independent {
        (factor(dx, span_x), factor(dy, span_y))
    } else {
        let k = match (dx, dy) {
            (Some(a), Some(b)) => {
                if a.abs() <= b.abs() {
                    factor(Some(a), span_x)
                } else {
                    factor(Some(b), span_y)
                }
            }
            (Some(a), None) => factor(Some(a), span_x),
            (None, Some(b)) => factor(Some(b), span_y),
            (None, None) => 1.0,
        };
        (k, k)
    };
    if !fx.is_finite() || !fy.is_finite() || fx <= 0.0 || fy <= 0.0 {
        return Vec::new();
    }

    if let Some(start_fs) = input.start_font_size {
        // 文字恒等比改字号并绕锚点补偿位置。
        let ItemKind::Text { font_size, .. } = &mut item.kind else {
            return Vec::new();
        };
        let new_fs = (*font_size * fx).clamp(TEXT_FONT_SIZE_MIN, TEXT_FONT_SIZE_MAX);
        let k_eff = if *font_size > 1e-4 {
            new_fs / *font_size
        } else {
            1.0
        };
        *font_size = new_fs;
        item.transform.pos = CanvasVector::new(
            anchor.x + (item.transform.pos.x - anchor.x) * k_eff,
            anchor.y + (item.transform.pos.y - anchor.y) * k_eff,
        );
        // 最终角点与包围盒（避免依赖可能未刷新的 measured_size）。
        let ratio = if start_fs > 1e-4 {
            new_fs / start_fs
        } else {
            1.0
        };
        let scaled = |p: CanvasPoint| {
            CanvasPoint::new(
                anchor.x + (p.x - anchor.x) * ratio,
                anchor.y + (p.y - anchor.y) * ratio,
            )
        };
        let final_d = scaled(d0);
        let mut bbox = CanvasRect::new(final_d, CanvasSize::new(0.0, 0.0));
        for c in input.start_corners {
            let p = scaled(c);
            bbox = bbox.union(&CanvasRect::new(p, CanvasSize::new(0.0, 0.0)));
        }
        let mut guides =
            align::collect_anchor_guides(bbox, &[final_d.x], input.others, GuideAxis::Vertical);
        guides.extend(align::collect_anchor_guides(
            bbox,
            &[final_d.y],
            input.others,
            GuideAxis::Horizontal,
        ));
        return guides;
    }

    // 普通元素：缩放 scale 并绕锚点补偿 pos。
    let new_sx = item.transform.scale.x * fx;
    let new_sy = item.transform.scale.y * fy;
    if new_sx < 0.05 || new_sy < 0.05 {
        return Vec::new();
    }
    item.transform.scale = CanvasVector::new(new_sx, new_sy);
    item.transform.pos = CanvasVector::new(
        anchor.x + (item.transform.pos.x - anchor.x) * fx,
        anchor.y + (item.transform.pos.y - anchor.y) * fy,
    );
    let bbox = item.bounding_rect();
    let final_d = item.canvas_corners()[drag_idx];
    let mut guides =
        align::collect_anchor_guides(bbox, &[final_d.x], input.others, GuideAxis::Vertical);
    guides.extend(align::collect_anchor_guides(
        bbox,
        &[final_d.y],
        input.others,
        GuideAxis::Horizontal,
    ));
    guides
}

/// 角点缩放光标：按**屏幕空间**的对角线方向在 ↖↘ / ↗↙ 之间选。
///
/// 规则：角点与对角点构成的屏幕向量 `dx*dy >= 0` → 左上-右下对角线（↖↘，
/// `ResizeNorthWest`）；否则为右上-左下（↗↙，`ResizeNorthEast`）。这样既修掉
/// 此前 NE/NW 写反的镜像问题，也自动适配旋转后的元素（视觉方位与局部角点标签
/// 不再一致）。
fn diagonal_resize_cursor(corner: egui::Pos2, opposite: egui::Pos2) -> egui::CursorIcon {
    if (opposite.x - corner.x) * (opposite.y - corner.y) >= 0.0 {
        egui::CursorIcon::ResizeNorthWest
    } else {
        egui::CursorIcon::ResizeNorthEast
    }
}

/// 变换手柄的缩放光标（`Resize*` 角点；其余手柄返回 `Default` 交由调用方兜底）。
///
/// `item.canvas_corners()` 顺序为 `[TL, TR, BL, BR]`，与 `TransformHandles` 的
/// 角点句柄一一对应；取被 hover 角点与其对角点的屏幕位置算对角线方向。
fn resize_handle_cursor(item: &Item, handle: Handle, viewport: &ViewportState) -> egui::CursorIcon {
    let corners = item.canvas_corners();
    let (i, j) = match handle {
        Handle::ResizeTopLeft => (0, 3),
        Handle::ResizeTopRight => (1, 2),
        Handle::ResizeBottomLeft => (2, 1),
        Handle::ResizeBottomRight => (3, 0),
        _ => return egui::CursorIcon::Default,
    };
    diagonal_resize_cursor(
        viewport.canvas_to_pos2(corners[i]),
        viewport.canvas_to_pos2(corners[j]),
    )
}

/// 多选群组框（轴对齐 AABB）的角点缩放光标：与单选
/// [`resize_handle_cursor`] 同一判据（按屏幕对角方向在 ↖↘ / ↗↙ 间选择）。
fn group_resize_cursor(
    bbox: CanvasRect,
    handle: Handle,
    viewport: &ViewportState,
) -> egui::CursorIcon {
    let sb = viewport.canvas_rect_to_egui(bbox);
    let layout = group_handle_layout(sb);
    let (i, j) = match handle {
        Handle::ResizeTopLeft => (0, 3),
        Handle::ResizeTopRight => (1, 2),
        Handle::ResizeBottomLeft => (2, 1),
        Handle::ResizeBottomRight => (3, 0),
        _ => return egui::CursorIcon::Default,
    };
    diagonal_resize_cursor(layout.corners[i], layout.corners[j])
}

/// 旋转手柄：以拖拽前的 4 角点中心为锚点旋转
///
/// 由于 `local_to_canvas` 的旋转绕局部原点（左上角），单纯改 `rotation` 会让图片
/// 围绕左上角旋转。这里在更新 rotation 后补pos，让旋转后的 4 角点中心等于
/// 旋转前的中心，从而视觉上围绕中心旋转。
///
/// `snap_45`（Ctrl 按住）= 最终角度吸附到 45°（`FRAC_PI_4`）的整数倍（绝对角：
/// 0°/45°/90°…，便于把歪掉的元素转正）。
fn apply_rotate_drag(
    viewport: &ViewportState,
    item: &mut Item,
    start_transform: preferz_core::Transform,
    start_corners: [CanvasPoint; 4],
    start_screen: egui::Pos2,
    current_screen: egui::Pos2,
    snap_45: bool,
) {
    let center_canvas = CanvasPoint::new(
        (start_corners[0].x + start_corners[1].x + start_corners[2].x + start_corners[3].x) * 0.25,
        (start_corners[0].y + start_corners[1].y + start_corners[2].y + start_corners[3].y) * 0.25,
    );
    let center_screen = viewport.canvas_to_screen(center_canvas);
    let start_angle = (start_screen.y - center_screen.y).atan2(start_screen.x - center_screen.x);
    let current_angle =
        (current_screen.y - center_screen.y).atan2(current_screen.x - center_screen.x);
    let delta = current_angle - start_angle;
    let mut rotation = start_transform.rotation + delta;
    if snap_45 {
        const STEP: f32 = std::f32::consts::FRAC_PI_4;
        rotation = (rotation / STEP).round() * STEP;
    }
    item.transform.rotation = rotation;

    // 补偿 pos：让旋转后的 4 角点中心 = 旋转前中心（center_canvas）    // local_to_canvas 的旋转绕局部原点，所以改 rotation 后中心会偏移    // 需把偏移量加回 pos
    let new_corners = item.canvas_corners();
    let new_center = CanvasPoint::new(
        (new_corners[0].x + new_corners[1].x + new_corners[2].x + new_corners[3].x) * 0.25,
        (new_corners[0].y + new_corners[1].y + new_corners[2].y + new_corners[3].y) * 0.25,
    );
    item.transform.pos = CanvasVector::new(
        item.transform.pos.x + (center_canvas.x - new_center.x),
        item.transform.pos.y + (center_canvas.y - new_center.y),
    );
}

// ─────────────────────────── 操作 ───────────────────────────

impl PReferZApp {
    /// 任意 [`egui::TextEdit`] 持焦时为 `true`。
    ///
    /// egui 0.37 的 TextEdit 用 `filtered_events` 读按键、不把事件从 `InputState` 移除，
    /// 因此全局派发必须自己避让：弹窗输入框里按 Backspace / 字母键时，否则会同时
    /// 删除画布选区 / 切换工具。覆盖 mermaid、画框编号、调色板 Hex 等无独立状态字段的输入框。
    fn text_edit_focused(ctx: &egui::Context) -> bool {
        ctx.memory(|m| m.focused())
            .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some())
    }

    /// 全局键盘派发。所有组合一律走 [`Keymap`] 查表，不再硬编码 `egui::Key`。
    ///
    /// 派发顺序即优先级：演示切换 → 工具切换 → 模式内（绘制/裁剪）→ 场景操作。
    /// 两条与改绑有关的约束：
    /// - 改绑捕获中与文本编辑中直接返回。编辑框会吃掉可打印字符，此时若仍派发，
    ///   把某个动作绑到字母键就会导致该字母打不进文本。
    /// - `Cancel` 走 [`Self::cancel_pressed`]（查表 + `Esc` 硬兜底），见 D1-a。
    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // 退出 / 关闭窗口（macOS 约定 ⌘Q / ⌘W）：放在「文本编辑避让」之前——
        // 正在输入文字时也必须能退出。不直接结束进程，而是发 Close 命令，由
        // `update` 顶部的 close_requested 检测统一走「dirty → 保存提示」流程。
        // 已有保存提示在等用户选择时不重复发，否则会绕过提示直接关窗丢改动。
        if self.pending_save_prompt.is_none()
            && (self.keymap.pressed(Action::Quit, ctx)
                || self.keymap.pressed(Action::CloseWindow, ctx))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        // F11 全屏切换：放在文本编辑守卫之前，输入文字/设置框聚焦时也能切全屏。
        if self.keymap.pressed(Action::ToggleFullscreen, ctx) {
            self.toggle_fullscreen(ctx);
        }

        // 不支持剪贴板变更序号的平台（非 Windows）：外部复制可能发生在窗口失焦期间，
        // 失焦时清空内部缓冲作为降级失效手段（Windows 走序号比对，失焦不清缓冲）。
        if !crate::clipboard_token::token_platform_supported()
            && ctx.input(|i| {
                i.events
                    .iter()
                    .any(|ev| matches!(ev, egui::Event::WindowFocused(false)))
            })
        {
            self.clipboard_items.clear();
            self.clipboard_token_at_copy = None;
        }

        // 文本编辑中不派发场景快捷键（Esc/Enter 由 render_text_editor 自行处理）
        // HUD 缩放输入框持焦时同理：回车用于提交缩放，不能被 EditText/Confirm 抢占。
        // 链接输入框持焦时同理（plan #6）：字母键不能切工具、Enter 用于提交链接。
        // 通用 TextEdit 检测补上 mermaid / 画框编号 / 调色板 Hex 等弹窗输入框。
        if self.editing_text.is_some()
            || self.zoom_hud_focused
            || self.link_input_focused
            || Self::text_edit_focused(ctx)
        {
            return;
        }

        // 纯净视图开关（Tab）：进入/退出均独占本次快捷键派发。
        if self.keymap.pressed(Action::TogglePureView, ctx) {
            self.set_pure_view(!self.pure_view);
            return;
        }
        // 纯净视图下 Esc 优先只退出纯净视图（不连锁退全屏、不清选区、不关别的状态）。
        if self.pure_view && self.cancel_pressed(ctx) {
            self.set_pure_view(false);
            return;
        }

        // 演示模式切换（present 内部输入走 handle_present_input）
        if self.keymap.pressed(Action::TogglePresent, ctx) {
            if matches!(self.app_mode, AppMode::Present { .. }) {
                self.exit_present(ctx);
            } else {
                self.enter_present(ctx);
            }
            return;
        }

        // 画布级防误触锁：开关快捷键随时可用；锁定时进入精简快捷键白名单后直接 return
        if self.keymap.pressed(Action::ToggleCanvasLock, ctx) {
            self.toggle_canvas_lock();
            return;
        }
        if self.canvas_locked {
            self.handle_canvas_locked_shortcuts(ctx);
            return;
        }

        // 工具切换快捷键（始终生效，即使当前工具非 Select）
        let tool_switch = self.tool_switch_shortcut(ctx);
        if let Some(new_tool) = tool_switch {
            self.drag = DragState::Idle; // 取消进行中的绘制
            if self.tool != new_tool {
                self.tool = new_tool;
            } else {
                self.tool = Tool::Select; // 再次按同键回 Select
            }
            return;
        }
        // 绘制工具激活：屏蔽其它场景快捷键，取消键回 Select
        if self.tool != Tool::Select {
            // 多边形进行中：Enter 收尾闭合（Excalidraw 语义）。
            // 裸 Enter 硬兜底同 cancel_pressed 的 Esc——Confirm 可被改绑，改坏了也得能收尾。
            if matches!(self.drag, DragState::CreatingPolygon { .. })
                && (self.keymap.pressed(Action::Confirm, ctx)
                    || ctx.input(|i| i.key_pressed(egui::Key::Enter)))
            {
                self.finish_create_polygon();
                return;
            }
            if self.cancel_pressed(ctx) {
                // 多边形进行中：Esc 丢弃全部已落顶点，而不只是退出工具
                if matches!(self.drag, DragState::CreatingPolygon { .. }) {
                    self.drag = DragState::Idle;
                }
                // 徒手绘制进行中：Esc 丢弃当前未定型的墨迹采样
                if matches!(self.drag, DragState::Drawing { .. }) {
                    self.drag = DragState::Idle;
                }
                self.tool = Tool::Select;
            }
            return;
        }

        // 裁剪模式：确认应用 / 取消
        if self.crop_mode.is_some() {
            if self.keymap.pressed(Action::Confirm, ctx) {
                self.apply_crop();
                return;
            }
            if self.cancel_pressed(ctx) {
                self.cancel_crop();
                return;
            }
            // 裁剪模式下屏蔽其他场景快捷键
            return;
        }

        // Enter：编辑选中项的文本（Excalidraw 语义）。单选才生效——
        // Text 直接改内容；封闭 Shape 编辑/新建绑定文本；其余类型不响应。
        // 注意必须排在裁剪分支之后，否则裁剪模式下 Enter 会被这里吃掉。
        if self.keymap.pressed(Action::EditText, ctx) {
            if let Some(id) = self.single_selected_id() {
                self.start_text_edit(id);
                return;
            }
        }

        // 编辑链接（plan #6，Excalidraw 同款 Ctrl+K）：恰选中 1 项时打开
        // 属性栏并聚焦链接输入框。无选中 / 多选时不响应（与 Excalidraw 一致）。
        if self.keymap.pressed(Action::EditLink, ctx) && self.single_selected_id().is_some() {
            self.focus_link_input(ctx);
            return;
        }

        // 显示右键菜单
        if self.keymap.pressed(Action::ContextMenu, ctx) && !self.context_menu_open {
            let pos = ctx
                .input(|i| i.pointer.latest_pos())
                .unwrap_or_else(|| ctx.content_rect().center());
            self.open_context_menu_at(pos);
        }

        // 取消键：关闭菜单 / 退出颜色采样
        if self.cancel_pressed(ctx) {
            if self.context_menu_open {
                self.context_menu_open = false;
            } else if self.export_dialog.open {
                self.export_dialog.open = false;
            } else if self.color_picker_active {
                self.color_picker_active = false;
            }
        }

        // 全选（Ctrl+A，Excalidraw 同款）：绑定文本不参与（随容器联动，同框选）。
        // 文本编辑中已在函数开头提前 return，TextEdit 自身的 Ctrl+A 全选文字不受影响。
        if self.keymap.pressed(Action::SelectAll, ctx) {
            self.session.scene.select_all();
        }

        // 取消全选（Ctrl+Shift+A）：Excalidraw 无专用快捷键（其 Esc 兼职清空选择），
        // 本项目 Esc 已被 Cancel 占用，按用户习惯挂独立组合键。
        if self.keymap.pressed(Action::DeselectAll, ctx) {
            self.session.scene.deselect_all();
        }

        // 删除选中（走命令栈）
        if self.keymap.pressed(Action::DeleteSelected, ctx)
            && !self.session.scene.selection.is_empty()
        {
            self.delete_selected();
        }

        // 原位复制选中项（Ctrl+D）：副本偏移 10px 画布，一次 undo 撤销
        if self.keymap.pressed(Action::DuplicateInPlace, ctx)
            && !self.session.scene.selection.is_empty()
        {
            self.duplicate_in_place();
        }

        // 编组 / 解组（plan #13）：Ctrl+G / Ctrl+Shift+G
        if self.keymap.pressed(Action::Group, ctx) {
            self.group_selected();
        }
        if self.keymap.pressed(Action::Ungroup, ctx) {
            self.ungroup_selected();
        }

        // z-order（叠放顺序）：Ctrl+[/]] 上下移一层，Ctrl+Shift+[/]] 置顶/置底
        if self.keymap.pressed(Action::MoveForward, ctx) {
            self.move_forward();
        }
        if self.keymap.pressed(Action::MoveBackward, ctx) {
            self.move_backward();
        }
        if self.keymap.pressed(Action::BringToFront, ctx) {
            self.bring_to_front();
        }
        if self.keymap.pressed(Action::SendToBack, ctx) {
            self.send_to_back();
        }

        // 面板显隐（Blender 同款）：T = 工具栏，N = 属性栏
        if self.keymap.pressed(Action::ToggleToolbar, ctx) {
            self.toolbar_visible = !self.toolbar_visible;
        }
        if self.keymap.pressed(Action::TogglePropsPanel, ctx) {
            self.props_visible = !self.props_visible;
        }

        // 流程图（plan #7，Excalidraw 同款）：Ctrl+方向=沿该向克隆连接节点+
        // 绑定箭头；Alt+方向=沿连接跳邻居。方向取自实际命中的绑定键（可改绑）。
        if let Some(bind) = self.keymap.pressed_bind(Action::AddConnectedShape, ctx) {
            if let Some(dir) = FlowDir::from_bind(&bind) {
                self.add_connected_shape(dir);
            }
        }
        if let Some(bind) = self.keymap.pressed_bind(Action::NavigateConnected, ctx) {
            if let Some(dir) = FlowDir::from_bind(&bind) {
                self.navigate_connected(dir);
            }
        }

        let do_undo = self.keymap.pressed(Action::Undo, ctx);
        if do_undo && self.perform_undo() {
            self.flash(t(self.lang, T::FlashUndo).to_string());
            ctx.request_repaint();
        }

        let do_redo = self.keymap.pressed(Action::Redo, ctx);
        if do_redo && self.perform_redo() {
            self.flash(t(self.lang, T::FlashRedo).to_string());
            ctx.request_repaint();
        }

        if self.keymap.pressed(Action::Save, ctx) {
            self.save_file(ctx);
        }
        if self.keymap.pressed(Action::SaveAs, ctx) {
            self.save_file_as(ctx);
        }
        // 导出选区（Excalidraw 同款 Ctrl+Shift+E）：无选中 = 整张画布
        if self.keymap.pressed(Action::ExportSelection, ctx) {
            if self.session.scene.items.is_empty() {
                self.flash(t(self.lang, T::FlashCanvasEmptyNoExport).to_string());
            } else {
                self.open_export_selection_dialog();
            }
        }
        if self.keymap.pressed(Action::OpenProject, ctx) {
            self.open_project_file(ctx);
        }
        if self.keymap.pressed(Action::LoadImage, ctx) {
            self.import_image_file(ctx);
        }
        if self.keymap.pressed(Action::NewCanvas, ctx) {
            self.new_canvas(ctx);
        }
        // 复制 / 剪切（释放沿，读 Event::Key 自带 modifiers 修同帧先松 Ctrl 竞态）
        if self.keymap.pressed(Action::Copy, ctx) {
            self.copy_selected();
        }
        if self.keymap.pressed(Action::Cut, ctx) {
            self.cut_selected();
        }
        // 粘贴（CB3）：按下沿三态归一（Paste 文本 / PasteImage 位图 / Key 按下）
        // 外加文件列表无按下事件时的释放沿兜底；内部与系统优先级由 CB1 序号仲裁。
        if let Some(trig) = self
            .keymap
            .paste_trigger(ctx, &mut self.paste_press_consumed)
        {
            match trig {
                PasteTrigger::Text(text) => {
                    self.paste_with_pre(ctx, file_io::PastePre::Text(text));
                }
                PasteTrigger::Image(img) => {
                    self.paste_with_pre(ctx, file_io::PastePre::Image(img));
                }
                PasteTrigger::ReadClipboard => self.paste_at_pointer(ctx),
            }
        }
        // 粘贴为（Ctrl+Alt+C）：弹格式小窗，选 PNG/JPG/WebP(无损) 后重编码粘贴
        if self.keymap.pressed(Action::PasteAs, ctx) {
            self.paste_as_open = true;
        }

        // 适应画布（Excalidraw Shift+1 = Zoom to fit all）
        if self.keymap.pressed(Action::FitToScreen, ctx) {
            self.fit_to_screen();
        }
        // 缩放到选中（Excalidraw Shift+2）与回到 100%（Shift+3）
        if self.keymap.pressed(Action::ZoomToSelection, ctx) {
            self.zoom_to_selection();
        }
        if self.keymap.pressed(Action::Zoom100, ctx) {
            self.session.viewport.zoom = 1.0; // 视口中心（pan）不动，仅改缩放
            self.flash(t(self.lang, T::FlashZoom100).to_string());
        }

        // 进入裁剪模式（仅单张图片选中时）
        if self.keymap.pressed(Action::Crop, ctx) && self.selected_pixmap_count() == 1 {
            self.enter_crop_mode();
        }

        // 切换取色器模式（独立，不要求选中）
        if self.keymap.pressed(Action::ColorPicker, ctx) {
            self.color_picker_active = !self.color_picker_active;
            self.flash(if self.color_picker_active {
                self.shortcut_hint(T::FlashColorPickerHint, &[Action::Cancel])
            } else {
                t(self.lang, T::ExitColorPicker).to_string()
            });
        }
    }

    /// 取消键：查 `Cancel` 绑定，**外加 `Esc` 硬兜底**（D1-a）。
    ///
    /// 用户在设置面板里可以把 `Cancel` 改成任何键，但 `Esc` 永远能退出裁剪 / 绘制
    /// 工具 / 取色器——否则一旦改坏就卡在某个模式里出不来。
    fn cancel_pressed(&self, ctx: &egui::Context) -> bool {
        self.keymap.pressed(Action::Cancel, ctx) || ctx.input(|i| i.key_pressed(egui::Key::Escape))
    }

    /// 工具切换快捷键。修饰键严格匹配由 [`Keymap::pressed`] 保证（默认绑定均无修饰键）。
    /// 再次按同键在 handle_shortcuts 里回 Select。
    fn tool_switch_shortcut(&self, ctx: &egui::Context) -> Option<Tool> {
        let pressed = |action| self.keymap.pressed(action, ctx);
        if pressed(Action::ToolSelect) {
            Some(Tool::Select)
        } else if pressed(Action::ToolRect) {
            Some(Tool::Shape(ShapeType::Rectangle))
        } else if pressed(Action::ToolEllipse) {
            Some(Tool::Shape(ShapeType::Ellipse))
        } else if pressed(Action::ToolDiamond) {
            Some(Tool::Shape(ShapeType::Diamond))
        } else if pressed(Action::ToolLine) {
            Some(Tool::Linear)
        } else if pressed(Action::ToolElbow) {
            Some(Tool::Elbow)
        } else if pressed(Action::ToolPolygon) {
            Some(Tool::Polygon)
        } else if pressed(Action::ToolFrame) {
            Some(Tool::Frame)
        } else if pressed(Action::ToolFreehand) {
            Some(Tool::Freehand)
        } else if pressed(Action::ToolText) {
            Some(Tool::Text)
        } else {
            None
        }
    }

    /// 某动作当前的首个绑定展示串（如 `Ctrl+Shift+S`），未绑定时给本地化占位。
    fn binding_display(&self, action: Action) -> String {
        self.keymap
            .bindings(action)
            .first()
            .map(|b| b.display())
            .unwrap_or_else(|| t(self.lang, T::SettingsKeymapUnbound).to_string())
    }

    /// 把 i18n 文案里的 `{0}`/`{1}`… 依次替换为对应动作的绑定展示串。
    /// 快捷键可改绑后，翻译表里不能再写死 `Ctrl+V` 之类。
    fn shortcut_hint(&self, key: T, actions: &[Action]) -> String {
        let parts: Vec<String> = actions.iter().map(|a| self.binding_display(*a)).collect();
        fill(t(self.lang, key), &parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use background_ops::SaveOutcome;
    use eframe::App;

    #[test]
    fn fill_replaces_indexed_placeholders() {
        assert_eq!(
            fill("a {0} b {1}", &["X".to_string(), "Y".to_string()]),
            "a X b Y"
        );
        // 占位多于参数时保留原样，便于开发期发现漏填
        assert_eq!(fill("a {0} b {1}", &["X".to_string()]), "a X b {1}");
    }

    /// macOS bundle 识别：只有 `…/X.app/Contents/MacOS/bin` 才算在 App 内，
    /// 否则 `spawn_self` 会错误地改用 `open`（开发态的 target/debug 就该直接 exec）。
    #[test]
    fn macos_bundle_root_only_matches_app_contents_layout() {
        let bundled = Path::new("/Applications/PReferZ.app/Contents/MacOS/preferz");
        assert_eq!(
            macos_bundle_root(bundled),
            Some(Path::new("/Applications/PReferZ.app"))
        );

        // 开发态：没有 bundle
        assert_eq!(
            macos_bundle_root(Path::new("/src/target/debug/preferz")),
            None
        );
        // 有 Contents/MacOS 但不叫 .app（例如手动解包到普通目录）
        assert_eq!(
            macos_bundle_root(Path::new("/tmp/PReferZ/Contents/MacOS/preferz")),
            None
        );
        // 层级不足
        assert_eq!(macos_bundle_root(Path::new("preferz")), None);
        assert_eq!(
            macos_bundle_root(Path::new("/X.app/Contents/preferz")),
            None
        );
        // 大小写不敏感（macOS 文件系统本身如此）
        assert_eq!(
            macos_bundle_root(Path::new(
                "/Applications/PReferZ.APP/Contents/MacOS/preferz"
            )),
            Some(Path::new("/Applications/PReferZ.APP"))
        );
    }

    /// 回归「Ctrl+D 复制形状 + 吸附 elbow 后吸附丢失」：走完整 App 层链路
    /// （选区收集 → duplicate_items → 入场景 → push AddItems），副本线两端
    /// 必须改绑到副本形状，anchor 原样保留。
    #[test]
    fn duplicate_in_place_preserves_elbow_bindings() {
        use preferz_core::item::{EndpointBinding, Item, ItemKind};
        use preferz_core::shape::{ShapeType, StrokeStyle};

        let mut app = PReferZApp::new();
        let mk_rect = |x: f32| {
            Item::new_shape(
                ShapeType::Rectangle,
                (100.0, 60.0),
                x,
                0.0,
                StrokeStyle::default(),
                None,
            )
        };
        let a = mk_rect(0.0);
        let b = mk_rect(300.0);
        let (a_id, b_id) = (a.id, b.id);
        let mut line = Item::new_elbow(
            vec![(0.0, 0.0), (200.0, 0.0)],
            (200.0, 1.0),
            None,
            None,
            100.0,
            30.0,
            StrokeStyle::default(),
        );
        line.set_start_binding(Some(EndpointBinding {
            target: a_id,
            anchor: Some((100.0, 30.0)),
        }));
        line.set_end_binding(Some(EndpointBinding {
            target: b_id,
            anchor: Some((0.0, 30.0)),
        }));
        let line_id = line.id;
        app.session.scene.add_item(a);
        app.session.scene.add_item(b);
        app.session.scene.add_item(line);
        for id in [a_id, b_id, line_id] {
            app.session.scene.select(id);
        }

        app.duplicate_in_place();

        let dups: Vec<&Item> = app
            .session
            .scene
            .items
            .iter()
            .filter(|it| it.id != a_id && it.id != b_id && it.id != line_id)
            .collect();
        assert_eq!(dups.len(), 3, "应复制出 2 个矩形 + 1 条 elbow");
        let dup_line = dups
            .iter()
            .find(|it| {
                matches!(
                    &it.kind,
                    ItemKind::Shape {
                        shape_type: ShapeType::Elbow,
                        ..
                    }
                )
            })
            .expect("副本 elbow 应存在");
        let sb = dup_line.start_binding().expect("副本起点仍应吸附");
        let eb = dup_line.end_binding().expect("副本终点仍应吸附");
        assert_ne!(sb.target, a_id, "不得仍指向原件 A");
        assert_ne!(eb.target, b_id, "不得仍指向原件 B");
        assert!(dups.iter().any(|it| it.id == sb.target), "起点应指向副本 A");
        assert!(dups.iter().any(|it| it.id == eb.target), "终点应指向副本 B");
        assert_eq!(sb.anchor, Some((100.0, 30.0)));
        assert_eq!(eb.anchor, Some((0.0, 30.0)));

        // 用户复现的第二步：复制后把副本集整体拖开整理布局。此时绑定目标
        // 与线同在移动组内，端点必须保持吸附（否则等于「复制丢了吸附」）。
        let (dup_a_id, dup_b_id, dup_line_id, snap) = {
            let (points, axis) = match &dup_line.kind {
                ItemKind::Shape {
                    points, elbow_axis, ..
                } => (points.clone(), *elbow_axis),
                _ => unreachable!(),
            };
            (
                sb.target,
                eb.target,
                dup_line.id,
                LineSnapState {
                    line_id: dup_line.id,
                    start_points: points,
                    start_start_binding: dup_line.start_binding(),
                    start_end_binding: dup_line.end_binding(),
                    start_axis: axis,
                },
            )
        };
        let start_canvas = app
            .session
            .viewport
            .pos2_to_canvas(egui::pos2(100.0, 100.0));
        let start_transforms: Vec<(ItemId, preferz_core::Transform)> =
            [dup_a_id, dup_b_id, dup_line_id]
                .iter()
                .filter_map(|id| app.session.scene.get_item(id).map(|it| (*id, it.transform)))
                .collect();
        app.drag = DragState::MoveItems {
            start_canvas,
            start_transforms,
            line_snaps: vec![snap],
            duplicate_ids: None,
            original_ids: vec![],
            pending_deselect: None,
        };
        app.update_drag_preview(egui::pos2(180.0, 150.0), false, false);

        let after = app.session.scene.get_item(&dup_line_id).unwrap();
        assert!(
            after.start_binding().is_some(),
            "副本集整体移动后起点仍应吸附"
        );
        assert!(
            after.end_binding().is_some(),
            "副本集整体移动后终点仍应吸附"
        );
        assert_eq!(after.start_binding().unwrap().target, dup_a_id);
        assert_eq!(after.end_binding().unwrap().target, dup_b_id);
    }

    /// 反向不变量：**只拖动一条线**（绑定目标不在移动组内）时，仍按 plan #14
    /// 语义解绑；上一条修复不能把「单独拖线脱离吸附」一起改掉。
    #[test]
    fn moving_bound_line_alone_still_detaches_endpoints() {
        use preferz_core::item::{EndpointBinding, Item, ItemKind};
        use preferz_core::shape::{ShapeType, StrokeStyle};

        let mut app = PReferZApp::new();
        let a = Item::new_shape(
            ShapeType::Rectangle,
            (100.0, 60.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let b = Item::new_shape(
            ShapeType::Rectangle,
            (100.0, 60.0),
            300.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let (a_id, b_id) = (a.id, b.id);
        let mut line = Item::new_elbow(
            vec![(0.0, 0.0), (200.0, 0.0)],
            (200.0, 1.0),
            None,
            None,
            100.0,
            30.0,
            StrokeStyle::default(),
        );
        line.set_start_binding(Some(EndpointBinding {
            target: a_id,
            anchor: Some((100.0, 30.0)),
        }));
        line.set_end_binding(Some(EndpointBinding {
            target: b_id,
            anchor: Some((0.0, 30.0)),
        }));
        let line_id = line.id;
        app.session.scene.add_item(a);
        app.session.scene.add_item(b);
        app.session.scene.add_item(line);
        app.session.scene.select(line_id);

        let (points, axis, start_tf) = {
            let it = app.session.scene.get_item(&line_id).unwrap();
            let (points, axis) = match &it.kind {
                ItemKind::Shape {
                    points, elbow_axis, ..
                } => (points.clone(), *elbow_axis),
                _ => unreachable!(),
            };
            (points, axis, it.transform)
        };
        let start_canvas = app
            .session
            .viewport
            .pos2_to_canvas(egui::pos2(100.0, 100.0));
        app.drag = DragState::MoveItems {
            start_canvas,
            start_transforms: vec![(line_id, start_tf)],
            line_snaps: vec![LineSnapState {
                line_id,
                start_points: points,
                start_start_binding: Some(EndpointBinding {
                    target: a_id,
                    anchor: Some((100.0, 30.0)),
                }),
                start_end_binding: Some(EndpointBinding {
                    target: b_id,
                    anchor: Some((0.0, 30.0)),
                }),
                start_axis: axis,
            }],
            duplicate_ids: None,
            original_ids: vec![],
            pending_deselect: None,
        };
        // 拖得足够远，端点附近无吸附目标 → 应解绑
        app.update_drag_preview(egui::pos2(400.0, 320.0), false, false);
        let after = app.session.scene.get_item(&line_id).unwrap();
        assert!(after.start_binding().is_none(), "单独拖线时起点应脱离吸附");
        assert!(after.end_binding().is_none(), "单独拖线时终点应脱离吸附");
    }

    /// E7：移动预览靠近其它项边缘时吸附到位并产生参考线；释放后参考线清空。
    #[test]
    fn move_items_snaps_to_alignment_guide_and_clears_on_release() {
        let mut app = PReferZApp::new();
        test_viewport(&mut app);
        let a = Item::new_shape(
            ShapeType::Rectangle,
            (50.0, 40.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let b = Item::new_shape(
            ShapeType::Rectangle,
            (50.0, 40.0),
            103.0,
            200.0,
            StrokeStyle::default(),
            None,
        );
        let a_id = a.id;
        let start_tf = a.transform;
        app.session.scene.add_item(a);
        app.session.scene.add_item(b);
        app.session.scene.select(a_id);
        let start_canvas = CanvasPoint::new(0.0, 0.0);
        app.drag = DragState::MoveItems {
            start_canvas,
            start_transforms: vec![(a_id, start_tf)],
            line_snaps: vec![],
            duplicate_ids: None,
            original_ids: vec![],
            pending_deselect: None,
        };
        // 指针移动画布 (100, 0)：A 左边到 100，离 B 左边 103 差 3（阈值 6）→ 吸附。
        let end_screen = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(100.0, 0.0));
        app.update_drag_preview(end_screen, false, false);

        let ax = app.session.scene.get_item(&a_id).unwrap().transform.pos.x;
        assert!((ax - 103.0).abs() < 1e-3, "应吸附到 B 的左边，实际 x={ax}");
        assert!(
            app.align_guides
                .iter()
                .any(|g| g.axis == preferz_core::align::GuideAxis::Vertical
                    && (g.pos - 103.0).abs() < 1e-3),
            "应产生 x=103 的竖直参考线"
        );

        app.end_drag();
        assert!(app.align_guides.is_empty(), "释放后参考线应清空");
        let ax_after = app.session.scene.get_item(&a_id).unwrap().transform.pos.x;
        assert!((ax_after - 103.0).abs() < 1e-3, "释放后应保留吸附位置");
    }

    /// E7：角点等比缩放时，被拖右边吸附到其它项锚点，锚点角保持不动。
    #[test]
    fn scale_handle_snaps_dragged_corner_to_other_item_edge() {
        let mut app = PReferZApp::new();
        test_viewport(&mut app);
        let a = Item::new_shape(
            ShapeType::Rectangle,
            (100.0, 60.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let b = Item::new_shape(
            ShapeType::Rectangle,
            (50.0, 40.0),
            200.0,
            300.0,
            StrokeStyle::default(),
            None,
        );
        let a_id = a.id;
        let start_tf = a.transform;
        let start_corners = a.canvas_corners();
        app.session.scene.add_item(a);
        app.session.scene.add_item(b);
        app.session.scene.select(a_id);
        let start_screen = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(100.0, 60.0));
        app.drag = DragState::HandleTransform {
            item_id: a_id,
            handle: Handle::ResizeBottomRight,
            start_screen,
            start_transform: start_tf,
            start_corners,
            start_font_size: None,
        };
        // 指针到画布 (203, 65)：等比预览右边 203（离 B 左边 200 差 3）→ 吸附到 200。
        let end_screen = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(203.0, 65.0));
        app.update_drag_preview(end_screen, false, false);

        let item = app.session.scene.get_item(&a_id).unwrap();
        let bbox = item.bounding_rect();
        assert!(
            (bbox.max_x() - 200.0).abs() < 1e-3,
            "右边应吸附到 200，实际 {}",
            bbox.max_x()
        );
        assert!(
            (item.transform.scale.x - 2.0).abs() < 1e-3
                && (item.transform.scale.y - 2.0).abs() < 1e-3,
            "等比缩放 scale={:?}",
            item.transform.scale
        );
        assert!(
            bbox.min_x().abs() < 1e-3 && bbox.min_y().abs() < 1e-3,
            "锚点角应保持不动"
        );
        assert!(
            app.align_guides
                .iter()
                .any(|g| g.axis == GuideAxis::Vertical && (g.pos - 200.0).abs() < 1e-3),
            "应产生 x=200 的竖直参考线"
        );

        app.end_drag();
        assert!(app.align_guides.is_empty(), "释放后参考线应清空");
        let sx = app.session.scene.get_item(&a_id).unwrap().transform.scale.x;
        assert!((sx - 2.0).abs() < 1e-3, "释放后应保留吸附结果 sx={sx}");
    }

    /// E7：Ctrl 自由缩放时两轴独立吸附（可同时对齐 x / y 两条参考线）。
    #[test]
    fn ctrl_scale_snaps_both_axes_independently() {
        let mut app = PReferZApp::new();
        test_viewport(&mut app);
        let a = Item::new_shape(
            ShapeType::Rectangle,
            (100.0, 60.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let b = Item::new_shape(
            ShapeType::Rectangle,
            (50.0, 40.0),
            200.0,
            300.0,
            StrokeStyle::default(),
            None,
        );
        let a_id = a.id;
        let start_tf = a.transform;
        let start_corners = a.canvas_corners();
        app.session.scene.add_item(a);
        app.session.scene.add_item(b);
        app.session.scene.select(a_id);
        let start_screen = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(100.0, 60.0));
        app.drag = DragState::HandleTransform {
            item_id: a_id,
            handle: Handle::ResizeBottomRight,
            start_screen,
            start_transform: start_tf,
            start_corners,
            start_font_size: None,
        };
        // 自由缩放预览 (2.03, 5.0833)：x 吸附 200、y 吸附 300 → scale (2.0, 5.0)。
        let end_screen = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(203.0, 305.0));
        app.update_drag_preview(end_screen, true, false);

        let item = app.session.scene.get_item(&a_id).unwrap();
        assert!(
            (item.transform.scale.x - 2.0).abs() < 1e-3,
            "sx={}",
            item.transform.scale.x
        );
        assert!(
            (item.transform.scale.y - 5.0).abs() < 1e-3,
            "sy={}",
            item.transform.scale.y
        );
        assert!(app
            .align_guides
            .iter()
            .any(|g| g.axis == GuideAxis::Vertical && (g.pos - 200.0).abs() < 1e-3));
        assert!(app
            .align_guides
            .iter()
            .any(|g| g.axis == GuideAxis::Horizontal && (g.pos - 300.0).abs() < 1e-3));
    }

    /// E7：自由文字缩放手柄同样参与对齐（改字号并保持锚点）。
    #[test]
    fn text_scale_handle_snaps_font_size_to_other_edge() {
        let mut app = PReferZApp::new();
        test_viewport(&mut app);
        let t = free_text_with_size("Hi", 20.0, (100.0, 40.0));
        let b = Item::new_shape(
            ShapeType::Rectangle,
            (50.0, 40.0),
            300.0,
            300.0,
            StrokeStyle::default(),
            None,
        );
        let t_id = t.id;
        let start_tf = t.transform;
        let start_corners = t.canvas_corners();
        app.session.scene.add_item(t);
        app.session.scene.add_item(b);
        app.session.scene.select(t_id);
        let start_screen = app.session.viewport.canvas_to_pos2(start_corners[3]);
        app.drag = DragState::HandleTransform {
            item_id: t_id,
            handle: Handle::ResizeBottomRight,
            start_screen,
            start_transform: start_tf,
            start_corners,
            start_font_size: Some(20.0),
        };
        // 沿对角到 A + 2.02*(100,40) = (302, 180.8)：右边 302 距 B 左边 300 差 2。
        let end_screen = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(302.0, 180.8));
        app.update_drag_preview(end_screen, false, false);

        let item = app.session.scene.get_item(&t_id).unwrap();
        let fs = match &item.kind {
            ItemKind::Text { font_size, .. } => *font_size,
            _ => unreachable!(),
        };
        assert!((fs - 40.0).abs() < 1e-2, "字号应吸附到 40，实际 {fs}");
        assert!(
            (item.transform.pos.x - 100.0).abs() < 1e-3
                && (item.transform.pos.y - 100.0).abs() < 1e-3,
            "锚点应保持不动"
        );
        assert!(app
            .align_guides
            .iter()
            .any(|g| g.axis == GuideAxis::Vertical && (g.pos - 300.0).abs() < 1e-3));
    }

    // ───────── P2：文字字号单一尺寸源（缩放手柄改字号，不改 transform.scale） ─────────

    /// 测试用：带固定 `measured_size` 的自由文本（几何计算不依赖真实字体测量）。
    fn free_text_with_size(text: &str, font_size: f32, size: (f32, f32)) -> Item {
        let mut item = Item::new_text(text.to_string(), 100.0, 100.0, font_size, [20, 20, 20, 255]);
        if let ItemKind::Text { measured_size, .. } = &mut item.kind {
            *measured_size = Some(size);
        }
        item
    }

    fn test_viewport(app: &mut PReferZApp) {
        app.session
            .viewport
            .set_screen_rect_egui(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            ));
    }

    fn start_handle_drag(app: &mut PReferZApp, id: ItemId, handle: Handle, font_size: Option<f32>) {
        let it = app.session.scene.get_item(&id).expect("item 存在");
        app.drag = DragState::HandleTransform {
            item_id: id,
            handle,
            start_screen: egui::pos2(0.0, 0.0),
            start_transform: it.transform,
            start_corners: it.canvas_corners(),
            start_font_size: font_size,
        };
    }

    /// P2：自由文字拖右下角手柄 → 只改 `font_size`（对数倍率），`transform.scale`
    /// 保持 (1,1)；锚点（左上角 local (0,0)）画布位置不动。
    #[test]
    fn text_handle_scale_changes_font_size_not_transform_scale() {
        let mut app = PReferZApp::new();
        test_viewport(&mut app);
        let item = free_text_with_size("Scale me", 20.0, (120.0, 30.0));
        let id = item.id;
        app.session.scene.add_item(item);
        start_handle_drag(&mut app, id, Handle::ResizeBottomRight, Some(20.0));

        // 右下角 (220,130) 拖到 (340,160)：对角向量 ×2
        let screen = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(340.0, 160.0));
        app.update_drag_preview(screen, false, false);

        let it = app.session.scene.get_item(&id).unwrap();
        match &it.kind {
            ItemKind::Text { font_size, .. } => {
                assert!((*font_size - 40.0).abs() < 1e-3, "字号应 ×2: {font_size}");
            }
            _ => panic!("expected Text"),
        }
        assert_eq!(it.transform.scale, CanvasVector::new(1.0, 1.0));
        // ResizeBottomRight 锚点 = 左上角 (local 0,0) = transform.pos，不动
        assert_eq!(it.transform.pos, CanvasVector::new(100.0, 100.0));
    }

    /// P2：旋转文本拖左上角手柄 → 字号 ×1.5、`scale` 仍 (1,1)，旋转后的对角锚点
    /// （右下角）画布位置保持不动（验证旋转下的 pos 补偿）。
    #[test]
    fn rotated_text_handle_scale_keeps_rotated_anchor() {
        let mut app = PReferZApp::new();
        test_viewport(&mut app);
        let mut item = free_text_with_size("Rotate me", 20.0, (120.0, 30.0));
        item.transform.rotation = 0.7;
        let id = item.id;
        app.session.scene.add_item(item);

        let corners = app.session.scene.get_item(&id).unwrap().canvas_corners();
        let anchor = corners[3]; // ResizeTopLeft 的锚点
        let v = corners[0] - anchor; // 锚点 → 被拖角
        let target = CanvasPoint::new(anchor.x + v.x * 1.5, anchor.y + v.y * 1.5);
        start_handle_drag(&mut app, id, Handle::ResizeTopLeft, Some(20.0));
        let screen = app.session.viewport.canvas_to_pos2(target);
        app.update_drag_preview(screen, false, false);

        // 模拟下一帧测量：底座尺寸随字号线性放大（120,30）×1.5 = (180,45)
        {
            let it = app.session.scene.get_item_mut(&id).unwrap();
            if let ItemKind::Text {
                font_size,
                measured_size,
                ..
            } = &mut it.kind
            {
                assert!((*font_size - 30.0).abs() < 1e-3, "字号应 ×1.5: {font_size}");
                *measured_size = Some((180.0, 45.0));
            }
        }
        let it = app.session.scene.get_item(&id).unwrap();
        assert_eq!(it.transform.scale, CanvasVector::new(1.0, 1.0));
        let new_anchor = it.canvas_corners()[3];
        assert!(
            (new_anchor - anchor).length() < 0.05,
            "旋转后锚点应保持不动: {new_anchor:?} vs {anchor:?}"
        );
    }

    /// P2：缩放释放入**一条** undo（字号 + pos 补偿）；撤销回原字号/位置，重做回新字号。
    #[test]
    fn text_scale_drag_commits_single_undo() {
        let mut app = PReferZApp::new();
        test_viewport(&mut app);
        let item = free_text_with_size("Undo me", 20.0, (120.0, 30.0));
        let id = item.id;
        app.session.scene.add_item(item);
        let start_tf = app.session.scene.get_item(&id).unwrap().transform;
        start_handle_drag(&mut app, id, Handle::ResizeTopLeft, Some(20.0));

        // 左上角锚点 (220,130)→右下角 (100,100) 的对角向量拖成 ×1.5
        let anchor = app.session.scene.get_item(&id).unwrap().canvas_corners()[3];
        let drag = app.session.scene.get_item(&id).unwrap().canvas_corners()[0];
        let v = drag - anchor;
        let target = CanvasPoint::new(anchor.x + v.x * 1.5, anchor.y + v.y * 1.5);
        let screen = app.session.viewport.canvas_to_pos2(target);
        app.update_drag_preview(screen, false, false);
        app.end_drag();

        {
            let it = app.session.scene.get_item(&id).unwrap();
            match &it.kind {
                ItemKind::Text { font_size, .. } => assert!((*font_size - 30.0).abs() < 1e-3),
                _ => panic!("expected Text"),
            }
        }
        assert!(app.session.undo(), "应有一条 undo 记录");
        {
            let it = app.session.scene.get_item(&id).unwrap();
            match &it.kind {
                ItemKind::Text { font_size, .. } => assert!((*font_size - 20.0).abs() < 1e-4),
                _ => panic!("expected Text"),
            }
            assert_eq!(it.transform, start_tf, "撤销后位置/旋转/scale 全回起始");
        }
        assert!(app.session.redo());
        {
            let it = app.session.scene.get_item(&id).unwrap();
            match &it.kind {
                ItemKind::Text { font_size, .. } => assert!((*font_size - 30.0).abs() < 1e-3),
                _ => panic!("expected Text"),
            }
        }
    }

    /// P2：字号被钳在 [TEXT_FONT_SIZE_MIN, TEXT_FONT_SIZE_MAX]；拖到上限后
    /// 状态停在边界（字号 == MAX，scale 仍 1）。
    #[test]
    fn text_handle_scale_clamps_font_size() {
        let mut app = PReferZApp::new();
        test_viewport(&mut app);
        let item = free_text_with_size("Clamp", 20.0, (120.0, 30.0));
        let id = item.id;
        app.session.scene.add_item(item);
        start_handle_drag(&mut app, id, Handle::ResizeBottomRight, Some(20.0));
        // 对角向量拖成 ×50 → 字号应钳到上限
        let screen = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(100.0 + 120.0 * 50.0, 100.0 + 30.0 * 50.0));
        app.update_drag_preview(screen, false, false);
        let it = app.session.scene.get_item(&id).unwrap();
        match &it.kind {
            ItemKind::Text { font_size, .. } => {
                assert_eq!(*font_size, TEXT_FONT_SIZE_MAX, "应钳到字号上限");
            }
            _ => panic!("expected Text"),
        }
        assert_eq!(it.transform.scale, CanvasVector::new(1.0, 1.0));
    }

    /// 旋转手柄拖拽：默认自由角度；按住 Ctrl 吸附到 45°（`FRAC_PI_4`）的整数倍
    ///（绝对角 0°/45°/90°…，便于把歪掉的元素转正）；两种模式都保持 4 角点中心不动。
    #[test]
    fn rotate_drag_snaps_to_45_degree_steps_with_ctrl() {
        let mut app = PReferZApp::new();
        test_viewport(&mut app);
        let item = free_text_with_size("Rotate", 20.0, (120.0, 30.0));
        let id = item.id;
        app.session.scene.add_item(item);
        let it = app.session.scene.get_item(&id).unwrap();
        let start_tf = it.transform;
        let start_corners = it.canvas_corners();
        let center_of = |c: [CanvasPoint; 4]| {
            CanvasPoint::new(
                (c[0].x + c[1].x + c[2].x + c[3].x) * 0.25,
                (c[0].y + c[1].y + c[2].y + c[3].y) * 0.25,
            )
        };
        let center_canvas = center_of(start_corners);
        let center_screen = app.session.viewport.canvas_to_pos2(center_canvas);
        let start_screen = center_screen + egui::vec2(100.0, 0.0);
        app.drag = DragState::HandleTransform {
            item_id: id,
            handle: Handle::Rotate,
            start_screen,
            start_transform: start_tf,
            start_corners,
            start_font_size: None,
        };
        // 拖到 40°：无 Ctrl → 自由 40°
        let a40 = 40.0_f32.to_radians();
        let target40 = center_screen + egui::vec2(100.0 * a40.cos(), 100.0 * a40.sin());
        app.update_drag_preview(target40, false, false);
        let r_free = app.session.scene.get_item(&id).unwrap().transform.rotation;
        assert!(
            (r_free - a40).abs() < 1e-3,
            "无 Ctrl 应为自由角度 40°: {r_free}"
        );

        // Ctrl → 吸附到最近 45° 整数倍（45°）
        app.update_drag_preview(target40, true, false);
        let it = app.session.scene.get_item(&id).unwrap();
        let step = std::f32::consts::FRAC_PI_4;
        assert!(
            (it.transform.rotation - step).abs() < 1e-4,
            "Ctrl 应吸附 45°: {}",
            it.transform.rotation
        );
        // 两种模式都保持 4 角点中心不动
        assert!(
            (center_of(it.canvas_corners()) - center_canvas).length() < 1e-2,
            "旋转吸附后中心应保持不动"
        );

        // 拖到 -30° + Ctrl → 吸附 -45°（0°/±45° 对称）
        let a_neg = (-30.0_f32).to_radians();
        let target_neg = center_screen + egui::vec2(100.0 * a_neg.cos(), 100.0 * a_neg.sin());
        app.update_drag_preview(target_neg, true, false);
        let r = app.session.scene.get_item(&id).unwrap().transform.rotation;
        assert!((r + step).abs() < 1e-4, "Ctrl 应吸附到 -45°: {r}");
    }

    /// 双击旋转手柄：旋转复位为 0°，4 角点中心不动，入一条 undo（可撤销/重做）。
    #[test]
    fn reset_rotation_at_rotate_handle_keeps_center_and_undo() {
        let mut app = PReferZApp::new();
        test_viewport(&mut app);
        let mut item = free_text_with_size("Reset", 20.0, (120.0, 80.0));
        item.transform.rotation = 0.7;
        let id = item.id;
        app.session.scene.add_item(item);
        app.session.scene.select(id);

        // 旋转手柄屏幕位置：视觉顶边中点上方 20px（同 transform_handles::handle_screen_positions）
        let corners = app.session.scene.get_item(&id).unwrap().canvas_corners();
        let mut pts: Vec<egui::Pos2> = corners
            .iter()
            .map(|c| app.session.viewport.canvas_to_pos2(*c))
            .collect();
        pts.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap());
        let top_mid = egui::pos2((pts[0].x + pts[1].x) * 0.5, (pts[0].y + pts[1].y) * 0.5);
        let rotate_pos = top_mid + egui::vec2(0.0, -20.0);
        let center_of = |c: [CanvasPoint; 4]| {
            CanvasPoint::new(
                (c[0].x + c[1].x + c[2].x + c[3].x) * 0.25,
                (c[0].y + c[1].y + c[2].y + c[3].y) * 0.25,
            )
        };
        let center_before = center_of(corners);

        // 远离手柄的点击不命中、不改旋转
        assert!(!app.reset_rotation_at_handle(egui::pos2(5.0, 5.0)));
        assert!((app.session.scene.get_item(&id).unwrap().transform.rotation - 0.7).abs() < 1e-6);

        assert!(app.reset_rotation_at_handle(rotate_pos), "应命中旋转手柄");
        let it = app.session.scene.get_item(&id).unwrap();
        assert_eq!(it.transform.rotation, 0.0, "旋转应复位为 0");
        assert!(
            (center_of(it.canvas_corners()) - center_before).length() < 1e-2,
            "复位后 4 角点中心应保持不动"
        );

        assert!(app.session.undo(), "应有一条 undo 记录");
        assert!(
            (app.session.scene.get_item(&id).unwrap().transform.rotation - 0.7).abs() < 1e-6,
            "撤销应恢复原旋转"
        );
        assert!(app.session.redo());
        assert_eq!(
            app.session.scene.get_item(&id).unwrap().transform.rotation,
            0.0
        );
    }

    // ───────── UI 级事件复现（真 egui Context + 合成 RawInput 驱动完整 App::ui） ─────────

    /// 驱动一帧完整的 App::ui（真 egui pass 生命周期：run_ui = begin_pass + end_pass）。
    /// 用于复现只靠直接调用 begin_drag / handle_shortcuts 覆盖不到的事件层问题
    /// （焦点、单击分类、双击判定等都发生在 egui 的 pass 之间）。
    fn run_ui_frame(
        app: &mut PReferZApp,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        time: f64,
    ) -> Vec<egui::Shape> {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let mut out = ctx.run_ui(
            egui::RawInput {
                time: Some(time),
                screen_rect: Some(screen),
                events,
                ..egui::RawInput::default()
            },
            |ui| {
                let mut frame = eframe::Frame::_new_kittest();
                app.ui(ui, &mut frame);
            },
        );
        // 无渲染器：字体图集等纹理增量无法上 GPU，显式清掉避免 Drop panic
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

    fn key_event(key: egui::Key, pressed: bool) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn pointer_button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn pointer_moved(pos: egui::Pos2) -> egui::Event {
        egui::Event::PointerMoved(pos)
    }

    /// 用户报告的场景：按 8 切到文字工具后，**单击**（按下+释放，无位移）应当
    /// 在落点起自由文本编辑框，且释放后编辑框仍然存活（不被释放沿误关闭）。
    #[test]
    fn ui_level_text_tool_single_click_opens_editor() {
        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        // 与 main.rs 启动路径一致：装上应用字体（缺了 Handwriting851 家族会 panic）
        ctx.set_fonts(crate::app_font_definitions());
        let p = egui::pos2(400.0, 300.0);
        let mut t = 0.0f64;

        // 预热帧：建立 pass 节奏
        run_ui_frame(&mut app, &ctx, vec![], t);
        t += 0.016;

        // 按 8 → 工具切到 Text
        run_ui_frame(&mut app, &ctx, vec![key_event(egui::Key::Num8, true)], t);
        t += 0.016;
        assert_eq!(app.tool, Tool::Text, "按 8 应切到文字工具");

        // 松开 8（独立一帧，避免与其它事件混在同一 pass）
        run_ui_frame(&mut app, &ctx, vec![key_event(egui::Key::Num8, false)], t);
        t += 0.016;

        // 单击：按下沿
        run_ui_frame(&mut app, &ctx, vec![pointer_button(p, true)], t);
        t += 0.016;
        assert!(app.editing_text.is_some(), "单击按下沿应进入文本编辑");

        // 单击：释放沿（关键断言——编辑框不应在释放后被关掉）
        run_ui_frame(&mut app, &ctx, vec![pointer_button(p, false)], t);
        assert!(
            app.editing_text.is_some(),
            "释放后编辑框应仍存活（lost_focus 不应在本次单击释放沿误触发）"
        );
    }

    /// 对照组：按 8 后拖拽（按下 → 移动 → 释放）也应起编辑框且释放后存活。
    #[test]
    fn ui_level_text_tool_drag_opens_editor() {
        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::app_font_definitions());
        let p = egui::pos2(400.0, 300.0);
        let p2 = egui::pos2(420.0, 310.0);
        let mut t = 0.0f64;

        run_ui_frame(&mut app, &ctx, vec![], t);
        t += 0.016;
        run_ui_frame(&mut app, &ctx, vec![key_event(egui::Key::Num8, true)], t);
        t += 0.016;
        assert_eq!(app.tool, Tool::Text);

        run_ui_frame(
            &mut app,
            &ctx,
            vec![pointer_button(p, true), pointer_moved(p2)],
            t,
        );
        t += 0.016;
        assert!(app.editing_text.is_some(), "拖拽路径应进入文本编辑");

        run_ui_frame(&mut app, &ctx, vec![pointer_button(p2, false)], t);
        assert!(app.editing_text.is_some(), "拖拽释放后编辑框应仍存活");
    }

    /// 用户报告的场景：Enter 编辑形状内**已有**的绑定文字时，编辑框应默认
    /// 全选，直接输入即整段替换（不必手动 Ctrl+A / 逐字删）。
    #[test]
    fn ui_level_bound_text_edit_selects_all_on_open() {
        use preferz_core::item::Item;
        use preferz_core::shape::{ShapeType, StrokeStyle};

        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::app_font_definitions());

        let shape = Item::new_shape(
            ShapeType::Rectangle,
            (200.0, 100.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let shape_id = shape.id;
        app.session.scene.add_item(shape);
        app.session.scene.add_item(Item::new_text_in(
            "旧文字".to_string(),
            0.0,
            0.0,
            18.0,
            [255; 4],
            shape_id,
        ));
        app.session.scene.select(shape_id);
        // 与 Enter 快捷键相同的入口（见 `handle_shortcuts` 的 Action::EditText）
        assert!(app.start_text_edit(shape_id), "矩形应可编辑绑定文字");
        assert_eq!(app.editing_text.as_ref().unwrap().buffer, "旧文字");

        // 首帧无指针事件 → 焦点延迟条件立即满足，request_focus + 全选同帧落下。
        run_ui_frame(&mut app, &ctx, vec![], 0.0);

        let focus_id = ctx.memory(|m| m.focused()).expect("编辑框应获得焦点");
        let state = egui::TextEdit::load_state(&ctx, focus_id).expect("TextEdit state");
        let range = state.cursor.char_range().expect("应预置选区");
        assert_eq!(
            range,
            egui::text::CCursorRange::select_all_str("旧文字"),
            "已有绑定文字应整段选中"
        );
    }

    /// 自由文本多行编辑：Ctrl+Enter 换行（不提交），裸 Enter 提交并写入含 `\n`
    /// 的内容；提交用的同一次 Enter 不得被 `Action::EditText` 抢去重新进入编辑。
    #[test]
    fn ui_level_free_text_ctrl_enter_newline_enter_commits() {
        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::app_font_definitions());
        let p = egui::pos2(400.0, 300.0);
        let mut t = 0.0f64;

        fn enter_key(modifiers: egui::Modifiers, pressed: bool) -> egui::Event {
            egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: Some(egui::Key::Enter),
                pressed,
                repeat: false,
                modifiers,
            }
        }

        run_ui_frame(&mut app, &ctx, vec![], t);
        t += 0.016;
        run_ui_frame(&mut app, &ctx, vec![key_event(egui::Key::Num8, true)], t);
        t += 0.016;
        run_ui_frame(&mut app, &ctx, vec![key_event(egui::Key::Num8, false)], t);
        t += 0.016;
        assert_eq!(app.tool, Tool::Text);

        // 单击起自由文本编辑框（按下 + 释放），再空一帧让焦点请求落下。
        run_ui_frame(&mut app, &ctx, vec![pointer_button(p, true)], t);
        t += 0.016;
        run_ui_frame(&mut app, &ctx, vec![pointer_button(p, false)], t);
        t += 0.016;
        run_ui_frame(&mut app, &ctx, vec![], t);
        t += 0.016;
        assert!(app.editing_text.is_some(), "单击应起编辑框");

        // 输入第一行
        run_ui_frame(
            &mut app,
            &ctx,
            vec![egui::Event::Text("第一行".to_string())],
            t,
        );
        t += 0.016;
        assert_eq!(app.editing_text.as_ref().unwrap().buffer, "第一行");

        // Ctrl+Enter → 插入换行，不提交
        run_ui_frame(
            &mut app,
            &ctx,
            vec![enter_key(egui::Modifiers::COMMAND, true)],
            t,
        );
        t += 0.016;
        run_ui_frame(
            &mut app,
            &ctx,
            vec![enter_key(egui::Modifiers::NONE, false)],
            t,
        );
        t += 0.016;
        assert!(app.editing_text.is_some(), "Ctrl+Enter 不应提交");
        assert_eq!(
            app.editing_text.as_ref().unwrap().buffer,
            "第一行\n",
            "Ctrl+Enter 应插入换行符"
        );

        // 输入第二行
        run_ui_frame(
            &mut app,
            &ctx,
            vec![egui::Event::Text("第二行".to_string())],
            t,
        );
        t += 0.016;
        assert_eq!(app.editing_text.as_ref().unwrap().buffer, "第一行\n第二行");

        // 裸 Enter → 提交
        run_ui_frame(
            &mut app,
            &ctx,
            vec![enter_key(egui::Modifiers::NONE, true)],
            t,
        );
        t += 0.016;
        assert!(app.editing_text.is_none(), "Enter 应提交并关闭编辑框");
        let texts: Vec<String> = app
            .session
            .scene
            .items
            .iter()
            .filter_map(|i| match &i.kind {
                ItemKind::Text { content, .. } => Some(content.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(texts, vec!["第一行\n第二行".to_string()]);

        // 释放 Enter 的下一帧也不应重新进入编辑（同一次 Enter 不被 EditText 抢占）
        run_ui_frame(
            &mut app,
            &ctx,
            vec![enter_key(egui::Modifiers::NONE, false)],
            t,
        );
        assert!(
            app.editing_text.is_none(),
            "提交用的 Enter 不应重新进入编辑"
        );
    }

    /// 绑定文本同语义：Ctrl+Enter 换行、裸 Enter 提交（此前 Enter 只会换行、只能失焦提交）。
    #[test]
    fn ui_level_bound_text_enter_commits_and_ctrl_enter_newlines() {
        use preferz_core::item::Item;
        use preferz_core::shape::{ShapeType, StrokeStyle};

        fn enter_key(modifiers: egui::Modifiers, pressed: bool) -> egui::Event {
            egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: Some(egui::Key::Enter),
                pressed,
                repeat: false,
                modifiers,
            }
        }

        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::app_font_definitions());

        let shape = Item::new_shape(
            ShapeType::Rectangle,
            (200.0, 100.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let shape_id = shape.id;
        app.session.scene.add_item(shape);
        let text = Item::new_text_in("旧文字".to_string(), 0.0, 0.0, 18.0, [255; 4], shape_id);
        let text_id = text.id;
        app.session.scene.add_item(text);
        app.session.scene.select(shape_id);
        assert!(app.start_text_edit(shape_id));

        // 首帧无指针事件 → 立即请求焦点并全选
        run_ui_frame(&mut app, &ctx, vec![], 0.0);

        // 输入替换全选内容，再 Ctrl+Enter 换行
        run_ui_frame(
            &mut app,
            &ctx,
            vec![egui::Event::Text("上行".to_string())],
            0.016,
        );
        run_ui_frame(
            &mut app,
            &ctx,
            vec![enter_key(egui::Modifiers::COMMAND, true)],
            0.032,
        );
        run_ui_frame(
            &mut app,
            &ctx,
            vec![enter_key(egui::Modifiers::NONE, false)],
            0.048,
        );
        run_ui_frame(
            &mut app,
            &ctx,
            vec![egui::Event::Text("下行".to_string())],
            0.064,
        );
        assert_eq!(
            app.editing_text.as_ref().unwrap().buffer,
            "上行\n下行",
            "绑定文本 Ctrl+Enter 应插入换行"
        );

        // 裸 Enter 提交
        run_ui_frame(
            &mut app,
            &ctx,
            vec![enter_key(egui::Modifiers::NONE, true)],
            0.080,
        );
        assert!(app.editing_text.is_none(), "绑定文本 Enter 应提交");
        let content = match &app.session.scene.get_item(&text_id).unwrap().kind {
            ItemKind::Text { content, .. } => content.clone(),
            _ => panic!("expected Text"),
        };
        assert_eq!(content, "上行\n下行");
    }

    /// 用户报告的场景：为图形添加链接，输入链接后按 Enter 确认，应只提交
    /// SetLink，不应同时进入图形的绑定文字编辑（egui 0.38 的 singleline
    /// TextEdit 在 Enter 上主动 surrender_focus，同帧 handle_shortcuts 会
    /// 抢走同一次 Enter）。
    #[test]
    fn ui_level_link_enter_does_not_start_text_edit() {
        use preferz_core::item::Item;
        use preferz_core::shape::{ShapeType, StrokeStyle};

        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::app_font_definitions());
        let mut t = 0.0f64;

        let shape = Item::new_shape(
            ShapeType::Rectangle,
            (200.0, 100.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let shape_id = shape.id;
        app.session.scene.add_item(shape);
        app.session.scene.add_item(Item::new_text_in(
            "旧文字".to_string(),
            0.0,
            0.0,
            18.0,
            [255; 4],
            shape_id,
        ));
        app.session.scene.select(shape_id);

        run_ui_frame(&mut app, &ctx, vec![], t);
        t += 0.016;

        // Ctrl+K 等价入口：聚焦链接输入框
        app.focus_link_input(&ctx);
        run_ui_frame(&mut app, &ctx, vec![], t);
        t += 0.016;
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(egui::Id::unique("link_input")),
            "链接输入框应获得焦点"
        );
        assert!(app.link_input_focused, "链接输入框应持焦");

        // 输入 URL
        run_ui_frame(
            &mut app,
            &ctx,
            vec![egui::Event::Text("https://example.com".to_string())],
            t,
        );
        t += 0.016;

        // Enter 确认：应提交链接且不进入文字编辑
        run_ui_frame(&mut app, &ctx, vec![key_event(egui::Key::Enter, true)], t);
        t += 0.016;
        assert_eq!(
            app.session
                .scene
                .get_item(&shape_id)
                .unwrap()
                .link
                .as_deref(),
            Some("https://example.com"),
            "Enter 应提交链接"
        );
        assert!(
            app.editing_text.is_none(),
            "提交链接的 Enter 不应同时进入绑定文字编辑"
        );
        assert!(app.link_input_focused, "提交帧守卫应屏蔽同帧快捷键派发");

        // 释放 Enter 后守卫复位，后续 Enter 仍能正常编辑图形文字
        run_ui_frame(&mut app, &ctx, vec![key_event(egui::Key::Enter, false)], t);
        t += 0.016;
        assert!(!app.link_input_focused, "下一帧守卫应复位");
        run_ui_frame(&mut app, &ctx, vec![key_event(egui::Key::Enter, true)], t);
        assert!(app.editing_text.is_some(), "后续 Enter 应仍可编辑绑定文字");
    }

    /// 鼠标悬停在元素右上角链接箭头 ↗ 上时，tooltip 应显示链接内容。
    #[test]
    fn ui_level_link_badge_hover_shows_link() {
        use preferz_core::item::Item;
        use preferz_core::shape::{ShapeType, StrokeStyle};

        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::app_font_definitions());
        let mut t = 0.0f64;
        let url = "https://example.com/path";

        let mut shape = Item::new_shape(
            ShapeType::Rectangle,
            (200.0, 100.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        shape.link = Some(url.to_string());
        app.session.scene.add_item(shape);

        run_ui_frame(&mut app, &ctx, vec![], t);
        t += 0.016;
        let badge_center = app
            .link_badge_rects
            .first()
            .expect("有链接且未选中的元素应渲染 badge")
            .1
            .center();

        // 一次移入后保持静止超过 tooltip_delay（egui 要求指针静止，不能每帧重发移动）
        let mut shapes = run_ui_frame(&mut app, &ctx, vec![pointer_moved(badge_center)], t);
        t += 0.016;
        for _ in 0..45 {
            shapes = run_ui_frame(&mut app, &ctx, vec![], t);
            t += 0.016;
        }
        assert!(
            shapes
                .iter()
                .any(|s| matches!(s, egui::Shape::Text(sh) if sh.galley.text().contains(url))),
            "悬停链接箭头应显示链接内容"
        );
    }

    // ───────── 多边形工具（Phase I） ─────────

    /// 构造一个已进入多边形绘制中状态的应用：直接摆好 DragState，不走 UI 事件。
    fn app_creating_polygon(points: Vec<CanvasPoint>, current: CanvasPoint) -> PReferZApp {
        let mut app = PReferZApp::new();
        app.tool = Tool::Polygon;
        app.drag = DragState::CreatingPolygon {
            points,
            current,
            shift: false,
        };
        app
    }

    #[test]
    fn finish_create_polygon_builds_closed_polyline_in_aabb_local_space() {
        let mut app = app_creating_polygon(
            vec![
                CanvasPoint::new(10.0, 20.0),
                CanvasPoint::new(60.0, 20.0),
                CanvasPoint::new(60.0, 70.0),
            ],
            // 与末顶点重合（双击收尾），不应追加成第四点
            CanvasPoint::new(60.0, 70.0),
        );
        app.finish_create_polygon();
        assert_eq!(app.session.scene.items.len(), 1);
        let item = &app.session.scene.items[0];
        // 整体位置 = AABB 左上角，局部坐标从 (0,0) 起算
        assert_eq!((item.transform.pos.x, item.transform.pos.y), (10.0, 20.0));
        match &item.kind {
            ItemKind::Shape {
                shape_type,
                points,
                closed,
                base_size,
                ..
            } => {
                assert_eq!(*shape_type, ShapeType::Polyline);
                assert!(closed, "多边形工具产物恒为闭合折线");
                assert_eq!(points.len(), 3);
                assert_eq!(points[0], (0.0, 0.0));
                assert_eq!(points[1], (50.0, 0.0));
                assert_eq!(points[2], (50.0, 50.0));
                assert_eq!(*base_size, (50.0, 50.0));
            }
            _ => panic!("多边形应为 Shape item"),
        }
        assert_eq!(app.tool, Tool::Select, "收尾后应回 Select");
    }

    // ───────── 徒手绘制工具（plan #10） ─────────

    #[test]
    fn finish_create_freedraw_builds_tapered_ink_and_resets_tool() {
        let mut app = PReferZApp::new();
        app.tool = Tool::Freehand;
        let base_width = app.default_stroke.width;
        let color = app.default_stroke.color;
        // 一段先慢后快的采样（画布坐标）：点数≥2 应成墨迹。速度→笔宽的曲线由
        // core `freedraw` 单测覆盖，这里只验手势落地的不变量。
        let raw = vec![
            CanvasPoint::new(10.0, 30.0),
            CanvasPoint::new(14.0, 30.0),
            CanvasPoint::new(18.0, 30.0),
            CanvasPoint::new(80.0, 30.0), // 大步距 = 快
            CanvasPoint::new(160.0, 30.0),
            CanvasPoint::new(240.0, 30.0),
        ];
        app.finish_create_freedraw(raw);
        assert_eq!(app.session.scene.items.len(), 1);
        assert_eq!(app.tool, Tool::Select, "收尾后应回 Select");
        let item = &app.session.scene.items[0];
        // 整体位置 = 点集 AABB 左上角 (10,30)。
        assert_eq!((item.transform.pos.x, item.transform.pos.y), (10.0, 30.0));
        match &item.kind {
            ItemKind::Freedraw {
                points,
                pressures,
                stroke_width,
                color: c,
            } => {
                // 落笔定型时做了 Catmull-Rom 重采样 → 点集被加密（远多于原始 6 点）。
                assert!(points.len() > 6, "平滑后点集应被加密");
                assert_eq!(points[0], (0.0, 0.0), "首点（AABB 左上角）保留");
                assert_eq!(pressures.len(), points.len());
                // 相对笔宽乘子恒在 (0,1]；基准宽 = 创建时的描边宽。
                assert!(pressures.iter().all(|&p| p > 0.0 && p <= 1.0 + 1e-6));
                assert!((*stroke_width - base_width).abs() < 1e-3);
                assert_eq!(*c, color);
            }
            _ => panic!("徒手产物应为 Freedraw item"),
        }
    }

    #[test]
    fn text_tool_click_starts_free_text_and_returns_to_select() {
        // plan #22：新建文本改由文字工具承担——单击落点起一段自由文本，随即回
        // Select（一次性工具），编辑期间 begin_drag 被 editing_text 守卫挡住。
        let mut app = PReferZApp::new();
        app.tool = Tool::Text;
        let screen = egui::pos2(40.0, 60.0);
        let expect_canvas = app.session.viewport.pos2_to_canvas(screen);
        app.begin_drag(screen, false, false, false);
        assert_eq!(app.tool, Tool::Select, "起文本后应回 Select");
        let editing = app.editing_text.take().expect("应进入文本编辑态");
        assert!(
            editing.editing_item_id.is_none() && editing.container_id.is_none(),
            "文字工具起的是自由文本"
        );
        assert_eq!(editing.canvas_pos, expect_canvas);
        assert!(matches!(app.drag, DragState::Idle), "不该顺带起任何拖拽");
    }

    #[test]
    fn finish_create_freedraw_discards_degenerate_stroke_but_resets_tool() {
        let mut app = PReferZApp::new();
        app.tool = Tool::Freehand;
        // 单点（误触/单击）：不产生 item，但仍回 Select。
        app.finish_create_freedraw(vec![CanvasPoint::new(5.0, 5.0)]);
        assert!(app.session.scene.items.is_empty(), "单点墨迹应被丢弃");
        assert_eq!(app.tool, Tool::Select);
    }

    #[test]
    fn finish_create_polygon_appends_rubber_band_tip_when_far_from_last_vertex() {
        // Enter 收尾时指针通常远离末顶点，此时橡皮筋末端应算作最后一个顶点
        let mut app = app_creating_polygon(
            vec![
                CanvasPoint::new(0.0, 0.0),
                CanvasPoint::new(50.0, 0.0),
                CanvasPoint::new(50.0, 50.0),
            ],
            CanvasPoint::new(0.0, 50.0),
        );
        app.finish_create_polygon();
        let item = &app.session.scene.items[0];
        match &item.kind {
            ItemKind::Shape { points, .. } => assert_eq!(points.len(), 4),
            _ => panic!("多边形应为 Shape item"),
        }
    }

    #[test]
    fn finish_create_polygon_discards_fewer_than_three_points() {
        let mut app = app_creating_polygon(
            vec![CanvasPoint::new(0.0, 0.0), CanvasPoint::new(50.0, 0.0)],
            CanvasPoint::new(50.0, 0.0),
        );
        app.finish_create_polygon();
        assert!(
            app.session.scene.items.is_empty(),
            "两点连不出面，不应产生 item"
        );
        assert_eq!(app.tool, Tool::Select);
        assert!(app.flash_status.is_some(), "应给出提示");
    }

    #[test]
    fn finish_create_polygon_ignores_other_drag_states() {
        let mut app = PReferZApp::new();
        app.drag = DragState::BoxSelect {
            start_canvas: CanvasPoint::new(0.0, 0.0),
            current_canvas: CanvasPoint::new(10.0, 10.0),
            additive: false,
        };
        app.finish_create_polygon();
        assert!(
            matches!(app.drag, DragState::BoxSelect { .. }),
            "非多边形状态应原样保留，不能被吞掉"
        );
        assert!(app.session.scene.items.is_empty());
    }

    // ───────── 多边形顶点编辑（plan #4） ─────────

    /// 放入一条 Polyline（局部点集从 (0,0) 起算，pos=0），返回应用与 item id。
    fn app_with_polyline(points: Vec<(f32, f32)>, closed: bool) -> (PReferZApp, ItemId) {
        let mut app = PReferZApp::new();
        let min_x = points.iter().map(|p| p.0).fold(f32::MAX, f32::min);
        let min_y = points.iter().map(|p| p.1).fold(f32::MAX, f32::min);
        let max_x = points.iter().map(|p| p.0).fold(f32::MIN, f32::max);
        let max_y = points.iter().map(|p| p.1).fold(f32::MIN, f32::max);
        let item = Item::new_polyline(
            points,
            (max_x - min_x, max_y - min_y),
            None,
            None,
            closed,
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        let id = item.id;
        app.session.scene.add_item(item);
        (app, id)
    }

    fn polyline_points(app: &PReferZApp, id: ItemId) -> Vec<(f32, f32)> {
        match &app.session.scene.get_item(&id).unwrap().kind {
            ItemKind::Shape { points, .. } => points.clone(),
            _ => panic!("应为 Shape"),
        }
    }

    #[test]
    fn elbow_segment_drag_fixes_segment_and_undo_restores() {
        // plan #24 阶段 D：拖 elbow 中间段——预览直改 fixed_segments（该段临时
        // 固化，路由绕其重算），释放入 SetElbowFixedSegments，undo 还原。
        let mut app = PReferZApp::new();
        let item = Item::new_elbow(
            vec![(0.0, 0.0), (200.0, 100.0)],
            (200.0, 100.0),
            None,
            Some(ArrowHeadStyle::Arrow),
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        let id = item.id;
        app.session.scene.add_item(item);
        // 中间 bar 段（Z 路由 4 点：段 1 = (0,0)→(0,100)? 按路由取实际段）：
        // dx=200 > dy=100 → 垂直先走，bar 为水平段 y=50；拖拽手柄命中该段。
        app.drag = DragState::ElbowSegment {
            item_id: id,
            start_canvas: CanvasPoint::new(100.0, 50.0),
            orig_start: (0.0, 50.0),
            orig_end: (200.0, 50.0),
            was_fixed: false,
            orig_fixed: Vec::new(),
        };
        // 垂直拖 30（局部 == 画布）：水平段沿 y 滑移
        let moved = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(100.0, 80.0));
        app.update_drag_preview(moved, false, false);
        match &app.session.scene.get_item(&id).unwrap().kind {
            ItemKind::Shape { fixed_segments, .. } => {
                assert_eq!(fixed_segments.len(), 1, "拖拽预览即固化该段");
                assert!(
                    (fixed_segments[0].start.1 - 80.0).abs() < 1e-3,
                    "段平移到 y=80"
                );
            }
            _ => panic!("应为 Shape"),
        }
        app.end_drag();
        assert_eq!(app.session.undo_stack.undo_len(), 1, "释放固化一条 undo");
        assert!(app.perform_undo());
        match &app.session.scene.get_item(&id).unwrap().kind {
            ItemKind::Shape { fixed_segments, .. } => {
                assert!(fixed_segments.is_empty(), "undo 还原固定段列表")
            }
            _ => panic!("应为 Shape"),
        }
    }

    #[test]
    fn elbow_tool_creates_connector_with_default_end_arrow() {
        // plan #24 DP-1：Arrow 工具改为 Elbow 工具——两点式创建 ShapeType::Elbow
        // （默认终点箭头），创建后回 Select；直线工具（Tool::Linear）仍建 Polyline。
        let mut app = PReferZApp::new();
        app.tool = Tool::Elbow;
        let s = egui::pos2(40.0, 60.0);
        app.begin_drag(s, false, false, false);
        assert!(matches!(app.drag, DragState::CreatingShape { .. }));
        app.update_drag_preview(egui::pos2(140.0, 120.0), false, false);
        app.end_drag();
        assert_eq!(app.tool, Tool::Select, "创建后回 Select");
        assert_eq!(app.session.scene.items.len(), 1);
        match &app.session.scene.items[0].kind {
            ItemKind::Shape {
                shape_type,
                points,
                end_arrow,
                ..
            } => {
                assert_eq!(*shape_type, ShapeType::Elbow);
                assert_eq!(points.len(), 2, "恒 2 端点（中间几何由路由推导）");
                assert_eq!(*end_arrow, Some(ArrowHeadStyle::Arrow), "默认终点箭头");
            }
            _ => panic!("应为 Shape"),
        }

        // 直线工具：仍创建 Polyline（无箭头）
        let mut app2 = PReferZApp::new();
        app2.tool = Tool::Linear;
        app2.begin_drag(egui::pos2(10.0, 10.0), false, false, false);
        app2.update_drag_preview(egui::pos2(110.0, 60.0), false, false);
        app2.end_drag();
        assert_eq!(app2.session.scene.items.len(), 1);
        match &app2.session.scene.items[0].kind {
            ItemKind::Shape {
                shape_type,
                end_arrow,
                ..
            } => {
                assert_eq!(*shape_type, ShapeType::Polyline);
                assert_eq!(*end_arrow, None);
            }
            _ => panic!("应为 Shape"),
        }
    }

    #[test]
    fn should_auto_close_requires_three_points_real_endpoint_and_screen_threshold() {
        let looped = vec![(0.0, 0.0), (50.0, 0.0), (1.0, 1.0)];
        assert!(
            should_auto_close(&looped, 2, 1.0),
            "末点拖回首点附近 → 闭合"
        );
        assert!(should_auto_close(&looped, 0, 1.0), "首点侧同样判定");
        assert!(!should_auto_close(&looped, 1, 1.0), "内部顶点不参与闭合");
        let two = vec![(0.0, 0.0), (1.0, 0.0)];
        assert!(!should_auto_close(&two, 1, 1.0), "两点恒开放");
        // 阈值按屏幕像素：zoom=4 时画布 1.5px ≈ 屏 6px 过；3px = 屏 12px 不过
        let near = vec![(0.0, 0.0), (50.0, 0.0), (1.5, 0.0)];
        assert!(should_auto_close(&near, 2, 4.0));
        let far = vec![(0.0, 0.0), (50.0, 0.0), (3.0, 0.0)];
        assert!(!should_auto_close(&far, 2, 4.0));
    }

    #[test]
    fn delete_vertex_guard_keeps_minimum_points() {
        // 两点开放线删端点：拒绝、不入 undo 栈、有 flash
        let (mut app, id) = app_with_polyline(vec![(0.0, 0.0), (50.0, 0.0)], false);
        app.try_delete_vertex(id, 0);
        assert_eq!(app.session.undo_stack.undo_len(), 0, "守卫失败不应产生命令");
        assert_eq!(polyline_points(&app, id).len(), 2);
        assert!(app.flash_status.is_some(), "应提示拒绝原因");
        // 闭合三角形删顶点：拒绝（保 ≥3）
        let (mut app, id) = app_with_polyline(vec![(0.0, 0.0), (50.0, 0.0), (25.0, 40.0)], true);
        app.try_delete_vertex(id, 1);
        assert_eq!(app.session.undo_stack.undo_len(), 0);
        assert_eq!(polyline_points(&app, id).len(), 3);
        // 开放三点删中间点：成功剩两点，一步 undo 还原
        let (mut app, id) = app_with_polyline(vec![(0.0, 0.0), (25.0, 10.0), (50.0, 0.0)], false);
        app.try_delete_vertex(id, 1);
        assert_eq!(app.session.undo_stack.undo_len(), 1);
        assert_eq!(polyline_points(&app, id), vec![(0.0, 0.0), (50.0, 0.0)]);
        assert!(app.perform_undo());
        assert_eq!(polyline_points(&app, id).len(), 3);
    }

    #[test]
    fn delete_endpoint_vertex_clears_its_binding_and_undoes() {
        let (mut app, line_id) =
            app_with_polyline(vec![(0.0, 0.0), (25.0, 10.0), (50.0, 0.0)], false);
        let (target_app, target_id) = app_with_polyline(vec![(0.0, 0.0), (10.0, 10.0)], false);
        drop(target_app); // 只取一个 id 作绑定目标占位
        if let Some(it) = app.session.scene.get_item_mut(&line_id) {
            if let ItemKind::Shape { start_binding, .. } = &mut it.kind {
                *start_binding = Some(EndpointBinding {
                    target: target_id,
                    anchor: None,
                });
            }
        }
        app.try_delete_vertex(line_id, 0);
        if let Some(it) = app.session.scene.get_item(&line_id) {
            if let ItemKind::Shape { start_binding, .. } = &it.kind {
                assert!(start_binding.is_none(), "删首顶点应解除起点绑定");
            }
        }
        assert!(app.perform_undo());
        if let Some(it) = app.session.scene.get_item(&line_id) {
            if let ItemKind::Shape { start_binding, .. } = &it.kind {
                assert_eq!(
                    *start_binding,
                    Some(EndpointBinding {
                        target: target_id,
                        anchor: None,
                    }),
                    "undo 应连同绑定一起还原"
                );
            }
        }
    }

    // ───────── 流程图（plan #7） ─────────

    fn app_with_rect(pos: (f32, f32), size: (f32, f32)) -> (PReferZApp, ItemId) {
        let mut app = PReferZApp::new();
        let item = Item::new_shape(
            ShapeType::Rectangle,
            size,
            pos.0,
            pos.1,
            StrokeStyle::default(),
            None,
        );
        let id = item.id;
        app.session.scene.add_item(item);
        app.session.scene.select(id);
        (app, id)
    }

    #[test]
    fn edge_anchor_local_gives_facing_edge_midpoints() {
        assert_eq!(
            edge_anchor_local(FlowDir::Right, 120.0, 80.0),
            (120.0, 40.0)
        );
        assert_eq!(edge_anchor_local(FlowDir::Left, 120.0, 80.0), (0.0, 40.0));
        assert_eq!(edge_anchor_local(FlowDir::Down, 120.0, 80.0), (60.0, 80.0));
        assert_eq!(edge_anchor_local(FlowDir::Up, 120.0, 80.0), (60.0, 0.0));
    }

    #[test]
    fn add_connected_shape_creates_bound_clone_with_one_undo_step() {
        let (mut app, src_id) = app_with_rect((10.0, 10.0), (120.0, 80.0));
        app.add_connected_shape(FlowDir::Right);

        assert_eq!(app.session.scene.items.len(), 3, "应新增节点+箭头各一");
        let src = app.session.scene.get_item(&src_id).unwrap().clone();
        let dup = app
            .session
            .scene
            .items
            .iter()
            .find(|i| {
                i.id != src_id
                    && matches!(
                        i.kind,
                        ItemKind::Shape {
                            shape_type: ShapeType::Rectangle,
                            ..
                        }
                    )
            })
            .expect("克隆的矩形节点")
            .clone();
        let arrow = app
            .session
            .scene
            .items
            .iter()
            .find(|i| {
                matches!(
                    i.kind,
                    ItemKind::Shape {
                        shape_type: ShapeType::Elbow,
                        ..
                    }
                )
            })
            .expect("连接箭头")
            .clone();
        assert_ne!(dup.id, src.id);
        // 主轴 = 源右边界 + 100 间距；交叉轴（同尺寸克隆）即 y 不变。
        assert_eq!((dup.transform.pos.x, dup.transform.pos.y), (230.0, 10.0));
        // 箭头：起点=源右边中点 (130,50)，终点=克隆左边中点 (230,50)，
        // 局部点集对齐 AABB 左上角；端头 = Arrow。
        match &arrow.kind {
            ItemKind::Shape {
                points,
                base_size,
                end_arrow,
                start_binding,
                end_binding,
                ..
            } => {
                assert_eq!(
                    (arrow.transform.pos.x, arrow.transform.pos.y),
                    (130.0, 50.0)
                );
                assert_eq!(*points, vec![(0.0, 0.0), (100.0, 0.0)]);
                assert_eq!(*base_size, (100.0, 0.0));
                assert_eq!(*end_arrow, Some(ArrowHeadStyle::Arrow));
                assert_eq!(
                    start_binding.as_ref().map(|b| (b.target, b.anchor)),
                    Some((src_id, Some((120.0, 40.0))))
                );
                assert_eq!(
                    end_binding.as_ref().map(|b| (b.target, b.anchor)),
                    Some((dup.id, Some((0.0, 40.0))))
                );
            }
            _ => unreachable!(),
        }
        // z 序：箭头在两者之上；选区 = 新节点（连按可接链）。
        assert!(arrow.z > dup.z && arrow.z > src.z);
        assert_eq!(app.session.scene.selection.len(), 1);
        assert!(app.session.scene.selection.contains(&dup.id));
        // 一条 undo 撤回整对；redo 恢复。
        assert_eq!(app.session.undo_stack.undo_len(), 1);
        assert!(app.perform_undo());
        assert_eq!(app.session.scene.items.len(), 1);
        assert!(app.perform_redo());
        assert_eq!(app.session.scene.items.len(), 3);
    }

    #[test]
    fn add_connected_shape_ignores_non_node_selection() {
        // 线性对象（Polyline）不作源（对齐 Excalidraw isFlowchartNodeElement），
        // 静默：不加 item、不入 undo。
        let (mut app, line_id) = app_with_polyline(vec![(0.0, 0.0), (50.0, 0.0)], false);
        app.session.scene.deselect_all();
        app.session.scene.select(line_id);
        app.add_connected_shape(FlowDir::Right);
        assert_eq!(app.session.scene.items.len(), 1);
        assert_eq!(app.session.undo_stack.undo_len(), 0);
    }

    #[test]
    fn navigate_connected_jumps_along_bound_arrows() {
        let (mut app, src_id) = app_with_rect((10.0, 10.0), (120.0, 80.0));
        app.add_connected_shape(FlowDir::Right); // 选区已在 dup 上
        let dup_id = *app.session.scene.selection.iter().next().unwrap();
        let undo_len = app.session.undo_stack.undo_len(); // 创建本身占 1 条

        // 从 dup 向左回到 src；从 src 向右到 dup。
        app.navigate_connected(FlowDir::Left);
        assert_eq!(app.session.scene.selection.len(), 1);
        assert!(app.session.scene.selection.contains(&src_id));
        app.navigate_connected(FlowDir::Right);
        assert!(app.session.scene.selection.contains(&dup_id));
        // 无该方向邻居：选区保持不动（不产生命令、不清选区）。
        app.navigate_connected(FlowDir::Up);
        assert!(app.session.scene.selection.contains(&dup_id));
        assert_eq!(
            app.session.undo_stack.undo_len(),
            undo_len,
            "导航不应新增命令"
        );
    }

    // ───────── mermaid 流程图（plan #9） ─────────

    #[test]
    fn generate_mermaid_flowchart_creates_bound_diagram_in_one_undo() {
        let mut app = PReferZApp::new();
        app.mermaid_buf = "flowchart TD\n a[开始] --> b{判断}\n b --> c(结束)".to_string();
        let ctx = egui::Context::default();
        app.generate_mermaid_flowchart(&ctx);

        // 3 节点形状 + 3 绑定文字 + 2 elbow 边（#17 C：边默认 Elbow 连接器）
        assert_eq!(app.session.scene.items.len(), 8);
        let arrows: Vec<Item> = app
            .session
            .scene
            .items
            .iter()
            .filter(|i| {
                matches!(
                    i.kind,
                    ItemKind::Shape {
                        shape_type: ShapeType::Elbow,
                        ..
                    }
                )
            })
            .cloned()
            .collect();
        assert_eq!(arrows.len(), 2);
        for a in &arrows {
            if let ItemKind::Shape {
                start_binding,
                end_binding,
                ..
            } = &a.kind
            {
                // 两端都绑定到节点形状（锚点 = 朝向边中点）
                assert!(start_binding.is_some(), "箭头起点应绑定");
                assert!(end_binding.is_some(), "箭头终点应绑定");
            }
        }
        // 绑定文字：container_id 指向各自的节点形状
        let texts = app
            .session
            .scene
            .items
            .iter()
            .filter(|i| matches!(i.kind, ItemKind::Text { .. }))
            .count();
        assert_eq!(texts, 3);
        // 整批一条 undo：一步撤回全消；redo 恢复
        assert_eq!(app.session.undo_stack.undo_len(), 1);
        assert!(app.perform_undo());
        assert!(app.session.scene.items.is_empty());
        assert!(app.perform_redo());
        assert_eq!(app.session.scene.items.len(), 8);
        // 弹窗关闭、缓冲已消费
        assert!(!app.mermaid_open);
        assert!(app.mermaid_buf.is_empty());
    }

    #[test]
    fn generate_mermaid_flowchart_keeps_input_on_parse_error() {
        let mut app = PReferZApp::new();
        app.mermaid_buf = "a --> b".to_string(); // 缺首行
        let ctx = egui::Context::default();
        app.generate_mermaid_flowchart(&ctx);
        assert!(app.session.scene.items.is_empty(), "解析失败不应生成 item");
        assert_eq!(app.session.undo_stack.undo_len(), 0);
        assert_eq!(app.mermaid_buf, "a --> b", "输入保留供修改");
    }

    #[test]
    fn generate_mermaid_flowchart_decodes_br_to_line_break() {
        let mut app = PReferZApp::new();
        app.mermaid_buf = "flowchart TD\n a[\"上<br/>下\"] --> b".to_string();
        let ctx = egui::Context::default();
        app.generate_mermaid_flowchart(&ctx);

        let texts: Vec<&String> = app
            .session
            .scene
            .items
            .iter()
            .filter_map(|i| match &i.kind {
                ItemKind::Text { content, .. } => Some(content),
                _ => None,
            })
            .collect();
        // 节点 a 两行标签 + 裸引用节点 b 的默认标签 "b"
        assert_eq!(texts.len(), 2);
        assert!(
            texts.iter().any(|c| c.as_str() == "上\n下"),
            "<br/> 应解码为换行，实际 {:?}",
            texts
        );

        // 两行标签的节点形状应高于单行基线高 60
        let node_h = app
            .session
            .scene
            .items
            .iter()
            .find_map(|i| match &i.kind {
                ItemKind::Shape {
                    shape_type: ShapeType::Rectangle,
                    ..
                } => Some(i.bounding_rect().height()),
                _ => None,
            })
            .unwrap();
        assert!(node_h > 60.0, "两行标签节点高应 > 60（实际 {}）", node_h);
    }

    // ───────── 右键菜单命中语义（P0） ─────────

    fn add_rect_at(app: &mut PReferZApp, x: f32, y: f32) -> ItemId {
        let it = Item::new_shape(
            ShapeType::Rectangle,
            (100.0, 60.0),
            x,
            y,
            StrokeStyle::default(),
            None,
        );
        let id = it.id;
        app.session.scene.add_item(it);
        id
    }

    #[test]
    fn right_click_element_selects_it_and_opens_element_menu() {
        let mut app = PReferZApp::new();
        let a = add_rect_at(&mut app, 0.0, 0.0);
        let b = add_rect_at(&mut app, 200.0, 0.0);
        app.session.scene.select(b);
        // A 的中心：画布 (50, 30)；默认视口 800×600、中心 (400,300)、zoom 1。
        let pos = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(50.0, 30.0));
        app.open_context_menu_at(pos);
        assert!(app.context_menu_open);
        assert_eq!(app.context_menu_kind, ContextMenuKind::Element);
        assert!(
            app.session.scene.selection.contains(&a),
            "应选中右键命中的元素"
        );
        assert!(
            !app.session.scene.selection.contains(&b),
            "右键未选中元素应替换原选区"
        );
    }

    #[test]
    fn right_click_empty_opens_canvas_menu_and_keeps_selection() {
        let mut app = PReferZApp::new();
        let a = add_rect_at(&mut app, 0.0, 0.0);
        app.session.scene.select(a);
        let pos = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(-300.0, -200.0));
        app.open_context_menu_at(pos);
        assert_eq!(app.context_menu_kind, ContextMenuKind::Canvas);
        assert!(
            app.session.scene.selection.contains(&a),
            "右键空白不丢选区（对齐 Excalidraw）"
        );
    }

    #[test]
    fn right_click_selected_element_preserves_multi_selection() {
        let mut app = PReferZApp::new();
        let a = add_rect_at(&mut app, 0.0, 0.0);
        let b = add_rect_at(&mut app, 200.0, 0.0);
        app.session.scene.select(a);
        app.session.scene.select(b);
        let pos = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(50.0, 30.0));
        app.open_context_menu_at(pos);
        assert_eq!(app.context_menu_kind, ContextMenuKind::Element);
        assert_eq!(
            app.session.scene.selection.len(),
            2,
            "右键已选中元素保留多选"
        );
    }

    #[test]
    fn paste_at_pointer_uses_internal_clipboard_when_token_unchanged() {
        // CB1：系统剪贴板序号自复制后未变 → 内部缓冲优先，不读系统剪贴板。
        let mut app = PReferZApp::new();
        let id = add_rect_at(&mut app, 0.0, 0.0);
        app.session.scene.select(id);
        app.copy_selected();
        let token = app.clipboard_token_at_copy;
        let ctx = egui::Context::default();
        app.paste_at_pointer_with_token(&ctx, token);
        assert_eq!(
            app.session.scene.items.len(),
            2,
            "序号未变时应粘贴内部缓冲副本"
        );
    }

    #[test]
    fn paste_at_pointer_prefers_system_when_token_changed_and_falls_back_when_empty() {
        use crate::clipboard_token::ClipboardToken;
        let tok = |seq: u64| Some(ClipboardToken { seq, updates: 0 });
        // CB1：令牌变了 → 系统内容优先，粘出新文本便签而不是旧的矩形副本
        let mut app = PReferZApp::new();
        let id = add_rect_at(&mut app, 0.0, 0.0);
        app.session.scene.select(id);
        app.copy_selected();
        app.clipboard_token_at_copy = tok(100);

        let ctx = egui::Context::default();
        app.paste_with_pre_and_token(
            &ctx,
            file_io::PastePre::Text("外部粘贴文本".to_string()),
            tok(101),
        );
        assert_eq!(app.session.scene.items.len(), 2, "只应新增 1 个系统文本项");
        assert!(
            app.session.scene.items.iter().any(
                |it| matches!(&it.kind, ItemKind::Text { content, .. } if content == "外部粘贴文本")
            ),
            "token 变化后应粘贴系统文本而非内部矩形"
        );

        // 序号变了但系统剪贴板无可粘贴内容（空文本）→ 回退内部缓冲，不丢内部复制能力
        let mut app2 = PReferZApp::new();
        let id2 = add_rect_at(&mut app2, 0.0, 0.0);
        app2.session.scene.select(id2);
        app2.copy_selected();
        app2.clipboard_token_at_copy = tok(100);
        app2.paste_with_pre_and_token(&ctx, file_io::PastePre::Text("".to_string()), tok(101));
        assert_eq!(
            app2.session.scene.items.len(),
            2,
            "系统无内容时应回退内部缓冲"
        );
        assert!(matches!(
            app2.session.scene.items.last().map(|it| &it.kind),
            Some(ItemKind::Shape { .. })
        ));
    }

    #[test]
    fn paste_plain_text_creates_undoable_text_item_at_mouse() {
        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        ctx.input_mut(|i| {
            i.events
                .push(egui::Event::PointerMoved(egui::pos2(300.0, 200.0)));
        });
        app.paste_with_pre(
            &ctx,
            file_io::PastePre::Text("第一行\r\n第二行\n".to_string()),
        );
        assert_eq!(app.session.scene.items.len(), 1);
        assert!(
            matches!(&app.session.scene.items[0].kind, ItemKind::Text { content, .. } if content == "第一行\n第二行"),
            "普通文本应转为文本项并统一换行、去掉末尾换行"
        );
        assert!(app.dirty, "粘贴文本必须标脏并可撤销");
        assert!(app.perform_undo());
        assert!(app.session.scene.items.is_empty(), "一次 undo 撤销粘贴文本");
    }

    // ───────── 自动保存（plan #5） ─────────

    #[test]
    fn autosave_path_appends_suffix() {
        let p = Path::new("D:/tmp/foo.prz");
        assert_eq!(
            autosave_path_for(p),
            PathBuf::from("D:/tmp/foo.prz.autosave")
        );
    }

    #[test]
    fn autosave_interval_normalizes_to_nearest_preset() {
        // 旧配置存秒（默认 30）；面板改为固定分钟档位后加载时取最近档位。
        assert_eq!(normalize_autosave_interval(0), 60);
        assert_eq!(normalize_autosave_interval(10), 60);
        assert_eq!(normalize_autosave_interval(30), 60);
        assert_eq!(normalize_autosave_interval(60), 60);
        assert_eq!(normalize_autosave_interval(5 * 60), 60);
        assert_eq!(normalize_autosave_interval(6 * 60), 600);
        assert_eq!(normalize_autosave_interval(25 * 60), 1800);
        assert_eq!(normalize_autosave_interval(50 * 60), 3600);
        assert_eq!(normalize_autosave_interval(100 * 60), 7200);
        assert_eq!(normalize_autosave_interval(999 * 60), 7200);
    }

    /// 回归：多选图片拖入时每次 start_import 都覆盖 import_rx，导致只导入第一张、
    /// pending 计数泄漏、进度条常驻转圈。现在同批共用通道，全部应导入且计数归零。
    #[test]
    fn multi_file_import_completes_all_and_clears_progress() {
        let dir = std::env::temp_dir().join(format!("pz_multi_import_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut paths = Vec::new();
        for i in 0..3u8 {
            let p = dir.join(format!("img{i}.png"));
            let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([i * 50, 10, 20, 255]));
            img.save(&p).unwrap();
            paths.push(p);
        }

        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        // 模拟 ui() 中的批量拖入：同一帧启动多个导入任务
        for p in &paths {
            app.pending_import.push(p.clone());
        }
        while let Some(path) = app.pending_import.pop() {
            app.bg_ops.start_import(&ctx, path, app.lang);
        }
        assert_eq!(app.bg_ops.pending, 3, "三个导入任务都应计入进度");

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.bg_ops.pending > 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
            app.poll_background(&ctx);
        }
        assert_eq!(app.bg_ops.pending, 0, "全部导入完成后进度计数应归零");
        assert!(app.bg_ops.msg.is_none(), "进度文案应清空");
        let pixmap_count = app
            .session
            .scene
            .items
            .iter()
            .filter(|it| matches!(it.kind, ItemKind::Pixmap { .. }))
            .count();
        assert_eq!(pixmap_count, 3, "三张图都应导入场景");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn newer_autosave_detects_fresh_backup_only() {
        let dir = std::env::temp_dir().join(format!("pz_as_detect_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let prz = dir.join("doc.prz");
        let auto = dir.join("doc.prz.autosave");
        std::fs::write(&prz, b"orig").unwrap();
        // 无备份 → None
        assert!(newer_autosave_for(&prz).is_none());
        // 备份比原文件新 → Some
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&auto, b"backup").unwrap();
        assert_eq!(newer_autosave_for(&prz), Some(auto.clone()));
        // 备份不比原文件新（这里把原文件再写一次使其更新）→ None
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&prz, b"orig-newer").unwrap();
        assert!(newer_autosave_for(&prz).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tick_autosave_writes_sidecar_and_keeps_doc_dirty() {
        let dir = std::env::temp_dir().join(format!("pz_as_tick_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let prz = dir.join("doc.prz");
        let auto = dir.join("doc.prz.autosave");

        let mut app = PReferZApp::new();
        // PReferZApp::new() 读真实 ~/.preferz/config.json——用户关闭自动保存时
        // 本测试会假失败，故显式打开（2026-09-28 修复环境耦合）。
        app.autosave_enabled = true;
        app.autosave_interval = 60;
        app.current_file = Some(prz.clone());
        // 变更（重置计时）→ 把计时起点拨回 61s 前，等效「已无操作 61s」
        app.mark_dirty();
        app.autosave_dirty_since =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(61));
        let ctx = egui::Context::default();
        app.tick_autosave(&ctx);

        // 已启动备份任务、计时清零；文档的未保存状态不受影响
        assert!(app.bg_ops.save_rx.is_some(), "应启动后台备份写盘");
        assert!(app.autosave_dirty_since.is_none());
        assert!(app.dirty, "自动保存不清除未保存标记");
        assert_eq!(app.current_file, Some(prz.clone()), "当前文件不变");

        // 等后台写盘完成 → poll 消费结果：静默（无 current_file / dirty 变化）。
        // 用截止时间而非固定轮数（原 100×20ms ≈ 2s 在 CI 慢机上偶发超时，
        // 2026-10-29 的 CI 失败即此）。
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.bg_ops.save_rx.is_some() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
            app.poll_background(&ctx);
        }
        assert!(
            app.bg_ops.save_rx.is_none(),
            "后台备份应在 30s 内完成（线程未回包？）"
        );
        assert!(auto.exists(), ".autosave 应已写盘");
        assert!(app.dirty);
        assert_eq!(app.current_file, Some(prz.clone()));

        // 备份完成后，无新变更不再重复启动（计时起点为 None）
        app.poll_background(&ctx);
        assert!(app.bg_ops.save_rx.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tick_autosave_skips_untitled_and_recent_changes() {
        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        // 未命名文档（从未存盘）：不自动保存
        app.mark_dirty();
        app.tick_autosave(&ctx);
        assert!(app.bg_ops.save_rx.is_none());
        // 刚变更（计时未到）：不触发
        let tmp = std::env::temp_dir().join(format!("pz_as_skip_{}.prz", std::process::id()));
        app.current_file = Some(tmp);
        app.mark_dirty();
        app.tick_autosave(&ctx);
        assert!(app.bg_ops.save_rx.is_none());
    }

    #[test]
    fn autosave_outcome_is_silent_not_manual() {
        // 手动保存 vs 自动保存按路径后缀分流：autosave 路径走静默分支。
        // 直接验证分流谓词（行为级测试见 tick_autosave_writes_sidecar）。
        let p = PathBuf::from("x/y.prz.autosave");
        assert!(p.to_string_lossy().ends_with(AUTOSAVE_SUFFIX));
        let p2 = PathBuf::from("x/y.prz");
        assert!(!p2.to_string_lossy().ends_with(AUTOSAVE_SUFFIX));
    }

    #[test]
    fn manual_save_clears_stale_autosave_sidecar() {
        let dir = std::env::temp_dir().join(format!("pz_as_clean_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let prz = dir.join("doc.prz");
        let auto = dir.join("doc.prz.autosave");
        std::fs::write(&auto, b"stale backup").unwrap();

        let mut app = PReferZApp::new();
        app.current_file = Some(prz.clone());
        app.mark_dirty();
        // 模拟手动保存已在后台完成：向通道塞一条成功的保存结果，poll 消费
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(SaveOutcome {
            path: prz.clone(),
            result: Ok(()),
        })
        .unwrap();
        app.bg_ops.save_rx = Some(rx);
        app.bg_ops.pending += 1;
        let ctx = egui::Context::default();
        app.poll_background(&ctx);

        assert!(!auto.exists(), "手动保存成功后 .autosave 旁车应被清理");
        assert_eq!(app.current_file, Some(prz.clone()));
        assert!(!app.dirty);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn autosave_outcome_race_guard_on_dirty() {
        // 自动保存完成时：文档已保存干净（dirty=false）→ 备份过时，清掉；
        // 文档仍有未保存变更（dirty=true）→ 备份仍有意义，保留。
        let dir = std::env::temp_dir().join(format!("pz_as_race_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let prz = dir.join("doc.prz");
        let auto = dir.join("doc.prz.autosave");
        let ctx = egui::Context::default();

        let send_save = |app: &mut PReferZApp| {
            let (tx, rx) = std::sync::mpsc::channel();
            tx.send(SaveOutcome {
                path: autosave_path_for(&prz),
                result: Ok(()),
            })
            .unwrap();
            app.bg_ops.save_rx = Some(rx);
            app.bg_ops.pending += 1;
        };

        // 场景 1：dirty=false（自动保存期间已被手动保存）→ 清理
        let mut app = PReferZApp::new();
        app.current_file = Some(prz.clone());
        app.dirty = false;
        std::fs::write(&auto, b"outdated backup").unwrap();
        send_save(&mut app);
        app.poll_background(&ctx);
        assert!(!auto.exists(), "文档已保存干净时过时备份应被清理");

        // 场景 2：dirty=true（还有未保存变更）→ 保留
        std::fs::write(&auto, b"fresh backup").unwrap();
        app.dirty = true;
        send_save(&mut app);
        app.poll_background(&ctx);
        assert!(auto.exists(), "文档仍有未保存变更时备份应保留");
        assert!(app.dirty, "自动保存不清除未保存标记");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ───────── 跨进程文档锁（ADR-0009 / T1） ─────────

    /// 先开者持排他写锁；同进程第二句柄（模拟第二个窗口）判 Busy 进只读态；
    /// 先开者新建画布释放锁后，后开者可重新获取升级为可写。
    #[test]
    fn doc_lock_second_window_readonly_and_released_on_new_canvas() {
        let dir = std::env::temp_dir().join(format!("pz_lock_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("board.prz");
        std::fs::write(&doc, b"").unwrap();

        let mut app1 = PReferZApp::new();
        let mut app2 = PReferZApp::new();
        let ctx = egui::Context::default();

        app1.acquire_doc_lock(&doc);
        assert!(app1.holds_write_lock_for(&doc), "先开者应持排他写锁");

        app2.acquire_doc_lock(&doc);
        assert!(!app2.holds_write_lock_for(&doc));
        assert!(
            matches!(app2.doc_lock, DocLockState::ReadOnly { .. }),
            "后开者应进入只读态"
        );

        app1.reset_canvas(&ctx);
        assert!(matches!(app1.doc_lock, DocLockState::NoDocument));
        app2.acquire_doc_lock(&doc);
        assert!(
            app2.holds_write_lock_for(&doc),
            "先开者释放后，后开者重新获取应成功"
        );

        drop(app1);
        drop(app2);
        let _ = std::fs::remove_file(DocLock::lock_path_for(&doc));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 另存为到新路径：写锁切到新文档，旧文档锁随之释放（另一窗口可取得）。
    #[test]
    fn doc_lock_follows_save_as_to_new_path() {
        let dir = std::env::temp_dir().join(format!("pz_lock_saveas_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc_a = dir.join("a.prz");
        let doc_b = dir.join("b.prz");

        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        app.current_file = Some(doc_a.clone());
        app.acquire_doc_lock(&doc_a);
        assert!(app.holds_write_lock_for(&doc_a));

        // 模拟另存为 doc_b 已成功：向通道塞保存结果，poll 消费
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(SaveOutcome {
            path: doc_b.clone(),
            result: Ok(()),
        })
        .unwrap();
        app.bg_ops.save_rx = Some(rx);
        app.bg_ops.pending += 1;
        app.poll_background(&ctx);

        assert_eq!(app.current_file, Some(doc_b.clone()));
        assert!(app.holds_write_lock_for(&doc_b), "另存为后应持新文档写锁");
        assert!(!app.holds_write_lock_for(&doc_a), "旧文档写锁应已释放");
        let reacquired = DocLock::try_acquire_exclusive(&doc_a);
        assert!(
            reacquired.is_ok(),
            "旧文档写锁应已释放可再获: {:?}",
            reacquired.err().map(|e| e.to_string())
        );
        drop(reacquired);

        drop(app);
        let _ = std::fs::remove_file(DocLock::lock_path_for(&doc_a));
        let _ = std::fs::remove_file(DocLock::lock_path_for(&doc_b));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ───────── 只读软态 UI 与 autosave 分流（ADR-0009 / T2） ─────────

    /// 一次性只读提示：同一路径只弹一次；换文档再遇只读会重新弹。
    #[test]
    fn readonly_notice_shown_once_per_path() {
        let dir = std::env::temp_dir().join(format!("pz_ro_notice_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc_a = dir.join("a.prz");
        let doc_b = dir.join("b.prz");

        let mut app1 = PReferZApp::new();
        let mut app2 = PReferZApp::new();

        app1.acquire_doc_lock(&doc_a);
        app2.acquire_doc_lock(&doc_a);
        assert!(app2.is_read_only());
        app2.show_readonly_notice_if_needed(&doc_a);
        assert_eq!(app2.readonly_prompt, ReadOnlyPrompt::Notice);

        // 同路径再次触发（重载 / 重复 finish_load）不重弹
        app2.readonly_prompt = ReadOnlyPrompt::None;
        app2.show_readonly_notice_if_needed(&doc_a);
        assert_eq!(app2.readonly_prompt, ReadOnlyPrompt::None);

        // 换一个被占文档 → 重新提示
        app1.acquire_doc_lock(&doc_b);
        app2.acquire_doc_lock(&doc_b);
        app2.show_readonly_notice_if_needed(&doc_b);
        assert_eq!(app2.readonly_prompt, ReadOnlyPrompt::Notice);

        drop(app1);
        drop(app2);
        let _ = std::fs::remove_file(DocLock::lock_path_for(&doc_a));
        let _ = std::fs::remove_file(DocLock::lock_path_for(&doc_b));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 只读窗口按保存：拦下保存流程（不启动后台保存），弹 SaveBlocked。
    #[test]
    fn readonly_save_is_blocked_with_prompt() {
        let dir = std::env::temp_dir().join(format!("pz_ro_save_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("doc.prz");
        std::fs::write(&doc, b"x").unwrap();

        let mut owner = PReferZApp::new();
        let mut viewer = PReferZApp::new();
        let ctx = egui::Context::default();
        owner.acquire_doc_lock(&doc);
        viewer.acquire_doc_lock(&doc);
        viewer.current_file = Some(doc.clone());

        viewer.save_file(&ctx);
        assert_eq!(viewer.readonly_prompt, ReadOnlyPrompt::SaveBlocked);
        assert!(
            viewer.bg_ops.save_rx.is_none(),
            "只读态保存应被拦截，不启动后台保存"
        );

        drop(owner);
        drop(viewer);
        let _ = std::fs::remove_file(DocLock::lock_path_for(&doc));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ───────── 保存前磁盘签名兜底校验（ADR-0009 / T6） ─────────

    /// 打开后磁盘被外部改写 → `save_file` 弹 SaveConflict 且不启动保存；
    /// 覆盖路径保存成功后基线推进到新签名，后续保存不再误报。
    #[test]
    fn save_conflict_prompt_on_external_disk_change_and_overwrite() {
        let dir = std::env::temp_dir().join(format!("pz_t6_conflict_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("doc.prz");
        {
            let mut prz = PrzFile::create(&doc).unwrap();
            prz.save_scene(
                &Scene::new(),
                &HashMap::new(),
                ViewportMeta {
                    pan_x: 0.0,
                    pan_y: 0.0,
                    zoom: 1.0,
                },
            )
            .unwrap();
        }

        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        app.acquire_doc_lock(&doc);
        app.current_file = Some(doc.clone());
        app.doc_disk_sig = DiskSig::of(&doc);
        app.dirty = true;
        assert!(
            !app.disk_changed_since_open(&doc),
            "刚打开未改动时不应报磁盘变化"
        );

        // 模拟外部修改：绕过本窗口直接重写文件（git checkout / 云同步等）
        {
            let mut prz = PrzFile::open(&doc).unwrap();
            prz.save_scene(
                &Scene::new(),
                &HashMap::new(),
                ViewportMeta {
                    pan_x: 42.0,
                    pan_y: 0.0,
                    zoom: 1.0,
                },
            )
            .unwrap();
        }
        assert_ne!(DiskSig::of(&doc), app.doc_disk_sig);

        app.save_file(&ctx);
        assert_eq!(app.readonly_prompt, ReadOnlyPrompt::SaveConflict);
        assert!(
            app.bg_ops.save_rx.is_none(),
            "外部修改命中兜底校验时不应直接启动保存"
        );

        // 选择「覆盖保存」：绕过校验启动真实后台保存，等待完成
        app.readonly_prompt = ReadOnlyPrompt::None;
        app.start_save(&ctx, doc.clone());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.dirty && std::time::Instant::now() < deadline {
            app.poll_background(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!app.dirty, "覆盖保存应成功落盘");
        assert_eq!(
            app.doc_disk_sig,
            DiskSig::of(&doc),
            "保存成功后磁盘签名基线应推进"
        );

        // 基线已推进：再次保存不再弹冲突
        app.dirty = true;
        app.save_file(&ctx);
        assert_eq!(app.readonly_prompt, ReadOnlyPrompt::None);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.dirty && std::time::Instant::now() < deadline {
            app.poll_background(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!app.dirty);

        // 基线缺失（未知）时不拦截
        app.doc_disk_sig = None;
        assert!(!app.disk_changed_since_open(&doc));

        drop(app);
        let _ = std::fs::remove_file(DocLock::lock_path_for(&doc));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 对方释放锁后「重新检测」就地升级可写；未 dirty 时不触发门控。
    #[test]
    fn recheck_upgrades_when_lock_released() {
        let dir = std::env::temp_dir().join(format!("pz_ro_recheck_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("doc.prz");
        std::fs::write(&doc, b"v1").unwrap();

        let mut owner = PReferZApp::new();
        let mut viewer = PReferZApp::new();
        let ctx = egui::Context::default();
        owner.acquire_doc_lock(&doc);
        viewer.acquire_doc_lock(&doc);
        viewer.current_file = Some(doc.clone());
        viewer.doc_disk_sig = DiskSig::of(&doc);
        assert!(viewer.is_read_only());

        // 尚未释放：重新检测保持只读并提示仍被占用
        viewer.recheck_doc_lock(&ctx);
        assert!(viewer.is_read_only());
        assert_eq!(viewer.readonly_prompt, ReadOnlyPrompt::None);

        // 对方退出释放写锁 → 重新检测升级可写
        drop(owner);
        viewer.recheck_doc_lock(&ctx);
        assert!(
            viewer.holds_write_lock_for(&doc),
            "对方释放后重新检测应升级为可写"
        );
        assert_eq!(viewer.readonly_prompt, ReadOnlyPrompt::None);
        assert!(viewer.readonly_notice_seen.is_none());

        drop(viewer);
        let _ = std::fs::remove_file(DocLock::lock_path_for(&doc));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 只读期间磁盘已变且本地 dirty：重新检测拿到锁也要退回只读并弹升级门控。
    #[test]
    fn recheck_gates_when_dirty_and_disk_changed() {
        let dir = std::env::temp_dir().join(format!("pz_ro_conflict_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("doc.prz");
        std::fs::write(&doc, b"v1").unwrap();

        let mut owner = PReferZApp::new();
        let mut viewer = PReferZApp::new();
        let ctx = egui::Context::default();
        owner.acquire_doc_lock(&doc);
        viewer.acquire_doc_lock(&doc);
        viewer.current_file = Some(doc.clone());
        viewer.doc_disk_sig = DiskSig::of(&doc);
        viewer.dirty = true;

        // 对方窗口在只读期间保存（磁盘内容变化）+ 退出释放锁
        std::fs::write(&doc, b"v2 saved by owner").unwrap();
        assert_ne!(DiskSig::of(&doc), viewer.doc_disk_sig);
        drop(owner);

        viewer.recheck_doc_lock(&ctx);
        assert!(
            viewer.is_read_only(),
            "升级门控未解除前应退回只读（不允许以可写态覆盖对方写入）"
        );
        assert!(!viewer.holds_write_lock_for(&doc));
        assert_eq!(viewer.readonly_prompt, ReadOnlyPrompt::UpgradeConflict);
        // 门控期间未持有写锁：别的窗口/句柄仍可取得
        let probe = DocLock::try_acquire_exclusive(&doc);
        assert!(probe.is_ok(), "门控退回只读后不应仍占着写锁");
        drop(probe);

        drop(viewer);
        let _ = std::fs::remove_file(DocLock::lock_path_for(&doc));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// autosave 路径辅助：只读草稿路径与规范 `.autosave` 互不混淆；
    /// `newer_autosave_for` 不认 `.ro-autosave-<pid>` 草稿。
    #[test]
    fn autosave_path_helpers_distinguish_readonly_draft() {
        let p = Path::new("D:/tmp/foo.prz");
        assert!(!is_autosave_like_path(p));
        assert!(is_autosave_like_path(&autosave_path_for(p)));
        let ro = readonly_autosave_path_for(p);
        assert!(is_autosave_like_path(&ro));
        assert_ne!(ro, autosave_path_for(p));
        assert!(ro
            .to_string_lossy()
            .ends_with(&format!(".ro-autosave-{}", std::process::id())));
        // 尾部不是纯数字（异常文件名）不算草稿
        assert!(!is_autosave_like_path(Path::new(
            "D:/tmp/foo.prz.ro-autosave-x"
        )));

        let dir = std::env::temp_dir().join(format!("pz_ro_newsave_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("doc.prz");
        std::fs::write(&doc, b"doc").unwrap();
        std::fs::write(readonly_autosave_path_for(&doc), b"draft").unwrap();
        assert!(
            newer_autosave_for(&doc).is_none(),
            "只读草稿不应触发恢复提示"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 只读窗口的本地草稿自动保存写 `.ro-autosave-<pid>`（不写规范
    /// `.autosave`），保存结果按备份路径静默处理：不改 current_file/dirty。
    #[test]
    fn readonly_autosave_writes_pid_sidecar_silently() {
        let dir = std::env::temp_dir().join(format!("pz_ro_autosave_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("doc.prz");
        std::fs::write(&doc, b"placeholder").unwrap();
        let canonical = autosave_path_for(&doc);
        let ro_draft = readonly_autosave_path_for(&doc);

        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        app.autosave_enabled = true;
        app.autosave_interval = 60;
        app.current_file = Some(doc.clone());
        app.doc_lock = DocLockState::ReadOnly { holder: None };
        app.mark_dirty();
        app.autosave_dirty_since =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(61));
        app.tick_autosave(&ctx);
        assert!(app.bg_ops.save_rx.is_some(), "只读窗口 dirty 也应备份草稿");

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.bg_ops.save_rx.is_some() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
            app.poll_background(&ctx);
        }
        assert!(
            app.bg_ops.save_rx.is_none(),
            "后台备份应在 30s 内完成（线程未回包？）"
        );
        assert!(ro_draft.exists(), "只读草稿应写到 .ro-autosave-<pid>");
        assert!(!canonical.exists(), "只读窗口不得写规范 .autosave");
        assert_eq!(app.current_file, Some(doc.clone()), "草稿保存不改当前文件");
        assert!(app.dirty, "草稿保存不清除未保存标记");

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ───────── 跟随同步（ADR-0009 / T3） ─────────

    /// 写一份最小 `.prz`（测试辅助）：给定 items 存到 path。
    fn write_prz_scene(path: &Path, items: Vec<Item>) {
        let mut scene = Scene::new();
        for item in items {
            scene.add_item(item);
        }
        let mut prz = PrzFile::create(path).expect("create prz");
        prz.save_scene(&scene, &HashMap::new(), ViewportMeta::default())
            .expect("save scene");
    }

    /// 带指定 id 的文本 item（测试辅助：跨两版场景保持同一 UUID）。
    fn text_item_with_id(id: ItemId, content: &str, x: f32) -> Item {
        let mut item = Item::new_text(content.to_string(), x, 20.0, 20.0, [30, 30, 30, 30]);
        item.id = id;
        item
    }

    /// 干净只读窗口：磁盘变化经防抖后自动重载——保留视口与仍在的选中项、
    /// 清 undo 栈、保持只读锁定态；交互忙（mermaid 打开）时延后触发。
    #[test]
    fn doc_sync_auto_reloads_clean_window_preserving_view_selection() {
        let dir = std::env::temp_dir().join(format!("pz_sync_reload_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("doc.prz");

        let keep_id = ItemId::new_v4();
        let drop_id = ItemId::new_v4();
        write_prz_scene(
            &doc,
            vec![
                text_item_with_id(keep_id, "v1", 10.0),
                text_item_with_id(drop_id, "gone", 200.0),
            ],
        );

        let mut app = PReferZApp::new();
        let mut old_scene = Scene::new();
        old_scene.add_item(text_item_with_id(keep_id, "v1", 10.0));
        old_scene.add_item(text_item_with_id(drop_id, "gone", 200.0));
        app.session.scene = old_scene;
        app.session.scene.select(keep_id);
        app.session.scene.select(drop_id);
        app.session.viewport.pan = CanvasVector::new(123.0, -45.0);
        app.session.viewport.zoom = 1.75;
        app.current_file = Some(doc.clone());
        app.doc_lock = DocLockState::ReadOnly { holder: None };
        app.doc_disk_sig = DiskSig::of(&doc);
        // 留一条 undo 历史，验证重载清栈
        app.session.push(Box::new(AddItem::new(Item::new_text(
            "temp".to_string(),
            0.0,
            0.0,
            20.0,
            [0, 0, 0, 255],
        ))));
        assert!(app.session.undo_stack.undo_len() > 0);

        // 写作窗口保存新版本：keep 内容更新、drop 已删除
        write_prz_scene(&doc, vec![text_item_with_id(keep_id, "v2-updated", 10.0)]);

        let ctx = egui::Context::default();
        // 首次轮询：只记候选，不动作
        app.tick_doc_sync(&ctx);
        assert!(app.doc_sync.candidate.is_some());
        assert!(app.bg_ops.sync_load_rx.is_none());

        // 候选稳定但交互忙（mermaid 弹窗打开）：延后触发
        std::thread::sleep(std::time::Duration::from_millis(260));
        app.doc_sync.last_poll =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        app.mermaid_open = true;
        app.tick_doc_sync(&ctx);
        assert!(app.bg_ops.sync_load_rx.is_none(), "交互进行中不应自动重载");
        assert!(
            app.session.scene.get_item(&drop_id).is_some(),
            "场景尚未替换"
        );

        // 空闲后下一轮触发后台重载
        app.mermaid_open = false;
        app.doc_sync.last_poll =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        app.tick_doc_sync(&ctx);
        assert!(app.bg_ops.sync_load_rx.is_some(), "稳定后应启动后台重载");

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.bg_ops.sync_load_rx.is_some() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
            app.poll_background(&ctx);
        }
        assert!(app.bg_ops.sync_load_rx.is_none(), "跟随重载应在 30s 内回包");

        // 场景已替换为最新磁盘内容
        assert!(
            app.session.scene.get_item(&drop_id).is_none(),
            "旧 item 应移除"
        );
        match &app
            .session
            .scene
            .get_item(&keep_id)
            .expect("keep 应仍在")
            .kind
        {
            ItemKind::Text { content, .. } => assert_eq!(content, "v2-updated"),
            other => panic!("期望 Text，实际 {other:?}"),
        }
        // 视口保留、选中按 UUID 过滤保留
        assert_eq!(app.session.viewport.zoom, 1.75);
        assert_eq!(app.session.viewport.pan, CanvasVector::new(123.0, -45.0));
        assert!(app.session.scene.selection.contains(&keep_id));
        assert!(!app.session.scene.selection.contains(&drop_id));
        // undo 栈清空、dirty 保持 false、锁定态仍为只读（不自动升级可写）
        assert_eq!(app.session.undo_stack.undo_len(), 0);
        assert!(!app.dirty);
        assert!(app.is_read_only(), "跟随重载不应自动升级为可写");
        assert_eq!(app.doc_disk_sig, DiskSig::of(&doc));
        assert!(app.doc_sync.candidate.is_none());

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 防抖：候选未稳定（<250ms）不动作；稳定后加载失败不破坏画面/不弹错误，
    /// 只记退避等下一轮重试。
    #[test]
    fn doc_sync_debounces_and_backs_off_on_load_failure() {
        let dir = std::env::temp_dir().join(format!("pz_sync_debounce_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("doc.prz");
        std::fs::write(&doc, b"v1").unwrap();

        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        app.current_file = Some(doc.clone());
        app.doc_lock = DocLockState::ReadOnly { holder: None };
        app.doc_disk_sig = DiskSig::of(&doc);

        // 磁盘变化（写入无效 .prz：加载会失败，用来验证失败分支）
        std::fs::write(&doc, b"v2-not-a-valid-prz").unwrap();

        app.tick_doc_sync(&ctx);
        assert!(app.doc_sync.candidate.is_some());
        // 同一候选但间隔不足 250ms：不触发
        app.doc_sync.last_poll =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        app.tick_doc_sync(&ctx);
        assert!(
            app.bg_ops.sync_load_rx.is_none(),
            "候选未稳定（<250ms）不应触发重载"
        );

        // 稳定后触发；加载失败：不破坏场景、不弹 flash、记退避
        std::thread::sleep(std::time::Duration::from_millis(260));
        app.doc_sync.last_poll =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        app.tick_doc_sync(&ctx);
        assert!(app.bg_ops.sync_load_rx.is_some());

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.bg_ops.sync_load_rx.is_some() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
            app.poll_background(&ctx);
        }
        assert!(app.bg_ops.sync_load_rx.is_none());
        assert!(app.session.scene.items.is_empty(), "失败不应破坏当前画面");
        assert!(app.flash_status.is_none(), "跟随重载失败不应弹打开失败提示");
        assert!(app.doc_sync.backoff_until.is_some(), "失败应记退避");
        assert!(app.is_read_only());

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 只读窗口有本地改动：磁盘变化不自动重载，弹 SyncDirty 三选一；
    /// 选「稍后」后同签名不再提示，磁盘再次变化才重新弹。
    #[test]
    fn doc_sync_dirty_prompts_and_later_snoozes_until_next_change() {
        let dir = std::env::temp_dir().join(format!("pz_sync_dirty_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("doc.prz");
        std::fs::write(&doc, b"v1").unwrap();

        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        app.current_file = Some(doc.clone());
        app.doc_lock = DocLockState::ReadOnly { holder: None };
        app.doc_disk_sig = DiskSig::of(&doc);
        app.dirty = true;

        std::fs::write(&doc, b"v2-from-writer").unwrap();
        app.tick_doc_sync(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(260));
        app.doc_sync.last_poll =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        app.tick_doc_sync(&ctx);
        assert_eq!(app.readonly_prompt, ReadOnlyPrompt::SyncDirty);
        assert!(app.bg_ops.sync_load_rx.is_none(), "dirty 窗口不应自动重载");

        // 选「稍后」：记住当前磁盘签名，同一签名不再弹
        app.readonly_prompt = ReadOnlyPrompt::None;
        app.snooze_doc_sync();
        assert_eq!(app.doc_sync.snoozed, Some(DiskSig::of(&doc).unwrap()));
        app.doc_sync.last_poll =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        app.tick_doc_sync(&ctx);
        assert_eq!(app.readonly_prompt, ReadOnlyPrompt::None);
        assert!(app.bg_ops.sync_load_rx.is_none());

        // 磁盘再次变化（新签名）→ 重新提示
        std::fs::write(&doc, b"v3-from-writer-new").unwrap();
        app.doc_sync.last_poll =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        app.tick_doc_sync(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(260));
        app.doc_sync.last_poll =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        app.tick_doc_sync(&ctx);
        assert_eq!(app.readonly_prompt, ReadOnlyPrompt::SyncDirty);

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ───────── 验收反馈批次（#4-1 / #7-2） ─────────

    /// 模拟"端点拖拽预览后释放"：直接摆好场景终态 + DragState，走 end_drag。
    fn finish_endpoint_drag(
        app: &mut PReferZApp,
        item_id: ItemId,
        endpoint: usize,
        start_points: Vec<(f32, f32)>,
    ) {
        let base_pos = start_points[endpoint];
        app.drag = DragState::LineEndpoint {
            item_id,
            endpoint,
            start_canvas: CanvasPoint::new(0.0, 0.0),
            start_points,
            base_pos,
            alt_extend: false,
            start_axis: None,
        };
        app.end_drag();
    }

    #[test]
    fn dragging_merged_endpoint_away_reopens_closed_shape() {
        // 验收反馈 #4-1：自动闭合产物（首尾重合 + closed）把其中一个端点拖开
        // （> 屏幕 8px）→ 释放时自动恢复开放，一条 undo 可还原重合 + closed。
        let start = vec![(0.0, 0.0), (50.0, 0.0), (0.0, 50.0), (0.0, 0.0)];
        let (mut app, id) = app_with_polyline(start.clone(), true);
        if let Some(it) = app.session.scene.get_item_mut(&id) {
            if let ItemKind::Shape { points, .. } = &mut it.kind {
                points[3] = (30.0, 20.0); // 预览已拖开
            }
        }
        finish_endpoint_drag(&mut app, id, 3, start);
        match &app.session.scene.get_item(&id).unwrap().kind {
            ItemKind::Shape { closed, points, .. } => {
                assert!(!*closed, "拖开合并点应自动恢复开放");
                assert_eq!(points[3], (30.0, 20.0));
            }
            _ => unreachable!(),
        }
        assert_eq!(app.session.undo_stack.undo_len(), 1);
        assert!(app.perform_undo());
        match &app.session.scene.get_item(&id).unwrap().kind {
            ItemKind::Shape { closed, points, .. } => {
                assert!(*closed, "undo 应还原闭合态");
                assert_eq!(points[3], (0.0, 0.0), "undo 应还原合并位置");
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn dragging_vertex_of_unmerged_closed_shape_stays_closed() {
        // 非重合的普通闭合多边形（侧栏手动闭合）拖顶点**不得**被自动开放。
        let start = vec![(0.0, 0.0), (50.0, 0.0), (25.0, 40.0)];
        let (mut app, id) = app_with_polyline(start.clone(), true);
        if let Some(it) = app.session.scene.get_item_mut(&id) {
            if let ItemKind::Shape { points, .. } = &mut it.kind {
                points[0] = (60.0, 10.0);
            }
        }
        finish_endpoint_drag(&mut app, id, 0, start);
        assert!(
            matches!(
                &app.session.scene.get_item(&id).unwrap().kind,
                ItemKind::Shape { closed: true, .. }
            ),
            "首尾不重合的闭合形状拖顶点保持闭合"
        );
    }

    #[test]
    fn add_connected_shape_forks_around_existing_neighbor() {
        // 落位修（对齐 Excalidraw placeCluster）：A→B 已连，选中 A 再按 Ctrl+→ ——
        // 新节点 C 主轴恒相对 A（与 B 同列 x=230），交叉轴在带内滑到最近空位、错到
        // B 的**下方**成上下分叉，不再外推到 B 远边、也不与 B 或其后续节点重叠；
        // 箭头仍是 A→C。
        let (mut app, a_id) = app_with_rect((10.0, 10.0), (120.0, 80.0));
        app.add_connected_shape(FlowDir::Right); // A→B，选区在 B
        let b_id = *app.session.scene.selection.iter().next().unwrap();
        app.session.scene.deselect_all();
        app.session.scene.select(a_id);
        app.add_connected_shape(FlowDir::Right);

        assert_eq!(app.session.scene.items.len(), 5, "3 节点 + 2 箭头");
        let c = app
            .session
            .scene
            .items
            .iter()
            .find(|i| {
                i.id != a_id
                    && i.id != b_id
                    && matches!(
                        i.kind,
                        ItemKind::Shape {
                            shape_type: ShapeType::Rectangle,
                            ..
                        }
                    )
            })
            .expect("第三个节点");
        // B 位于 (230,10)、占据 y 10..90；A 右列带内交叉轴理想位 10 被占 →
        // 平票取正方向滑到 B 下方，C = (230, 190)（与 B 同 x，上下分叉）。
        assert_eq!((c.transform.pos.x, c.transform.pos.y), (230.0, 190.0));
        // 第二条箭头：A→C
        let arrow = app
            .session
            .scene
            .items
            .iter()
            .filter(|i| {
                matches!(
                    i.kind,
                    ItemKind::Shape {
                        shape_type: ShapeType::Elbow,
                        ..
                    }
                )
            })
            .max_by_key(|i| i.z)
            .expect("第二条箭头");
        match &arrow.kind {
            ItemKind::Shape {
                start_binding,
                end_binding,
                ..
            } => {
                assert_eq!(start_binding.as_ref().map(|b| b.target), Some(a_id));
                assert_eq!(end_binding.as_ref().map(|b| b.target), Some(c.id));
            }
            _ => unreachable!(),
        }
    }

    /// flash 提示必须跟随界面语言。这批文案曾直接写死中文（`已删除 3 项`…），
    /// 切到 EN 界面后弹出的仍是中文。这里跑一遍常用动作，断言 EN 下提示里无 CJK。
    #[test]
    fn flash_messages_follow_selected_language() {
        fn has_cjk(s: &str) -> bool {
            s.chars()
                .any(|c| matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}'))
        }

        let mut app = PReferZApp::new();
        app.lang = Lang::En;
        let a = Item::new_shape(
            ShapeType::Rectangle,
            (40.0, 40.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let b = Item::new_shape(
            ShapeType::Rectangle,
            (40.0, 40.0),
            120.0,
            60.0,
            StrokeStyle::default(),
            None,
        );
        let (a_id, b_id) = (a.id, b.id);
        app.session.scene.add_item(a);
        app.session.scene.add_item(b);

        // 取出本步产生的 flash，断言已按英文出文案
        let expect_ascii_flash = |app: &mut PReferZApp, what: &str| {
            let msg = app
                .flash_status
                .take()
                .map(|(m, _)| m)
                .unwrap_or_else(|| panic!("{what} 应给出 flash 提示"));
            assert!(!msg.is_empty(), "{what} 的提示不应为空");
            assert!(!has_cjk(&msg), "EN 界面下 {what} 的提示未翻译: {msg}");
        };

        app.session.scene.deselect_all();
        app.session.scene.select(a_id);
        app.session.scene.select(b_id);
        app.align_selected(AlignMode::Left);
        expect_ascii_flash(&mut app, "对齐");
        app.arrange_selected(ArrangeMode::Grid);
        expect_ascii_flash(&mut app, "排列");

        app.session.scene.deselect_all();
        app.session.scene.select(b_id);
        app.delete_selected();
        expect_ascii_flash(&mut app, "删除");

        app.finish_create_frame(CanvasPoint::new(0.0, 0.0), CanvasPoint::new(200.0, 200.0));
        expect_ascii_flash(&mut app, "创建画框");
    }

    /// 跨类型公共属性编辑（属性级交集）的 undo 合成：形状 + 墨迹的混合快照在
    /// prop_cmd 的 Stroke 分支按类型分流（SetStrokeStyle + SetFreedrawStyle），
    /// 打包成一条 MultiCommand，undo 一次回到改色前。
    #[test]
    fn prop_cmd_merges_freedraw_snapshot_for_common_color() {
        let mut scene = Scene::new();
        let shape = Item::new_shape(
            ShapeType::Rectangle,
            (40.0, 40.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let ink = Item::new_freedraw(
            &[(0.0, 0.0), (10.0, 10.0)],
            &[1.0, 1.0],
            2.0,
            [0, 0, 0, 255],
        );
        let (shape_id, ink_id) = (shape.id, ink.id);
        scene.add_item(shape);
        scene.add_item(ink);

        let old_stroke = StrokeStyle::default();
        let old_ink = FreedrawStyle {
            color: [0, 0, 0, 255],
            stroke_width: 2.0,
        };

        // 预览：直接改色（apply_common_color 的预览阶段等价操作）
        if let Some(item) = scene.get_item_mut(&shape_id) {
            if let ItemKind::Shape { stroke, .. } = &mut item.kind {
                stroke.color = [255, 0, 0, 255];
            }
        }
        if let Some(item) = scene.get_item_mut(&ink_id) {
            if let ItemKind::Freedraw { color, .. } = &mut item.kind {
                *color = [255, 0, 0, 255];
            }
        }

        let pending = PropEdit {
            kind: PropKind::Stroke,
            items: vec![
                (shape_id, PropValue::Stroke(old_stroke)),
                (ink_id, PropValue::Freedraw(old_ink)),
            ],
        };
        let Some(mut cmd) = prop_cmd(pending, &scene) else {
            panic!("混合快照应合成一条命令");
        };
        assert!(cmd.skip_first_redo(), "预览已改状态，首次 redo 应跳过");
        cmd.undo(&mut scene);
        // 两种类型一起回到改色前
        match &scene.get_item(&shape_id).unwrap().kind {
            ItemKind::Shape { stroke, .. } => assert_eq!(stroke.color, old_stroke.color),
            _ => unreachable!(),
        }
        match &scene.get_item(&ink_id).unwrap().kind {
            ItemKind::Freedraw {
                color,
                stroke_width,
                ..
            } => {
                assert_eq!(*color, old_ink.color);
                assert_eq!(*stroke_width, old_ink.stroke_width);
            }
            _ => unreachable!(),
        }
    }

    /// 属性栏比例下拉的「跟随全局」项（原「跟随全局比例」勾选框并进下拉而来）：
    /// 选它 = 状态翻回跟随 + 按全局比例立即重算尺寸，整步只用一条 undo。
    #[test]
    fn set_frames_follow_global_switches_state_and_geometry_in_one_undo() {
        let mut app = PReferZApp::new();
        app.frame_ratio = Some((16, 9));
        // 400×400 正方形画框（`new_frame` 默认跟随全局）
        app.finish_create_frame(CanvasPoint::new(0.0, 0.0), CanvasPoint::new(400.0, 400.0));
        let id = app.session.scene.items[0].id;
        let size = |app: &PReferZApp| match &app.session.scene.get_item(&id).unwrap().kind {
            ItemKind::Frame { base_size, .. } => *base_size,
            _ => panic!("选中项应为画框"),
        };
        let follows = |app: &PReferZApp| {
            app.session
                .scene
                .get_item(&id)
                .unwrap()
                .frame_follows_global_ratio()
        };
        assert!(follows(&app));

        // 套用具体比例 / 纸张 = 覆盖全局 → 解除跟随，且不动既有几何
        let square = size(&app);
        app.set_frames_follow_global(&[id], false);
        assert!(!follows(&app));
        assert_eq!(size(&app), square, "解除跟随不该动几何");

        // 重新选「跟随全局」→ 按 16:9 重算（保持有效长边 400、中心锚定）
        let cmds = app.session.undo_stack.undo_len();
        app.set_frames_follow_global(&[id], true);
        assert!(follows(&app));
        assert_eq!(size(&app), (400.0, 225.0), "16:9 应压短边");
        assert_eq!(
            app.session.undo_stack.undo_len(),
            cmds + 1,
            "状态 + 尺寸合并成一条"
        );

        // 已跟随时再选同项：幂等，不产生空命令
        app.set_frames_follow_global(&[id], true);
        assert_eq!(app.session.undo_stack.undo_len(), cmds + 1);

        // 一条 undo 同时回滚状态与尺寸
        assert!(app.perform_undo());
        assert!(!follows(&app));
        assert_eq!(size(&app), square);
    }

    // ───────── 缩放光标方向（按屏幕对角线，而非局部角点标签） ─────────

    #[test]
    fn resize_cursor_follows_screen_diagonal_and_rotation() {
        let (mut app, id) = app_with_rect((10.0, 10.0), (120.0, 80.0));
        test_viewport(&mut app);
        let viewport = app.session.viewport.clone();
        let item = app.session.scene.get_item(&id).unwrap().clone();
        use egui::CursorIcon::{ResizeNorthEast, ResizeNorthWest};

        // 轴对齐：左上/右下 → ↖↘（ResizeNorthWest），右上/左下 → ↗↙（ResizeNorthEast）
        assert_eq!(
            resize_handle_cursor(&item, Handle::ResizeTopLeft, &viewport),
            ResizeNorthWest
        );
        assert_eq!(
            resize_handle_cursor(&item, Handle::ResizeBottomRight, &viewport),
            ResizeNorthWest
        );
        assert_eq!(
            resize_handle_cursor(&item, Handle::ResizeTopRight, &viewport),
            ResizeNorthEast
        );
        assert_eq!(
            resize_handle_cursor(&item, Handle::ResizeBottomLeft, &viewport),
            ResizeNorthEast
        );

        // 旋转 90°：局部 TopLeft 跑到屏幕右上 → 光标跟着视觉方位换成 ↗↙
        let mut rotated = item.clone();
        rotated.transform.rotation = std::f32::consts::FRAC_PI_2;
        assert_eq!(
            resize_handle_cursor(&rotated, Handle::ResizeTopLeft, &viewport),
            ResizeNorthEast
        );
        assert_eq!(
            resize_handle_cursor(&rotated, Handle::ResizeTopRight, &viewport),
            ResizeNorthWest
        );
    }

    #[test]
    fn crop_corner_cursor_matches_screen_diagonal() {
        let mut app = PReferZApp::new();
        let item = Item::new_pixmap(1, None, (200, 100), 10.0, 20.0, 1.0, 1.0);
        let id = item.id;
        app.session.scene.add_item(item);
        app.session.scene.select(id);
        test_viewport(&mut app);
        app.enter_crop_mode();
        assert!(app.crop_mode.is_some());

        let cursor_at = |app: &PReferZApp, which: usize| {
            let crop = app.crop_mode.as_ref().unwrap();
            let item = app.session.scene.get_item(&crop.item_id).unwrap();
            let quad = item.crop_corners(crop.rect).unwrap();
            let pos = app.session.viewport.canvas_to_pos2(quad[which]);
            app.crop_hover_cursor(pos)
        };
        use egui::CursorIcon::{ResizeNorthEast, ResizeNorthWest};
        // 角点顺序 TL → TR → BR → BL
        assert_eq!(cursor_at(&app, 0), Some(ResizeNorthWest));
        assert_eq!(cursor_at(&app, 1), Some(ResizeNorthEast));
        assert_eq!(cursor_at(&app, 2), Some(ResizeNorthWest));
        assert_eq!(cursor_at(&app, 3), Some(ResizeNorthEast));

        // 非手柄位置不返回缩放光标
        assert_eq!(app.crop_hover_cursor(egui::pos2(400.0, 300.0)), None);

        // 旋转 90°：裁剪框随图旋转，光标按屏幕视觉对角线选
        app.session
            .scene
            .get_item_mut(&id)
            .unwrap()
            .transform
            .rotation = std::f32::consts::FRAC_PI_2;
        assert_eq!(cursor_at(&app, 0), Some(ResizeNorthEast));
        assert_eq!(cursor_at(&app, 1), Some(ResizeNorthWest));
    }
}

#[cfg(test)]
mod image_perf_tests {
    use super::*;

    #[test]
    fn grayscale_preview_rgba_matches_preview_dims_and_bt601() {
        // 8×4 纯红 + 右侧半幅纯蓝：灰度先在预览尺寸算，尺寸与 preview_dims / downsample_rgba 完全一致
        let (w, h) = (8u32, 4u32);
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                if x < 4 {
                    rgba.extend_from_slice(&[255, 0, 0, 255]);
                } else {
                    rgba.extend_from_slice(&[0, 0, 255, 255]);
                }
                let _ = y;
            }
        }
        let (nw, nh, out) = grayscale_preview_rgba(&rgba, w, h, 4);
        assert_eq!((nw, nh), preview_dims(w, h, 4));
        assert_eq!((nw, nh), (4, 2));
        assert_eq!(out.len(), (nw * nh * 4) as usize);
        // 左半：纯红 lum = 0.299*255 = 76.245 → 76；右半：纯蓝 lum = 0.114*255 = 29.07 → 29
        assert_eq!(&out[0..4], &[76, 76, 76, 255]);
        let last_row_right = ((nh as usize - 1) * nw as usize + nw as usize - 1) * 4;
        assert_eq!(&out[last_row_right..last_row_right + 4], &[29, 29, 29, 255]);
        // 小图不放大：2×2 保持 2×2
        let small = [10u8, 20, 30, 255].repeat(4);
        let (sw, sh, _) = grayscale_preview_rgba(&small, 2, 2, 2048);
        assert_eq!((sw, sh), (2, 2));
    }

    #[test]
    fn downsample_rgba_uniform_keeps_color_and_shrinks() {
        // 4x2 全同一色 → 2x1 仍同色
        let w = 4u32;
        let h = 2u32;
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            rgba.extend_from_slice(&[10, 20, 30, 200]);
        }
        let (nw, nh, out) = downsample_rgba(&rgba, w, h, 2);
        assert_eq!((nw, nh), (2, 1));
        assert_eq!(out.len(), 8);
        for px in out.as_chunks::<4>().0 {
            assert_eq!(px, &[10, 20, 30, 200]);
        }
    }

    #[test]
    fn downsample_rgba_averages_distinct_pixels() {
        // 2x1: 黑 + 白 → 1x1 灰
        let rgba = vec![0, 0, 0, 255, 255, 255, 255, 255];
        let (nw, nh, out) = downsample_rgba(&rgba, 2, 1, 1);
        assert_eq!((nw, nh), (1, 1));
        assert_eq!(out, vec![127, 127, 127, 255]);
    }

    #[test]
    fn pure_view_resets_overlays_and_zoom_focus_and_fullscreen_fallback() {
        let mut app = Box::new(PReferZApp::new());
        app.context_menu_open = true;
        app.settings_open = true;
        app.zoom_hud_focused = true;

        app.set_pure_view(true);
        assert!(app.pure_view);
        assert!(!app.context_menu_open);
        assert!(!app.settings_open);
        assert!(
            !app.zoom_hud_focused,
            "进入纯净视图必须清 zoom_hud_focused 防快捷键死锁"
        );
        assert!(app.pure_view_entered_at.is_some());
        // 模拟纯净视图下某帧意外置真，跳过 render_hud 分支显式复位语义：
        app.zoom_hud_focused = true;
        if app.pure_view {
            app.zoom_hud_focused = false;
        }
        assert!(!app.zoom_hud_focused);

        app.set_pure_view(false);
        assert!(!app.pure_view);
        assert!(app.pure_view_entered_at.is_none());

        // 模拟 viewport().fullscreen 为 None 时回退本地状态翻转
        app.fullscreen_local = false;
        let ctx = egui::Context::default();
        ctx.begin_pass(egui::RawInput::default());
        app.toggle_fullscreen(&ctx);
        let mut out = ctx.end_pass();
        assert!(app.fullscreen_local);
        let has_fs_cmd = out.viewport_output.values().any(|vo| {
            vo.commands
                .iter()
                .any(|c| matches!(c, egui::ViewportCommand::Fullscreen(true)))
        });
        out.textures_delta.clear();
        assert!(has_fs_cmd, "应下发全屏 ViewportCommand");
        ctx.begin_pass(egui::RawInput::default());
        app.toggle_fullscreen(&ctx);
        let mut out2 = ctx.end_pass();
        out2.textures_delta.clear();
        assert!(!app.fullscreen_local);
    }

    #[test]
    fn canvas_lock_whitelist_and_state_machine_never_touches_undo() {
        assert!(canvas_lock_can_engage(false, false));
        assert!(!canvas_lock_can_engage(true, false));
        assert!(!canvas_lock_can_engage(false, true));

        // 白名单不含任何修改画布/历史栈的 Action
        assert!(canvas_lock_allows_action(Action::ToggleCanvasLock));
        assert!(canvas_lock_allows_action(Action::FitToScreen));
        for bad in [
            Action::Undo,
            Action::Redo,
            Action::DeleteSelected,
            Action::Paste,
            Action::PasteAs,
            Action::DuplicateInPlace,
            Action::Group,
            Action::ToolRect,
            Action::ToolText,
            Action::ColorPicker,
            Action::Crop,
        ] {
            assert!(
                !canvas_lock_allows_action(bad),
                "锁定白名单不应放行修改类动作 {bad:?}"
            );
        }

        let mut app = Box::new(PReferZApp::new());
        let depth0 = app.session.undo_stack.undo_len();
        assert!(app.set_canvas_locked(true));
        assert!(app.canvas_locked);
        assert_eq!(
            app.session.undo_stack.undo_len(),
            depth0,
            "加锁不应产生 undo 记录"
        );
        // 幂等加锁
        assert!(app.set_canvas_locked(true));
        // 解锁不产生 undo 也不标 dirty
        let dirty0 = app.dirty;
        assert!(app.set_canvas_locked(false));
        assert!(!app.canvas_locked);
        assert_eq!(app.dirty, dirty0);
    }

    // ───────── 窗口标题（文件名 + 目录 + 未保存 `*` / 未命名） ─────────

    #[test]
    fn window_title_formats_path_name_dirty_and_untitled() {
        let file = Path::new("/tmp/docs/board.prz");
        assert_eq!(
            window_title(Some(file), false, false, false, Lang::Zh),
            "board.prz — /tmp/docs — PReferZ",
            "已存文档：文件名 — 目录 — 应用名"
        );
        assert_eq!(
            window_title(Some(file), true, false, false, Lang::En),
            "* board.prz — /tmp/docs — PReferZ",
            "dirty 加 `* ` 前缀"
        );
        assert_eq!(
            window_title(Some(Path::new("board.prz")), false, false, false, Lang::En),
            "board.prz — PReferZ",
            "无父目录时省略目录段"
        );
        assert_eq!(
            window_title(None, false, false, false, Lang::Zh),
            "未命名 — PReferZ"
        );
        assert_eq!(
            window_title(None, true, false, false, Lang::En),
            "* Untitled — PReferZ",
            "未命名走 i18n 且同样带 dirty 前缀"
        );
        assert_eq!(
            window_title(Some(file), false, true, false, Lang::Zh),
            "board.prz — /tmp/docs — PReferZ [只读]",
            "只读态加 [只读] 后缀"
        );
        assert_eq!(
            window_title(Some(file), true, true, false, Lang::En),
            "* board.prz — /tmp/docs — PReferZ (Read-only)",
            "dirty 与只读可叠加"
        );
        assert_eq!(
            window_title(None, false, true, false, Lang::Zh),
            "未命名 — PReferZ [只读]",
            "未命名只读同样带后缀"
        );
        assert_eq!(
            window_title(Some(file), true, true, true, Lang::Zh),
            "PReferZ Help",
            "帮助实例标题固定，不跟随 current_file/dirty/只读"
        );
    }

    /// 驱动一帧完整 `App::ui` 并取回本帧下发的 Title 命令。
    fn run_title_frame(app: &mut PReferZApp, ctx: &egui::Context, t: f64) -> Vec<String> {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let mut out = ctx.run_ui(
            egui::RawInput {
                time: Some(t),
                screen_rect: Some(screen),
                ..egui::RawInput::default()
            },
            |ui| {
                let mut frame = eframe::Frame::_new_kittest();
                <PReferZApp as eframe::App>::ui(app, ui, &mut frame);
            },
        );
        let titles: Vec<String> = out
            .viewport_output
            .values()
            .flat_map(|vo| vo.commands.iter())
            .filter_map(|c| match c {
                egui::ViewportCommand::Title(s) => Some(s.clone()),
                _ => None,
            })
            .collect();
        out.textures_delta.clear();
        titles
    }

    #[test]
    fn ui_window_title_command_emitted_only_when_title_changes() {
        let mut app = PReferZApp::new();
        app.lang = Lang::Zh;
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::app_font_definitions());

        // 首帧：未命名、干净。
        let t1 = run_title_frame(&mut app, &ctx, 0.0);
        assert_eq!(
            t1,
            vec!["未命名 — PReferZ".to_string()],
            "首帧应下发未命名标题"
        );

        // 状态不变：不再下发（避免每帧触发 winit set_title）。
        let t2 = run_title_frame(&mut app, &ctx, 0.02);
        assert!(t2.is_empty(), "标题未变不应重复下发: {t2:?}");

        // 换成已存的 dirty 文档：`* ` 前缀 + 文件名 + 目录。
        app.current_file = Some(PathBuf::from("/tmp/docs/board.prz"));
        app.dirty = true;
        let t3 = run_title_frame(&mut app, &ctx, 0.04);
        assert_eq!(
            t3,
            vec!["* board.prz — /tmp/docs — PReferZ".to_string()],
            "改文档/变脏应重新下发标题"
        );

        // 保存完成（dirty 清零）：`*` 消失。
        app.dirty = false;
        let t4 = run_title_frame(&mut app, &ctx, 0.06);
        assert_eq!(t4, vec!["board.prz — /tmp/docs — PReferZ".to_string()]);

        // 只读态（写锁被另一窗口持有）：追加 [只读] 后缀。
        app.doc_lock = DocLockState::ReadOnly { holder: None };
        let t5 = run_title_frame(&mut app, &ctx, 0.08);
        assert_eq!(
            t5,
            vec!["board.prz — /tmp/docs — PReferZ [只读]".to_string()],
            "进只读态应追加只读标记"
        );

        // 升级回可写：后缀消失。
        app.doc_lock = DocLockState::NoDocument;
        let t6 = run_title_frame(&mut app, &ctx, 0.10);
        assert_eq!(t6, vec!["board.prz — /tmp/docs — PReferZ".to_string()]);

        // 新建空白画布：回到未命名。
        app.current_file = None;
        let t7 = run_title_frame(&mut app, &ctx, 0.12);
        assert_eq!(t7, vec!["未命名 — PReferZ".to_string()]);
    }

    // ───────── 反馈入口与诊断信息 ─────────

    #[test]
    fn diagnostics_info_lists_version_os_and_language() {
        let en = diagnostics_info(Lang::En);
        let zh = diagnostics_info(Lang::Zh);
        for text in [&en, &zh] {
            assert!(text.contains(env!("CARGO_PKG_VERSION")), "{text}");
            assert!(text.contains(std::env::consts::OS), "{text}");
            assert!(text.contains(std::env::consts::ARCH), "{text}");
        }
        assert!(en.contains("Language: en"), "{en}");
        assert!(zh.contains("Language: zh-CN"), "{zh}");
    }

    #[test]
    fn feedback_url_points_to_issue_chooser() {
        assert_eq!(
            super::link::feedback_url(),
            format!("{}/issues/new/choose", env!("CARGO_PKG_REPOSITORY"))
        );
    }

    /// 以当前选区装配 GroupTransform 拖拽态（起始快照 = 选区当前状态）。
    fn start_group_drag(app: &mut PReferZApp, handle: Handle, start_screen: egui::Pos2) {
        let ids: Vec<ItemId> = app.session.scene.selection.iter().copied().collect();
        let start_transforms: Vec<(ItemId, preferz_core::Transform)> = ids
            .iter()
            .filter_map(|id| app.session.scene.get_item(id).map(|it| (*id, it.transform)))
            .collect();
        let start_font_sizes: Vec<(ItemId, f32)> = start_transforms
            .iter()
            .filter_map(
                |(id, _)| match app.session.scene.get_item(id).map(|it| &it.kind) {
                    Some(ItemKind::Text { font_size, .. }) => Some((*id, *font_size)),
                    _ => None,
                },
            )
            .collect();
        let start_bounds = app
            .session
            .scene
            .selection_bounding_rect()
            .expect("选区应有包围盒");
        app.drag = DragState::GroupTransform {
            handle,
            start_screen,
            start_transforms,
            start_font_sizes,
            start_bounds,
        };
    }

    /// 多选群组等比缩放：角手柄以对角为不动点，形状缩放 scale + pos，自由文字改
    /// 字号 + 缩放 pos；释放一条 MultiCommand；undo/redo 对称。
    #[test]
    fn group_scale_drag_scales_shapes_and_free_text_with_undo() {
        let mut app = PReferZApp::new();
        app.session
            .viewport
            .set_screen_rect_egui(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            ));
        let a = Item::new_shape(
            ShapeType::Rectangle,
            (50.0, 50.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let b = Item::new_shape(
            ShapeType::Rectangle,
            (50.0, 50.0),
            100.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let text = Item::new_text("hi".to_string(), 200.0, 100.0, 20.0, [0, 0, 0, 255]);
        let (aid, bid, tid) = (a.id, b.id, text.id);
        app.session.scene.add_item(a);
        app.session.scene.add_item(b);
        app.session.scene.add_item(text);
        for id in [aid, bid, tid] {
            app.session.scene.select(id);
        }
        let start = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(224.0, 124.0));
        start_group_drag(&mut app, Handle::ResizeBottomRight, start);
        // 拖到 2 倍位置：w = 2v → factor 2
        let end = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(448.0, 248.0));
        app.update_drag_preview(end, false, false);

        let a_tf = app.session.scene.get_item(&aid).unwrap().transform;
        let b_tf = app.session.scene.get_item(&bid).unwrap().transform;
        let t_tf = app.session.scene.get_item(&tid).unwrap().transform;
        assert!((a_tf.scale.x - 2.0).abs() < 1e-3 && (a_tf.scale.y - 2.0).abs() < 1e-3);
        assert!(a_tf.pos.x.abs() < 1e-3 && a_tf.pos.y.abs() < 1e-3);
        assert!((b_tf.scale.x - 2.0).abs() < 1e-3 && (b_tf.pos.x - 200.0).abs() < 1e-3);
        assert!(b_tf.pos.y.abs() < 1e-3);
        assert!(
            (t_tf.pos.x - 400.0).abs() < 1e-3 && (t_tf.pos.y - 200.0).abs() < 1e-3,
            "文字 pos 绕锚点缩放: {t_tf:?}"
        );
        let fs = match &app.session.scene.get_item(&tid).unwrap().kind {
            ItemKind::Text { font_size, .. } => *font_size,
            _ => panic!("expected text"),
        };
        assert!((fs - 40.0).abs() < 1e-3, "文字字号 20→40，实际 {fs}");

        app.end_drag();
        assert!(matches!(app.drag, DragState::Idle));
        assert_eq!(
            app.session.undo_stack.undo_len(),
            1,
            "整组缩放只应产生一条 undo"
        );
        assert!(app.session.undo(), "应可 undo");
        assert!((app.session.scene.get_item(&aid).unwrap().transform.scale.x - 1.0).abs() < 1e-4);
        assert!((app.session.scene.get_item(&bid).unwrap().transform.pos.x - 100.0).abs() < 1e-4);
        let fs_after_undo = match &app.session.scene.get_item(&tid).unwrap().kind {
            ItemKind::Text { font_size, .. } => *font_size,
            _ => panic!("expected text"),
        };
        assert!((fs_after_undo - 20.0).abs() < 1e-4, "undo 应还原字号");
        assert!(app.session.redo(), "应可 redo");
        assert!((app.session.scene.get_item(&aid).unwrap().transform.scale.x - 2.0).abs() < 1e-3);
    }

    /// 多选群组旋转：绕群组框中心公转 + 自身 rotation 增量；释放一条 undo，可撤销。
    #[test]
    fn group_rotate_drag_orbits_items_with_undo() {
        let mut app = PReferZApp::new();
        app.session
            .viewport
            .set_screen_rect_egui(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            ));
        let a = Item::new_shape(
            ShapeType::Rectangle,
            (50.0, 50.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let b = Item::new_shape(
            ShapeType::Rectangle,
            (50.0, 50.0),
            100.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let (aid, bid) = (a.id, b.id);
        app.session.scene.add_item(a);
        app.session.scene.add_item(b);
        app.session.scene.select(aid);
        app.session.scene.select(bid);
        // 群组框 (0..150, 0..50)，中心 (75,25)。起始指针在中心正右方 → 拖到正下方 = 顺时针 90°。
        let start = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(175.0, 25.0));
        start_group_drag(&mut app, Handle::Rotate, start);
        let end = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(75.0, 125.0));
        app.update_drag_preview(end, false, false);

        let a_item = app.session.scene.get_item(&aid).unwrap();
        let b_item = app.session.scene.get_item(&bid).unwrap();
        assert!((a_item.transform.rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-3);
        assert!((b_item.transform.rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-3);
        // A 中心 (25,25) 绕 (75,25) 顺时针 90° → (75,-25)；B (125,25) → (75,75)
        let ca = a_item.canvas_center();
        let cb = b_item.canvas_center();
        assert!(
            (ca.x - 75.0).abs() < 1e-2 && (ca.y + 25.0).abs() < 1e-2,
            "A 中心应公转到 (75,-25)，实际 {ca:?}"
        );
        assert!(
            (cb.x - 75.0).abs() < 1e-2 && (cb.y - 75.0).abs() < 1e-2,
            "B 中心应公转到 (75,75)，实际 {cb:?}"
        );

        app.end_drag();
        assert_eq!(
            app.session.undo_stack.undo_len(),
            1,
            "整组旋转只应产生一条 undo"
        );
        assert!(app.session.undo());
        assert!(
            app.session
                .scene
                .get_item(&aid)
                .unwrap()
                .transform
                .rotation
                .abs()
                < 1e-4
        );
        assert!((app.session.scene.get_item(&aid).unwrap().canvas_center().x - 25.0).abs() < 1e-3);
    }

    /// 零位移释放不应产生 undo。
    #[test]
    fn group_transform_zero_movement_creates_no_undo() {
        let mut app = PReferZApp::new();
        app.session
            .viewport
            .set_screen_rect_egui(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            ));
        let a = Item::new_shape(
            ShapeType::Rectangle,
            (50.0, 50.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let b = Item::new_shape(
            ShapeType::Rectangle,
            (50.0, 50.0),
            100.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let (aid, bid) = (a.id, b.id);
        app.session.scene.add_item(a);
        app.session.scene.add_item(b);
        app.session.scene.select(aid);
        app.session.scene.select(bid);
        let start = app
            .session
            .viewport
            .canvas_to_pos2(CanvasPoint::new(150.0, 50.0));
        start_group_drag(&mut app, Handle::ResizeBottomRight, start);
        app.update_drag_preview(start, false, false);
        app.end_drag();
        assert_eq!(app.session.undo_stack.undo_len(), 0, "零位移不产生 undo");
    }
}
