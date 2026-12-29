use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::shape::{
    ArrowHeadStyle, CurveType, ElbowAxis, FillStyle, FontFamily, ShapeType, Sloppiness,
    StrokeStyle, TextAlignH, TextAlignV, TextStyle,
};
use crate::spaces::{CanvasPoint, CanvasRect, CanvasVector};
use crate::transform::Transform;

pub type ItemId = Uuid;

/// 图表默认尺寸（局部空间宽×高，plan #8）。
pub const CHART_DEFAULT_SIZE: (f32, f32) = (440.0, 300.0);
/// 图表默认系列颜色（Excalidraw 蓝色档）。
pub const CHART_DEFAULT_COLOR: [u8; 4] = [0x19, 0x71, 0xc2, 0xff];

/// 文字字号下限（属性面板步进器与画布缩放手柄共用同一钳制）。
pub const TEXT_FONT_SIZE_MIN: f32 = 6.0;
/// 文字字号上限（同上）。
pub const TEXT_FONT_SIZE_MAX: f32 = 200.0;

/// 端点绑定（plan #5/#14）：线端点钉在目标图形上。
///
/// `target` 为被吸附图形；`anchor` 为端点钉在目标**局部坐标系**的表面点
/// （吸附命中时记录）。目标图形移动/缩放/旋转时按锚点重算端点画布位置，
/// 端点钉在同一表面点不沿边缘滑动。`anchor: None` 表示旧存档迁移（只有
/// 目标），`resolve_bindings` 回退“另一端点的最近轮廓点”旧行为。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EndpointBinding {
    pub target: ItemId,
    #[serde(default)]
    pub anchor: Option<(f32, f32)>,
}

/// 旧存档兼容：`start_binding`/`end_binding` 曾是 `Option<ItemId>`（JSON 中为
/// uuid 字符串或 null）。反序列化时接受 uuid 字符串（→ 无锚点绑定）或
/// `{target, anchor}` 对象，均归一为 `Option<EndpointBinding>`。
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum EndpointBindingRepr {
    Legacy(ItemId),
    Full {
        target: ItemId,
        #[serde(default)]
        anchor: Option<(f32, f32)>,
    },
}

pub fn deserialize_endpoint_binding_opt<'de, D>(
    deserializer: D,
) -> Result<Option<EndpointBinding>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let repr = Option::<EndpointBindingRepr>::deserialize(deserializer)?;
    Ok(repr.map(|r| match r {
        EndpointBindingRepr::Legacy(target) => EndpointBinding {
            target,
            anchor: None,
        },
        EndpointBindingRepr::Full { target, anchor } => EndpointBinding { target, anchor },
    }))
}

/// Item 局部坐标空间。原点为 item 的 `transform.pos`，未旋转/缩放前的左上角。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ItemLocalSpace;
/// Item 局部 → 画布 变换矩阵。
pub type ItemLocalToCanvas = euclid::Transform2D<f32, ItemLocalSpace, crate::spaces::CanvasSpace>;
/// 画布 → Item 局部 变换矩阵（用于 hit-test）。
pub type CanvasToItemLocal = euclid::Transform2D<f32, crate::spaces::CanvasSpace, ItemLocalSpace>;
/// Item 局部 → 屏幕 变换矩阵（画布 → 屏幕 再叠加 ItemLocal → Canvas）。
pub type ItemLocalToScreen = euclid::Transform2D<f32, ItemLocalSpace, crate::spaces::ScreenSpace>;

/// `ItemKind::Text::follow_stroke` 的 serde 默认值：`true`。
/// 旧存档无此字段时，绑定文字默认跟随容器描边色（保持历史行为）。
fn default_follow_stroke() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ItemKind {
    Pixmap {
        texture_id: u64,
        filename: Option<String>,
        original_size: (u32, u32),
        opacity: f32,
        grayscale: bool,
        crop: Option<CropRect>,
    },
    Text {
        content: String,
        font_size: f32,
        color: [u8; 4], // RGBA
        editing: bool,
        /// UI 层用 egui 实际测量的文字尺寸（画布空间像素）。
        /// `base_size()` 优先用此值，使变换边框与实际渲染一致（修 B6）。
        /// None 时退回到字符宽度估算。
        measured_size: Option<(f32, f32)>,
        /// 绑定的容器形状 id（None = 自由文本）。绑定文本随容器联动（Phase C）。
        /// `#[serde(default)]`：旧存档无此字段也能加载。
        #[serde(default)]
        container_id: Option<ItemId>,
        /// 文字背景色（RGBA）。`None` = **全透明**（默认，与 Excalidraw 一致）。
        ///
        /// 保留此字段是为了将来侧栏能按需给文字加底色；默认不画任何背景矩形，
        /// 避免出现"文字自带灰色底"的观感。
        /// `#[serde(default)]`：旧存档无此字段视为透明。
        #[serde(default)]
        background: Option<[u8; 4]>,
        /// 水平对齐（plan #1）。仅绑定文字生效；默认 `Center`（旧存档自动居中）。
        #[serde(default)]
        align_h: TextAlignH,
        /// 垂直对齐（plan #1）。仅绑定文字生效；默认 `Middle` 同上。
        #[serde(default)]
        align_v: TextAlignV,
        /// 字体族（plan #1）：黑体 / 伪手写。默认黑体。
        #[serde(default)]
        font_family: FontFamily,
        /// 文字色是否跟随容器描边色（仅绑定文字有意义）。
        /// `#[serde(default = "default_follow_stroke")]` 默认 `true`：旧存档的绑定
        /// 文字保持"跟随边框"语义（与历史"改描边即覆盖文字色"行为一致）；用户在
        /// 调色板手选文字色后置 `false`，此后改边框不再影响该文字。
        #[serde(default = "default_follow_stroke")]
        follow_stroke: bool,
    },
    Shape {
        shape_type: ShapeType,
        /// 局部空间尺寸（矩形族 = w×h；线类 = points 包围盒）。
        base_size: (f32, f32),
        /// 线性对象顶点，局部坐标（矩形族为空 Vec；N ≥ 2）。
        points: Vec<(f32, f32)>,
        stroke: StrokeStyle,
        fill: Option<[u8; 4]>, // RGBA；None = 无填充（Excalidraw "transparent"）
        /// 填充样式（仅闭合图形生效；fill 为 None 时无意义）。
        /// `#[serde(default)]`：旧存档缺该字段按 Solid 加载（历史 fill=Some 即纯色）。
        #[serde(default)]
        fill_style: FillStyle,
        /// 填充色是否跟随本形状描边色（"背景跟随形状"）。
        /// `#[serde(default = "default_follow_stroke")]` 默认 `true`：改描边色时填充 RGB
        /// 跟随（保留 alpha，与历史行为一致）；用户在填充调色板手选色后置 `false`（独立）。
        #[serde(default = "default_follow_stroke")]
        fill_follow_stroke: bool,
        /// 起点箭头样式（仅线性对象 Polyline / Elbow 使用；矩形族忽略）。
        start_arrow: Option<ArrowHeadStyle>,
        /// 终点箭头样式（仅线性对象 Polyline / Elbow 使用；矩形族忽略）。
        end_arrow: Option<ArrowHeadStyle>,
        /// 是否闭合（仅 Polyline 使用；矩形族 / Elbow 恒开放，忽略）。闭合时首尾
        /// 相连，可填充。`#[serde(default)]`：旧存档无此字段按 `false`（开放）加载
        /// （Phase I 子阶段 D 补）。
        #[serde(default)]
        closed: bool,
        /// 曲线模式（Phase I）。仅 Polyline 使用；矩形族 / Elbow 忽略。
        /// `#[serde(default)]`：旧存档无此字段按 `Straight` 加载。
        #[serde(default)]
        curve_type: CurveType,
        /// elbow 连接器中间 bar 的交叉轴偏移（plan #16 E1 / #24）。仅
        /// `ShapeType::Elbow` 消费（plan #24 前是 `curve_type=Elbow` 的两点
        /// Polyline，加载时由 fileio 迁移 shim 转换）。值为**短轴偏移**：几何层
        /// 沿垂直于两端点主导轴的方向，把中间正交段从中点平移此有符号距离（局部
        /// 坐标）；渲染/命中/导出三处经同一 `elbow_polyline_offset` 消费，clamp
        /// 保证 bar 不越过任一端点。端点/绑定重算后偏移保持（用户意图），超界由
        /// clamp 兜底。`#[serde(default)]`：旧存档无此字段按 0（居中）加载。
        #[serde(default)]
        elbow_mid_offset: f32,
        /// elbow 取向滞回状态（plan #21 DP-B 落地 / #24 阶段 C 前过渡）。仅
        /// `ShapeType::Elbow` 消费：`Some(axis)` = 上次解析的路由取向，对角线
        /// 附近由滞回（[`elbow_axis_effective`]）避免 `|dx|`/`|dy|` 关系翻转时
        /// 路径 90° 跳变；`None` = 旧存档（按几何即时推断，行为不变）。解析与
        /// 写回只发生在端点变化的变更点（端点拖拽 / `Scene::resolve_bindings`），
        /// 渲染 / 命中 / 手柄 / 导出只读本字段派生路径（同源不变量）。
        /// `#[serde(default)]`：旧存档无此字段按 `None` 加载。
        #[serde(default)]
        elbow_axis: Option<ElbowAxis>,
        /// elbow 固定段（plan #24 阶段 D，DP-5）：用户拖动中间段后固化的走线，
        /// item 局部坐标、坐标锚定（不存 index）。仅 `ShapeType::Elbow` 消费；
        /// 非空时路由以固定段为锚点缝合（A\* / 确定性），空 = 全自动路由。
        /// `#[serde(default)]`：旧存档无此字段按空加载，`.prz` 零迁移。
        #[serde(default)]
        fixed_segments: Vec<crate::routing::ElbowFixedSegment>,
        /// 圆角比例 0..1（Phase I / plan #23）。矩形族与 Elbow 连接器（倒角，
        /// `radius = min(w,h) * roundness`）使用；Polyline 忽略。
        /// `#[serde(default)]`：旧存档无此字段按 0.0（直角）加载。
        #[serde(default)]
        roundness: f32,
        /// 手绘风描边抖动种子（Phase F）。同种子恒得同一抖动，保证重绘/存盘后形状不变。
        seed: u64,
        /// 手绘风抖动档位（plan #3，取代旧 `rough: bool`）。
        /// `alias = "rough"` 兼容旧存档的 bool 字段（false→Off、true→Artist），
        /// 见 [`crate::shape::deserialize_sloppiness`]。
        /// `#[serde(default)]`：旧存档无此字段（未开手绘风）按 `Off` 加载。
        #[serde(
            default,
            alias = "rough",
            deserialize_with = "crate::shape::deserialize_sloppiness"
        )]
        sloppiness: Sloppiness,
        /// 端点绑定（吸附语义，仅 Polyline 使用）：`points[0]` = `start_binding`，
        /// `points[last]` = `end_binding`。绑定记录**目标 + 锚点**（锚点为端点钉在
        /// 目标局部坐标系的位置），目标图形移动/缩放/旋转时由
        /// `Scene::resolve_bindings` 按锚点重算端点，端点钉在同一表面点不滑动
        /// （Excalidraw 语义）。`anchor=None`（旧存档迁移）回退“最近轮廓点”重算。
        #[serde(default, deserialize_with = "deserialize_endpoint_binding_opt")]
        start_binding: Option<EndpointBinding>,
        /// 见 `start_binding`（终点）。
        #[serde(default, deserialize_with = "deserialize_endpoint_binding_opt")]
        end_binding: Option<EndpointBinding>,
        /// 边标签（仅线性对象 Polyline 使用；矩形族忽略）。mermaid `-->|文本|` /
        /// `-- 文本 -->` 生成的连线文字，渲染期每帧画在当前曲线中点，随端点重路由
        /// 自动跟随（plan #17 DP2）。`#[serde(default)]`：旧存档无此字段按 `None` 加载。
        #[serde(default)]
        label: Option<String>,
    },
    /// 幻灯片画框（Phase D）。不旋转/不翻转；仅边框点选命中，内容区域点击穿透。
    /// 渲染恒在其它 item 之下（创建时 z 置为最小）。
    Frame {
        /// 局部空间尺寸（宽×高）。
        base_size: (f32, f32),
        /// 画框编号（决定演示翻页顺序）。
        number: u32,
        /// 可选名称。
        #[serde(default)]
        name: Option<String>,
        /// 是否跟随全局画框比例（设置面板）：跟随中的画框在全局比例变更时
        /// 联动重算尺寸；侧栏套用预设即解除跟随（覆盖全局）。
        /// `#[serde(default)]`：旧存档无此字段按 `false`（不联动，行为不变）。
        #[serde(default)]
        follow_global_ratio: bool,
    },
    /// 徒手绘制墨迹（plan #10）。中心线点（局部坐标，AABB 左上角为原点）+ 逐点**相对
    /// 笔宽**（pressures ∈ (0,1]，速度锥形/收笔形状）+ 一个**基准笔宽** `stroke_width`
    /// （画布单位）+ 颜色。实际每点笔宽 = `stroke_width × pressures[i]`。把「形状
    /// (pressures)」与「粗细 (stroke_width)」分离存，改粗细只动一个标量、不改形状，
    /// 且属性 undo 快照是 Copy（不必携带点级 Vec）。渲染成逐段描边的可变宽墨迹
    /// （见 `crate::freedraw` 与 binary `stylers`）。与线性对象共用「points 相对 AABB
    /// 左上角、整体位置交给 transform.pos」的约定。
    Freedraw {
        /// 墨迹中心线点，局部坐标（N ≥ 2）。
        points: Vec<(f32, f32)>,
        /// 与 `points` 一一对应的相对笔宽乘子，取值 (0,1]（慢/中段 = 1，快/收笔 < 1）。
        pressures: Vec<f32>,
        /// 基准笔宽（画布单位，慢速运笔即此宽度）。
        stroke_width: f32,
        /// 墨迹颜色 RGBA。
        color: [u8; 4],
    },
    /// 单系列图表（plan #8）：两列剪贴板数据粘贴生成。数据存 item（.prz 随
    /// kind JSON 落盘），渲染层逐段矢量绘制（binary `draw_chart_item`）。
    /// 变换框走 `base_size`（同 Frame），可移动/缩放。
    Chart {
        chart_type: ChartType,
        /// 局部空间尺寸（宽×高）。
        base_size: (f32, f32),
        /// 类别标签（与 `values` 一一对应）。
        labels: Vec<String>,
        /// 数值（单系列，支持负值：零线随数据范围浮动）。
        values: Vec<f32>,
        /// 柱/折线颜色 RGBA。
        color: [u8; 4],
        /// 折线宽（Line）/ 柱描边宽（Bar），画布单位。
        stroke_width: f32,
        /// 手绘风抖动档位。serde 缺省 = `Architect`：图表网格/轴线/柱边细密，
        /// 用最小抖动档保住可读性（2026-10-15 拍板：中间偏精确 + hachure 斜线）。
        #[serde(default = "default_chart_sloppiness")]
        sloppiness: Sloppiness,
        /// 手绘抖动种子（旧存档缺省 0，同种子恒得同抖动）。
        #[serde(default)]
        seed: u64,
    },
}

/// 图表手绘档位的 serde 缺省值：旧存档（无该字段）与新图表统一 Architect。
fn default_chart_sloppiness() -> Sloppiness {
    Sloppiness::Architect
}

/// 图表类型（plan #8）。首轮单系列柱状/折线。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChartType {
    Bar,
    Line,
}

impl ItemKind {
    pub fn pixmap_original_width(&self) -> Option<f32> {
        match self {
            ItemKind::Pixmap { original_size, .. } => Some(original_size.0 as f32),
            _ => None,
        }
    }

    pub fn pixmap_original_height(&self) -> Option<f32> {
        match self {
            ItemKind::Pixmap { original_size, .. } => Some(original_size.1 as f32),
            _ => None,
        }
    }

    /// 更新线性对象（Polyline / Elbow）端点，并把 `base_size` 同步为 points 的
    /// AABB，保证持久化与 `base_size()` 推导一致。非线类调用无副作用。
    pub fn set_line_points(&mut self, points: Vec<(f32, f32)>) {
        if let ItemKind::Shape {
            shape_type,
            base_size,
            points: pts,
            ..
        } = self
        {
            *pts = points;
            if matches!(shape_type, ShapeType::Polyline | ShapeType::Elbow) && !pts.is_empty() {
                let mut min_x = f32::MAX;
                let mut min_y = f32::MAX;
                let mut max_x = f32::MIN;
                let mut max_y = f32::MIN;
                for (x, y) in pts.iter() {
                    min_x = min_x.min(*x);
                    min_y = min_y.min(*y);
                    max_x = max_x.max(*x);
                    max_y = max_y.max(*y);
                }
                *base_size = (max_x - min_x, max_y - min_y);
            }
        }
    }

    /// Text 样式快照（plan #1 扩展对齐与字体族）；非 Text 返回 `None`。
    pub fn text_style(&self) -> Option<TextStyle> {
        match self {
            ItemKind::Text {
                font_size,
                color,
                background,
                align_h,
                align_v,
                font_family,
                follow_stroke,
                ..
            } => Some(TextStyle {
                font_size: *font_size,
                color: *color,
                background: *background,
                align_h: *align_h,
                align_v: *align_v,
                font_family: *font_family,
                follow_stroke: *follow_stroke,
            }),
            _ => None,
        }
    }

    /// 整份写入 Text 样式（供 `SetTextStyle` 命令使用）；
    /// 同时作废测量尺寸缓存（字号变化后变换框须重测）。非 Text 调用无副作用。
    pub fn set_text_style(&mut self, style: TextStyle) {
        if let ItemKind::Text {
            font_size,
            color,
            background,
            align_h,
            align_v,
            font_family,
            follow_stroke,
            measured_size,
            ..
        } = self
        {
            *font_size = style.font_size;
            *color = style.color;
            *background = style.background;
            *align_h = style.align_h;
            *align_v = style.align_v;
            *font_family = style.font_family;
            *follow_stroke = style.follow_stroke;
            *measured_size = None;
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct CropRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl CropRect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// 限制 crop 在 [0, w] × [0, h] 范围内并保证 width/height > 0。
    pub fn clamp_to(self, w: f32, h: f32) -> Self {
        let x = self.x.clamp(0.0, w.max(0.0));
        let y = self.y.clamp(0.0, h.max(0.0));
        let max_w = (w - x).max(0.0);
        let max_h = (h - y).max(0.0);
        let width = self.width.min(max_w).max(1.0);
        let height = self.height.min(max_h).max(1.0);
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    pub kind: ItemKind,
    pub transform: Transform,
    pub z: i32,
    /// 所属编组 id（plan #13，单组模型：一个元素至多属一组）。
    /// `None` = 未编组。同组元素点击命中扩展为整组选中（G2）。
    /// `#[serde(default)]`：旧存档无此字段按未编组加载。
    #[serde(default)]
    pub group_id: Option<Uuid>,
    /// 元素超链接（plan #6，决策 H1；issue #1 扩展本地文件/文件夹）：
    /// web URL（http/https）、本地 `.prz` 项目文件或任意本地文件/文件夹路径。
    /// `None` = 无链接。
    /// `#[serde(default)]`：旧存档无此字段按无链接加载。
    #[serde(default)]
    pub link: Option<String>,
}

impl Item {
    pub fn new_pixmap(
        texture_id: u64,
        filename: Option<String>,
        original_size: (u32, u32),
        pos_x: f32,
        pos_y: f32,
        scale_x: f32,
        scale_y: f32,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind: ItemKind::Pixmap {
                texture_id,
                filename,
                original_size,
                opacity: 1.0,
                grayscale: false,
                crop: None,
            },
            transform: Transform::new(pos_x, pos_y, scale_x, scale_y),
            z: 0,
            group_id: None,
            link: None,
        }
    }

    pub fn new_text(
        content: String,
        pos_x: f32,
        pos_y: f32,
        font_size: f32,
        color: [u8; 4],
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind: ItemKind::Text {
                content,
                font_size,
                color,
                editing: false,
                measured_size: None,
                container_id: None,
                background: None,
                align_h: TextAlignH::Center,
                align_v: TextAlignV::Middle,
                font_family: FontFamily::Normal,
                // 自由文本无容器可跟随，恒为独立色。
                follow_stroke: false,
            },
            transform: Transform::new(pos_x, pos_y, 1.0, 1.0),
            z: 0,
            group_id: None,
            link: None,
        }
    }

    /// 新建单系列图表（plan #8）。位置以左上角锚定（调用方自行居中换算），
    /// 颜色/线宽取默认常量，后续如需属性面板再暴露。
    pub fn new_chart(
        chart_type: ChartType,
        labels: Vec<String>,
        values: Vec<f32>,
        pos_x: f32,
        pos_y: f32,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind: ItemKind::Chart {
                chart_type,
                base_size: CHART_DEFAULT_SIZE,
                labels,
                values,
                color: CHART_DEFAULT_COLOR,
                stroke_width: 2.0,
                sloppiness: Sloppiness::Architect,
                seed: Uuid::new_v4().as_u128() as u64,
            },
            transform: Transform::new(pos_x, pos_y, 1.0, 1.0),
            z: 0,
            group_id: None,
            link: None,
        }
    }

    /// 绑定到容器（封闭形状）的文本构造器。`pos` 通常为容器中心（Phase C）。
    /// 由调用方负责后续随容器联动（移动/缩放/删除连带）。
    pub fn new_text_in(
        content: String,
        pos_x: f32,
        pos_y: f32,
        font_size: f32,
        color: [u8; 4],
        container_id: ItemId,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind: ItemKind::Text {
                content,
                font_size,
                color,
                editing: false,
                measured_size: None,
                container_id: Some(container_id),
                background: None,
                align_h: TextAlignH::Center,
                align_v: TextAlignV::Middle,
                font_family: FontFamily::Normal,
                // 绑定文字默认跟随容器描边色（用户手选文字色后脱离）。
                follow_stroke: true,
            },
            transform: Transform::new(pos_x, pos_y, 1.0, 1.0),
            z: 0,
            group_id: None,
            link: None,
        }
    }

    /// 该 item 是否可作为文本容器（封闭形状）。矩形/椭圆/菱形恒可；多段线仅闭合时可；
    /// Elbow 连接器恒不可（开放线，非容器）。
    pub fn shape_can_host_text(&self) -> bool {
        if let ItemKind::Shape {
            shape_type, closed, ..
        } = &self.kind
        {
            matches!(
                shape_type,
                ShapeType::Rectangle | ShapeType::Ellipse | ShapeType::Diamond
            ) || (matches!(shape_type, ShapeType::Polyline) && *closed)
        } else {
            false
        }
    }

    /// 文字背景色（`None` = 透明）。非 Text item 恒为 `None`。
    pub fn text_background(&self) -> Option<[u8; 4]> {
        match &self.kind {
            ItemKind::Text { background, .. } => *background,
            _ => None,
        }
    }

    /// 设置文字背景色。非 Text item 无副作用。
    pub fn set_text_background(&mut self, background: Option<[u8; 4]>) {
        if let ItemKind::Text { background: bg, .. } = &mut self.kind {
            *bg = background;
        }
    }

    /// 幻灯片画框构造器（Phase D）。创建时 transform 不旋转不翻转。
    pub fn new_frame(
        number: u32,
        base_size: (f32, f32),
        pos_x: f32,
        pos_y: f32,
        name: Option<String>,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind: ItemKind::Frame {
                base_size,
                number,
                name,
                follow_global_ratio: true,
            },
            transform: Transform::new(pos_x, pos_y, 1.0, 1.0),
            z: 0,
            group_id: None,
            link: None,
        }
    }

    /// 该 item 是否为画框。
    pub fn is_frame(&self) -> bool {
        matches!(self.kind, ItemKind::Frame { .. })
    }

    /// 画框编号（非画框返回 None）。
    pub fn frame_number(&self) -> Option<u32> {
        match &self.kind {
            ItemKind::Frame { number, .. } => Some(*number),
            _ => None,
        }
    }

    /// 画框名称（非画框返回 None）。
    pub fn frame_name(&self) -> Option<&str> {
        match &self.kind {
            ItemKind::Frame { name, .. } => name.as_deref(),
            _ => None,
        }
    }

    /// 画框是否在边界阈值内命中（仅边框；内容区域穿透）。`threshold` 为画布单位。
    pub fn frame_border_hit(&self, canvas_pos: CanvasPoint, threshold: f32) -> bool {
        if !self.is_frame() {
            return false;
        }
        let r = self.bounding_rect();
        let min = r.min();
        let max = r.max();
        // 扩展矩形（含阈值松弛）：点须落在此范围内。
        let in_x = canvas_pos.x >= min.x - threshold && canvas_pos.x <= max.x + threshold;
        let in_y = canvas_pos.y >= min.y - threshold && canvas_pos.y <= max.y + threshold;
        if !(in_x && in_y) {
            return false;
        }
        // 内缩矩形（阈值内缩）：点落在内缩矩形内部 = 远离边框 = 非边框命中。
        // 旧实现用 `dx <= threshold && dy <= threshold`，但内部点 dx=dy=0 也满足，
        // 导致整个 frame 内部都被判为边框命中，吞掉框内成员的点击（issue #1）。
        let inner_x = canvas_pos.x > min.x + threshold && canvas_pos.x < max.x - threshold;
        let inner_y = canvas_pos.y > min.y + threshold && canvas_pos.y < max.y - threshold;
        // 边框命中 = 在扩展矩形内 且 不在内缩矩形内。
        !(inner_x && inner_y)
    }

    /// 修改画框编号（非画框无副作用）。
    pub fn set_frame_number(&mut self, number: u32) {
        if let ItemKind::Frame { number: n, .. } = &mut self.kind {
            *n = number;
        }
    }

    /// 修改画框名称（非画框无副作用）。
    pub fn set_frame_name(&mut self, name: Option<String>) {
        if let ItemKind::Frame { name: nm, .. } = &mut self.kind {
            *nm = name;
        }
    }

    /// 画框是否跟随全局比例（非画框返回 `false`）。
    pub fn frame_follows_global_ratio(&self) -> bool {
        match &self.kind {
            ItemKind::Frame {
                follow_global_ratio,
                ..
            } => *follow_global_ratio,
            _ => false,
        }
    }

    /// 修改画框「跟随全局比例」状态（非画框无副作用）。
    pub fn set_frame_follow_global_ratio(&mut self, follow: bool) {
        if let ItemKind::Frame {
            follow_global_ratio,
            ..
        } = &mut self.kind
        {
            *follow_global_ratio = follow;
        }
    }

    pub fn new_shape(
        shape_type: ShapeType,
        base_size: (f32, f32),
        pos_x: f32,
        pos_y: f32,
        stroke: StrokeStyle,
        fill: Option<[u8; 4]>,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind: ItemKind::Shape {
                shape_type,
                base_size,
                points: Vec::new(),
                stroke,
                fill,
                fill_style: FillStyle::Solid,
                fill_follow_stroke: true,
                start_arrow: None,
                end_arrow: None,
                closed: false,
                curve_type: CurveType::Straight,
                elbow_mid_offset: 0.0,
                elbow_axis: None,
                fixed_segments: Vec::new(),
                roundness: 0.0,
                seed: 0,
                sloppiness: Sloppiness::Off,
                start_binding: None,
                end_binding: None,
                label: None,
            },
            transform: Transform::new(pos_x, pos_y, 1.0, 1.0),
            z: 0,
            group_id: None,
            link: None,
        }
    }

    /// 线性对象（Polyline）构造器：points 为局部坐标（已对齐左上角 AABB），
    /// base_size 即 AABB 宽高；起点/终点箭头独立可配；closed 表示首尾相连闭合
    /// （闭合图形可填充，箭头无意义）；线类默认无填充。
    /// 参数均为独立数据位（无重叠可合并），故显式列出而非引入 builder 结构体。
    #[allow(clippy::too_many_arguments)]
    pub fn new_polyline(
        points: Vec<(f32, f32)>,
        base_size: (f32, f32),
        start_arrow: Option<ArrowHeadStyle>,
        end_arrow: Option<ArrowHeadStyle>,
        closed: bool,
        pos_x: f32,
        pos_y: f32,
        stroke: StrokeStyle,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind: ItemKind::Shape {
                shape_type: ShapeType::Polyline,
                base_size,
                points,
                stroke,
                fill: None,
                fill_style: FillStyle::Solid,
                fill_follow_stroke: true,
                start_arrow,
                end_arrow,
                closed,
                curve_type: CurveType::Straight,
                elbow_mid_offset: 0.0,
                elbow_axis: None,
                fixed_segments: Vec::new(),
                roundness: 0.0,
                seed: 0,
                sloppiness: Sloppiness::Off,
                start_binding: None,
                end_binding: None,
                label: None,
            },
            transform: Transform::new(pos_x, pos_y, 1.0, 1.0),
            z: 0,
            group_id: None,
            link: None,
        }
    }

    /// elbow 连接器构造器（plan #24）：`points` 恒为 2 个端点（局部坐标，已对齐
    /// 左上角 AABB），路径由 [`elbow_polyline_offset`] 从两端点 + `elbow_mid_offset`
    /// 推导（派生几何不存储）。起/终点箭头独立可配；`closed` / `curve_type` 对
    /// Elbow 无语义（恒 false / Straight）。
    #[allow(clippy::too_many_arguments)]
    pub fn new_elbow(
        points: Vec<(f32, f32)>,
        base_size: (f32, f32),
        start_arrow: Option<ArrowHeadStyle>,
        end_arrow: Option<ArrowHeadStyle>,
        pos_x: f32,
        pos_y: f32,
        stroke: StrokeStyle,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind: ItemKind::Shape {
                shape_type: ShapeType::Elbow,
                base_size,
                points,
                stroke,
                fill: None,
                fill_style: FillStyle::Solid,
                fill_follow_stroke: true,
                start_arrow,
                end_arrow,
                closed: false,
                curve_type: CurveType::Straight,
                elbow_mid_offset: 0.0,
                elbow_axis: None,
                fixed_segments: Vec::new(),
                roundness: 0.0,
                seed: 0,
                sloppiness: Sloppiness::Off,
                start_binding: None,
                end_binding: None,
                label: None,
            },
            transform: Transform::new(pos_x, pos_y, 1.0, 1.0),
            z: 0,
            group_id: None,
            link: None,
        }
    }

    /// builder：设置线性对象的边标签（plan #17 DP2）。非 Shape 无副作用。
    pub fn with_label(mut self, label: Option<String>) -> Self {
        if let ItemKind::Shape { label: l, .. } = &mut self.kind {
            *l = label.filter(|s| !s.is_empty());
        }
        self
    }

    /// 设置线性对象的边标签（`None` 或空串清除；非 Shape 无副作用）。
    pub fn set_label(&mut self, label: Option<String>) {
        if let ItemKind::Shape { label: l, .. } = &mut self.kind {
            *l = label.filter(|s| !s.is_empty());
        }
    }

    /// 设置文本绑定的容器 id（仅 Text 生效；`None` 解绑为自由文本）。
    pub fn set_container_id(&mut self, container_id: Option<ItemId>) {
        if let ItemKind::Text {
            container_id: c, ..
        } = &mut self.kind
        {
            *c = container_id;
        }
    }

    /// 线性对象的边标签（非 Shape / 无标签返回 `None`）。
    pub fn label(&self) -> Option<&str> {
        match &self.kind {
            ItemKind::Shape { label, .. } => label.as_deref(),
            _ => None,
        }
    }

    /// 墨迹（Freedraw）构造器：入参为**画布坐标**中心线点 + 逐点相对笔宽 `pressures`
    /// (0,1] + 基准 `stroke_width`（画布单位）+ 颜色。内部把中心线归一化成「AABB 左上角
    /// 为原点」的局部点，整体位置交给 `transform.pos`——与线性对象/多边形创建共用同一
    /// 约定，后续移动/缩放/命中都走既有点集代码路径。
    pub fn new_freedraw(
        canvas_points: &[(f32, f32)],
        pressures: &[f32],
        stroke_width: f32,
        color: [u8; 4],
    ) -> Self {
        let (min_x, min_y) = canvas_points
            .iter()
            .fold((f32::MAX, f32::MAX), |(mx, my), &(x, y)| {
                (mx.min(x), my.min(y))
            });
        let (min_x, min_y) = (
            if min_x == f32::MAX { 0.0 } else { min_x },
            if min_y == f32::MAX { 0.0 } else { min_y },
        );
        let points: Vec<(f32, f32)> = canvas_points
            .iter()
            .map(|&(x, y)| (x - min_x, y - min_y))
            .collect();
        Self {
            id: Uuid::new_v4(),
            kind: ItemKind::Freedraw {
                points,
                pressures: pressures.to_vec(),
                stroke_width,
                color,
            },
            transform: Transform::new(min_x, min_y, 1.0, 1.0),
            z: 0,
            group_id: None,
            link: None,
        }
    }

    /// 手绘风抖动档位（非 Shape 恒为 `Off`）。
    pub fn sloppiness(&self) -> Sloppiness {
        match &self.kind {
            ItemKind::Shape { sloppiness, .. } => *sloppiness,
            _ => Sloppiness::Off,
        }
    }

    /// builder：设置手绘风档位。非 `Off` 时若 `seed` 仍为 0，则生成一个随机种子，
    /// 避免所有手绘图形抖出一模一样的轮廓。
    pub fn with_sloppiness(mut self, sloppiness: Sloppiness) -> Self {
        self.set_sloppiness(sloppiness);
        self
    }

    /// 设置手绘风档位（供 `SetSloppiness` 命令使用），语义同 [`Item::with_sloppiness`]。
    pub fn set_sloppiness(&mut self, sloppiness: Sloppiness) {
        if let ItemKind::Shape {
            sloppiness: s,
            seed,
            ..
        } = &mut self.kind
        {
            *s = sloppiness;
            if sloppiness != Sloppiness::Off && *seed == 0 {
                *seed = Uuid::new_v4().as_u128() as u64;
            }
        }
    }

    /// builder：设置文字字体族（仅 `Text` item 生效，其余 kind 原样返回）。
    /// 新建文本时注入「默认风格」的字体档（默认风格总开关，2026-09-28）。
    pub fn with_font_family(mut self, font_family: FontFamily) -> Self {
        if let ItemKind::Text { font_family: f, .. } = &mut self.kind {
            *f = font_family;
        }
        self
    }

    /// 整份写入 Text 样式（plan #1：委托给 [`ItemKind::set_text_style`]）。
    pub fn set_text_style(&mut self, style: TextStyle) {
        self.kind.set_text_style(style);
    }

    /// 文字尺寸不变量（P2）：`font_size` 是文字视觉大小的**唯一真相源**，Text 的
    /// `transform.scale` 恒为 `(1, 1)`、`flip_h/flip_v` 恒为 `false`（文字不支持
    /// 拉伸/镜像）。移改字号走 [`Item::set_text_style`]（`SetTextStyle` 命令），
    /// 变换手柄只改位置/旋转（`TransformItem` 对 Text 强制忽略 scale/flip）。
    ///
    /// 本方法是**旧档迁移**：把历史遗留的 scale 烘焙进字号（旧自由文字渲染公式为
    /// `font_size × |scale.x|`，故取 `scale.x` 绝对值以保持视觉不变；`scale.y`
    /// 历史上只作用于边框、从未作用于字形，丢弃），并清掉 flip 位。幂等；
    /// 非 Text 或本已规范时返回 `false`。
    pub fn normalize_text_transform(&mut self) -> bool {
        let ItemKind::Text { font_size, .. } = &mut self.kind else {
            return false;
        };
        let mut changed = false;
        let sx = self.transform.scale.x.abs();
        if sx.is_finite() && sx > 1e-4 && (sx - 1.0).abs() > 1e-6 {
            *font_size *= sx;
            changed = true;
        }
        if self.transform.scale.x != 1.0 || self.transform.scale.y != 1.0 {
            self.transform.scale = CanvasVector::new(1.0, 1.0);
            changed = true;
        }
        if self.transform.flip_h || self.transform.flip_v {
            self.transform.flip_h = false;
            self.transform.flip_v = false;
            changed = true;
        }
        changed
    }

    /// 画布点 → item 局部坐标（逆 [`Item::local_to_canvas`]）。退化变换（缩放为 0）
    /// 时返回 `None`。吸附/联动换算端点位置用。
    pub fn canvas_to_local_point(&self, p: CanvasPoint) -> Option<(f32, f32)> {
        self.local_to_canvas().inverse().map(|inv| {
            let q = inv.transform_point(p);
            (q.x, q.y)
        })
    }

    /// item 局部坐标点 → 画布点（[`Item::local_to_canvas`] 正向变换）。
    /// 吸附查询端点位置时用。
    pub fn local_point_to_canvas(&self, p: (f32, f32)) -> CanvasPoint {
        self.local_to_canvas()
            .transform_point(euclid::Point2D::<f32, ItemLocalSpace>::new(p.0, p.1))
    }

    /// 起点（`points[0]`）绑定的目标 item id（仅 Polyline 有意义）。
    pub fn start_binding(&self) -> Option<EndpointBinding> {
        match &self.kind {
            ItemKind::Shape { start_binding, .. } => *start_binding,
            _ => None,
        }
    }

    /// 终点（`points[last]`）绑定的目标 item id（仅 Polyline 有意义）。
    pub fn end_binding(&self) -> Option<EndpointBinding> {
        match &self.kind {
            ItemKind::Shape { end_binding, .. } => *end_binding,
            _ => None,
        }
    }

    /// 设置起点绑定目标（非 Polyline 无副作用）。
    pub fn set_start_binding(&mut self, binding: Option<EndpointBinding>) {
        if let ItemKind::Shape { start_binding, .. } = &mut self.kind {
            *start_binding = binding;
        }
    }

    /// 设置终点绑定目标（非 Polyline 无副作用）。
    pub fn set_end_binding(&mut self, binding: Option<EndpointBinding>) {
        if let ItemKind::Shape { end_binding, .. } = &mut self.kind {
            *end_binding = binding;
        }
    }

    /// builder：设置填充样式（仅 Shape 生效）。颜色由 `fill` 字段独立表达，
    /// "无填充" = `fill: None`，本方法只写样式值。
    pub fn with_fill_style(mut self, style: FillStyle) -> Self {
        if let ItemKind::Shape { fill_style, .. } = &mut self.kind {
            *fill_style = style;
        }
        self
    }

    /// Item 未旋转/缩放前的原始尺寸（item 局部空间的宽高，单位：画布空间像素）。
    ///
    /// 注意：返回的是"未应用 scale"的尺寸；`scale` 由调用方通过
    /// [`local_to_canvas`] 自行应用到矩形。
    ///
    /// [`local_to_canvas`]: Item::local_to_canvas
    pub fn base_size(&self) -> CanvasVector {
        match &self.kind {
            ItemKind::Pixmap { original_size, .. } => {
                CanvasVector::new(original_size.0 as f32, original_size.1 as f32)
            }
            ItemKind::Text {
                content,
                font_size,
                measured_size,
                ..
            } => {
                // 优先用 UI 层 egui 实际测量的尺寸（修 B6：边框与渲染内容一致）
                if let Some((w, h)) = measured_size {
                    return CanvasVector::new(w.max(1.0), h.max(1.0));
                }
                // 估算文本宽度：CJK 字符约 1.0 * font_size，ASCII 约 0.6 * font_size。
                let width: f32 = content
                    .chars()
                    .map(|c| {
                        if c.is_ascii() && !c.is_ascii_control() {
                            0.6
                        } else {
                            1.0
                        }
                    })
                    .sum::<f32>()
                    * font_size;
                let height = *font_size * 1.2;
                CanvasVector::new(width.max(1.0), height.max(1.0))
            }
            ItemKind::Shape {
                shape_type,
                base_size,
                points,
                ..
            } => {
                // 线类（Polyline / Elbow）：base_size 取 points 的 AABB（局部坐标已
                // 对齐左上角），保证 local_to_canvas / 变换手柄正确。
                if matches!(shape_type, ShapeType::Polyline | ShapeType::Elbow)
                    && !points.is_empty()
                {
                    let mut min_x = f32::MAX;
                    let mut min_y = f32::MAX;
                    let mut max_x = f32::MIN;
                    let mut max_y = f32::MIN;
                    for (x, y) in points.iter() {
                        min_x = min_x.min(*x);
                        min_y = min_y.min(*y);
                        max_x = max_x.max(*x);
                        max_y = max_y.max(*y);
                    }
                    return CanvasVector::new((max_x - min_x).max(1.0), (max_y - min_y).max(1.0));
                }
                CanvasVector::new(base_size.0.max(1.0), base_size.1.max(1.0))
            }
            ItemKind::Frame { base_size, .. } => {
                CanvasVector::new(base_size.0.max(1.0), base_size.1.max(1.0))
            }
            ItemKind::Chart { base_size, .. } => {
                CanvasVector::new(base_size.0.max(1.0), base_size.1.max(1.0))
            }
            // 墨迹：base_size 取中心线点 AABB（与线性对象同约定；笔宽超出部分由
            // bounding_rect/hit-test 的 slop 容忍，变换框略小于最粗处可接受）。
            ItemKind::Freedraw { points, .. } => {
                if points.is_empty() {
                    return CanvasVector::new(1.0, 1.0);
                }
                let mut min_x = f32::MAX;
                let mut min_y = f32::MAX;
                let mut max_x = f32::MIN;
                let mut max_y = f32::MIN;
                for (x, y) in points.iter() {
                    min_x = min_x.min(*x);
                    min_y = min_y.min(*y);
                    max_x = max_x.max(*x);
                    max_y = max_y.max(*y);
                }
                CanvasVector::new((max_x - min_x).max(1.0), (max_y - min_y).max(1.0))
            }
        }
    }

    /// 构造 ItemLocal → Canvas 的仿射变换。
    ///
    /// 局部坐标系的原点 (0,0) 对应 item 的 `transform.pos`，正 X 向右、正 Y 向下。
    /// 该变换已应用 `flip`、`scale`、`rotation`，因此用其逆变换把画布点变到局部空间后，
    /// 用 `base_size()` 做轴对齐测试即可正确处理旋转后的命中。
    pub fn local_to_canvas(&self) -> ItemLocalToCanvas {
        // 顺序：先翻转/缩放（绕局部中点），再旋转（绕局部原点），再平移到 pos
        let base = self.base_size();
        let mut t = ItemLocalToCanvas::identity();

        // 1) flip（绕局部中点镜像：scale 后平移补偿 base，使翻转绕 (base/2) 进行）
        let sx = if self.transform.flip_h { -1.0 } else { 1.0 };
        let sy = if self.transform.flip_v { -1.0 } else { 1.0 };
        if sx != 1.0 || sy != 1.0 {
            t = t.then_scale(sx, sy);
            let tx = if self.transform.flip_h { base.x } else { 0.0 };
            let ty = if self.transform.flip_v { base.y } else { 0.0 };
            if tx != 0.0 || ty != 0.0 {
                t = t.then_translate(CanvasVector::new(tx, ty));
            }
        }

        // 2) scale（局部尺寸缩放）
        if self.transform.scale.x != 1.0 || self.transform.scale.y != 1.0 {
            t = t.then_scale(self.transform.scale.x, self.transform.scale.y);
        }

        // 3) 旋转（绕局部原点）
        if self.transform.rotation != 0.0 {
            t = t.then_rotate(euclid::Angle::radians(self.transform.rotation));
        }

        // 4) 平移到 pos
        t = t.then_translate(self.transform.pos);

        t
    }

    /// 画布点是否落在 item 内（OBB 命中，正确处理旋转/翻转/缩放；
    /// 线类改为点到线段距离命中）。
    pub fn contains_canvas_point(&self, canvas_pos: CanvasPoint) -> bool {
        self.contains_canvas_point_with_route(canvas_pos, None)
    }

    /// 同 [`Self::contains_canvas_point`]，但 elbow 项可注入 **Scene 感知的完整
    /// 路由**（含障碍避让，`Scene::elbow_route_local` 产物）。命中与渲染必须走
    /// 同一条路径（同源不变量）——`interaction.rs` 的场景命中入口恒注入；无注入
    /// （边缘路径）时退化为无障碍 fallback 路由，仅在无障碍时与渲染逐点一致。
    pub fn contains_canvas_point_with_route(
        &self,
        canvas_pos: CanvasPoint,
        elbow_route: Option<&[(f32, f32)]>,
    ) -> bool {
        // 画框不参与内容命中：仅边框命中（见 [`Item::frame_border_hit`]），内容穿透到下层。
        if self.is_frame() {
            return false;
        }
        let inv = match self.local_to_canvas().inverse() {
            Some(inv) => inv,
            None => return false,
        };
        let local = inv.transform_point(canvas_pos);
        // 墨迹：命中 = 到中心线任一段的距离 ≤ 该段半宽 + 少量容差（细笔也点得中）。
        // 半宽 = stroke_width × 相邻两点较大乘子 × 0.5；逆变换已消化旋转/缩放/翻转。
        if let ItemKind::Freedraw {
            points,
            pressures,
            stroke_width,
            ..
        } = &self.kind
        {
            if points.len() < 2 {
                // 退化：单点墨迹按点距命中。
                return points
                    .first()
                    .map(|&p| dist_point_segment(local, p, p) <= HIT_SLOP)
                    .unwrap_or(false);
            }
            let half_at = |i: usize| -> f32 {
                pressures
                    .get(i)
                    .copied()
                    .map(|pr| pr * stroke_width * 0.5)
                    .unwrap_or(0.0)
            };
            for i in 0..points.len() - 1 {
                let half = half_at(i).max(half_at(i + 1));
                if dist_point_segment(local, points[i], points[i + 1]) <= half + HIT_SLOP {
                    return true;
                }
            }
            return false;
        }
        if let ItemKind::Shape {
            shape_type,
            points,
            stroke,
            closed,
            curve_type,
            elbow_mid_offset,
            elbow_axis,
            fixed_segments,
            roundness,
            ..
        } = &self.kind
        {
            if matches!(shape_type, ShapeType::Polyline | ShapeType::Elbow) {
                // 线类命中：点到任一（采样后）线段距离 ≤ max(线宽, 6.0)。
                // 旋转/缩放由逆变换处理；曲线先经 Catmull-Rom 采样成折线再测距。
                let threshold = stroke.width.max(6.0);
                if points.len() >= 2 {
                    let pts = match shape_type {
                        ShapeType::Elbow => {
                            // elbow 路由（plan #24 阶段 C）：优先注入的 Scene 完整
                            // 路由（含障碍避让），否则无障碍 fallback；倒角与渲染
                            // 同源（plan #23），圆过的角也要点得中。
                            let base = match elbow_route {
                                Some(r) if r.len() >= 2 => r.to_vec(),
                                _ => elbow_route_fallback(
                                    points,
                                    *elbow_mid_offset,
                                    elbow_axis_effective(points, *elbow_axis),
                                    fixed_segments,
                                ),
                            };
                            let size = self.base_size();
                            let r = roundness_radius((size.x, size.y), *roundness);
                            if r > 1e-3 {
                                round_orthogonal_corners(&base, false, r)
                            } else {
                                base
                            }
                        }
                        _ => match curve_type {
                            CurveType::Curved => {
                                catmull_rom_polyline(points, *closed, CURVE_SAMPLES)
                            }
                            CurveType::Straight => points.clone(),
                        },
                    };
                    let seg_hit = pts
                        .windows(2)
                        .any(|seg| dist_point_segment(local, seg[0], seg[1]) <= threshold);
                    if seg_hit {
                        return true;
                    }
                    // 闭合图形：命中多边形内部也算（填充区域可点选）
                    if *closed && point_in_polygon((local.x, local.y), &pts) {
                        return true;
                    }
                }
                return false;
            }
        }
        let size = self.base_size();
        // 局部空间下的命中矩形：[0, size.x] x [0, size.y]
        local.x >= 0.0 && local.x <= size.x && local.y >= 0.0 && local.y <= size.y
    }

    /// Item 在画布空间下的轴对齐包围盒（用于粗剔除；旋转后的精确命中应走
    /// [`contains_canvas_point`]）。
    pub fn bounding_rect(&self) -> CanvasRect {
        let size = self.base_size();
        // 取 4 个局部角点变换到画布空间，再求 AABB
        let corners = [
            euclid::Point2D::<_, ItemLocalSpace>::origin(),
            euclid::Point2D::new(size.x, 0.0),
            euclid::Point2D::new(0.0, size.y),
            euclid::Point2D::new(size.x, size.y),
        ];
        let to_canvas = self.local_to_canvas();
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        for c in corners.iter() {
            let p = to_canvas.transform_point(*c);
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        }
        CanvasRect::new(
            euclid::Point2D::new(min_x, min_y),
            euclid::Size2D::new(max_x - min_x, max_y - min_y),
        )
    }

    /// 4 个角点（画布空间），按 TopLeft / TopRight / BottomLeft / BottomRight 顺序。
    /// 用于变换手柄绘制与命中。
    ///
    /// ⚠️ **不是环形顺序**（第 3 个是 BL 而非 BR）：直接按此顺序连多边形会画成
    /// 交叉四边形。要画轮廓请用 [`Item::canvas_corners_ring`]。
    pub fn canvas_corners(&self) -> [CanvasPoint; 4] {
        let size = self.base_size();
        let to_canvas = self.local_to_canvas();
        [
            to_canvas.transform_point(euclid::Point2D::<_, ItemLocalSpace>::origin()),
            to_canvas.transform_point(euclid::Point2D::new(size.x, 0.0)),
            to_canvas.transform_point(euclid::Point2D::new(0.0, size.y)),
            to_canvas.transform_point(euclid::Point2D::new(size.x, size.y)),
        ]
    }

    /// 同 [`Item::canvas_corners`]，但重排为**环形顺序** TL → TR → BR → BL，
    /// 可直接用于连多边形（`Shape::convex_polygon` `PathShape::closed_line` 等）。
    pub fn canvas_corners_ring(&self) -> [CanvasPoint; 4] {
        let c = self.canvas_corners();
        // canvas_corners 是 [TL, TR, BL, BR] → 环形 [TL, TR, BR, BL]
        [c[0], c[1], c[3], c[2]]
    }

    /// 视觉中心（4 角点平均，旋转/翻转/缩放均计入）。
    pub fn canvas_center(&self) -> CanvasPoint {
        let c = self.canvas_corners();
        CanvasPoint::new(
            (c[0].x + c[1].x + c[2].x + c[3].x) * 0.25,
            (c[0].y + c[1].y + c[2].y + c[3].y) * 0.25,
        )
    }

    /// 「未旋转外框」左上角的画布坐标（`update` 的 `x`/`y` 语义，Excalidraw 同款）：
    /// 视觉中心减去缩放后 `base_size` 的一半。绕中心旋转不改变它；未旋转时等于
    /// `transform.pos`。
    pub fn unrotated_top_left(&self) -> CanvasPoint {
        let center = self.canvas_center();
        let size = self.base_size();
        CanvasPoint::new(
            center.x - size.x * self.transform.scale.x * 0.5,
            center.y - size.y * self.transform.scale.y * 0.5,
        )
    }

    /// 返回把旋转角设为绝对 `rotation`（弧度）后的 transform：绕视觉中心旋转并
    /// 补偿 `pos`（`local_to_canvas` 的旋转绕局部原点，直接改会让元素跳位；同
    /// GUI 旋转拖拽 / 双击复位）。
    pub fn transform_with_rotation(&self, rotation: f32) -> Transform {
        let before = self.canvas_center();
        let mut probe = self.clone();
        probe.transform.rotation = rotation;
        let after = probe.canvas_center();
        let mut tf = probe.transform;
        tf.pos += before - after;
        tf
    }

    /// 返回把未旋转外框左上角移到 `(x, y)`（`None` 分量保持现值）后的 transform；
    /// 保持当前旋转/翻转/缩放（只平移 `pos`）。
    pub fn transform_with_top_left(&self, x: Option<f32>, y: Option<f32>) -> Transform {
        let current = self.unrotated_top_left();
        let target = CanvasPoint::new(x.unwrap_or(current.x), y.unwrap_or(current.y));
        let mut tf = self.transform;
        tf.pos += target - current;
        tf
    }

    /// 当前生效的裁剪区域（原图像素坐标）；未裁剪时为整图。
    ///
    /// 即画面上**实际可见**的那块原图区域。应用裁剪时 `transform.scale` 会同步按
    /// 裁剪比例缩小，因此 item 的显示尺寸始终等于该区域的像素尺寸。
    pub fn current_crop(&self) -> Option<CropRect> {
        let (ow, oh) = self.original_pixel_size()?;
        match &self.kind {
            ItemKind::Pixmap { crop: Some(c), .. } => Some(*c),
            ItemKind::Pixmap { crop: None, .. } => Some(CropRect::new(0.0, 0.0, ow, oh)),
            _ => None,
        }
    }

    /// 裁剪框 4 角（画布空间），按**环形顺序** TL → TR → BR → BL。
    ///
    /// `crop` 以原图像素为单位（见 [`CropRect`]），但归一化基准是
    /// [`Item::current_crop`]（**当前可见区域**）而非整图——应用裁剪后
    /// `transform.scale` 已按裁剪比例缩小，若仍以整图为基准会二次缩放，
    /// 裁剪框比图片小一圈。以当前可见区域为基准，`crop == current_crop()`
    /// 时裁剪框与图片重合。
    ///
    /// 归一化后再走完整的 [`Item::local_to_canvas`]，旋转/缩放/翻转下裁剪框
    /// 会**跟随 item 一起变换**。
    ///
    /// ⚠️ 不要用画布 AABB 对 crop 做线性插值来定位裁剪框——AABB 在旋转下会膨胀，
    /// 且轴对齐插值不含旋转，裁剪框会与图片错位（历史 bug）。
    ///
    /// 非 Pixmap 或尺寸退化时返回 `None`。
    pub fn crop_corners(&self, crop: CropRect) -> Option<[CanvasPoint; 4]> {
        let base = self.current_crop()?;
        let size = self.base_size();
        if base.width <= 0.0 || base.height <= 0.0 || size.x <= 0.0 || size.y <= 0.0 {
            return None;
        }
        let to_canvas = self.local_to_canvas();
        let local = |u: f32, v: f32| {
            to_canvas.transform_point(euclid::Point2D::<_, ItemLocalSpace>::new(
                u * size.x,
                v * size.y,
            ))
        };
        let (u0, v0) = (
            (crop.x - base.x) / base.width,
            (crop.y - base.y) / base.height,
        );
        let (u1, v1) = (
            (crop.x + crop.width - base.x) / base.width,
            (crop.y + crop.height - base.y) / base.height,
        );
        Some([local(u0, v0), local(u1, v0), local(u1, v1), local(u0, v1)])
    }

    /// 画布坐标 → 原图像素坐标（裁剪框拖拽用的逆变换）。
    ///
    /// 是 [`Item::crop_corners`] 的逆运算：先逆变换回 item 局部空间，按 `base_size`
    /// 归一化，再映射回 [`Item::current_crop`] 坐标系。结果可能落在当前可见区域
    /// 之外（拖到图外时），由调用方 clamp。
    pub fn canvas_to_crop_pixel(&self, canvas_pos: CanvasPoint) -> Option<(f32, f32)> {
        let base = self.current_crop()?;
        let inv = self.local_to_canvas().inverse()?;
        let size = self.base_size();
        if base.width <= 0.0 || base.height <= 0.0 || size.x <= 0.0 || size.y <= 0.0 {
            return None;
        }
        let local = inv.transform_point(canvas_pos);
        Some((
            base.x + local.x / size.x * base.width,
            base.y + local.y / size.y * base.height,
        ))
    }

    /// 应用裁剪后的 transform：使裁剪区域在画布上的**位置与尺寸保持不变**。
    ///
    /// 裁剪语义（与渲染端 UV 计算一致）：item 局部空间 `[0, size]²` 经 UV 映射到
    /// 原图的 `crop` 子区域，因此局部坐标 ℓ 对应原图像素
    /// `crop.x + ℓ / size * crop.width`。由此：
    /// - 新缩放 = 旧缩放 × (`crop` / 当前可见区域)，不是除以整图尺寸——
    ///   否则对**已裁剪过的图片**二次裁剪会再缩小一次（历史 bug）
    /// - 新 `pos` = 让局部原点落在 `crop` 左上角的画布位置（含旋转/翻转）
    ///
    /// 返回的新 transform 保持 `rotation` / `flip_*` 不变。非 Pixmap 或尺寸
    /// 退化时返回 `None`。
    pub fn transform_after_crop(&self, crop: CropRect) -> Option<Transform> {
        let base = self.current_crop()?;
        let size = self.base_size();
        if base.width <= 0.0
            || base.height <= 0.0
            || size.x <= 0.0
            || size.y <= 0.0
            || crop.width <= 0.0
            || crop.height <= 0.0
        {
            return None;
        }
        let old = self.transform;
        let new_scale = CanvasVector::new(
            old.scale.x * (crop.width / base.width),
            old.scale.y * (crop.height / base.height),
        );

        // crop 左上角在局部空间的坐标（注意基准是 base，不是整图）
        let u = (crop.x - base.x) / base.width * size.x;
        let v = (crop.y - base.y) / base.height * size.y;
        let crop_tl_canvas = self
            .local_to_canvas()
            .transform_point(euclid::Point2D::<_, ItemLocalSpace>::new(u, v));

        // 新 transform 下局部原点的画布位置（scale 已变、pos 置零）
        let mut probe = self.clone();
        probe.transform.scale = new_scale;
        probe.transform.pos = CanvasVector::zero();
        let new_origin_canvas = probe
            .local_to_canvas()
            .transform_point(euclid::Point2D::<_, ItemLocalSpace>::origin());

        Some(Transform {
            pos: CanvasVector::new(
                crop_tl_canvas.x - new_origin_canvas.x,
                crop_tl_canvas.y - new_origin_canvas.y,
            ),
            scale: new_scale,
            rotation: old.rotation,
            flip_h: old.flip_h,
            flip_v: old.flip_v,
        })
    }

    /// 「重置图片」后的目标 transform：恢复完整原图（调用方配套把 `crop` 置 `None`），
    /// 并将 `rotation` / `flip_h` / `flip_v` 归零。
    ///
    /// 几何保证：
    /// - 以**重置前可见区域（当前 quad 选框）的中心**在画布上的位置为锚点——恢复完整
    ///   原图、去翻转并正立后，原先可见内容的中心不跑位，原图围绕它向外展开；
    /// - `scale` 沿用 [`Self::transform_after_crop`] 展开整图的比例（即反推回未裁剪时的
    ///   等效缩放），**不恢复到 `scale = 1.0`**，避免大图按原图像素 1:1 瞬间撑满画布。
    ///
    /// 非 Pixmap 或尺寸退化时返回 `None`。
    pub fn reset_pixmap_transform(&self) -> Option<Transform> {
        let (ow, oh) = self.original_pixel_size()?;
        let full = CropRect::new(0.0, 0.0, ow, oh);
        let expanded = self.transform_after_crop(full)?;

        // 局部 quad 即 [0, base_size]²（base_size = 原图像素尺寸），当前可见区域中心为 (ow/2, oh/2)。
        let center_local = euclid::Point2D::<f32, ItemLocalSpace>::new(ow * 0.5, oh * 0.5);
        let center_canvas = self
            .local_to_canvas()
            .transform_point(center_local)
            .to_vector();

        let target = Transform {
            pos: CanvasVector::zero(),
            scale: expanded.scale,
            rotation: 0.0,
            flip_h: false,
            flip_v: false,
        };
        let mut probe_target = self.clone();
        probe_target.transform = target;
        // pos = 0 时 local_to_canvas 是纯线性部分（不含平移），求值即局部中心的相对偏移。
        let center_offset = probe_target
            .local_to_canvas()
            .transform_point(center_local)
            .to_vector();

        Some(Transform {
            pos: center_canvas - center_offset,
            ..target
        })
    }

    /// 是否存在可被右键「重置图片」恢复的属性偏离：
    /// 裁剪 `crop`、水平/垂直翻转、旋转、不透明度偏离 1.0、灰度。
    ///
    /// 不含显示缩放 `scale` 与存储字节编码格式（两者不属于可无损重置的变换属性）。
    pub fn pixmap_needs_reset(&self) -> bool {
        match &self.kind {
            ItemKind::Pixmap {
                opacity,
                grayscale,
                crop,
                ..
            } => {
                crop.is_some()
                    || *grayscale
                    || (*opacity - 1.0).abs() > 1e-6
                    || self.transform.flip_h
                    || self.transform.flip_v
                    || self.transform.rotation.abs() > 1e-6
            }
            _ => false,
        }
    }

    /// Pixmap 的原始像素尺寸 `(w, h)`；非 Pixmap 或尺寸退化时返回 `None`。
    pub fn original_pixel_size(&self) -> Option<(f32, f32)> {
        match &self.kind {
            ItemKind::Pixmap { original_size, .. } => {
                let (w, h) = (original_size.0 as f32, original_size.1 as f32);
                if w > 0.0 && h > 0.0 {
                    Some((w, h))
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

/// 曲线（Curved）每段的采样点数；16 足够平滑且廉价。
pub const CURVE_SAMPLES: usize = 16;

/// 墨迹命中容差（画布单位）：在逐点半宽之外额外放宽，保证细笔/收笔处也点得中。
const HIT_SLOP: f32 = 3.0;

/// 单段 Catmull-Rom 插值点（标准 α=0.5 的 centripetal 近似）。
fn catmull_rom_point(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    t: f32,
) -> (f32, f32) {
    let t2 = t * t;
    let t3 = t2 * t;
    let x = 0.5
        * ((2.0 * p1.0)
            + (-p0.0 + p2.0) * t
            + (2.0 * p0.0 - 5.0 * p1.0 + 4.0 * p2.0 - p3.0) * t2
            + (-p0.0 + 3.0 * p1.0 - 3.0 * p2.0 + p3.0) * t3);
    let y = 0.5
        * ((2.0 * p1.1)
            + (-p0.1 + p2.1) * t
            + (2.0 * p0.1 - 5.0 * p1.1 + 4.0 * p2.1 - p3.1) * t2
            + (-p0.1 + 3.0 * p1.1 - 3.0 * p2.1 + p3.1) * t3);
    (x, y)
}

/// 圆角矩形的每个角的采样段数。8 段在常见缩放下已看不出折角。
pub const ROUNDED_CORNER_SEGMENTS: usize = 8;

/// 圆角半径（局部坐标）：`min(w, h) × roundness × 0.5`，不超过短边的一半。
/// 矩形族与 elbow 折线（plan #23）共用同一比例语义——同一个 roundness 档位
/// （None/S/M/L/XL）在两类对象上观感一致。
pub fn roundness_radius(base_size: (f32, f32), roundness: f32) -> f32 {
    let short = base_size.0.min(base_size.1).max(0.0);
    (short * roundness * 0.5).clamp(0.0, short / 2.0)
}

/// 手绘风轮廓分段（2026-10-01）：直边与圆角分开表达。渲染层（binary
/// `ui::stylers`）据此对直边与角弧**分别**施加抖动——角弧是单条贝塞尔
/// （控制点抖、端点钉死），直边走逐边抖动，相邻段共用同一端点坐标，天然无缝。
///
/// 此前圆角渲染把弧采样点与直边端点混成一个点环喂给均匀 Catmull-Rom：
/// 直边仅 1 条长段、弧 `ROUNDED_CORNER_SEGMENTS` 条 ~0.2r 短段，间距极不
/// 均匀，交界点控制柄 `|p2−p0|/6` 被直边撑到弧段长的数倍，曲线在交界处
/// 甩出鼓包/回头环（小尺寸尤甚）。rough.js/Excalidraw 从不这样喂曲线——
/// 其圆角矩形是 `path()` 的 4×L + 4×Q，Q 控制点恰在直角顶点上。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OutlineSeg {
    /// 直线段 `a → b`。
    Line { a: (f32, f32), b: (f32, f32) },
    /// 圆角：切点 `p_in → p_out`，`vertex` 为直角顶点（二次近似弧的控制点），
    /// `center` / `radius` 供点列扁平化时重采样圆弧（与命中测试同源）。
    Corner {
        p_in: (f32, f32),
        vertex: (f32, f32),
        p_out: (f32, f32),
        center: (f32, f32),
        radius: f32,
    },
}

/// 单个可倒角拐角的切线几何（`orthogonal_outline_segments` 的内部中间结构）。
struct CornerGeom {
    p_in: (f32, f32),
    vertex: (f32, f32),
    p_out: (f32, f32),
    center: (f32, f32),
    radius: f32,
}

impl CornerGeom {
    fn to_seg(&self) -> OutlineSeg {
        OutlineSeg::Corner {
            p_in: self.p_in,
            vertex: self.vertex,
            p_out: self.p_out,
            center: self.center,
            radius: self.radius,
        }
    }
}

/// 无倒角轮廓的纯直边分段（退化兜底：`n < 2` 或 `radius ≈ 0`）。
fn polygon_lines(pts: &[(f32, f32)], closed: bool) -> Vec<OutlineSeg> {
    let n = pts.len();
    if n < 2 {
        return Vec::new();
    }
    let leg_count = if closed { n } else { n - 1 };
    (0..leg_count)
        .map(|j| OutlineSeg::Line {
            a: pts[j],
            b: pts[(j + 1) % n],
        })
        .collect()
}

/// [`round_orthogonal_corners`] 的段形式：同样的拐角判定 / 全局半径 cap /
/// 逐角钳制，但输出"直边 + 圆角"段列表而非采样点环。渲染层用它对手绘风
/// 圆角做分段抖动；命中测试仍走 [`round_orthogonal_corners`] 的点列扁平化
/// （两函数共享全部几何推导，保证"看着圆过的角一定点得中"）。
///
/// 段按路径顺序排列且首尾相接：`Line.b` / `Corner.p_out` 恒等于下一段起点；
/// 闭合链的收尾 `Line` 指回首段起点，开放链首末点是路径端点、不倒角。
pub fn orthogonal_outline_segments(
    pts: &[(f32, f32)],
    closed: bool,
    radius: f32,
) -> Vec<OutlineSeg> {
    let n = pts.len();
    if n < 2 {
        return Vec::new();
    }
    let leg_count = if closed { n } else { n - 1 };
    if radius <= 1e-3 {
        return polygon_lines(pts, closed);
    }
    let wrap = |i: i64| -> (f32, f32) { pts[(i.rem_euclid(n as i64)) as usize] };
    let is_corner = |i: usize| closed || (i > 0 && i + 1 < n);
    let roundable = |i: usize| -> bool {
        if !is_corner(i) {
            return false;
        }
        let v = pts[i];
        let (prev, next) = if closed {
            (wrap(i as i64 - 1), wrap(i as i64 + 1))
        } else {
            (pts[i - 1], pts[i + 1])
        };
        let (d_in, d_out) = ((v.0 - prev.0, v.1 - prev.1), (next.0 - v.0, next.1 - v.1));
        let (lin, lout) = (d_in.0.hypot(d_in.1), d_out.0.hypot(d_out.1));
        lin >= 1e-3
            && lout >= 1e-3
            && (d_in.0 * d_out.0 + d_in.1 * d_out.1).abs() <= 1e-3 * lin * lout
    };
    // 全局半径 cap：段被几个可倒角拐角共用，就除以几（两端共用 ≤ 半段长，
    // 单端 ≤ 全段长）；退化段不参与（其端点拐角由逐角 min 兜底）。
    let mut radius = radius;
    for j in 0..leg_count {
        let a = pts[j];
        let b = pts[(j + 1) % n];
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        if len < 1.0 {
            continue;
        }
        let mut k = 0;
        if roundable(j) {
            k += 1;
        }
        if roundable((j + 1) % n) {
            k += 1;
        }
        if k > 0 {
            radius = radius.min(len / k as f32);
        }
    }
    // 逐角切线几何（表达式与旧实现逐字一致，保证扁平化点列逐位不变）
    let geom: Vec<Option<CornerGeom>> = (0..n)
        .map(|i| {
            if !roundable(i) {
                return None;
            }
            let v = pts[i];
            let (prev, next) = if closed {
                (wrap(i as i64 - 1), wrap(i as i64 + 1))
            } else {
                (pts[i - 1], pts[i + 1])
            };
            let (d_in, d_out) = ((v.0 - prev.0, v.1 - prev.1), (next.0 - v.0, next.1 - v.1));
            let (lin, lout) = (d_in.0.hypot(d_in.1), d_out.0.hypot(d_out.1));
            let r = radius.min(lin / 2.0).min(lout / 2.0);
            let u_in = (d_in.0 / lin, d_in.1 / lin);
            let u_out = (d_out.0 / lout, d_out.1 / lout);
            Some(CornerGeom {
                p_in: (v.0 - u_in.0 * r, v.1 - u_in.1 * r),
                vertex: v,
                p_out: (v.0 + u_out.0 * r, v.1 + u_out.1 * r),
                center: (v.0 + (u_out.0 - u_in.0) * r, v.1 + (u_out.1 - u_in.1) * r),
                radius: r,
            })
        })
        .collect();
    let mut segs: Vec<OutlineSeg> = Vec::with_capacity(leg_count * 2);
    if closed {
        for i in 0..n {
            if let Some(g) = &geom[i] {
                segs.push(g.to_seg());
            }
            let j = (i + 1) % n;
            let a = geom[i].as_ref().map(|g| g.p_out).unwrap_or(pts[i]);
            let b = geom[j].as_ref().map(|g| g.p_in).unwrap_or(pts[j]);
            segs.push(OutlineSeg::Line { a, b });
        }
    } else {
        for j in 0..n - 1 {
            // 腿 j 起点侧的拐角先于腿入列（路径顺序）
            if j >= 1 {
                if let Some(g) = &geom[j] {
                    segs.push(g.to_seg());
                }
            }
            let a = if j >= 1 {
                geom[j].as_ref().map(|g| g.p_out).unwrap_or(pts[j])
            } else {
                pts[0]
            };
            let b = if j < n - 2 {
                geom[j + 1].as_ref().map(|g| g.p_in).unwrap_or(pts[j + 1])
            } else {
                pts[j + 1]
            };
            segs.push(OutlineSeg::Line { a, b });
        }
    }
    segs
}

/// 把轮廓段扁平化为采样点列（[`round_orthogonal_corners`] 的实现体）。
/// 弧段按 [`ROUNDED_CORNER_SEGMENTS`] 段重采样（与旧实现同公式、同起止角，
/// 输出与重构前的点列逐位一致）；相邻段共享端点按精确相等去重。
fn flatten_outline_segments(segs: &[OutlineSeg], closed: bool) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::new();
    for seg in segs {
        match *seg {
            OutlineSeg::Line { a, b } => {
                if out.is_empty() {
                    out.push(a);
                }
                if out.last() != Some(&b) {
                    out.push(b);
                }
            }
            OutlineSeg::Corner {
                p_in,
                p_out,
                center,
                radius,
                ..
            } => {
                if out.last() != Some(&p_in) {
                    out.push(p_in);
                }
                let a0 = (p_in.1 - center.1).atan2(p_in.0 - center.0);
                let mut delta = (p_out.1 - center.1).atan2(p_out.0 - center.0) - a0;
                while delta > std::f32::consts::PI {
                    delta -= std::f32::consts::TAU;
                }
                while delta < -std::f32::consts::PI {
                    delta += std::f32::consts::TAU;
                }
                for s in 1..ROUNDED_CORNER_SEGMENTS {
                    let a = a0 + delta * (s as f32 / ROUNDED_CORNER_SEGMENTS as f32);
                    out.push((center.0 + radius * a.cos(), center.1 + radius * a.sin()));
                }
                if out.last() != Some(&p_out) {
                    out.push(p_out);
                }
            }
        }
    }
    // 闭合环的收尾线指回首点，去掉重复（与旧实现一致：环不重复首点）
    if closed && out.len() > 1 && out.last() == out.first() {
        out.pop();
    }
    out
}

/// 正交折线的倒角后处理（plan #23）：每个 90° 拐角按 [`ROUNDED_CORNER_SEGMENTS`]
/// 段圆弧替换。半径与矩形族同语义——**全部拐角同一个半径**：先按各段的约束
/// （一端拐角 ≤ 段长、两端拐角 ≤ 段长一半）求全局 cap，再统一使用（2026-09-25
/// 七次验收反馈：此前逐角独立钳制，多顶点 elbow 派生路径的短小段会把相邻拐角
/// 压成小半径，同一线上出现大小不一的圆角）。个别退化段（<1px）不参与 cap，
/// 其相邻拐角由逐角 min 兜底。输入须是横平竖直、无连续重复点的折线（elbow
/// 派生路径满足）；退化/非正交拐角原样通过。开放链首末点是路径端点、不倒角；
/// 闭合链环绕取邻。输出未闭合——闭合由调用方按 `is_closed` 处理（与圆角矩形
/// 轮廓同约定）。命中测试（[`Item::contains_canvas_point`]）与渲染（binary 层
/// `ui::stylers`）共用此函数，保证"看着圆过的角一定点得中"。
pub fn round_orthogonal_corners(pts: &[(f32, f32)], closed: bool, radius: f32) -> Vec<(f32, f32)> {
    if pts.len() < 2 || radius <= 1e-3 {
        return pts.to_vec();
    }
    flatten_outline_segments(&orthogonal_outline_segments(pts, closed, radius), closed)
}

/// 把控制点采样成折线。开曲线端点用 clamp（首/末点复制）；闭曲线用环绕索引。
///
/// 命中测试（[`Item::contains_canvas_point`]）与渲染（`binary` 层 `ui::stylers`）
/// 共用此函数——两者必须采出同一条曲线，否则"看起来点在曲线上"却点不中。
pub fn catmull_rom_polyline(pts: &[(f32, f32)], closed: bool, samples: usize) -> Vec<(f32, f32)> {
    let n = pts.len();
    if n < 2 || (!closed && n == 2) {
        return pts.to_vec();
    }
    // 验收反馈 #4-1：自动闭合是"端点吸附至起点重合 + closed 标志"（保留两个端点
    // 供拖开解闭合），但闭合样条按重合两点采样会在接缝处产生零长段 → 反向环。
    // 首尾精确重合时视作**一个点**：去掉重复尾点再采样。
    if closed && pts[0] == pts[n - 1] {
        return catmull_rom_polyline(&pts[..n - 1], true, samples);
    }
    let seg_count = if closed { n } else { n - 1 };
    let mut out = Vec::with_capacity(seg_count * samples + 1);
    for i in 0..seg_count {
        let p0 = if closed {
            pts[(i as isize - 1).rem_euclid(n as isize) as usize]
        } else {
            pts[i.saturating_sub(1)]
        };
        let p1 = pts[i % n];
        let p2 = pts[(i + 1) % n];
        let p3 = if closed {
            pts[(i + 2) % n]
        } else {
            pts[(i + 2).min(n - 1)]
        };
        for s in 0..samples {
            let t = s as f32 / samples as f32;
            out.push(catmull_rom_point(p0, p1, p2, p3, t));
        }
    }
    out.push(pts[if closed { 0 } else { n - 1 }]);
    out
}

/// elbow 直角折线展开（居中）：`elbow_polyline_offset` 偏移为 0、取向按几何推断
/// 的薄封装（测试便捷入口；生产路径一律经 `elbow_axis_effective` 显式取向）。
pub fn elbow_polyline(pts: &[(f32, f32)]) -> Vec<(f32, f32)> {
    elbow_polyline_offset(pts, 0.0, elbow_axis_infer(pts))
}

/// **elbow 路由函数**（plan #24 首版 = 确定性 L/Z/S 规则；阶段 C 换 A* 避障）：
/// 两端点 + bar 偏移 + 取向 → 正交路径点列，是 `ShapeType::Elbow` 唯一的派生几何源
/// （命中 / 渲染 / 手柄 / 导出全消费它——两边必须算出同一条路径，否则"看着在
/// 线上"却点不中）。把两端点展开成「短腿 → 中间正交 bar → 短腿」的 3 段正交折线，
/// bar 垂直于取向轴，从连线中点平移 `offset`（局部坐标，有符号）。
///
/// 取向 `axis` 由 [`elbow_axis_effective`] 解析（绑定锚点优先 / 无绑定滞回）后传入：
/// `HorizontalFirst` = 首段水平（bar 为垂直段）；`VerticalFirst` = 首段垂直（bar 为
/// 水平段）。取向在端点变化的变更点解析并写回存储字段，本函数**只消费不解析**——
/// 这是 plan #21 DP-B 的核心：历史上按 `|dx| <= |dy|` 即时选轴，两端点连线跨过
/// 对角线时整条路径 90° 跳变，绑定连线被拖动的图形时会破坏流程图结构；改为显式
/// 取向后，对角线附近的路径由滞回状态钉住。
///
/// `offset` 是拖 bar 的用户意图（存储原值不 clamp）：端点移动 / 绑定重算后 bar 相对
/// 位置保持；仅当 bar 越过任一端点时由 clamp 收到两端点之间，走线恒为干净 Z 形、
/// 不出回钩。`offset = 0` 退化为居中 Z（与历史 [`elbow_polyline`] 完全一致）。
///
/// 仅两点线性对象有意义（其余长度原样返回）；首/末点保持与输入一致，退化（近水平/
/// 垂直）时直接返回直线，避免零长段干扰箭头方向与命中。
pub fn elbow_polyline_offset(pts: &[(f32, f32)], offset: f32, axis: ElbowAxis) -> Vec<(f32, f32)> {
    if pts.len() != 2 {
        return pts.to_vec();
    }
    let (a, b) = (pts[0], pts[1]);
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    const EPS: f32 = 1e-3;
    if dx.abs() < EPS || dy.abs() < EPS {
        return vec![a, b];
    }
    match axis {
        ElbowAxis::HorizontalFirst => {
            // 水平先走：bar 为垂直段（x = 中点 x + offset），clamp 在两端点 x 之间。
            let mx = bar_axis((a.0 + b.0) * 0.5, offset, a.0, b.0);
            let mut out = vec![a, (mx, a.1), (mx, b.1), b];
            out.dedup(); // clamp 贴端点时可能产生重合点，去零长段（防箭头方向 NaN）
            out
        }
        ElbowAxis::VerticalFirst => {
            // 垂直先走：bar 为水平段（y = 中点 y + offset），clamp 在两端点 y 之间。
            let my = bar_axis((a.1 + b.1) * 0.5, offset, a.1, b.1);
            let mut out = vec![a, (a.0, my), (b.0, my), b];
            out.dedup();
            out
        }
    }
}

/// 滞回翻转系数（plan #21 DP-B）：仅当**另一轴**的 Δ 超出当前轴此倍数时才翻转
/// 取向。1.3 意味着对角线两侧各留 ±30% 的稳定带——拖动端点 / 绑定图形在对角线
/// 附近来回移动时取向不再振荡，也不再有"跨线即 90° 跳变"。
const ELBOW_FLIP_FACTOR: f32 = 1.3;

/// 按两端点几何即时推断取向（历史规则）：`|dx| <= |dy|` → 水平先走。
/// 仅作 `elbow_axis = None`（旧存档）的回退与新取向滞回的初始值。
pub fn elbow_axis_infer(pts: &[(f32, f32)]) -> ElbowAxis {
    if pts.len() == 2 {
        let dx = (pts[1].0 - pts[0].0).abs();
        let dy = (pts[1].1 - pts[0].1).abs();
        if dx > dy {
            return ElbowAxis::VerticalFirst;
        }
    }
    ElbowAxis::HorizontalFirst
}

/// elbow 消费方取向解析：直接读存储值，`None`（旧存档）按几何即时推断（历史
/// 规则，行为不变）。**不做任何翻转**——渲染 / 命中 / 手柄 / 导出对同一存储值
/// 必须得到同一路径；滞回翻转只发生在端点变化的变更点
/// （[`elbow_axis_hysteresis`]，由 `Scene::resolve_elbow_axis` 调用并写回）。
pub fn elbow_axis_effective(pts: &[(f32, f32)], stored: Option<ElbowAxis>) -> ElbowAxis {
    stored.unwrap_or_else(|| elbow_axis_infer(pts))
}

/// elbow 取向滞回解析（变更点专用）：`None`（旧档）按几何即时推断；`Some(current)`
/// 只有当**另一轴**的 Δ 超出当前轴 [`ELBOW_FLIP_FACTOR`] 倍时才翻转，对角线附近
/// 取向被当前状态钉住（拖动端点 / 绑定图形来回移动不振荡、不跨线跳变）。
///
/// 绑定锚点驱动的取向优先级更高（[`elbow_axis_from_anchor`]），不经本函数——
/// 锚点所在边决定走向，与两端点相对位置解耦。
pub fn elbow_axis_hysteresis(pts: &[(f32, f32)], stored: Option<ElbowAxis>) -> ElbowAxis {
    let Some(current) = stored else {
        return elbow_axis_infer(pts);
    };
    if pts.len() != 2 {
        return current;
    }
    let dx = (pts[1].0 - pts[0].0).abs();
    let dy = (pts[1].1 - pts[0].1).abs();
    match current {
        ElbowAxis::HorizontalFirst => {
            if dy > dx * ELBOW_FLIP_FACTOR {
                ElbowAxis::VerticalFirst
            } else {
                ElbowAxis::HorizontalFirst
            }
        }
        ElbowAxis::VerticalFirst => {
            if dx > dy * ELBOW_FLIP_FACTOR {
                ElbowAxis::HorizontalFirst
            } else {
                ElbowAxis::VerticalFirst
            }
        }
    }
}

/// 绑定锚点 → 取向（plan #21 DP-B）：锚点钉在目标形状局部包围盒（`size` 为
/// w×h）的哪条边上，连线就沿该边法线进/出——左/右边缘（法线水平）→
/// `HorizontalFirst`，上/下边缘（法线垂直）→ `VerticalFirst`。判定取锚点到四边
/// 的最近距离，对矩形 / 椭圆 / 菱形 / 文字容器等局部 AABB 语义统一成立。
///
/// 由此**结构走向与两端点相对位置解耦**：流程图连线拖动被绑图形无论拖到什么
/// 相对位置（Δ 关系如何翻转），首/末段始终垂直离开/进入边界，不再跳变。
pub fn elbow_axis_from_anchor(size: (f32, f32), anchor: (f32, f32)) -> ElbowAxis {
    let (w, h) = size;
    let (ax, ay) = anchor;
    let dist = (ax, w - ax, ay, h - ay); // 到左/右/上/下边的距离
    if dist.0.min(dist.1) <= dist.2.min(dist.3) {
        ElbowAxis::HorizontalFirst
    } else {
        ElbowAxis::VerticalFirst
    }
}

/// elbow 无障碍回退路由（`Scene` 不可达的消费方——命中测试兜底、导出边缘
/// 路径——用）：heading 由存储取向推导（末段与首段同轴同向，Z 拓扑），无障碍
/// 时与现行确定性 L/Z/S 逐点一致。Scene 感知的完整路由（含障碍避让、绑定锚点
/// heading）见 `Scene::elbow_route_local`。
pub fn elbow_route_fallback(
    points: &[(f32, f32)],
    offset: f32,
    axis: ElbowAxis,
    fixed_segments: &[crate::routing::ElbowFixedSegment],
) -> Vec<(f32, f32)> {
    if points.len() != 2 {
        return points.to_vec();
    }
    let (a, b) = (points[0], points[1]);
    let heading = match axis {
        ElbowAxis::HorizontalFirst => ((b.0 - a.0).signum(), 0.0),
        ElbowAxis::VerticalFirst => (0.0, (b.1 - a.1).signum()),
    };
    crate::routing::elbow_route(&crate::routing::ElbowRouteInput {
        start: a,
        end: b,
        start_heading: heading,
        end_heading: heading,
        start_bound: false,
        end_bound: false,
        offset,
        fixed_segments,
        obstacles: &[],
    })
}

/// bar 轴坐标 = 中点 + 偏移，clamp 在两端点（`p`/`q`）之间——bar 恒落在端点内侧，
/// 折线不出回钩。端点重算后偏移存原值、超界部分由这里兜底。
fn bar_axis(mid: f32, offset: f32, p: f32, q: f32) -> f32 {
    (mid + offset).clamp(p.min(q), p.max(q))
}

/// 射线法判断点是否在多边形内（局部坐标）。
fn point_in_polygon(p: (f32, f32), poly: &[(f32, f32)]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        if (a.1 > p.1) != (b.1 > p.1) {
            let x_intercept = a.0 + (p.1 - a.1) * (b.0 - a.0) / (b.1 - a.1);
            if p.0 < x_intercept {
                inside = !inside;
            }
        }
    }
    inside
}

/// 点到线段的最短距离（局部空间，供线类命中使用）。
fn dist_point_segment(
    p: euclid::Point2D<f32, ItemLocalSpace>,
    a: (f32, f32),
    b: (f32, f32),
) -> f32 {
    let a = euclid::Point2D::<_, ItemLocalSpace>::new(a.0, a.1);
    let b = euclid::Point2D::<_, ItemLocalSpace>::new(b.0, b.1);
    let ab = b - a;
    let ap = p - a;
    let len2 = ab.x * ab.x + ab.y * ab.y;
    if len2 <= f32::EPSILON {
        return ap.length();
    }
    let t = ((ap.x * ab.x + ap.y * ab.y) / len2).clamp(0.0, 1.0);
    let closest = a + ab * t;
    (p - closest).length()
}

/// 把画框几何调整为目标宽高比 `ratio = (w, h)`（侧栏比例预设与全局比例联动共用）。
/// 保持**有效长边**长度不变、另一边按比例缩放；以画框中心为锚点重算左上角，
/// scale 归一到 1、尺寸写进 base_size，使结果确定且后续手柄缩放从干净状态开始。
pub fn frame_geom_for_ratio(
    g: crate::commands::FrameGeom,
    ratio: (f32, f32),
) -> crate::commands::FrameGeom {
    let (ew, eh) = (g.base.0 * g.scale.0, g.base.1 * g.scale.1);
    let (cx, cy) = (g.pos.0 + ew / 2.0, g.pos.1 + eh / 2.0);
    let (rw, rh) = ratio;
    let long = ew.max(eh);
    let (nw, nh) = if rw >= rh {
        (long, long * rh / rw)
    } else {
        (long * rw / rh, long)
    };
    crate::commands::FrameGeom {
        pos: (cx - nw / 2.0, cy - nh / 2.0),
        base: (nw, nh),
        scale: (1.0, 1.0),
    }
}

/// 画框比例 / 纸张预设（core 无 i18n 版本；`ops.frame_preset` 与 GUI 预设菜单共用）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FramePresetSpec {
    /// 演示比例：保持有效长边、按目标比例重算（中心锚定、scale 归 1）。
    Ratio { w: f32, h: f32 },
    /// 纸张尺寸：固定像素绝对值（中心锚定、scale 归 1；A4 按 96 DPI）。
    Paper { w: f32, h: f32 },
}

/// 预设键 → 规格（键即 MCP / JSONL 协议字面量；与 GUI `FRAME_PRESETS` 一一对应）。
pub const FRAME_PRESET_SPECS: &[(&str, FramePresetSpec)] = &[
    ("16:9", FramePresetSpec::Ratio { w: 16.0, h: 9.0 }),
    ("16:10", FramePresetSpec::Ratio { w: 16.0, h: 10.0 }),
    ("4:3", FramePresetSpec::Ratio { w: 4.0, h: 3.0 }),
    ("3:2", FramePresetSpec::Ratio { w: 3.0, h: 2.0 }),
    ("1:1", FramePresetSpec::Ratio { w: 1.0, h: 1.0 }),
    (
        "a4_portrait",
        FramePresetSpec::Paper {
            w: 794.0,
            h: 1123.0,
        },
    ),
    (
        "a4_landscape",
        FramePresetSpec::Paper {
            w: 1123.0,
            h: 794.0,
        },
    ),
];

/// 按协议键查预设（大小写不敏感），返回规范键与规格。
pub fn frame_preset_spec(key: &str) -> Option<(&'static str, FramePresetSpec)> {
    let lower = key.to_ascii_lowercase();
    FRAME_PRESET_SPECS
        .iter()
        .find(|(k, _)| *k == lower)
        .copied()
}

/// 按预设重算画框几何（中心锚定、scale 归 1）：
/// - 比例预设保持当前有效长边不变（同 [`frame_geom_for_ratio`]）；
/// - 纸张预设套用固定像素尺寸。
pub fn frame_geom_for_preset(
    old: crate::commands::FrameGeom,
    spec: FramePresetSpec,
) -> crate::commands::FrameGeom {
    match spec {
        FramePresetSpec::Ratio { w, h } => frame_geom_for_ratio(old, (w, h)),
        FramePresetSpec::Paper { w, h } => {
            let (ew, eh) = (old.base.0 * old.scale.0, old.base.1 * old.scale.1);
            let (cx, cy) = (old.pos.0 + ew / 2.0, old.pos.1 + eh / 2.0);
            crate::commands::FrameGeom {
                pos: (cx - w / 2.0, cy - h / 2.0),
                base: (w, h),
                scale: (1.0, 1.0),
            }
        }
    }
}

/// 拖拽创建画框时的比例钳制：长边跟拖拽主方向，另一边按 `ratio = (w, h)` 锁定。
/// 保留拖拽方向（起点到终点可指向任意象限，含反向拖动）。
pub fn constrain_drag_to_ratio(
    start: CanvasPoint,
    current: CanvasPoint,
    ratio: (f32, f32),
) -> CanvasPoint {
    let (rw, rh) = ratio;
    let dx = current.x - start.x;
    let dy = current.y - start.y;
    let (dx, dy) = if dx.abs() >= dy.abs() {
        (dx, dx * rh / rw)
    } else {
        (dy * rw / rh, dy)
    };
    CanvasPoint::new(start.x + dx, start.y + dy)
}

// ─────────────────────────── 元素超链接（plan #6） ───────────────────────────

/// 链接分类结果（[`classify_link`] 的产出）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    /// web URL（http/https），交系统默认浏览器打开。
    Web(String),
    /// 本地 `.prz` 项目文件（已解析为绝对路径），spawn 新窗口打开（H2）。
    LocalPrz(std::path::PathBuf),
    /// 本地普通文件 / 文件夹（已解析路径），交系统默认程序打开（issue #1）。
    LocalPath(std::path::PathBuf),
    /// 策略 B 拦截：高危可执行/脚本/快捷方式/安装包后缀，或 UNC/远程路径。
    Blocked,
    /// 无法识别或目标不存在（空串 / 非白名单协议 / 路径不存在）。
    Invalid,
}

/// 高危链接后缀（策略 B，issue #1）：小写、无前导点。本地目标命中即
/// [`LinkTarget::Blocked`]，不交 OS 默认程序（防 `.prz` 被当启动器）。
const BLOCKED_LINK_EXTENSIONS: &[&str] = &[
    // Windows：可执行 / 脚本 / 快捷方式 / 安装包 / 管理单元
    "exe",
    "com",
    "bat",
    "cmd",
    "btm",
    "pif",
    "scr",
    "cpl",
    "hta",
    "msi",
    "msp",
    "mst",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "ps1",
    "psm1",
    "psd1",
    "ps1xml",
    "reg",
    "inf",
    "ins",
    "isp",
    "lnk",
    "url",
    "scf",
    "chm",
    "hlp",
    "job",
    "diagcab",
    "diagpkg",
    "appref-ms",
    "application",
    "appx",
    "appxbundle",
    "msix",
    "msixbundle",
    "xll",
    "dll",
    "ocx",
    "sys",
    "drv",
    "msc",
    "gadget",
    "library-ms",
    "search-ms",
    "searchconnector-ms",
    "settingcontent-ms",
    "website",
    "workflow",
    // macOS：应用包 / 脚本 / 自动化 / 安装包
    "app",
    "command",
    "tool",
    "scpt",
    "scptd",
    "pkg",
    "mpkg",
    "action",
    // Linux / 通用：shell 脚本 / 桌面启动器 / 软件包
    "sh",
    "bash",
    "zsh",
    "fish",
    "csh",
    "ksh",
    "run",
    "desktop",
    "appimage",
    "deb",
    "rpm",
    // 在宿主解释器中运行的包
    "jar",
    "jnlp",
];

/// 清洗用户输入的链接文本（Excalidraw `normalizeLink` 的极简对应物）：
/// 去首尾空白、去掉成对包裹的双引号（Windows「复制为路径」产物）；空串归
/// `None`。不做协议改写——协议合法性由 [`classify_link`] 判定。
pub fn sanitize_link(raw: &str) -> Option<String> {
    let mut trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed = trimmed[1..trimmed.len() - 1].trim();
    }
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// 链接分类（决策 H3 + issue #1 扩展）：web URL 走浏览器；本地 `.prz` spawn
/// 新窗口；其余本地文件 / 文件夹交系统默认程序；高危后缀与远程路径按
/// 策略 B 拦截（[`LinkTarget::Blocked`]）。相对路径按 `base_dir` 解析。
///
/// - `http://` / `https://` → [`LinkTarget::Web`]；
/// - `file://` URI（`file:///…`、`file://localhost/…`，路径支持 `%XX` UTF-8
///   编码）→ 本地路径；带其它 host 的 `file://server/…` 视为网络路径拦截；
/// - 其它协议形态（`javascript:`、`data:` 等）一律 `Invalid`——天然拒绝协议
///   注入；
/// - 本地路径：相对输入经 `base_dir.join()` 解析；必须存在，命中高危后缀或
///   UNC/设备路径 → `Blocked`，`.prz` 文件 → `LocalPrz`，其余文件/目录 →
///   `LocalPath`。
pub fn classify_link(link: &str, base_dir: Option<&std::path::Path>) -> LinkTarget {
    let Some(link) = sanitize_link(link) else {
        return LinkTarget::Invalid;
    };
    let lower = link.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return LinkTarget::Web(link);
    }
    if lower.starts_with("file://") {
        return classify_file_uri(&link);
    }
    // 本地路径：拒绝 URL 形态里可能被 shell 消费的协议头（javascript: 等）。
    if link.contains(':') && !std::path::Path::new(&link).is_absolute() {
        // 形如 "javascript:..." 的带协议串（Windows 盘符 "C:\..." 是绝对
        // 路径，已在 is_absolute 分支放行）。
        return LinkTarget::Invalid;
    }
    let path = std::path::Path::new(&link);
    let resolved = if path.is_absolute() {
        path.to_path_buf()
    } else {
        match base_dir {
            Some(base) => base.join(path),
            None => path.to_path_buf(),
        }
    };
    classify_local_path(resolved)
}

/// 本地路径终判（[`classify_link`] 的绝对路径分支与 `file://` 共用）：
/// 网络/设备命名空间 → `Blocked`；不存在 → `Invalid`；`.prz` 文件 →
/// `LocalPrz`；高危后缀 → `Blocked`；其余文件或目录 → `LocalPath`。
fn classify_local_path(path: std::path::PathBuf) -> LinkTarget {
    if is_blocked_network_path(&path) {
        return LinkTarget::Blocked;
    }
    if !path.exists() {
        return LinkTarget::Invalid;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    if path.is_file() && ext.as_deref() == Some("prz") {
        return LinkTarget::LocalPrz(path);
    }
    if ext
        .as_deref()
        .is_some_and(|e| BLOCKED_LINK_EXTENSIONS.contains(&e))
    {
        return LinkTarget::Blocked;
    }
    if path.is_file() || path.is_dir() {
        LinkTarget::LocalPath(path)
    } else {
        LinkTarget::Invalid
    }
}

/// `file://` URI 转本地目标：空 authority 或 `localhost` 视为本机；其它
/// host（`file://server/share/…`）属远程路径，按策略 B 直接拦截。
/// 路径部分做 `%XX` 字节解码（UTF-8）。
fn classify_file_uri(link: &str) -> LinkTarget {
    let rest = &link["file://".len()..];
    let (authority, raw_path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if !authority.is_empty() && !authority.eq_ignore_ascii_case("localhost") {
        return LinkTarget::Blocked;
    }
    let Some(decoded) = percent_decode(raw_path) else {
        return LinkTarget::Invalid;
    };
    match file_uri_path_to_local(&decoded) {
        Some(path) => classify_local_path(path),
        None => LinkTarget::Invalid,
    }
}

/// `file://` 解码后的路径部分 → 本地路径（平台规则不同）：
/// Windows 只认 `/X:/…` 盘符形式（去前导 `/`）；Unix 要求绝对 `/…`。
#[cfg(windows)]
fn file_uri_path_to_local(decoded: &str) -> Option<std::path::PathBuf> {
    let bytes = decoded.as_bytes();
    if bytes.len() >= 4
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
        && (bytes[3] == b'/' || bytes[3] == b'\\')
    {
        Some(std::path::PathBuf::from(&decoded[1..]))
    } else {
        None
    }
}

#[cfg(not(windows))]
fn file_uri_path_to_local(decoded: &str) -> Option<std::path::PathBuf> {
    if decoded.starts_with('/') {
        Some(std::path::PathBuf::from(decoded))
    } else {
        None
    }
}

/// 网络 / 设备命名空间路径判定：Windows 的 UNC（`\\server\share`）、
/// `\\?\UNC\…` 与设备路径（`\\.\…`）按策略 B 拦截；Unix 无此形态。
fn is_blocked_network_path(path: &std::path::Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        match path.components().next() {
            Some(Component::Prefix(prefix)) => matches!(
                prefix.kind(),
                Prefix::UNC(_, _) | Prefix::VerbatimUNC(_, _) | Prefix::DeviceNS(_)
            ),
            _ => false,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// `%XX` 百分号解码（按字节解，结果须为合法 UTF-8）；非法转义返回 `None`。
fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = hex_nibble(*bytes.get(i + 1)?)?;
            let lo = hex_nibble(*bytes.get(i + 2)?)?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造一个画框：transform.pos = (pos_x, pos_y)，base_size = (w, h)，scale 1。
    /// AABB = (pos_x, pos_y) .. (pos_x+w, pos_y+h)。
    fn make_frame(pos_x: f32, pos_y: f32, w: f32, h: f32) -> Item {
        Item::new_frame(1, (w, h), pos_x, pos_y, None)
    }

    // ─────────────────────── 元素超链接（plan #6） ───────────────────────

    #[test]
    fn link_field_defaults_on_serde_roundtrip() {
        // 旧存档 JSON（无 link 字段）反序列化 → None；带 link 往返保真。
        let item = Item::new_text("a".into(), 0.0, 0.0, 16.0, [0, 0, 0, 255]);
        let json = serde_json::to_string(&item).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        // Option::None 默认序列化为 null（未启用 skip_serializing_if）
        assert_eq!(v.get("link"), Some(&serde_json::Value::Null));
        let back: Item = serde_json::from_str(&json).unwrap();
        assert_eq!(back.link, None);
        let mut with_link = item.clone();
        with_link.link = Some("https://example.com".into());
        let json2 = serde_json::to_string(&with_link).unwrap();
        let back2: Item = serde_json::from_str(&json2).unwrap();
        assert_eq!(back2.link.as_deref(), Some("https://example.com"));
    }

    #[test]
    fn sanitize_link_trims_and_rejects_empty() {
        assert_eq!(sanitize_link("  https://a.b  "), Some("https://a.b".into()));
        assert_eq!(
            sanitize_link("  \"E:\\临时\\工地照片\"  "),
            Some("E:\\临时\\工地照片".into())
        );
        assert_eq!(sanitize_link("   "), None);
        assert_eq!(sanitize_link(""), None);
        assert_eq!(sanitize_link("\"\""), None);
    }

    #[test]
    fn classify_web_urls() {
        let base = std::path::Path::new("E:/nonexistent-base");
        assert_eq!(
            classify_link("https://example.com/x?y=1", Some(base)),
            LinkTarget::Web("https://example.com/x?y=1".into())
        );
        assert_eq!(
            classify_link("HTTP://EXAMPLE.COM", Some(base)),
            LinkTarget::Web("HTTP://EXAMPLE.COM".into())
        );
    }

    #[test]
    fn classify_rejects_protocol_injection() {
        let base = std::path::Path::new("E:/nonexistent-base");
        for evil in [
            "javascript:alert(1)",
            "data:text/html,x",
            "cmd:/c calc",
            "file:/c:/windows",
            "file:///c:/windows/evil%ZZ",
        ] {
            assert_eq!(
                classify_link(evil, Some(base)),
                LinkTarget::Invalid,
                "{evil} 应被拒绝"
            );
        }
    }

    /// 测试用唯一临时目录（并行测试互不踩）。
    fn unique_temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "preferz_link_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// 测试用路径 percent-encoding（保留 ASCII 字母数字与 `/ : . - _ ~`）。
    fn percent_encode_path(s: &str) -> String {
        let mut out = String::new();
        for &b in s.as_bytes() {
            let literal =
                b.is_ascii_alphanumeric() || matches!(b, b'/' | b':' | b'.' | b'-' | b'_' | b'~');
            if literal {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        out
    }

    /// 构造本机绝对路径的 `file://` URI（`authority` 为空 → `file:///…`）。
    fn file_uri_for_local(path: &std::path::Path, authority: &str) -> String {
        let raw = path.to_str().unwrap().replace('\\', "/");
        let abs = raw.trim_start_matches('/');
        format!("file://{authority}/{}", percent_encode_path(abs))
    }

    #[test]
    fn classify_local_prz_relative_then_absolute() {
        let dir = unique_temp_dir("prz");
        let name = "board.prz";
        let target = dir.join(name);
        std::fs::write(&target, b"x").unwrap();

        // 相对路径按 base 解析
        assert_eq!(
            classify_link(name, Some(&dir)),
            LinkTarget::LocalPrz(target.clone())
        );
        // 绝对路径直接判定
        assert_eq!(
            classify_link(target.to_str().unwrap(), Some(&dir)),
            LinkTarget::LocalPrz(target.clone())
        );
        // 大写扩展名同样识别（大小写敏感比较是旧实现的坑）
        let upper = dir.join("UPPER.PRZ");
        std::fs::write(&upper, b"x").unwrap();
        assert_eq!(
            classify_link(upper.to_str().unwrap(), Some(&dir)),
            LinkTarget::LocalPrz(upper.clone())
        );
        // 带成对引号的路径（Windows「复制为路径」）清洗后照常识别
        let quoted = format!("\"{}\"", target.display());
        assert_eq!(
            classify_link(&quoted, Some(&dir)),
            LinkTarget::LocalPrz(target.clone())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn classify_local_files_and_dirs() {
        let dir = unique_temp_dir("local");
        let txt = dir.join("notes.txt");
        std::fs::write(&txt, b"x").unwrap();

        // 普通文件 → LocalPath（不再限定 .prz）
        assert_eq!(
            classify_link(txt.to_str().unwrap(), Some(&dir)),
            LinkTarget::LocalPath(txt.clone())
        );
        // 相对路径按 base 解析
        assert_eq!(
            classify_link("notes.txt", Some(&dir)),
            LinkTarget::LocalPath(txt.clone())
        );
        // 目录（含尾部分隔符形式）→ LocalPath
        assert_eq!(
            classify_link(dir.to_str().unwrap(), None),
            LinkTarget::LocalPath(dir.clone())
        );
        let with_sep = format!("{}/", dir.to_str().unwrap());
        assert_eq!(
            classify_link(&with_sep, None),
            LinkTarget::LocalPath(dir.clone())
        );
        // 不存在的目标 → Invalid
        assert_eq!(
            classify_link("no_such_file_12345.prz", Some(&dir)),
            LinkTarget::Invalid
        );
        assert_eq!(
            classify_link(dir.join("missing.jpg").to_str().unwrap(), Some(&dir)),
            LinkTarget::Invalid
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn classify_blocks_dangerous_extensions_and_network() {
        let dir = unique_temp_dir("blocked");
        for name in [
            "evil.exe",
            "run.PS1",
            "shortcut.lnk",
            "installer.msi",
            "launch.desktop",
        ] {
            let p = dir.join(name);
            std::fs::write(&p, b"x").unwrap();
            assert_eq!(
                classify_link(p.to_str().unwrap(), Some(&dir)),
                LinkTarget::Blocked,
                "{name} 应被策略 B 拦截"
            );
        }
        // 不存在的目标仍按不存在处理（先判存在再判后缀）
        assert_eq!(
            classify_link(dir.join("missing.exe").to_str().unwrap(), Some(&dir)),
            LinkTarget::Invalid
        );
        // 带非本机 host 的 file:// URI 一律拦截
        assert_eq!(
            classify_link("file://server/share/x.pdf", Some(&dir)),
            LinkTarget::Blocked
        );
        #[cfg(windows)]
        {
            // UNC / 设备命名空间拦截
            assert_eq!(
                classify_link(r"\\server\share\x.pdf", Some(&dir)),
                LinkTarget::Blocked
            );
            assert_eq!(
                classify_link(r"\\.\pipe\x", Some(&dir)),
                LinkTarget::Blocked
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn classify_file_uri_local_forms() {
        let dir = unique_temp_dir("uri");
        let photo = dir.join("工地 照片.jpg");
        std::fs::write(&photo, b"x").unwrap();

        // file:/// 绝对 URI（中文/空格 percent-encoding 解码）
        assert_eq!(
            classify_link(&file_uri_for_local(&photo, ""), None),
            LinkTarget::LocalPath(photo.clone())
        );
        // file://localhost/ 形式
        assert_eq!(
            classify_link(&file_uri_for_local(&photo, "localhost"), None),
            LinkTarget::LocalPath(photo.clone())
        );
        // 目录 URI
        assert_eq!(
            classify_link(&file_uri_for_local(&dir, ""), None),
            LinkTarget::LocalPath(dir.clone())
        );
        // file:// 目标是 .prz → LocalPrz
        let prz = dir.join("uri_board.prz");
        std::fs::write(&prz, b"x").unwrap();
        assert_eq!(
            classify_link(&file_uri_for_local(&prz, ""), None),
            LinkTarget::LocalPrz(prz.clone())
        );
        // 非法转义 / 不存在目标 → Invalid
        assert_eq!(classify_link("file:///bad%2G", None), LinkTarget::Invalid);
        assert_eq!(
            classify_link("file:///no_such_dir_12345/x.jpg", None),
            LinkTarget::Invalid
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn frame_border_hit_only_on_border_band() {
        // 画框 AABB (100,100)-(300,250)，阈值 6。
        let frame = make_frame(100.0, 100.0, 200.0, 150.0);
        let t = 6.0;

        // 内部点（曾因 dx=dy=0 被旧实现误判为边框命中，导致框内成员无法选中）。
        assert!(
            !frame.frame_border_hit(CanvasPoint::new(200.0, 175.0), t),
            "内部点不应命中边框"
        );
        assert!(
            !frame.frame_border_hit(CanvasPoint::new(290.0, 240.0), t),
            "靠近角但仍在内部的点不应命中边框"
        );

        // 左边缘上的点 -> 命中。
        assert!(
            frame.frame_border_hit(CanvasPoint::new(100.0, 175.0), t),
            "左边缘点应命中边框"
        );
        // 边缘内侧 3px（阈值内）-> 命中。
        assert!(
            frame.frame_border_hit(CanvasPoint::new(103.0, 175.0), t),
            "边缘内侧阈值内应命中边框"
        );
        // 边缘外侧 5px（阈值内）-> 命中。
        assert!(
            frame.frame_border_hit(CanvasPoint::new(95.0, 175.0), t),
            "边缘外侧阈值内应命中边框"
        );
        // 完全在外侧且超出阈值 -> 不命中。
        assert!(
            !frame.frame_border_hit(CanvasPoint::new(50.0, 175.0), t),
            "框外远点不应命中边框"
        );
    }

    fn make_line(points: Vec<(f32, f32)>, pos_x: f32, pos_y: f32) -> Item {
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        for (x, y) in points.iter() {
            min_x = min_x.min(*x);
            min_y = min_y.min(*y);
            max_x = max_x.max(*x);
            max_y = max_y.max(*y);
        }
        Item::new_polyline(
            points,
            (max_x - min_x, max_y - min_y),
            None,
            Some(ArrowHeadStyle::Arrow),
            false,
            pos_x,
            pos_y,
            StrokeStyle::default(),
        )
    }

    #[test]
    fn polyline_arrow_constructors() {
        // 无箭头
        let line = Item::new_polyline(
            vec![(0.0, 0.0), (80.0, 0.0)],
            (80.0, 0.0),
            None,
            None,
            false,
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        match &line.kind {
            ItemKind::Shape {
                shape_type,
                start_arrow,
                end_arrow,
                closed,
                ..
            } => {
                assert_eq!(*shape_type, ShapeType::Polyline);
                assert_eq!(*start_arrow, None);
                assert_eq!(*end_arrow, None);
                assert!(!*closed);
            }
            _ => panic!("expected Shape kind"),
        }
        // 双向箭头
        let both = Item::new_polyline(
            vec![(0.0, 0.0), (80.0, 0.0)],
            (80.0, 0.0),
            Some(ArrowHeadStyle::Arrow),
            Some(ArrowHeadStyle::Arrow),
            false,
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        match &both.kind {
            ItemKind::Shape {
                start_arrow,
                end_arrow,
                closed,
                ..
            } => {
                assert_eq!(*start_arrow, Some(ArrowHeadStyle::Arrow));
                assert_eq!(*end_arrow, Some(ArrowHeadStyle::Arrow));
                assert!(!*closed);
            }
            _ => panic!("expected Shape kind"),
        }
        // 闭合构造
        let closed = Item::new_polyline(
            vec![(0.0, 0.0), (80.0, 0.0)],
            (80.0, 0.0),
            None,
            None,
            true,
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        match &closed.kind {
            ItemKind::Shape { closed, .. } => assert!(*closed),
            _ => panic!("expected Shape kind"),
        }
    }

    #[test]
    fn line_base_size_is_points_aabb() {
        let item = make_line(vec![(0.0, 0.0), (80.0, 40.0)], 100.0, 100.0);
        let size = item.base_size();
        assert!((size.x - 80.0).abs() < 1e-3);
        assert!((size.y - 40.0).abs() < 1e-3);
        // 负方向也归一化到 AABB
        let item = make_line(vec![(0.0, 0.0), (-60.0, -30.0)], 0.0, 0.0);
        let size = item.base_size();
        assert!((size.x - 60.0).abs() < 1e-3);
        assert!((size.y - 30.0).abs() < 1e-3);
    }

    #[test]
    fn line_hit_uses_point_to_segment_distance() {
        // 水平线 (0,0)→(80,0)，阈值 max(线宽 2, 6) = 6
        let item = make_line(vec![(0.0, 0.0), (80.0, 0.0)], 0.0, 0.0);
        // 距线段 3 像素 → 命中
        assert!(item.contains_canvas_point(CanvasPoint::new(40.0, 3.0)));
        // 端点附近 2 像素 → 命中
        assert!(item.contains_canvas_point(CanvasPoint::new(-2.0, 0.0)));
        // 距线段 10 像素 → 未命中
        assert!(!item.contains_canvas_point(CanvasPoint::new(40.0, 10.0)));
        // 端点延长线上 100 像素 → 未命中
        assert!(!item.contains_canvas_point(CanvasPoint::new(180.0, 0.0)));
    }

    #[test]
    fn line_hit_with_rotation() {
        // 水平线旋转 90° → 变成竖线 (0,0)→(0,100)
        let mut item = make_line(vec![(0.0, 0.0), (100.0, 0.0)], 0.0, 0.0);
        item.transform.rotate_by(std::f32::consts::FRAC_PI_2);
        // 距竖线 2 像素 → 命中
        assert!(item.contains_canvas_point(CanvasPoint::new(2.0, 50.0)));
        // 距竖线 50 像素 → 未命中
        assert!(!item.contains_canvas_point(CanvasPoint::new(50.0, 50.0)));
    }

    #[test]
    fn new_shape_defaults_curve_straight_roundness_zero() {
        let s = Item::new_shape(
            ShapeType::Rectangle,
            (10.0, 10.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        match &s.kind {
            ItemKind::Shape {
                curve_type,
                roundness,
                ..
            } => {
                assert_eq!(*curve_type, CurveType::Straight);
                assert_eq!(*roundness, 0.0);
            }
            _ => panic!("expected Shape kind"),
        }
    }

    #[test]
    fn closed_polygon_hits_interior_and_rejects_exterior() {
        // 闭合三角形 (0,0)-(80,0)-(40,60)，内部点 (40,30) 距任一边 > 阈值，
        // 仅靠 point-in-polygon 命中；外部点不命中。
        let tri = Item::new_polyline(
            vec![(0.0, 0.0), (80.0, 0.0), (40.0, 60.0)],
            (80.0, 60.0),
            None,
            None,
            true,
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        assert!(tri.contains_canvas_point(CanvasPoint::new(40.0, 30.0)));
        assert!(!tri.contains_canvas_point(CanvasPoint::new(40.0, 100.0)));
    }

    #[test]
    fn catmull_rom_open_preserves_endpoints_and_samples() {
        let pts = vec![(0.0, 0.0), (10.0, 10.0), (20.0, 0.0)];
        let out = catmull_rom_polyline(&pts, false, 8);
        assert_eq!(out.len(), (pts.len() - 1) * 8 + 1);
        assert!((out[0].0 - 0.0).abs() < 1e-3 && (out[0].1 - 0.0).abs() < 1e-3);
        let last = out[out.len() - 1];
        assert!((last.0 - 20.0).abs() < 1e-3 && (last.1 - 0.0).abs() < 1e-3);
    }

    #[test]
    fn elbow_steps_orthogonally_choosing_smaller_delta_axis() {
        // dx<dy → 水平先走（首末段水平）；拐点在 x 中点。
        let out = elbow_polyline(&[(0.0, 0.0), (40.0, 100.0)]);
        assert_eq!(
            out,
            vec![(0.0, 0.0), (20.0, 0.0), (20.0, 100.0), (40.0, 100.0)]
        );
        // dx>dy → 垂直先走（首末段垂直）；拐点在 y 中点。
        let out = elbow_polyline(&[(0.0, 0.0), (100.0, 40.0)]);
        assert_eq!(
            out,
            vec![(0.0, 0.0), (0.0, 20.0), (100.0, 20.0), (100.0, 40.0)]
        );
    }

    #[test]
    fn elbow_is_axis_aligned_and_endpoint_preserving() {
        let pts = [(130.0, 50.0), (230.0, 230.0)]; // 流程图右向分叉的实际两端
        let out = elbow_polyline(&pts);
        assert_eq!(out.first().unwrap(), &pts[0]);
        assert_eq!(out.last().unwrap(), &pts[1]);
        // 每一段都必须是水平或垂直（正交折线）。
        for w in out.windows(2) {
            let axis_aligned = (w[0].0 - w[1].0).abs() < 1e-3 || (w[0].1 - w[1].1).abs() < 1e-3;
            assert!(axis_aligned, "段 {:?}→{:?} 非正交", w[0], w[1]);
        }
    }

    #[test]
    fn elbow_aligned_or_non_two_point_falls_back() {
        // 近水平/近垂直 → 直接直线两点。
        assert_eq!(
            elbow_polyline(&[(0.0, 0.0), (100.0, 0.0)]),
            vec![(0.0, 0.0), (100.0, 0.0)]
        );
        // 非两点（多点/退化）→ 原样返回（不做正交化）。
        let tri = vec![(0.0, 0.0), (10.0, 5.0), (20.0, 0.0)];
        assert_eq!(elbow_polyline(&tri), tri);
    }

    #[test]
    fn elbow_offset_shifts_bar_on_short_axis() {
        // dx>dy → 垂直先走、bar 为水平段 y = 中点 + offset；offset=0 与居中版一致。
        let pts = [(0.0, 0.0), (100.0, 40.0)];
        let v = ElbowAxis::VerticalFirst;
        let h = ElbowAxis::HorizontalFirst;
        assert_eq!(elbow_polyline_offset(&pts, 0.0, v), elbow_polyline(&pts));
        assert_eq!(
            elbow_polyline_offset(&pts, 10.0, v),
            vec![(0.0, 0.0), (0.0, 30.0), (100.0, 30.0), (100.0, 40.0)]
        );
        // dx<dy → bar 为垂直段 x = 中点 + offset，负偏移向 x-。
        let pts = [(0.0, 0.0), (40.0, 100.0)];
        assert_eq!(
            elbow_polyline_offset(&pts, -8.0, h),
            vec![(0.0, 0.0), (12.0, 0.0), (12.0, 100.0), (40.0, 100.0)]
        );
    }

    #[test]
    fn elbow_offset_clamped_between_endpoints_no_hook() {
        // 偏移存原值；几何层把 bar 收在两端点之间（不出回钩），贴端点时去零长段。
        let pts = [(0.0, 0.0), (100.0, 40.0)];
        let v = ElbowAxis::VerticalFirst;
        // 越界 +500 → bar 贴 b.y=40，末段与端点重合被去掉（3 点）。
        assert_eq!(
            elbow_polyline_offset(&pts, 500.0, v),
            vec![(0.0, 0.0), (0.0, 40.0), (100.0, 40.0)]
        );
        // 越界 -500 → bar 贴 a.y=0。
        assert_eq!(
            elbow_polyline_offset(&pts, -500.0, v),
            vec![(0.0, 0.0), (100.0, 0.0), (100.0, 40.0)]
        );
        // 仍保持正交 + 端点不变量。
        let out = elbow_polyline_offset(&pts, 500.0, v);
        assert_eq!(out.first().unwrap(), &pts[0]);
        assert_eq!(out.last().unwrap(), &pts[1]);
    }

    #[test]
    fn elbow_axis_infer_matches_historic_rule() {
        // 历史 |dx| <= |dy| 规则：dx<dy 水平先走，dx>dy 垂直先走。
        assert_eq!(
            elbow_axis_infer(&[(0.0, 0.0), (40.0, 100.0)]),
            ElbowAxis::HorizontalFirst
        );
        assert_eq!(
            elbow_axis_infer(&[(0.0, 0.0), (100.0, 40.0)]),
            ElbowAxis::VerticalFirst
        );
        // 恰在对角线上 → 水平先走（<=）。
        assert_eq!(
            elbow_axis_infer(&[(0.0, 0.0), (100.0, 100.0)]),
            ElbowAxis::HorizontalFirst
        );
    }

    #[test]
    fn elbow_axis_none_stored_infers_geometry() {
        // 旧存档（stored=None）：与即时推断一致（行为不变承诺）。
        let pts = [(0.0, 0.0), (40.0, 100.0)];
        assert_eq!(elbow_axis_effective(&pts, None), elbow_axis_infer(&pts));
        assert_eq!(
            elbow_axis_effective(&pts, Some(ElbowAxis::VerticalFirst)),
            ElbowAxis::VerticalFirst,
            "消费方直读存储值，不做翻转"
        );
        // 滞回解析（变更点专用）同样以推断为 None 回退。
        assert_eq!(elbow_axis_hysteresis(&pts, None), elbow_axis_infer(&pts));
    }

    #[test]
    fn elbow_axis_hysteresis_holds_near_diagonal() {
        let h = ElbowAxis::HorizontalFirst;
        let v = ElbowAxis::VerticalFirst;
        // stored=HorizontalFirst：|dy| 在 1.3|dx| 以内（含旧翻转线 |dy|=|dx| 附近）
        // 不翻转——这正是跳变修复点：历史规则在 dy 越过 dx 一刻 90° 翻转。
        assert_eq!(
            elbow_axis_hysteresis(&[(0.0, 0.0), (100.0, 90.0)], Some(h)),
            h,
            "dy 略小于 dx 不翻转"
        );
        assert_eq!(
            elbow_axis_hysteresis(&[(0.0, 0.0), (100.0, 110.0)], Some(h)),
            h,
            "dy 略大于 dx（1.1×）不翻转"
        );
        assert_eq!(
            elbow_axis_hysteresis(&[(0.0, 0.0), (100.0, 140.0)], Some(h)),
            v,
            "dy 越过 1.3× 阈值才翻转"
        );
        // stored=VerticalFirst：对称方向，|dx| 略大于 |dy| 同样钉住。
        assert_eq!(
            elbow_axis_hysteresis(&[(0.0, 0.0), (110.0, 100.0)], Some(v)),
            v,
            "dx 略大于 dy 不翻转"
        );
        assert_eq!(
            elbow_axis_hysteresis(&[(0.0, 0.0), (140.0, 100.0)], Some(v)),
            h,
            "dx 越过 1.3× 阈值才翻转"
        );
    }

    #[test]
    fn elbow_axis_from_anchor_edge_sides() {
        // 目标局部 AABB 100×80；锚点在右边缘中点 → 法线水平 → 水平先走。
        assert_eq!(
            elbow_axis_from_anchor((100.0, 80.0), (100.0, 40.0)),
            ElbowAxis::HorizontalFirst
        );
        // 左边缘。
        assert_eq!(
            elbow_axis_from_anchor((100.0, 80.0), (0.0, 40.0)),
            ElbowAxis::HorizontalFirst
        );
        // 上边缘 → 法线垂直 → 垂直先走。
        assert_eq!(
            elbow_axis_from_anchor((100.0, 80.0), (50.0, 0.0)),
            ElbowAxis::VerticalFirst
        );
        // 下边缘。
        assert_eq!(
            elbow_axis_from_anchor((100.0, 80.0), (50.0, 80.0)),
            ElbowAxis::VerticalFirst
        );
    }

    #[test]
    fn elbow_mid_offset_serde_roundtrip_and_legacy_default() {
        let mut item = make_line(vec![(0.0, 0.0), (80.0, 40.0)], 10.0, 20.0);
        if let ItemKind::Shape {
            shape_type,
            elbow_mid_offset,
            ..
        } = &mut item.kind
        {
            *shape_type = ShapeType::Elbow;
            *elbow_mid_offset = 30.0;
        }
        let json = serde_json::to_string(&item).unwrap();
        let back: Item = serde_json::from_str(&json).unwrap();
        match &back.kind {
            ItemKind::Shape {
                elbow_mid_offset, ..
            } => assert!((*elbow_mid_offset - 30.0).abs() < 1e-6),
            _ => panic!("kind 往返变形"),
        }
        // 旧存档兼容：kind JSON 无该字段 → 按 0（居中）加载，`.prz` 零迁移。
        // ItemKind 是 externally-tagged enum（`{"Shape": {...}}`），删字段走 Shape 子键。
        let mut v: serde_json::Value = serde_json::to_value(&item).unwrap();
        v["kind"]["Shape"]
            .as_object_mut()
            .unwrap()
            .remove("elbow_mid_offset");
        let legacy: Item = serde_json::from_value(v).unwrap();
        match &legacy.kind {
            ItemKind::Shape {
                elbow_mid_offset, ..
            } => assert_eq!(*elbow_mid_offset, 0.0),
            _ => panic!("kind 往返变形"),
        }
    }

    #[test]
    fn elbow_axis_serde_roundtrip_and_legacy_default() {
        let mut item = make_line(vec![(0.0, 0.0), (80.0, 40.0)], 10.0, 20.0);
        if let ItemKind::Shape {
            shape_type,
            elbow_axis,
            ..
        } = &mut item.kind
        {
            *shape_type = ShapeType::Elbow;
            *elbow_axis = Some(ElbowAxis::VerticalFirst);
        }
        let json = serde_json::to_string(&item).unwrap();
        let back: Item = serde_json::from_str(&json).unwrap();
        match &back.kind {
            ItemKind::Shape { elbow_axis, .. } => {
                assert_eq!(*elbow_axis, Some(ElbowAxis::VerticalFirst))
            }
            _ => panic!("kind 往返变形"),
        }
        // 旧存档兼容：kind JSON 无该字段 → None（按几何即时推断，行为不变）。
        let mut v: serde_json::Value = serde_json::to_value(&item).unwrap();
        v["kind"]["Shape"]
            .as_object_mut()
            .unwrap()
            .remove("elbow_axis");
        let legacy: Item = serde_json::from_value(v).unwrap();
        match &legacy.kind {
            ItemKind::Shape { elbow_axis, .. } => assert_eq!(*elbow_axis, None),
            _ => panic!("kind 往返变形"),
        }
    }

    #[test]
    fn elbow_offset_affects_contains_canvas_point() {
        // bar 平移后命中跟随（与渲染同源）：pos=(10,20)、scale=1 → 画布 = 局部 + pos。
        let mut item = make_line(vec![(0.0, 0.0), (100.0, 40.0)], 10.0, 20.0);
        if let ItemKind::Shape {
            shape_type,
            elbow_mid_offset,
            ..
        } = &mut item.kind
        {
            *shape_type = ShapeType::Elbow;
            *elbow_mid_offset = 10.0; // 局部 bar y=30 → 画布 y=50
        }
        // offset 后 bar 上：局部 (50,30) → 画布 (60,50)，距 0 ≤ 阈值。
        assert!(item.contains_canvas_point(CanvasPoint::new(60.0, 50.0)));
        // 居中 bar 位置（画布 y=40）：距偏移后 bar 10 > 阈值 6，不命中。
        assert!(!item.contains_canvas_point(CanvasPoint::new(60.0, 50.0 - 10.0)));
        // 对照：无偏移 item 命中居中 bar（画布 y=40）。
        let plain = make_line(vec![(0.0, 0.0), (100.0, 40.0)], 10.0, 20.0);
        assert!(plain.contains_canvas_point(CanvasPoint::new(60.0, 40.0)));
        assert!(!plain.contains_canvas_point(CanvasPoint::new(60.0, 50.0)));
    }

    #[test]
    fn roundness_radius_matches_rect_semantics() {
        // 与矩形族同式：min(w,h) × roundness × 0.5，1.0 = 短边全圆弧
        assert_eq!(roundness_radius((100.0, 40.0), 0.0), 0.0);
        assert!((roundness_radius((100.0, 40.0), 0.5) - 10.0).abs() < 1e-5);
        assert!((roundness_radius((100.0, 40.0), 1.0) - 20.0).abs() < 1e-5);
    }

    #[test]
    fn round_orthogonal_corners_l_shape_arc_and_clamp() {
        // L 形 [(0,0),(100,0),(100,80)] r=10：拐角 (100,0) → 弧心 (90,10)
        let out = round_orthogonal_corners(&[(0.0, 0.0), (100.0, 0.0), (100.0, 80.0)], false, 10.0);
        assert_eq!(out[0], (0.0, 0.0));
        assert_eq!(out[1], (90.0, 0.0), "切点内缩 r");
        assert_eq!(out[9], (100.0, 10.0), "弧切出点");
        assert_eq!(
            *out.last().unwrap(),
            (100.0, 80.0),
            "末段直线：终点必须保留"
        );
        let mid = out[1 + ROUNDED_CORNER_SEGMENTS / 2];
        assert!((mid.0 - (90.0 + 10.0 * std::f32::consts::FRAC_1_SQRT_2)).abs() < 1e-3);
        assert!((mid.1 - (10.0 - 10.0 * std::f32::consts::FRAC_1_SQRT_2)).abs() < 1e-3);
        // 短段相接：半径逐角钳到相邻半段长（4px 竖段两角各占 2px，段中点相汇）
        let out = round_orthogonal_corners(
            &[(0.0, 0.0), (10.0, 0.0), (10.0, 4.0), (20.0, 4.0)],
            false,
            10.0,
        );
        assert_eq!(out[1], (8.0, 0.0));
        assert_eq!(*out.last().unwrap(), (20.0, 4.0), "末段直线：终点必须保留");
        assert_eq!(
            out.iter().filter(|p| **p == (10.0, 2.0)).count(),
            1,
            "两角在短段中点相汇，精确切点 dedup 成一点"
        );
        // 闭合正方形：4 角各 9 点 = 36，起点为角 0 的切入切点
        let sq = round_orthogonal_corners(
            &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
            true,
            2.0,
        );
        assert_eq!(sq.len(), 4 * (ROUNDED_CORNER_SEGMENTS + 1));
        assert_eq!(sq[0], (0.0, 2.0));
        assert!(sq
            .iter()
            .all(|(x, y)| (0.0..=10.0).contains(x) && (0.0..=10.0).contains(y)));
    }

    #[test]
    fn orthogonal_outline_segments_are_chained() {
        // 分段契约（渲染层接缝零脱开的依据）：相邻段共享端点坐标、
        // 闭合环收回首段起点；开放链首末点为路径端点、不倒角。
        let segs = orthogonal_outline_segments(
            &[(0.0, 0.0), (100.0, 0.0), (100.0, 60.0), (0.0, 60.0)],
            true,
            15.0,
        );
        assert_eq!(segs.len(), 8, "4 角 + 4 直边");
        let start_of = |s: &OutlineSeg| match s {
            OutlineSeg::Line { a, .. } => *a,
            OutlineSeg::Corner { p_in, .. } => *p_in,
        };
        let end_of = |s: &OutlineSeg| match s {
            OutlineSeg::Line { b, .. } => *b,
            OutlineSeg::Corner { p_out, .. } => *p_out,
        };
        for i in 0..segs.len() {
            assert_eq!(
                end_of(&segs[i]),
                start_of(&segs[(i + 1) % segs.len()]),
                "段 {i} 与下一段端点不衔接"
            );
        }
        let open =
            orthogonal_outline_segments(&[(0.0, 0.0), (100.0, 0.0), (100.0, 80.0)], false, 40.0);
        assert_eq!(open.len(), 3, "2 直边 + 1 角");
        assert_eq!(start_of(&open[0]), (0.0, 0.0), "路径端点不倒角");
        assert_eq!(end_of(&open[open.len() - 1]), (100.0, 80.0));
    }

    #[test]
    fn round_orthogonal_corners_radius_is_uniform() {
        // 七次验收反馈：全部拐角同一半径（与矩形同语义——最短受拘束段定全局
        // cap），不再因短小段把个别拐角压小。路径 100/30/100/70，radius=20：
        // 30px 段两端拐角共用 → cap = 15，三个拐角全为 15（逐角旧算法会给出
        // 15/15/20 不一致）。
        let out = round_orthogonal_corners(
            &[
                (0.0, 0.0),
                (100.0, 0.0),
                (100.0, 30.0),
                (200.0, 30.0),
                (200.0, 100.0),
            ],
            false,
            20.0,
        );
        assert_eq!(out[1], (85.0, 0.0), "角 1 切入点内缩 15");
        assert_eq!(*out.last().unwrap(), (200.0, 100.0));
        assert!(
            out.contains(&(200.0, 45.0)),
            "角 3 切出点内缩 15（旧逐角算法此处为 20）"
        );
        assert_eq!(
            out.iter().filter(|p| **p == (100.0, 15.0)).count(),
            1,
            "30px 短段两端圆弧在中点精确相汇"
        );
    }

    #[test]
    fn elbow_roundness_affects_contains_canvas_point() {
        // 倒角与渲染同源：圆弧上的点命中，直角路径上同一点不命中
        let mut rounded = make_line(vec![(0.0, 0.0), (100.0, 0.0), (100.0, 80.0)], 0.0, 0.0);
        if let ItemKind::Shape {
            shape_type,
            roundness,
            ..
        } = &mut rounded.kind
        {
            *shape_type = ShapeType::Elbow;
            *roundness = 1.0; // 半径 = min(100,80) × 1.0 × 0.5 = 40，弧心 (60,40)
        }
        // 45° 弧上点（局部=画布）：距直角路径 11.7 > 阈值 6
        assert!(rounded.contains_canvas_point(CanvasPoint::new(88.28, 11.72)));
        let mut sharp = make_line(vec![(0.0, 0.0), (100.0, 0.0), (100.0, 80.0)], 0.0, 0.0);
        if let ItemKind::Shape { shape_type, .. } = &mut sharp.kind {
            *shape_type = ShapeType::Elbow;
        }
        assert!(!sharp.contains_canvas_point(CanvasPoint::new(88.28, 11.72)));
    }

    #[test]
    fn catmull_rom_closed_wraps_and_closes() {
        let pts = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let out = catmull_rom_polyline(&pts, true, 4);
        assert_eq!(out.len(), pts.len() * 4 + 1);
        // 闭合：末点回到首点
        assert!((out[out.len() - 1].0 - 0.0).abs() < 1e-3);
    }

    #[test]
    fn catmull_rom_closed_merged_endpoint_samples_as_single_point() {
        // 验收反馈 #4-1：自动闭合的"合并点"（首尾精确重合）必须视作一个点采样，
        // 否则闭合侧零长段产生反向环（圆滑模式接缝处的反向曲线）。
        let tri = vec![(0.0, 0.0), (50.0, 0.0), (0.0, 50.0)];
        let merged = vec![(0.0, 0.0), (50.0, 0.0), (0.0, 50.0), (0.0, 0.0)];
        assert_eq!(
            catmull_rom_polyline(&merged, true, 8),
            catmull_rom_polyline(&tri, true, 8),
            "首尾重合与不重合的闭合采样必须一致"
        );
    }

    #[test]
    fn line_shape_serde_roundtrip() {
        let item = make_line(vec![(0.0, 0.0), (80.0, 40.0)], 10.0, 20.0);
        let json = serde_json::to_string(&item).unwrap();
        let back: Item = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, item.id);
        match &back.kind {
            ItemKind::Shape {
                shape_type,
                base_size,
                points,
                stroke,
                start_arrow,
                end_arrow,
                closed,
                ..
            } => {
                assert_eq!(*shape_type, ShapeType::Polyline);
                assert_eq!(*base_size, (80.0, 40.0));
                assert_eq!(points, &vec![(0.0, 0.0), (80.0, 40.0)]);
                assert_eq!(stroke.color, StrokeStyle::default().color);
                assert_eq!(*start_arrow, None);
                assert_eq!(*end_arrow, Some(ArrowHeadStyle::Arrow));
                assert!(!*closed);
            }
            _ => panic!("expected Shape kind"),
        }
    }

    #[test]
    fn closed_polyline_hits_closing_segment() {
        // 三角形：闭合边为 (50,50)→(0,0)。(25,25) 位于该闭合边上。
        let mut item = Item::new_polyline(
            vec![(0.0, 0.0), (100.0, 0.0), (50.0, 50.0)],
            (100.0, 50.0),
            None,
            None,
            true,
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        // 闭合时：命中闭合边
        assert!(item.contains_canvas_point(CanvasPoint::new(25.0, 25.0)));
        // 打开时：该点远离两条开放边（≥35/25 > 阈值 6）→ 未命中
        if let ItemKind::Shape { closed, .. } = &mut item.kind {
            *closed = false;
        }
        assert!(!item.contains_canvas_point(CanvasPoint::new(25.0, 25.0)));
    }

    #[test]
    fn bound_text_has_container_id() {
        let container = Item::new_shape(
            ShapeType::Rectangle,
            (100.0, 60.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let txt = Item::new_text_in(
            "hello".to_string(),
            50.0,
            30.0,
            16.0,
            [255; 4],
            container.id,
        );
        match &txt.kind {
            ItemKind::Text { container_id, .. } => assert_eq!(*container_id, Some(container.id)),
            _ => panic!("expected Text kind"),
        }
        // 自由文本 container_id 应为 None
        let free = Item::new_text("x".to_string(), 0.0, 0.0, 16.0, [255; 4]);
        match &free.kind {
            ItemKind::Text { container_id, .. } => assert_eq!(*container_id, None),
            _ => panic!("expected Text kind"),
        }
        // 矩形/椭圆/菱形可作容器；未闭合多段线不可
        assert!(container.shape_can_host_text());
        for st in [ShapeType::Ellipse, ShapeType::Diamond] {
            let s = Item::new_shape(st, (10.0, 10.0), 0.0, 0.0, StrokeStyle::default(), None);
            assert!(s.shape_can_host_text());
        }
        let open = Item::new_polyline(
            vec![(0.0, 0.0), (10.0, 0.0)],
            (10.0, 0.0),
            None,
            None,
            false,
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        assert!(!open.shape_can_host_text());
        let closed = Item::new_polyline(
            vec![(0.0, 0.0), (10.0, 0.0), (5.0, 5.0)],
            (10.0, 5.0),
            None,
            None,
            true,
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        assert!(closed.shape_can_host_text());
    }

    #[test]
    fn text_serde_backward_compat_without_container_id() {
        // 旧版本 Text JSON 无 container_id 字段，应加载为 None（不报错）。
        let json = r#"{
            "Text": {
                "content": "abc",
                "font_size": 16.0,
                "color": [255,255,255,255],
                "editing": false,
                "measured_size": null
            }
        }"#;
        let kind: ItemKind = serde_json::from_str(json).unwrap();
        match &kind {
            ItemKind::Text { container_id, .. } => assert_eq!(*container_id, None),
            _ => panic!("expected Text kind"),
        }
        // 新版本序列化应包含 container_id，roundtrip 保真
        let txt = Item::new_text_in("abc".to_string(), 0.0, 0.0, 16.0, [255; 4], Uuid::new_v4());
        let s = serde_json::to_string(&txt).unwrap();
        let back: Item = serde_json::from_str(&s).unwrap();
        assert_eq!(back.id, txt.id);
    }

    #[test]
    fn text_background_defaults_to_transparent() {
        let free = Item::new_text("x".to_string(), 0.0, 0.0, 16.0, [255; 4]);
        assert_eq!(free.text_background(), None, "默认必须无背景");
        let bound = Item::new_text_in("x".to_string(), 0.0, 0.0, 16.0, [255; 4], Uuid::new_v4());
        assert_eq!(bound.text_background(), None);

        let mut it = free;
        it.set_text_background(Some([10, 20, 30, 255]));
        assert_eq!(it.text_background(), Some([10, 20, 30, 255]));
        it.set_text_background(None);
        assert_eq!(it.text_background(), None);
    }

    #[test]
    fn text_serde_backward_compat_without_background() {
        // 旧版本 Text JSON 无 background 字段，应加载为 None（= 透明，不报错）。
        let json = r#"{
            "Text": {
                "content": "abc",
                "font_size": 16.0,
                "color": [255,255,255,255],
                "editing": false,
                "measured_size": null,
                "container_id": null
            }
        }"#;
        let kind: ItemKind = serde_json::from_str(json).unwrap();
        match &kind {
            ItemKind::Text { background, .. } => assert_eq!(*background, None),
            _ => panic!("expected Text kind"),
        }
    }

    #[test]
    fn text_follow_stroke_defaults_by_binding() {
        // 绑定文字默认跟随边框；自由文字恒独立。
        let bound = Item::new_text_in("x".to_string(), 0.0, 0.0, 16.0, [255; 4], Uuid::new_v4());
        assert!(
            bound.kind.text_style().unwrap().follow_stroke,
            "绑定文字默认跟随"
        );
        let free = Item::new_text("x".to_string(), 0.0, 0.0, 16.0, [255; 4]);
        assert!(
            !free.kind.text_style().unwrap().follow_stroke,
            "自由文字不跟随"
        );
        // set_text_style 应把 follow_stroke 写回（undo 依赖整份快照还原）
        let mut it = bound;
        let mut st = it.kind.text_style().unwrap();
        st.follow_stroke = false;
        it.set_text_style(st);
        assert!(!it.kind.text_style().unwrap().follow_stroke);
    }

    #[test]
    fn text_serde_backward_compat_follow_stroke_true() {
        // 旧存档 Text JSON 无 follow_stroke 字段 → 默认 true（保持历史"改边框覆盖文字色"语义）。
        let json = r#"{
            "Text": {
                "content": "abc",
                "font_size": 16.0,
                "color": [255,255,255,255],
                "editing": false,
                "measured_size": null,
                "container_id": "6b1f0c2e-0000-0000-0000-000000000000"
            }
        }"#;
        let kind: ItemKind = serde_json::from_str(json).unwrap();
        match &kind {
            ItemKind::Text { follow_stroke, .. } => {
                assert!(*follow_stroke, "旧存档绑定文字默认跟随")
            }
            _ => panic!("expected Text kind"),
        }
    }

    #[test]
    fn shape_fill_follow_stroke_defaults_true_for_legacy() {
        // 新建形状：填充默认跟随描边。
        let it = Item::new_shape(
            ShapeType::Rectangle,
            (10.0, 10.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            Some([1, 2, 3, 4]),
        );
        assert!(
            matches!(
                it.kind,
                ItemKind::Shape {
                    fill_follow_stroke: true,
                    ..
                }
            ),
            "新建形状填充默认跟随"
        );
        // 旧存档 Shape JSON 无 fill_follow_stroke 字段 → 默认 true（保持历史"改边框覆盖填充"语义）。
        let mut v = serde_json::to_value(&it.kind).unwrap();
        v["Shape"]
            .as_object_mut()
            .unwrap()
            .remove("fill_follow_stroke");
        let kind: ItemKind = serde_json::from_value(v).unwrap();
        match kind {
            ItemKind::Shape {
                fill_follow_stroke, ..
            } => assert!(fill_follow_stroke, "旧存档填充默认跟随"),
            _ => panic!("expected Shape kind"),
        }
    }

    #[test]
    fn chart_serde_backward_compat_and_defaults() {
        // 旧存档 Chart JSON 无 sloppiness/seed 字段 → sloppiness 默认 Architect
        // （图表统一手绘观感，2026-10-15 拍板）、seed 缺省 0（同种子恒同抖动）。
        let json = r#"{
            "Chart": {
                "chart_type": "Bar",
                "base_size": [440.0, 300.0],
                "labels": ["a", "b"],
                "values": [1.0, 2.0],
                "color": [25, 113, 194, 255],
                "stroke_width": 2.0
            }
        }"#;
        let kind: ItemKind = serde_json::from_str(json).unwrap();
        match &kind {
            ItemKind::Chart {
                sloppiness, seed, ..
            } => {
                assert_eq!(*sloppiness, Sloppiness::Architect);
                assert_eq!(*seed, 0);
            }
            _ => panic!("expected Chart kind"),
        }

        // 新建图表：Architect + 非零随机种子；serde 往返保真。
        let item = Item::new_chart(
            ChartType::Bar,
            vec!["a".into(), "b".into()],
            vec![1.0, 2.0],
            0.0,
            0.0,
        );
        let ItemKind::Chart {
            sloppiness, seed, ..
        } = &item.kind
        else {
            panic!("expected Chart kind")
        };
        assert_eq!(*sloppiness, Sloppiness::Architect);
        assert_ne!(*seed, 0, "新图表应生成非零抖动种子");
        let round: ItemKind =
            serde_json::from_str(&serde_json::to_string(&item.kind).unwrap()).unwrap();
        match round {
            ItemKind::Chart {
                sloppiness: s,
                seed: sd,
                ..
            } => {
                assert_eq!(s, *sloppiness);
                assert_eq!(sd, *seed);
            }
            _ => panic!("expected Chart kind"),
        }
    }

    #[test]
    fn shape_serde_backward_compat_without_sloppiness() {
        // 旧版本 Shape JSON 无手绘风字段（Phase F 起有 bool `rough`，plan #3 改枚举），
        // 缺字段应加载为 Off（不报错）。
        let json = r#"{
            "Shape": {
                "shape_type": "Rectangle",
                "base_size": [10.0, 20.0],
                "points": [],
                "stroke": {"color": [255,255,255,255], "width": 2.0, "dash": "Solid"},
                "fill": null,
                "start_arrow": null,
                "end_arrow": null,
                "closed": false,
                "seed": 0
            }
        }"#;
        let kind: ItemKind = serde_json::from_str(json).unwrap();
        match &kind {
            ItemKind::Shape { sloppiness, .. } => assert_eq!(*sloppiness, Sloppiness::Off),
            _ => panic!("expected Shape kind"),
        }
    }

    #[test]
    fn shape_serde_legacy_rough_bool_maps_to_sloppiness() {
        // 旧存档的 `"rough": bool`（Phase F–K）应被 alias 兼容加载：
        // false → Off（观感不变）、true → Artist（保住手绘观感）；
        // 新存档为小写字符串枚举，序列化后应能回读。
        let base = r#"{
            "Shape": {
                "shape_type": "Rectangle",
                "base_size": [10.0, 20.0],
                "points": [],
                "stroke": {"color": [255,255,255,255], "width": 2.0, "dash": "Solid"},
                "fill": null,
                "start_arrow": null,
                "end_arrow": null,
                "closed": false,
                "seed": 7,
                "rough": %s
            }
        }"#;
        let kind: ItemKind = serde_json::from_str(&base.replace("%s", "true")).unwrap();
        match &kind {
            ItemKind::Shape { sloppiness, .. } => assert_eq!(*sloppiness, Sloppiness::Artist),
            _ => panic!("expected Shape kind"),
        }
        let kind: ItemKind = serde_json::from_str(&base.replace("%s", "false")).unwrap();
        match &kind {
            ItemKind::Shape { sloppiness, .. } => assert_eq!(*sloppiness, Sloppiness::Off),
            _ => panic!("expected Shape kind"),
        }

        // 新格式：小写字符串，往返一致
        let json = r#"{
            "Shape": {
                "shape_type": "Rectangle",
                "base_size": [10.0, 20.0],
                "points": [],
                "stroke": {"color": [255,255,255,255], "width": 2.0, "dash": "Solid"},
                "fill": null,
                "start_arrow": null,
                "end_arrow": null,
                "closed": false,
                "seed": 7,
                "sloppiness": "cartoonist"
            }
        }"#;
        let kind: ItemKind = serde_json::from_str(json).unwrap();
        match &kind {
            ItemKind::Shape { sloppiness, .. } => assert_eq!(*sloppiness, Sloppiness::Cartoonist),
            _ => panic!("expected Shape kind"),
        }
        let out = serde_json::to_string(&kind).unwrap();
        assert!(out.contains("\"sloppiness\":\"cartoonist\""));
        assert!(!out.contains("\"rough\""), "新存档不应再写旧字段 rough");
    }

    #[test]
    fn shape_serde_backward_compat_without_phase_i_fields() {
        // Phase I 前的 Shape JSON 缺 curve_type / closed / roundness（I4 决策：新字段全 `#[serde(default)]`），
        // 应加载为 Straight / false / 0.0 而不报错——保证旧 .prz 直接打开。
        let json = r#"{
            "Shape": {
                "shape_type": "Rectangle",
                "base_size": [10.0, 20.0],
                "points": [],
                "stroke": {"color": [255,255,255,255], "width": 2.0, "dash": "Solid"},
                "fill": null,
                "start_arrow": null,
                "end_arrow": null,
                "seed": 0
            }
        }"#;
        let kind: ItemKind = serde_json::from_str(json).unwrap();
        match &kind {
            ItemKind::Shape {
                curve_type,
                closed,
                roundness,
                ..
            } => {
                assert_eq!(*curve_type, CurveType::Straight);
                assert!(!*closed);
                assert_eq!(*roundness, 0.0);
            }
            _ => panic!("expected Shape kind"),
        }
    }

    #[test]
    fn shape_sloppiness_serde_roundtrip() {
        let item = Item::new_shape(
            ShapeType::Rectangle,
            (10.0, 10.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        )
        .with_sloppiness(Sloppiness::Artist);
        assert_eq!(item.sloppiness(), Sloppiness::Artist);
        let s = serde_json::to_string(&item).unwrap();
        let back: Item = serde_json::from_str(&s).unwrap();
        assert_eq!(back.sloppiness(), Sloppiness::Artist);
        // seed 一并持久化，保证重开后抖动形状不变
        match (&item.kind, &back.kind) {
            (ItemKind::Shape { seed: a, .. }, ItemKind::Shape { seed: b, .. }) => {
                assert_eq!(*a, *b)
            }
            _ => panic!("expected Shape kind"),
        }
    }

    #[test]
    fn with_sloppiness_assigns_seed_only_when_zero() {
        let item = Item::new_shape(
            ShapeType::Rectangle,
            (10.0, 10.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let seed_of = |it: &Item| match &it.kind {
            ItemKind::Shape { seed, .. } => *seed,
            _ => panic!("expected Shape kind"),
        };
        assert_eq!(seed_of(&item), 0);

        let rough = item.clone().with_sloppiness(Sloppiness::Artist);
        let seed = seed_of(&rough);
        assert_ne!(seed, 0, "开启手绘应生成非 0 种子");
        // 二次切换保留原种子：重绘时轮廓不跳变
        assert_eq!(
            seed_of(&rough.clone().with_sloppiness(Sloppiness::Artist)),
            seed
        );
        assert_eq!(
            seed_of(&rough.clone().with_sloppiness(Sloppiness::Cartoonist)),
            seed
        );

        // 切档不改 seed（换档沿用同一抖动，观感连续）
        let other = rough.clone().with_sloppiness(Sloppiness::Architect);
        assert_eq!(other.sloppiness(), Sloppiness::Architect);
        assert_eq!(seed_of(&other), seed);

        // 关闭手绘不改 seed（再次打开沿用同一抖动）
        let off = rough.with_sloppiness(Sloppiness::Off);
        assert_eq!(off.sloppiness(), Sloppiness::Off);
        assert_eq!(seed_of(&off), seed);
    }

    #[test]
    fn sloppiness_is_off_for_non_shape_items() {
        let txt = Item::new_text("x".to_string(), 0.0, 0.0, 16.0, [255; 4]);
        assert_eq!(txt.sloppiness(), Sloppiness::Off);
        let frame = Item::new_frame(1, (10.0, 10.0), 0.0, 0.0, None);
        assert_eq!(frame.sloppiness(), Sloppiness::Off);
    }

    #[test]
    fn with_font_family_sets_text_and_ignores_non_text() {
        let txt = Item::new_text("x".to_string(), 0.0, 0.0, 16.0, [255; 4])
            .with_font_family(FontFamily::Handwriting);
        assert_eq!(
            txt.kind.text_style().map(|s| s.font_family),
            Some(FontFamily::Handwriting)
        );

        let bound = Item::new_text_in("x".to_string(), 0.0, 0.0, 16.0, [255; 4], Uuid::new_v4())
            .with_font_family(FontFamily::Handwriting);
        assert_eq!(
            bound.kind.text_style().map(|s| s.font_family),
            Some(FontFamily::Handwriting)
        );

        // 非 Text kind 原样返回，不 panic、不报错
        let frame = Item::new_frame(1, (10.0, 10.0), 0.0, 0.0, None)
            .with_font_family(FontFamily::Handwriting);
        assert!(frame.kind.text_style().is_none());
    }

    // ── crop 几何（旋转感知） ──

    /// 200×100 的图，放在 (10, 20)，scale 1.0。
    fn pixmap(rotation: f32) -> Item {
        let mut it = Item::new_pixmap(1, None, (200, 100), 10.0, 20.0, 1.0, 1.0);
        it.transform.rotation = rotation;
        it
    }

    const FULL: CropRect = CropRect {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 100.0,
    };

    fn assert_pts_eq(a: &[CanvasPoint], b: &[(f32, f32)]) {
        assert_eq!(a.len(), b.len());
        for (p, (x, y)) in a.iter().zip(b) {
            assert!(
                (p.x - x).abs() < 1e-3 && (p.y - y).abs() < 1e-3,
                "期望 ({x}, {y})，实际 ({}, {})",
                p.x,
                p.y
            );
        }
    }

    /// 模拟 CropItems 效果：套用 transform_after_crop 并写入 crop 字段。
    fn apply_crop(item: &Item, crop: CropRect) -> Item {
        let mut out = item.clone();
        out.transform = item
            .transform_after_crop(crop)
            .expect("应能算出新 transform");
        if let ItemKind::Pixmap { crop: c, .. } = &mut out.kind {
            *c = Some(crop);
        } else {
            panic!("apply_crop 只用于 Pixmap");
        }
        out
    }

    fn assert_quads_eq(a: &[CanvasPoint], b: &[CanvasPoint], ctx: &str) {
        for (p, q) in a.iter().zip(b.iter()) {
            assert!(
                (p.x - q.x).abs() < 1e-2 && (p.y - q.y).abs() < 1e-2,
                "{ctx}: 期望 ({}, {})，实际 ({}, {})",
                q.x,
                q.y,
                p.x,
                p.y
            );
        }
    }

    #[test]
    fn crop_corners_without_rotation_matches_item_corners() {
        let it = pixmap(0.0);
        let c = it.crop_corners(FULL).expect("Pixmap 应有 crop 角点");
        // 满幅裁剪 = item 自身；环形顺序 TL → TR → BR → BL
        assert_pts_eq(
            &c,
            &[(10.0, 20.0), (210.0, 20.0), (210.0, 120.0), (10.0, 120.0)],
        );
        assert_pts_eq(
            &it.crop_corners(FULL).unwrap(),
            &it.canvas_corners_ring()
                .iter()
                .map(|p| (p.x, p.y))
                .collect::<Vec<_>>(),
        );
    }

    #[test]
    fn crop_corners_follows_rotation() {
        // 90° 旋转（绕局部原点，即 item 左上角）：局部 (w,0) → 画布 (0,w)
        let it = pixmap(std::f32::consts::FRAC_PI_2);
        let c = it.crop_corners(FULL).expect("应有 crop 角点");
        assert_pts_eq(
            &c,
            &[
                (10.0, 20.0),   // TL 仍在旋转中心
                (10.0, 220.0),  // TR: +200 宽 → +200 y
                (-90.0, 220.0), // BR: 再 +100 高 → -100 x
                (-90.0, 20.0),  // BL
            ],
        );
    }

    #[test]
    fn crop_corners_is_subset_of_rotated_item() {
        // 45° 旋转 + 内缩裁剪：4 角必须落在 item 四边形内部
        // （crop 从 (50,25) 起而非 (0,0)，避免角点正好压在 item 边界上触发浮点判定抖动）
        let it = pixmap(std::f32::consts::FRAC_PI_4);
        let inner = CropRect::new(50.0, 25.0, 100.0, 50.0);
        let crop = it.crop_corners(inner).unwrap();
        for p in crop {
            assert!(
                it.contains_canvas_point(p),
                "crop 角点 ({}, {}) 应落在 item 内",
                p.x,
                p.y
            );
        }
    }

    #[test]
    fn crop_pixel_roundtrip_is_inverse_of_crop_corners() {
        let it = pixmap(0.7);
        let c = CropRect::new(20.0, 10.0, 120.0, 60.0);
        let corners = it.crop_corners(c).unwrap();
        // 4 角逆变换回原图像素，应还原 crop 的 4 角
        let expect = [(20.0, 10.0), (140.0, 10.0), (140.0, 70.0), (20.0, 70.0)];
        for (p, (x, y)) in corners.iter().zip(expect) {
            let (px, py) = it.canvas_to_crop_pixel(*p).expect("应可逆");
            assert!(
                (px - x).abs() < 1e-2 && (py - y).abs() < 1e-2,
                "期望 ({x}, {y})，实际 ({px}, {py})"
            );
        }
    }

    /// 已裁剪过的图片：item.crop = Some(..)，且 transform.scale 已按裁剪比例缩小
    /// （与 `CropItems` 命令一致）。返回 (item, 当前 crop)。
    fn cropped_pixmap(rotation: f32) -> (Item, CropRect) {
        let crop = CropRect::new(50.0, 25.0, 100.0, 50.0); // 原图右下半
        let mut it = Item::new_pixmap(1, None, (200, 100), 0.0, 0.0, 1.0, 1.0);
        if let ItemKind::Pixmap { crop: c, .. } = &mut it.kind {
            *c = Some(crop);
        }
        // 与 CropItems 一致：scale *= crop / original，使显示尺寸 = crop 像素尺寸
        it.transform.scale = CanvasVector::new(100.0 / 200.0, 50.0 / 100.0);
        it.transform.rotation = rotation;
        (it, crop)
    }

    #[test]
    fn reset_pixmap_transform_restores_full_upright_around_center() {
        let mut it = Item::new_pixmap(7, None, (200, 100), 40.0, 60.0, 1.5, 1.5);
        let crop = CropRect::new(40.0, 20.0, 80.0, 30.0);
        // 模拟真实裁剪命令：transform 与 crop 同步更新
        let t1 = it.transform_after_crop(crop).unwrap();
        it.transform = t1;
        if let ItemKind::Pixmap {
            crop: c,
            opacity,
            grayscale,
            ..
        } = &mut it.kind
        {
            *c = Some(crop);
            *opacity = 0.4;
            *grayscale = true;
        }
        it.transform.rotation = 0.65;
        it.transform.flip_h = true;
        it.transform.flip_v = true;

        let expanded = it
            .transform_after_crop(CropRect::new(0.0, 0.0, 200.0, 100.0))
            .unwrap();
        let reset = it.reset_pixmap_transform().unwrap();
        assert!(reset.rotation.abs() < 1e-6 && !reset.flip_h && !reset.flip_v);
        assert!(
            (reset.scale.x - 1.5).abs() < 1e-4,
            "显示缩放应还原到未裁剪比例 1.5"
        );
        assert!((reset.scale.x - expanded.scale.x).abs() < 1e-5);
        assert!(
            (reset.scale.y - reset.scale.x).abs() < 1e-5,
            "原本等比缩放的图片重置后仍保持等比"
        );

        // 中心锚点不动：重置前后局部中心 (100, 50) 映射到的画布点一致。
        let center_local = euclid::Point2D::<f32, ItemLocalSpace>::new(100.0, 50.0);
        let before_c = it.local_to_canvas().transform_point(center_local);
        let mut after_item = it.clone();
        after_item.transform = reset;
        if let ItemKind::Pixmap {
            crop,
            opacity,
            grayscale,
            ..
        } = &mut after_item.kind
        {
            *crop = None;
            *opacity = 1.0;
            *grayscale = false;
        }
        let after_c = after_item.local_to_canvas().transform_point(center_local);
        assert!(
            (before_c.x - after_c.x).abs() < 1e-2 && (before_c.y - after_c.y).abs() < 1e-2,
            "重置后中心不应移动：前 {before_c:?} 后 {after_c:?}"
        );
        assert!(
            !after_item.pixmap_needs_reset(),
            "重置后不应再判定为需要重置（避免产生空 undo）"
        );
    }

    #[test]
    fn pixmap_needs_reset_covers_exactly_recoverable_fields() {
        let mut it = Item::new_pixmap(1, None, (200, 100), 0.0, 0.0, 1.0, 1.0);
        assert!(!it.pixmap_needs_reset());

        // 纯显示尺寸缩放不属于重置范围
        it.transform.scale = CanvasVector::new(3.0, 0.5);
        assert!(!it.pixmap_needs_reset());
        it.transform.scale = CanvasVector::new(1.0, 1.0);

        let mutations: Vec<fn(&mut Item)> = vec![
            |i| {
                if let ItemKind::Pixmap { crop, .. } = &mut i.kind {
                    *crop = Some(CropRect::new(0.0, 0.0, 200.0, 100.0)); // 即使裁满整图，Some(crop) 也归 None
                }
            },
            |i| i.transform.flip_h = true,
            |i| i.transform.flip_v = true,
            |i| i.transform.rotation = 0.2,
            |i| {
                if let ItemKind::Pixmap { opacity, .. } = &mut i.kind {
                    *opacity = 0.5;
                }
            },
            |i| {
                if let ItemKind::Pixmap { grayscale, .. } = &mut i.kind {
                    *grayscale = true;
                }
            },
        ];
        for (idx, m) in mutations.into_iter().enumerate() {
            let mut probe = it.clone();
            m(&mut probe);
            assert!(
                probe.pixmap_needs_reset(),
                "第 {idx} 项偏离应被识别为需要重置"
            );
        }
    }

    #[test]
    fn reset_pixmap_commands_undo_redo_as_one_unit() {
        use crate::commands::{CropItems, MultiCommand, SetPixmapProps};

        let mut session = crate::session::Session::new();
        let mut it = Item::new_pixmap(3, None, (200, 100), 10.0, 20.0, 1.2, 1.2);
        let crop = CropRect::new(20.0, 10.0, 90.0, 50.0);
        it.transform = it.transform_after_crop(crop).unwrap();
        if let ItemKind::Pixmap {
            crop: c,
            opacity,
            grayscale,
            ..
        } = &mut it.kind
        {
            *c = Some(crop);
            *opacity = 0.3;
            *grayscale = true;
        }
        it.transform.rotation = 0.5;
        it.transform.flip_v = true;
        let id = it.id;
        let orig_transform = it.transform;
        let orig_opacity = 0.3_f32;
        session.scene.add_item(it);

        let new_transform = session
            .scene
            .get_item(&id)
            .unwrap()
            .reset_pixmap_transform()
            .unwrap();
        let cmds: Vec<Box<dyn crate::commands::Command>> = vec![
            Box::new(CropItems::new(
                id,
                Some(crop),
                None,
                orig_transform,
                new_transform,
            )),
            Box::new(
                SetPixmapProps::new(id)
                    .with_opacity(orig_opacity, 1.0)
                    .with_grayscale(true, false),
            ),
        ];
        session.push(Box::new(MultiCommand::new(cmds)));

        let get = |s: &crate::session::Session| {
            let it = s.scene.get_item(&id).unwrap();
            let (crop, op, gray) = match &it.kind {
                ItemKind::Pixmap {
                    crop,
                    opacity,
                    grayscale,
                    ..
                } => (*crop, *opacity, *grayscale),
                _ => unreachable!(),
            };
            (it.transform, crop, op, gray)
        };

        let (t_now, c_now, o_now, g_now) = get(&session);
        assert_eq!(c_now, None);
        assert_eq!(o_now, 1.0);
        assert!(!g_now);
        assert!((t_now.rotation - new_transform.rotation).abs() < 1e-6);

        assert!(session.undo(), "一步 Ctrl+Z 应回滚整批重置");
        let (t_undo, c_undo, o_undo, g_undo) = get(&session);
        assert_eq!(c_undo, Some(crop));
        assert!((o_undo - orig_opacity).abs() < 1e-6);
        assert!(g_undo);
        assert!((t_undo.pos.x - orig_transform.pos.x).abs() < 1e-4);
        assert!((t_undo.pos.y - orig_transform.pos.y).abs() < 1e-4);
        assert!((t_undo.scale.x - orig_transform.scale.x).abs() < 1e-4);
        assert!((t_undo.rotation - orig_transform.rotation).abs() < 1e-4);
        assert_eq!(t_undo.flip_v, orig_transform.flip_v);

        assert!(session.redo(), "redo 应重新应用全部重置");
        let (_, c_redo, o_redo, g_redo) = get(&session);
        assert_eq!(c_redo, None);
        assert_eq!(o_redo, 1.0);
        assert!(!g_redo);
    }

    #[test]
    fn crop_corners_matches_item_when_rect_equals_current_crop() {
        // 二次进入裁剪模式、未改动裁剪框时，裁剪框应与图片本身重合
        let (it, crop) = cropped_pixmap(0.0);
        let quad = it.crop_corners(crop).unwrap();
        let item = it.canvas_corners_ring();
        for (a, b) in quad.iter().zip(item.iter()) {
            assert!(
                (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3,
                "裁剪框 ({}, {}) 应与图片角点 ({}, {}) 重合",
                a.x,
                a.y,
                b.x,
                b.y
            );
        }
    }

    #[test]
    fn crop_corners_on_cropped_item_follows_rotation() {
        // 已裁剪 + 旋转 90°：裁剪框仍与图片重合（相对关系不受旋转影响）
        let (it, crop) = cropped_pixmap(std::f32::consts::FRAC_PI_2);
        let quad = it.crop_corners(crop).unwrap();
        let item = it.canvas_corners_ring();
        for (a, b) in quad.iter().zip(item.iter()) {
            assert!(
                (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3,
                "旋转下裁剪框仍应与图片重合：({}, {}) vs ({}, {})",
                a.x,
                a.y,
                b.x,
                b.y
            );
        }
    }

    #[test]
    fn crop_pixel_roundtrip_on_cropped_item() {
        // 已裁剪 + 旋转：在图片内再选一个子区域，往返应还原
        let (it, base) = cropped_pixmap(0.6);
        let inner = CropRect::new(base.x + 20.0, base.y + 10.0, 60.0, 30.0);
        let quad = it.crop_corners(inner).unwrap();
        let expect = [
            (base.x + 20.0, base.y + 10.0),
            (base.x + 80.0, base.y + 10.0),
            (base.x + 80.0, base.y + 40.0),
            (base.x + 20.0, base.y + 40.0),
        ];
        for (p, (x, y)) in quad.iter().zip(expect) {
            let (px, py) = it.canvas_to_crop_pixel(*p).unwrap();
            assert!(
                (px - x).abs() < 1e-2 && (py - y).abs() < 1e-2,
                "期望 ({x}, {y})，实际 ({px}, {py})"
            );
        }
    }

    /// 核心不变式：应用裁剪后，item 的 4 角应正好落在裁剪前裁剪框的 4 角上
    /// ——即裁剪只是把边框收缩到该区域，不改变区域在画布上的位置/尺寸/角度。
    #[test]
    fn transform_after_crop_keeps_region_in_place_when_rotated() {
        let mut it = pixmap(0.7);
        it.transform.scale = CanvasVector::new(1.3, 1.3);
        let c = CropRect::new(30.0, 20.0, 100.0, 50.0);

        let before = it.crop_corners(c).expect("应有 crop 角点");
        let after = apply_crop(&it, c);
        assert_quads_eq(
            &after.canvas_corners_ring(),
            &before,
            "旋转下裁剪后边框应对齐裁剪框",
        );
    }

    #[test]
    fn transform_after_crop_keeps_region_in_place_when_flipped() {
        let mut it = pixmap(-0.4);
        it.transform.scale = CanvasVector::new(0.8, 1.5);
        it.transform.flip_h = true;
        it.transform.flip_v = true;
        let c = CropRect::new(20.0, 15.0, 120.0, 60.0);

        let before = it.crop_corners(c).expect("应有 crop 角点");
        let after = apply_crop(&it, c);
        assert_quads_eq(
            &after.canvas_corners_ring(),
            &before,
            "翻转下裁剪后边框应对齐裁剪框",
        );
    }

    /// 回归：二次裁剪曾以「整图尺寸」而非「当前可见区域」为基准，导致图片被
    /// 再缩小一次。两步裁剪的结果必须与一步裁到最终区域完全一致。
    #[test]
    fn repeated_crop_is_equivalent_to_single_crop() {
        let mut it = pixmap(0.7);
        it.transform.scale = CanvasVector::new(1.3, 1.3);

        let c1 = CropRect::new(20.0, 10.0, 150.0, 80.0);
        let c2 = CropRect::new(50.0, 30.0, 60.0, 40.0); // c2 ⊂ c1

        let two_step = apply_crop(&apply_crop(&it, c1), c2);
        let one_step = apply_crop(&it, c2);

        assert_quads_eq(
            &two_step.canvas_corners_ring(),
            &one_step.canvas_corners_ring(),
            "二次裁剪应与一次裁到 c2 等价",
        );
    }

    #[test]
    fn transform_after_crop_preserves_rotation_and_flip() {
        let mut it = pixmap(0.7);
        it.transform.flip_h = true;
        let t = it
            .transform_after_crop(CropRect::new(10.0, 10.0, 50.0, 50.0))
            .expect("应能算出新 transform");
        assert!((t.rotation - 0.7).abs() < 1e-6);
        assert!(t.flip_h);
        assert!(!t.flip_v);
    }

    #[test]
    fn transform_after_crop_returns_none_for_degenerate_rect() {
        let it = pixmap(0.0);
        assert!(it
            .transform_after_crop(CropRect::new(0.0, 0.0, 0.0, 10.0))
            .is_none());
        assert!(it
            .transform_after_crop(CropRect::new(0.0, 0.0, 10.0, 0.0))
            .is_none());
    }

    #[test]
    fn crop_geometry_returns_none_for_non_pixmap() {
        let txt = Item::new_text("x".to_string(), 0.0, 0.0, 16.0, [255; 4]);
        assert!(txt.crop_corners(FULL).is_none());
        assert!(txt
            .canvas_to_crop_pixel(CanvasPoint::new(1.0, 1.0))
            .is_none());
        assert!(txt.original_pixel_size().is_none());
    }

    #[test]
    fn canvas_corners_ring_is_counter_clockwise_order() {
        // 环形顺序下，相邻点连线不应交叉：用叉积符号一致性验证（无旋转的矩形）
        let it = pixmap(0.0);
        let r = it.canvas_corners_ring();
        let mut sign = 0.0f32;
        for i in 0..4 {
            let a = r[i];
            let b = r[(i + 1) % 4];
            let c = r[(i + 2) % 4];
            let cross = (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x);
            assert!(cross.abs() > 1e-6, "相邻边不应共线");
            if sign == 0.0 {
                sign = cross.signum();
            } else {
                assert_eq!(sign, cross.signum(), "环形顺序应保持同一绕向");
            }
        }
    }

    #[test]
    fn frame_serde_roundtrip_preserves_fields() {
        let f = Item::new_frame(7, (300.0, 200.0), 10.0, 20.0, Some("封面".to_string()));
        let s = serde_json::to_string(&f).unwrap();
        let back: Item = serde_json::from_str(&s).unwrap();
        assert_eq!(back.id, f.id);
        assert!(back.is_frame());
        assert_eq!(back.frame_number(), Some(7));
        assert!(back.bounding_rect().width() >= 300.0);
        match &back.kind {
            ItemKind::Frame {
                number,
                name,
                base_size,
                follow_global_ratio,
            } => {
                assert_eq!(*number, 7);
                assert_eq!(name.as_deref(), Some("封面"));
                assert_eq!(*base_size, (300.0, 200.0));
                // new_frame 构造的画框默认跟随全局比例，roundtrip 后保持
                assert!(*follow_global_ratio);
            }
            _ => panic!("expected Frame kind"),
        }
    }

    #[test]
    fn frame_serde_without_name_loads_as_none() {
        // 旧/外部 JSON 未提供 name 字段 → 加载为 None（serde default）。
        let json = r#"{
            "Frame": {
                "base_size": [400.0, 300.0],
                "number": 3
            }
        }"#;
        let kind: ItemKind = serde_json::from_str(json).unwrap();
        match &kind {
            ItemKind::Frame { number, name, .. } => {
                assert_eq!(*number, 3);
                assert!(name.is_none());
            }
            _ => panic!("expected Frame kind"),
        }
    }

    #[test]
    fn frame_serde_without_follow_global_ratio_loads_as_false() {
        // 旧存档无 follow_global_ratio 字段 → 按 false 加载（不联动全局，行为不变）。
        let json = r#"{
            "Frame": {
                "base_size": [400.0, 300.0],
                "number": 3
            }
        }"#;
        let kind: ItemKind = serde_json::from_str(json).unwrap();
        match &kind {
            ItemKind::Frame {
                follow_global_ratio,
                ..
            } => assert!(!follow_global_ratio),
            _ => panic!("expected Frame kind"),
        }
    }

    #[test]
    fn frame_geom_for_ratio_keeps_long_edge_and_center() {
        use crate::commands::FrameGeom;
        // 200×100（横长）套 16:9：长边 200 不变，短边 = 200*9/16 = 112.5
        let g = FrameGeom {
            pos: (0.0, 0.0),
            base: (200.0, 100.0),
            scale: (1.0, 1.0),
        };
        let n = frame_geom_for_ratio(g, (16.0, 9.0));
        assert!((n.base.0 - 200.0).abs() < 1e-4);
        assert!((n.base.1 - 112.5).abs() < 1e-4);
        // 中心锚定：原中心 (100, 50) 不动
        let cx = n.pos.0 + n.base.0 / 2.0;
        let cy = n.pos.1 + n.base.1 / 2.0;
        assert!((cx - 100.0).abs() < 1e-4 && (cy - 50.0).abs() < 1e-4);
        // scale 归一
        assert_eq!(n.scale, (1.0, 1.0));
        // scale≠1 的旧几何按有效尺寸（base × scale）参与计算
        let g2 = FrameGeom {
            pos: (0.0, 0.0),
            base: (100.0, 100.0),
            scale: (2.0, 2.0), // 有效 200×200
        };
        let n2 = frame_geom_for_ratio(g2, (1.0, 1.0));
        assert!((n2.base.0 - 200.0).abs() < 1e-4 && (n2.base.1 - 200.0).abs() < 1e-4);
    }

    #[test]
    fn constrain_drag_to_ratio_follows_dominant_axis() {
        // 横向主导：终点 x 保持，y 按比例重算（16:9 → h = w*9/16）
        let start = CanvasPoint::new(0.0, 0.0);
        let c = constrain_drag_to_ratio(start, CanvasPoint::new(160.0, 50.0), (16.0, 9.0));
        assert!((c.x - 160.0).abs() < 1e-4);
        assert!((c.y - 90.0).abs() < 1e-4);
        // 纵向主导：终点 y 保持，x 按比例重算
        let c2 = constrain_drag_to_ratio(start, CanvasPoint::new(30.0, 90.0), (16.0, 9.0));
        assert!((c2.x - 160.0).abs() < 1e-4);
        assert!((c2.y - 90.0).abs() < 1e-4);
        // 反向拖（起点向左上）方向保留
        let c3 = constrain_drag_to_ratio(start, CanvasPoint::new(-160.0, -20.0), (16.0, 9.0));
        assert!((c3.x + 160.0).abs() < 1e-4);
        assert!((c3.y + 90.0).abs() < 1e-4);
    }

    #[test]
    fn frame_follow_global_ratio_helpers() {
        let mut f = Item::new_frame(1, (100.0, 100.0), 0.0, 0.0, None);
        assert!(f.frame_follows_global_ratio());
        f.set_frame_follow_global_ratio(false);
        assert!(!f.frame_follows_global_ratio());
        // 非画框无副作用
        let mut s = Item::new_shape(
            crate::shape::ShapeType::Rectangle,
            (50.0, 50.0),
            0.0,
            0.0,
            crate::shape::StrokeStyle::default(),
            None,
        );
        s.set_frame_follow_global_ratio(true);
        assert!(!s.frame_follows_global_ratio());
    }

    // ── 墨迹（Freedraw，plan #10）──

    fn make_freedraw() -> Item {
        // 画布点：一条从 (100,50) 向右下走的短斜线，基准宽 4、恒压（等宽）。
        let canvas = vec![(100.0, 50.0), (140.0, 50.0), (160.0, 90.0)];
        Item::new_freedraw(&canvas, &[1.0, 1.0, 1.0], 4.0, [10, 20, 30, 255])
    }

    #[test]
    fn freedraw_normalizes_points_to_aabb_origin() {
        let it = make_freedraw();
        // transform.pos 落在点集 AABB 左上角 (100,50)。
        assert!((it.transform.pos.x - 100.0).abs() < 1e-3);
        assert!((it.transform.pos.y - 50.0).abs() < 1e-3);
        match &it.kind {
            ItemKind::Freedraw { points, .. } => {
                assert_eq!(points[0], (0.0, 0.0));
                assert_eq!(points[1], (40.0, 0.0));
            }
            _ => panic!("expected Freedraw kind"),
        }
        // base_size = 点集 AABB 宽高 (60,40)。
        let size = it.base_size();
        assert!((size.x - 60.0).abs() < 1e-3);
        assert!((size.y - 40.0).abs() < 1e-3);
    }

    #[test]
    fn freedraw_hit_uses_variable_half_width() {
        let it = make_freedraw();
        // 第一段中心线中点上方 1px（半宽 2 + 容差 3 = 5 阈值内）→ 命中。
        assert!(it.contains_canvas_point(CanvasPoint::new(120.0, 51.0)));
        // 远离所有段（右上方 40px）→ 不命中。
        assert!(!it.contains_canvas_point(CanvasPoint::new(140.0, 5.0)));
    }

    #[test]
    fn freedraw_serde_roundtrip() {
        let it = make_freedraw();
        let s = serde_json::to_string(&it).unwrap();
        assert!(s.contains("\"Freedraw\""));
        let back: Item = serde_json::from_str(&s).unwrap();
        assert_eq!(back.id, it.id);
        match (&it.kind, &back.kind) {
            (
                ItemKind::Freedraw {
                    points: pa,
                    pressures: wa,
                    stroke_width: sa,
                    color: ca,
                },
                ItemKind::Freedraw {
                    points: pb,
                    pressures: wb,
                    stroke_width: sb,
                    color: cb,
                },
            ) => {
                assert_eq!(pa, pb);
                assert_eq!(wa, wb);
                assert_eq!(*sa, *sb);
                assert_eq!(ca, cb);
            }
            _ => panic!("expected Freedraw on both"),
        }
    }

    /// P2 旧档迁移：历史 Text 的 `transform.scale` 烘焙进字号（旧自由文字字形
    /// 公式 `font_size × |scale.x|`；`scale.y` 只作用于过边框、从未作用于字形，
    /// 丢弃），清 flip 位；幂等；非 Text 不触碰。
    #[test]
    fn normalize_text_transform_bakes_legacy_scale_into_font_size() {
        let mut text = Item::new_text("hi".to_string(), 10.0, 20.0, 20.0, [255; 4]);
        text.transform.scale = CanvasVector::new(2.0, 3.0);
        text.transform.flip_h = true;
        text.transform.flip_v = true;
        text.transform.rotation = 0.5;
        assert!(text.normalize_text_transform());
        match &text.kind {
            ItemKind::Text { font_size, .. } => assert_eq!(*font_size, 40.0),
            _ => panic!("expected Text"),
        }
        assert_eq!(text.transform.scale, CanvasVector::new(1.0, 1.0));
        assert!(!text.transform.flip_h && !text.transform.flip_v);
        assert_eq!(text.transform.rotation, 0.5, "迁移不得改旋转");
        assert_eq!(text.transform.pos, CanvasVector::new(10.0, 20.0));
        assert!(!text.normalize_text_transform(), "第二次调用应无操作");

        // 非 Text 不触碰
        let mut shape = Item::new_shape(
            crate::shape::ShapeType::Rectangle,
            (10.0, 10.0),
            0.0,
            0.0,
            crate::shape::StrokeStyle::default(),
            None,
        );
        shape.transform.scale = CanvasVector::new(2.0, 2.0);
        shape.transform.flip_h = true;
        assert!(!shape.normalize_text_transform());
        assert_eq!(shape.transform.scale, CanvasVector::new(2.0, 2.0));
        assert!(shape.transform.flip_h);
    }
}
