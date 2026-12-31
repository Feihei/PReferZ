//! 极简 i18n：枚举查表方案（无外部依赖）。
//!
//! 设计：`Lang` 枚举 + `t(lang, key)` 函数，所有文案集中在 `TRANSLATIONS` 表。
//! 新增语言只需扩展 `Lang` 变体 + `TRANSLATIONS` 对应分支。

use serde::{Deserialize, Serialize};

use crate::keymap::Action;

/// 支持的语言。默认 `En`，可在设置面板切换为 `Zh`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Lang {
    #[default]
    En,
    Zh,
}

impl Lang {
    pub fn display_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Zh => "中文",
        }
    }

    /// 悬浮 HUD 语言按钮用的极短标签（`EN` / `中`），比 `display_name` 省地方。
    pub fn short_name(self) -> &'static str {
        match self {
            Lang::En => "EN",
            Lang::Zh => "中",
        }
    }

    /// 切换到另一种语言。
    pub fn toggled(self) -> Lang {
        match self {
            Lang::En => Lang::Zh,
            Lang::Zh => Lang::En,
        }
    }
}

/// 翻译 key。新增文案在此追加变体，然后在 `translate` 中提供两种语言文案。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum T {
    // ── 右键菜单 ──
    NewCanvas,
    OpenProject,
    LoadImage,
    PasteImage, // 含 {0} 快捷键占位
    Save,
    SaveAs,
    ExportScene,
    ExportImagesToDir,
    DeleteSelected,
    Copy, // 复制选中（右键菜单，有选中时才显示）
    Cut,  // 剪切选中（右键菜单，有选中时才显示）
    BringToFront,
    SendToBack,
    MoveForward,
    MoveBackward,
    CropMode,
    NormalizeSize,
    Arrange,
    NormalizeByWidth,
    NormalizeByHeight,
    NormalizeByArea,
    ArrangeLinear,
    ArrangeGrid,
    ArrangeOptimal,
    Settings,
    About, // 右键菜单「关于」
    FitToCanvas,
    ZoomToSelection,
    ResetZoom,
    ZoomIn,
    ZoomOut,
    ZoomHint,
    OpenHelp, // plan #25：HUD ? 按钮 hover 提示
    Exit,
    ToggleGrayscale,
    CancelGrayscale,
    ColorPickerMode,
    ExitColorPicker,
    // ── 导出子菜单 ──
    ExportSelectionMenu, // 导出当前选择…（无选中=全部）
    ExportImagesMenu,    // 导出选中图片到目录…（无选中=全部图片）
    // ── 导出选区对话框（Ctrl+Shift+E）──
    ExportSelectionDialog,     // 对话框标题：导出选区
    ExportTransparentBg,       // 透明背景
    ExportToPng,               // 导出 PNG
    ExportToJpg,               // 导出 JPG
    ExportToWebP,              // 导出 WebP（无损）
    ExportToSvg,               // 导出 SVG
    ExportCopyToClipboard,     // 复制到剪贴板
    ExportFormatOriginal,      // 目录导出：原格式
    ExportImagesDialogTitle,   // 目录导出小窗标题
    ExportImagesScopeAll,      // 全部图片
    ExportImagesScopeSelected, // 选中图片
    ExportImagesScopeView,     // 视口内图片
    ExportImagesChooseDir,     // 选择目录…
    ExportImagesCancel,        // 取消
    // ── 粘贴为 / 格式转换 ──
    PasteAsDialogTitle,     // 粘贴为
    MenuConvertFormat,      // 转换格式
    MenuResetImage,         // 重置图片
    TooltipResetImageHint,  // 重置图片范围说明（hover）
    FlashImagesReset,       // 已重置 {0} 张图片
    FlashConverting,        // 正在转换图片…
    FlashConvertInProgress, // 上一批图片仍在转换中
    FlashConvertedImages,   // 已转换 {0} 张图片
    FlashNothingToConvert,  // 图片已是该格式
    FlashConvertFailed,     // 格式转换失败
    ExportSizeLabel,        // 尺寸 {0} × {1} px · 导出 {2} × {3} px
    ExportScaleLabel,       // 倍率
    FlashCopiedToClipboard, // 图片已复制到剪贴板
    // ── flash 消息 ──
    FlashTextCreated,
    FlashTextUpdated,
    FlashUndo,
    FlashRedo,
    FlashNewCanvas,
    FlashNoClipboardImage,
    FlashNoClipboardContent,
    FlashCanvasEmptyNoExport,
    FlashNoSelectionToExport,
    FlashPixelDataNotReady,
    FlashResetZoom,
    FlashBroughtToFront,
    FlashSentToBack,
    FlashMovedForward,
    FlashMovedBackward,
    FlashFitToCanvas,
    FlashZoomToSelection,
    FlashZoom100,
    FlashNoSelection,
    FlashFitRestore,
    FlashToggleGrayscale,
    FlashCropNeedSingleImage,
    FlashCropImageOnly,
    FlashCropHint,
    FlashCropNoChange,
    FlashCropInvalidSize,
    FlashCropApplied,
    FlashCropCancelled,
    FlashColorPickerMissed,
    FlashColorPickerImageOnly,
    FlashColorPickerHint, // 取色器模式：单击图片采样 · Esc 退出
    ColorPickerPos,       // 取色浮层：原图像素坐标标签
    PureViewExitHint,     // 纯净视图底部短暂/悬停退出提示
    FlashColorCopiedHex,  // 取色后已复制 HEX 色值到剪贴板（{0}=色值）
    MenuLockCanvas,
    MenuUnlockCanvas,
    TooltipLockCanvas,
    FlashLockBlockedEditing,
    FlashCanvasLockedHint,
    FlashCanvasLocked,
    FlashNormalizeNeedMultiple,
    FlashExportedTo,           // 已导出到 {path}
    FlashExportImagesTo,       // 导出图片到 {path}
    FlashPasteImage,           // 粘贴图片（进度条）
    FlashExportProgress,       // 导出: {path}（进度条）
    FlashExportImagesProgress, // 导出图片到: {path}（进度条）
    FlashExportedNImages,      // 已导出 {n} 个图片到 {path}
    FlashExportFailed,         // 导出失败: {err}
    FlashProcessing,           // 处理中...（进度条默认）
    FlashDuplicated,           // 已复制 {0} 个元素（Ctrl+拖动 / Ctrl+D）
    FlashCopied,               // 已复制 {0} 项（Ctrl+C）
    FlashCut,                  // 已剪切 {0} 项（Ctrl+X）
    // ── flash / 进度条文案（原散落在 preferz_app.rs 里写死中文，收进表内）──
    FlashSaved,           // 已保存: {0}
    FlashSaveFailed,      // 保存失败: {0}
    FlashOpened,          // 已打开: {0}
    FlashOpenFailed,      // 打开失败: {0}
    FlashHelpSpawnFailed, // plan #25：启动帮助窗口失败: {0}
    FlashImported,        // 已导入: {0}
    FlashImportFailed,    // 导入失败 {0}: {1}
    FlashClipboardFailed, // 剪贴板访问失败: {0}
    ProgressImportImage,  // 导入图片: {0}（进度条）
    ProgressOpenFile,     // 打开文件: {0}（进度条）
    ProgressSaveFile,     // 保存文件: {0}（进度条）
    FlashFlipH,           // 水平翻转
    FlashFlipV,           // 垂直翻转
    FlashTransform,       // 变换: 缩放=({0}, {1}) 旋转={2}°
    FlashFontSize,        // 字号: {0}
    FlashRotationReset,   // 旋转已复位
    FlashMoved,           // 移动: ({0}, {1})
    FlashDeleted,         // 已删除 {0} 项
    FlashShapeCreated,    // 已创建图形
    FlashLineCreated,     // 已创建直线
    FlashArrowCreated,    // 已创建箭头
    FlashFrameCreated,    // 已创建画框 #{0}
    FlashFrameRenumbered, // 画框编号 → #{0}
    // ── 图表粘贴（plan #8）──
    ChartChooserTitle,  // 检测到两列数据，粘贴为图表
    ChartChooserBar,    // 柱状图
    ChartChooserLine,   // 折线图
    ChartChooserCancel, // 取消
    ChartChooserMore,   // …还有 {0} 行
    FlashChartCreated,  // 已创建图表
    // ── mermaid 流程图（plan #9）──
    MenuMermaid,             // 右键菜单：Mermaid 图表…
    MermaidTitle,            // 弹窗标题
    MermaidPlaceholder,      // 语法提示
    MermaidGenerate,         // 生成
    FlashMermaidParseFailed, // 解析失败：{0}
    FlashMermaidCreated,     // 已生成流程图：{0} 个节点、{1} 条边
    // ── 元素超链接（plan #6）──
    MenuEditLink,       // 右键菜单：添加/编辑链接（恰选中 1 项时显示）
    MenuRemoveLink,     // 右键菜单：移除链接（选中项已有链接时显示）
    PropsSectionLink,   // 属性面板节标题
    LinkPlaceholder,    // 链接输入框 placeholder
    LinkBrowseFile,     // 属性面板：选择本地文件…
    LinkBrowseFolder,   // 属性面板：选择本地文件夹…
    FlashLinkBrowser,   // 已在浏览器打开: {0}
    FlashLinkNewWindow, // 已在新窗口打开: {0}
    FlashLinkOpened,    // 已在系统默认程序打开: {0}
    FlashLinkBlocked,   // 出于安全原因已阻止打开: {0}
    FlashLinkInvalid,   // 链接无效或目标不存在: {0}
    FlashLinkRemoved,   // 已移除链接
    // ── 自动保存（plan #5）──
    SettingsAutosave,
    UnitMinutes, // 分钟单位后缀（如 "min" / "分钟"）         // 设置面板节标题
    SettingsAutosaveEnabled, // 启用自动保存（checkbox）
    SettingsAutosaveInterval, // 自动保存间隔（分钟档位按钮）
    ProgressAutosave, // 自动保存: {path}（进度条）
    AutosaveRestorePrompt, // 检测到较新的自动保存备份…
    AutosaveRestore, // 恢复
    AutosaveDismiss, // 忽略
    FlashAutosaveFailed, // 自动保存失败: {0}
    FlashNoSelectedImages, // 无选中的图片项
    FlashNoExportableImages, // 无可导出的图片项
    FlashArranged, // 排列：{0}
    FlashAligned, // 对齐：{0}
    FlashDistributed, // 分布：{0}
    FlashNormalized, // 归一化：{0}
    ArrangeModeLinear, // 线形（toast 用，不带菜单里的快捷键提示）
    ArrangeModeGrid, // 网格
    ArrangeModeOptimal, // 最优装箱
    // ── 欢迎页 ──
    WelcomeTitle, // PReferZ（固定不翻译）
    WelcomeRecentFiles,
    WelcomeHint,
    // ── 设置面板 ──
    SettingsTitle,
    AboutTitle,
    AboutVersion,
    AboutDescription,
    AboutRepository,
    AboutCheckUpdate,
    AboutChecking,
    AboutUpToDate,
    AboutUpdateAvailable,
    AboutDownload,
    AboutCheckFailed,
    AboutCopyDiagnostics,
    AboutDonate,
    Feedback,
    FlashDiagnosticsCopied,
    SettingsDefaultStyle,
    DefaultStyleSketch,
    DefaultStyleClean,
    SettingsArrange,
    SettingsSpacing,
    SettingsWindow,
    SettingsAlwaysOnTop,
    SettingsFrameless,
    SettingsBgAlpha,
    SettingsCanvasBg,
    CanvasBgFollowTheme,
    CanvasBgCustom,
    SettingsCanvasCheckerboard,
    SettingsLanguage,
    SettingsTheme,
    SettingsShortcuts,
    SettingsKeymapHint,
    SettingsKeymapCapturing,
    SettingsKeymapUnbound,
    SettingsKeymapRestore,
    SettingsKeymapConflict,
    // ── 保存提示对话框 ──
    SavePromptMessage,
    SavePromptSave,
    SavePromptDiscard,
    SavePromptCancel,
    // ── 绘制工具/样式面板 ──
    ToolSelect,
    ToolRectangle,
    ToolEllipse,
    ToolDiamond,
    ToolLine,
    ToolElbow,
    #[allow(dead_code)]
    ToolFrame,
    /// 多边形工具（Phase I）。
    ToolPolygon,
    /// 徒手绘制工具（plan #10）。
    ToolFreehand,
    /// 文字工具（plan #22）：点画布起一段自由文本，替代「双击建文本」。
    ToolText,
    /// 墨迹创建成功反馈（plan #10）。
    FlashFreedrawCreated,
    /// 多边形收尾反馈：顶点不足 3 个时无法成面（Phase I）。
    PolygonTooFewPoints,
    /// 多边形创建成功反馈（Phase I）。
    PolygonCreated,
    Present,
    PresentNoFrames,
    StyleStrokeColor,
    StyleStrokeWidth,
    /// 线型标题（属性栏 / 默认样式栏）。
    StyleDashLabel,
    StyleDashSolid,
    StyleDashDashed,
    StyleDashDotted,
    StyleFillNone,
    /// 填充节标题。
    StyleFillLabel,
    /// 填充不透明度滑块（plan #2）。
    StyleFillOpacity,
    /// 不透明度 5 档按钮文案（plan #2 档位化）。
    OpMin,
    OpLow,
    OpMed,
    OpHigh,
    OpMax,
    /// 填充样式五态（无填充复用 StyleFillNone）。
    StyleFillSolid,
    StyleFillHachure,
    StyleFillCrossHatch,
    StyleFillZigzag,
    StyleFillDots,
    /// 绘制工具激活时的默认样式侧栏标题。
    PropsDefaultsTitle,
    StyleClosed,
    // ── 箭头样式 ──
    StyleArrowStart,
    StyleArrowEnd,
    /// 箭头五态：无 / 箭头 / 三角 / 空心三角 / 圆点（属性栏以小图标呈现，此处为悬停提示文案）。
    StyleArrowNone,
    StyleArrowArrow,
    StyleArrowTriangle,
    StyleArrowTriangleOutline,
    StyleArrowDot,
    // ── 曲线 / 圆角（Phase I）──
    StyleCurve,
    StyleCurveStraight,
    StyleCurveCurved,
    StyleRoundness,
    // ── 属性侧栏（Phase H）──
    /// 面板标题里的选中数量：`已选 {0} 项`。
    PropsSelectedCount,
    /// 选中项类型不一致时的提示。
    PropsMixedSelection,
    /// 多选时某属性值各不相同的标注（Excalidraw 的 "Mixed"）。
    PropsMixedValue,
    /// 分节标题：形状 / 文字 / 图片 / 画框。
    PropsSectionShape,
    PropsSectionFreedraw,
    PropsSectionText,
    PropsSectionPixmap,
    PixmapFormatLabel, // 图片存储格式标签
    PropsSectionFrame,
    /// 分节标题：跨类型多选的公共属性（属性级交集，Excalidraw 同款语义）。
    PropsSectionCommon,
    /// 画框节：编号字段的标签。
    PropsFrameNumber,
    // ── 对齐 / 分布（plan #6）──
    /// 属性栏分节标题：对齐。
    PropsSectionAlign,
    /// 属性栏分节标题：叠放顺序。
    PropsSectionZOrder,
    /// 6 向对齐。
    AlignLeft,
    AlignHCenter,
    AlignRight,
    AlignTop,
    AlignVCenter,
    AlignBottom,
    /// 分节标题：分布。
    Distribute,
    /// 分布四选：轴向 × 基准（等距 = 边界空隙相等；等心 = 中心距相等）。
    DistributeHGap,
    DistributeHCenters,
    DistributeVGap,
    DistributeVCenters,
    /// 分布需要 ≥3 个元素（不足时按钮禁用并提示）。
    FlashDistributeNeedThree,
    // ── 端点吸附（plan #5）──
    /// 线/箭头端点吸附到图形边缘时的提示。
    FlashSnappedToShape,
    // ── 多边形顶点编辑（plan #4）──
    /// Alt+单击删除顶点成功。
    FlashVertexDeleted,
    /// 开放折线顶点数已达下限，拒绝删除。
    FlashVertexMinOpen,
    /// 闭合多边形顶点数已达下限，拒绝删除。
    FlashVertexMinClosed,
    /// 端点拖回起点附近，自动闭合成多边形。
    FlashPolygonClosed,
    /// 拖开闭合合并点，自动恢复开放。
    FlashPolygonOpened,
    /// HUD 主题切换按钮 hover 提示。
    ThemeToggleHint,
    /// HUD 风格切换按钮 hover 提示：当前草绘，点击切到规整。
    StyleToggleToClean,
    /// 侧栏默认风格切换按钮 hover 提示：当前规整，点击切到草绘。
    StyleToggleToSketch,
    // ── HUD MCP 桥接徽标（OpenCADStudio 式单一天选窗口）──
    /// MCP 徽标 hover 提示：本窗口正被 agent 控制（{0} = 端口）。
    McpActiveHint,
    /// MCP 徽标 hover 提示：待命（另一窗口控制中，控制方退出后自动认领）。
    McpStandbyHint,
    /// MCP 徽标 hover 提示：用户已手动关闭。
    McpDisabledHint,
    /// MCP 接管确认弹窗标题。
    McpTakeoverTitle,
    /// MCP 接管确认弹窗正文（{0} = 对方监听端口）。
    McpTakeoverPrompt,
    /// MCP 接管确认弹窗小字提醒：接管后原窗口转待命、其进行中的调用可能中断。
    McpTakeoverNote,
    /// MCP 接管确认弹窗：确认接管按钮。
    McpTakeoverConfirm,
    /// MCP 接管确认弹窗：拒绝按钮（保持待命）。
    McpTakeoverDecline,
    /// 原控制窗口已退出、本窗口自动认领后的提示。
    FlashMcpAutoClaimed,
    /// 控制权被另一窗口接管的提示（本窗口让位）。
    FlashMcpLostToOther,
    /// 用户确认接管后的提示（{0} = 本窗口端口）。
    FlashMcpTookOver,
    // ── 编组/解组（plan #13）──
    /// 编组成功提示。
    FlashGrouped,
    /// 解组成功提示。
    FlashUngrouped,
    /// 右键菜单：编组。
    MenuGroup,
    /// 右键菜单：复制一份（Ctrl+D）。
    MenuDuplicate,
    /// 右键菜单：解组。
    MenuUngroup,
    /// 右键菜单：elbow 连接器烘焙为多段线（plan #24 DP-3）。
    MenuConvertToPolyline,
    /// 烘焙完成的 flash 提示（plan #24 DP-3）。
    FlashConvertedToPolyline,
    // ── 手绘风（Phase F）──
    StyleRough,
    /// 手绘风档位四选一（plan #3，对齐 Excalidraw sloppiness）。
    SloppinessOff,
    SloppinessArchitect,
    SloppinessArtist,
    SloppinessCartoonist,
    // ── 属性侧栏文字/图片节（Phase H）──
    StyleTextBackground,
    StyleGrayscale,
    // ── 调色板弹层（Excalidraw 式：内联 picks + Colors/Shades/Hex 三段）──
    /// 弹层「Colors」段标签。
    PaletteColors,
    /// 弹层「Shades」段标签（当前色系的五档明暗）。
    PaletteShades,
    /// 弹层底部 hex 输入段标签。
    PaletteHex,
    /// 展开箭头按钮的 tooltip（打开完整调色板）。
    PaletteMore,
    /// 「跟随形状」格子的 tooltip（文字色/填充色随容器/自身描边变色）。
    PaletteFollowShape,
    /// 文字节的颜色控件标签。
    StyleTextColor,
    /// 绑定文字色正跟随容器描边时的提示。
    TextColorFollowingStroke,
    // ── 文字样式（plan #1：对齐 + 伪手写字体）──
    StyleFontLabel,
    StyleFontSize,
    FontNormal,
    FontHandwriting,
    StyleAlignH,
    StyleAlignV,
    TextAlignLeft,
    TextAlignCenter,
    TextAlignRight,
    TextAlignTop,
    TextAlignMiddle,
    TextAlignBottom,
    // ── 画框比例预设（plan #3）──
    /// 属性栏：画框比例/纸张预设下拉的分节标签。
    FramePresetLabel,
    /// 下拉框未选中任何预设时的占位项。
    FramePresetPick,
    /// 预设：演示比例（纯比例，保持当前长边长度）。
    Preset16x9,
    Preset16x10,
    Preset4x3,
    Preset3x2,
    Preset1x1,
    /// 预设：A4 纸张（96 DPI 绝对尺寸，竖 / 横）。
    PresetA4Portrait,
    PresetA4Landscape,
    /// 套用预设后的提示。
    FlashFramePresetApplied,
    // ── 全局画框比例（设置面板）──
    /// 设置面板：全局画框比例节标题。
    SettingsFrameRatio,
    /// 全局比例下拉：自由（不锁定，行为同旧版）。
    SettingsFrameRatioFree,
    /// 全局比例下拉：自定义 w:h。
    SettingsFrameRatioCustom,
    /// 属性栏：比例下拉里的「跟随全局比例」项（未设全局比例时的裸文案）。
    PropsFollowGlobal,
    /// 属性栏：比例下拉里的「跟随全局比例」项 + 全局比例标注（{0} = "16:9"）。
    PropsFollowGlobalRatio,
    /// 属性栏：全局为「自由」时下拉下方的提示。
    PropsFollowGlobalHint,
    /// 全局比例变更联动到画框后的提示（{0} = 画框数）。
    FlashGlobalRatioApplied,
    // ── 多进程同文档只读态（ADR-0009 / T2）──
    /// 只读横幅（画布顶部常驻）：写锁被另一窗口持有。
    ReadOnlyBanner,
    /// 一次性只读提示弹窗标题。
    ReadOnlyNoticeTitle,
    /// 一次性只读提示弹窗正文。
    ReadOnlyNoticeBody,
    /// 一次性只读提示弹窗确认按钮。
    ReadOnlyNoticeOk,
    /// 只读窗口 Ctrl+S 被拦下的弹窗标题。
    ReadOnlySaveBlockedTitle,
    /// 只读窗口 Ctrl+S 被拦下的弹窗正文。
    ReadOnlySaveBlockedBody,
    /// 「放弃改动」按钮（保存拦截弹窗）。
    ReadOnlyDiscard,
    /// 「重新检测」按钮（只读横幅 / 保存拦截弹窗）。
    ReadOnlyRecheck,
    /// 升级门控弹窗标题：只读期间磁盘已变且本地 dirty。
    ReadOnlyUpgradeConflictTitle,
    /// 升级门控弹窗正文。
    ReadOnlyUpgradeConflictBody,
    /// 「重新加载」按钮（升级门控）。
    ReadOnlyReload,
    /// flash：文件仍被另一窗口编辑，保持只读。
    FlashDocStillLocked,
    /// flash：只读窗口重新检测成功，已切换为可写。
    FlashDocWritable,
    /// 跟随同步：只读期间磁盘已更新且本地 dirty 的弹窗标题。
    DocSyncDirtyTitle,
    /// 跟随同步：只读期间磁盘已更新且本地 dirty 的弹窗正文。
    DocSyncDirtyBody,
    /// 「稍后」按钮（跟随同步 dirty 提示：暂不处理，磁盘再变才再提示）。
    DocSyncLater,
    /// flash：只读窗口已自动同步到磁盘最新内容。
    FlashDocSynced,
    // ── 保存前磁盘签名校验兜底（ADR-0009 / T6）──
    /// 弹窗标题：打开后文件被外部修改。
    SaveConflictTitle,
    /// 弹窗正文：保存会覆盖磁盘上的外部修改。
    SaveConflictBody,
    /// 「覆盖保存」按钮。
    SaveConflictOverwrite,
    /// 「放弃并重载」按钮（丢弃本地改动并载入磁盘内容）。
    SaveConflictReload,
    // ── 窗口标题 ──
    /// 窗口标题里的未保存文档占位名（有文件时用文件名本身，不翻译）。
    WindowTitleUntitled,
    /// 窗口标题里的只读态标记（与标题主文以空格分隔）。
    WindowTitleReadOnly,
}

/// 查表翻译。未命中的 key 返回 debug 字符串（开发期易发现遗漏）。
pub fn t(lang: Lang, key: T) -> &'static str {
    match lang {
        Lang::En => translate_en(key),
        Lang::Zh => translate_zh(key),
    }
}

fn translate_en(key: T) -> &'static str {
    match key {
        // 右键菜单
        T::NewCanvas => "New Canvas",
        T::OpenProject => "Open Project...",
        T::LoadImage => "Load Image...",
        T::PasteImage => "Paste ({0})",
        T::Save => "Save",
        T::SaveAs => "Save As...",
        T::ExportScene => "Export Scene",
        T::ExportImagesToDir => "Export Images to Folder",
        T::Copy => "Copy ({0})",
        T::Cut => "Cut ({0})",
        T::DeleteSelected => "Delete ({0})",
        T::BringToFront => "Bring to Front ({0})",
        T::SendToBack => "Send to Back ({0})",
        T::MoveForward => "Move Forward ({0})",
        T::MoveBackward => "Move Backward ({0})",
        T::CropMode => "Crop Mode ({0})",
        T::NormalizeSize => "Normalize Size",
        T::Arrange => "Arrange",
        T::NormalizeByWidth => "By Width",
        T::NormalizeByHeight => "By Height",
        T::NormalizeByArea => "By Area",
        T::ArrangeLinear => "Linear",
        T::ArrangeGrid => "Grid",
        T::ArrangeOptimal => "Optimal Packing",
        T::Settings => "Settings...",
        T::About => "About PReferZ",
        T::FitToCanvas => "Fit to Canvas ({0})",
        T::ZoomToSelection => "Zoom to Selection ({0})",
        T::ResetZoom => "Reset Zoom",
        T::ZoomIn => "Zoom in",
        T::ZoomOut => "Zoom out",
        T::ZoomHint => "Drag left/right to adjust; right-click to type a percentage",
        T::OpenHelp => "Help (opens the built-in help document in a new window)",
        T::Exit => "Exit",
        T::ToggleGrayscale => "Toggle Grayscale",
        T::CancelGrayscale => "Cancel Grayscale",
        T::ColorPickerMode => "Color Picker Mode",
        T::ExitColorPicker => "Exit Color Picker",
        // 导出子菜单
        T::ExportSelectionMenu => "Export Selection As...",
        T::ExportImagesMenu => "Export Images to Folder...",
        T::ExportSelectionDialog => "Export Selection",
        T::ExportTransparentBg => "Transparent background",
        T::ExportToPng => "PNG",
        T::ExportToJpg => "JPG",
        T::ExportToWebP => "WebP",
        T::ExportToSvg => "SVG",
        T::ExportCopyToClipboard => "Copy to clipboard",
        T::ExportFormatOriginal => "Original format",
        T::ExportImagesDialogTitle => "Export Images to Folder",
        T::ExportImagesScopeAll => "All images",
        T::ExportImagesScopeSelected => "Selected images",
        T::ExportImagesScopeView => "Images in view",
        T::ExportImagesChooseDir => "Choose Folder...",
        T::ExportImagesCancel => "Cancel",
        T::PasteAsDialogTitle => "Paste as",
        T::MenuConvertFormat => "Convert format",
        T::MenuResetImage => "Reset image",
        T::TooltipResetImageHint => {
            "Restore full image, clear flip, rotation and grayscale, and set opacity to 100% (display size unchanged)"
        }
        T::FlashImagesReset => "Reset {0} image(s)",
        T::FlashConverting => "Converting images...",
        T::FlashConvertInProgress => "Another batch is still converting, please wait...",
        T::FlashConvertedImages => "Converted {0} images",
        T::FlashNothingToConvert => "Images are already in that format",
        T::FlashConvertFailed => "Format conversion failed",
        T::ExportSizeLabel => "Size {0} × {1} px · export {2} × {3} px",
        T::ExportScaleLabel => "Scale",
        T::FlashCopiedToClipboard => "Image copied to clipboard",
        // flash 消息
        T::FlashTextCreated => "Text note created",
        T::FlashTextUpdated => "Text note updated",
        T::FlashUndo => "Undo",
        T::FlashRedo => "Redo",
        T::FlashNewCanvas => "New canvas",
        T::FlashNoClipboardImage => "No image in clipboard",
        T::FlashNoClipboardContent => "No pasteable image, file, or text in clipboard",
        T::FlashCanvasEmptyNoExport => "Canvas is empty, nothing to export",
        T::FlashNoSelectionToExport => "No selection to export",
        T::FlashPixelDataNotReady => "Image pixel data not ready, please retry",
        T::FlashResetZoom => "Reset zoom",
        T::FlashBroughtToFront => "Brought to front",
        T::FlashSentToBack => "Sent to back",
        T::FlashMovedForward => "Moved forward",
        T::FlashMovedBackward => "Moved back",
        T::FlashFitToCanvas => "Fit to canvas",
        T::FlashZoomToSelection => "Zoom to selection",
        T::FlashZoom100 => "Zoom 100%",
        T::FlashNoSelection => "Nothing selected",
        T::FlashFitRestore => "Restored previous view",
        T::FlashToggleGrayscale => "Grayscale toggled",
        T::FlashCropNeedSingleImage => "Crop requires a single selected image",
        T::FlashCropImageOnly => "Only images support cropping",
        T::FlashCropHint => "Crop mode: drag corners · {0} to apply · {1} to cancel",
        T::FlashCropNoChange => "Crop unchanged",
        T::FlashCropInvalidSize => "Invalid crop size",
        T::FlashCropApplied => "Crop applied",
        T::FlashCropCancelled => "Crop cancelled",
        T::FlashColorPickerMissed => "No image hit",
        T::FlashColorPickerImageOnly => "Only images support sampling",
        T::FlashColorPickerHint => "Color picker: click image to sample · {0} to exit",
        T::ColorPickerPos => "Position",
        T::PureViewExitHint => "Distraction-free view: press Tab or Esc to exit",
        T::FlashColorCopiedHex => "Color {0} copied to clipboard",
        T::MenuLockCanvas => "Lock canvas",
        T::MenuUnlockCanvas => "Unlock canvas",
        T::TooltipLockCanvas => "Lock canvas (prevent accidental edits)",
        T::FlashLockBlockedEditing => "Finish or cancel text/crop editing before locking canvas",
        T::FlashCanvasLockedHint => "Canvas locked: drag to pan, Esc or lock button to unlock",
        T::FlashCanvasLocked => "Canvas is locked (editing disabled)",
        T::FlashNormalizeNeedMultiple => "Normalize requires multiple selected images",
        T::FlashExportedTo => "Exported to",          // 后接路径
        T::FlashExportImagesTo => "Export images to", // 后接路径
        T::FlashPasteImage => "Pasting image",
        T::FlashExportProgress => "Export", // 后接路径
        T::FlashExportImagesProgress => "Export images to", // 后接路径
        T::FlashExportedNImages => "Exported", // 后接数量+路径
        T::FlashExportFailed => "Export failed", // 后接错误
        T::FlashProcessing => "Processing...",
        T::FlashDuplicated => "Duplicated {0} elements",
        T::FlashCopied => "Copied {0} item(s)",
        T::FlashCut => "Cut {0} item(s)",
        T::FlashSaved => "Saved {0}",
        T::FlashSaveFailed => "Save failed: {0}",
        T::FlashOpened => "Opened {0}",
        T::FlashOpenFailed => "Open failed: {0}",
        T::FlashHelpSpawnFailed => "Failed to launch help window: {0}",
        T::FlashImported => "Imported {0}",
        T::FlashImportFailed => "Import failed {0}: {1}",
        T::FlashClipboardFailed => "Clipboard access failed: {0}",
        T::ProgressImportImage => "Importing image {0}",
        T::ProgressOpenFile => "Opening file {0}",
        T::ProgressSaveFile => "Saving file {0}",
        T::FlashFlipH => "Flipped horizontally",
        T::FlashFlipV => "Flipped vertically",
        T::FlashTransform => "Transform: scale=({0}, {1}) rotation={2}°",
        T::FlashFontSize => "Font size: {0}",
        T::FlashRotationReset => "Rotation reset",
        T::FlashMoved => "Moved ({0}, {1})",
        T::FlashDeleted => "Deleted {0} item(s)",
        T::FlashShapeCreated => "Shape created",
        T::FlashLineCreated => "Line created",
        T::FlashArrowCreated => "Arrow created",
        T::FlashFrameCreated => "Frame created #{0}",
        T::FlashFrameRenumbered => "Frame renumbered → #{0}",
        T::ChartChooserTitle => "Two-column data detected — paste as chart",
        T::ChartChooserBar => "Bar chart",
        T::ChartChooserLine => "Line chart",
        T::ChartChooserCancel => "Cancel",
        T::ChartChooserMore => "…and {0} more rows",
        T::FlashChartCreated => "Chart created",
        T::MenuMermaid => "Mermaid chart…",
        T::MermaidTitle => "Paste mermaid flowchart code",
        T::MermaidPlaceholder => {
            "Supported: flowchart/graph TD|LR · id[label] id(label) id{label} · a --> b"
        }
        T::MermaidGenerate => "Generate",
        T::FlashMermaidParseFailed => "Parse failed: {0}",
        T::FlashMermaidCreated => "Flowchart created: {0} nodes, {1} edges",
        T::MenuEditLink => "Add/Edit Link… ({0})",
        T::MenuRemoveLink => "Remove Link",
        T::PropsSectionLink => "Link",
        T::LinkPlaceholder => "https://… or a local file/folder path",
        T::LinkBrowseFile => "Choose file…",
        T::LinkBrowseFolder => "Choose folder…",
        T::FlashLinkBrowser => "Opened in browser: {0}",
        T::FlashLinkNewWindow => "Opened in new window: {0}",
        T::FlashLinkOpened => "Opened in default app: {0}",
        T::FlashLinkBlocked => "Blocked for safety: {0}",
        T::FlashLinkInvalid => "Invalid or missing link: {0}",
        T::FlashLinkRemoved => "Link removed",
        T::SettingsAutosave => "Autosave",
        T::SettingsAutosaveEnabled => "Enable autosave",
        T::SettingsAutosaveInterval => "Idle time",
        T::UnitMinutes => "min",
        T::ProgressAutosave => "Autosaving: {0}",
        T::AutosaveRestorePrompt => "A newer autosave backup was found for this file. Restore it?",
        T::AutosaveRestore => "Restore",
        T::AutosaveDismiss => "Dismiss",
        T::FlashAutosaveFailed => "Autosave failed: {0}",
        T::FlashNoSelectedImages => "No selected image items",
        T::FlashNoExportableImages => "No exportable image items",
        T::FlashArranged => "Arranged: {0}",
        T::FlashAligned => "Align: {0}",
        T::FlashDistributed => "Distributed: {0}",
        T::FlashNormalized => "Normalized: {0}",
        T::ArrangeModeLinear => "Linear",
        T::ArrangeModeGrid => "Grid",
        T::ArrangeModeOptimal => "Optimal packing",
        // 欢迎页
        T::WelcomeTitle => "PReferZ",
        T::WelcomeRecentFiles => "Recent Files",
        T::WelcomeHint => "Top-left menu → New / Open / Save / Load Image · Right-click → Paste",
        // 设置面板
        T::SettingsTitle => "Settings",
        T::AboutTitle => "About",
        T::AboutVersion => "Version {0}",
        T::AboutDescription => "Picture Reference Zoomer — a minimal reference image board",
        T::AboutRepository => "GitHub Repository",
        T::AboutCheckUpdate => "Check for Updates",
        T::AboutChecking => "Checking…",
        T::AboutUpToDate => "You're on the latest version.",
        T::AboutUpdateAvailable => "New version available: {0}",
        T::AboutDownload => "Download",
        T::AboutCheckFailed => "Update check failed: {0}",
        T::AboutCopyDiagnostics => "Copy diagnostics",
        T::AboutDonate => "Support PReferZ",
        T::Feedback => "Feedback",
        T::FlashDiagnosticsCopied => "Diagnostics copied to clipboard",
        T::SettingsDefaultStyle => "Default Style",
        T::DefaultStyleSketch => "Sketch",
        T::DefaultStyleClean => "Clean",
        T::SettingsArrange => "Arrange",
        T::SettingsSpacing => "Spacing",
        T::SettingsWindow => "Window",
        T::SettingsAlwaysOnTop => "Always on Top",
        T::SettingsFrameless => "Frameless Float Mode",
        T::SettingsBgAlpha => "Background Opacity",
        T::SettingsCanvasBg => "Canvas Background",
        T::CanvasBgFollowTheme => "Follow theme",
        T::CanvasBgCustom => "Custom",
        T::SettingsCanvasCheckerboard => "Checkerboard (inspect alpha edges)",
        T::SettingsLanguage => "Language",
        T::SettingsTheme => "Theme",
        T::SettingsShortcuts => "Shortcuts",
        T::SettingsKeymapHint => "Click a shortcut, then press the new combination.",
        T::SettingsKeymapCapturing => "Press the new combination...",
        T::SettingsKeymapUnbound => "Unbound",
        T::SettingsKeymapRestore => "Restore defaults",
        T::SettingsKeymapConflict => "Conflicts with {0} — overridden",
        // 保存提示
        T::SavePromptMessage => "Canvas has unsaved changes. Save?",
        T::SavePromptSave => "Save",
        T::SavePromptDiscard => "Discard",
        T::SavePromptCancel => "Cancel",
        // 绘制工具/样式面板
        T::ToolSelect => "Select",
        T::ToolRectangle => "Rectangle",
        T::ToolEllipse => "Ellipse",
        T::ToolDiamond => "Diamond",
        T::ToolLine => "Line",
        T::ToolElbow => "Elbow",
        T::ToolFrame => "Frame",
        T::ToolPolygon => "Polygon",
        T::ToolFreehand => "Freedraw",
        T::ToolText => "Text",
        T::FlashFreedrawCreated => "Ink created",
        T::PolygonTooFewPoints => "A polygon needs at least 3 points — discarded.",
        T::PolygonCreated => "Polygon created",
        T::Present => "Present slides ({0})",
        T::PresentNoFrames => "No frames to present. Create a frame first (Tool ▢).",
        T::StyleStrokeColor => "Stroke color",
        T::StyleStrokeWidth => "Stroke width",
        T::StyleDashLabel => "Stroke style",
        T::StyleDashSolid => "Solid",
        T::StyleDashDashed => "Dashed",
        T::StyleDashDotted => "Dotted",
        T::StyleFillNone => "No fill",
        T::StyleFillLabel => "Fill",
        T::StyleFillOpacity => "Opacity",
        T::OpMin => "Min",
        T::OpLow => "Low",
        T::OpMed => "Med",
        T::OpHigh => "High",
        T::OpMax => "Max",
        T::StyleFillSolid => "Solid",
        T::StyleFillHachure => "Hachure",
        T::StyleFillCrossHatch => "Cross-hatch",
        T::StyleFillZigzag => "Zigzag",
        T::StyleFillDots => "Dots",
        T::PropsDefaultsTitle => "Default style for new elements",
        T::StyleClosed => "Closed",
        T::StyleArrowStart => "Start arrow",
        T::StyleArrowEnd => "End arrow",
        T::StyleArrowNone => "None",
        T::StyleArrowArrow => "Arrow",
        T::StyleArrowTriangle => "Triangle",
        T::StyleArrowTriangleOutline => "Hollow triangle",
        T::StyleArrowDot => "Dot",
        T::StyleCurve => "Edges",
        T::StyleCurveStraight => "Sharp",
        T::StyleCurveCurved => "Round",
        T::StyleRoundness => "Roundness",
        T::PropsSelectedCount => "{0} selected",
        T::PropsMixedSelection => "Mixed types — no shared properties to edit.",
        T::PropsMixedValue => "Mixed",
        T::PropsSectionShape => "Shape",
        T::PropsSectionFreedraw => "Ink",
        T::PropsSectionText => "Text",
        T::PropsSectionPixmap => "Image",
        T::PixmapFormatLabel => "Format",
        T::PropsSectionFrame => "Frame",
        T::PropsSectionCommon => "Common",
        T::PropsFrameNumber => "Number",
        T::PropsSectionAlign => "Align",
        T::PropsSectionZOrder => "Layer",
        T::AlignLeft => "Align left",
        T::AlignHCenter => "Center horizontally",
        T::AlignRight => "Align right",
        T::AlignTop => "Align top",
        T::AlignVCenter => "Center vertically",
        T::AlignBottom => "Align bottom",
        T::Distribute => "Distribute",
        T::DistributeHGap => "H gap",
        T::DistributeHCenters => "H centers",
        T::DistributeVGap => "V gap",
        T::DistributeVCenters => "V centers",
        T::FlashDistributeNeedThree => "Distribute needs at least 3 elements",
        T::FlashSnappedToShape => "Snapped to shape",
        T::FlashVertexDeleted => "Vertex deleted",
        T::FlashVertexMinOpen => "An open line needs at least 2 points",
        T::FlashVertexMinClosed => "A closed shape needs at least 3 points",
        T::FlashPolygonClosed => "Closed into a polygon",
        T::FlashPolygonOpened => "Reopened",
        T::ThemeToggleHint => "Toggle light / dark theme",
        T::StyleToggleToClean => "Switch to clean style (precise lines + sans font)",
        T::StyleToggleToSketch => "Switch to sketch style (hand-drawn lines + handwriting font)",
        T::McpActiveHint => {
            "MCP bridge active on port {0} - agents control this window; click to release"
        }
        T::McpStandbyHint => {
            "MCP standby - another window is under agent control; click to ask for a takeover"
        }
        T::McpDisabledHint => "MCP bridge off - click to let agents control this window",
        T::McpTakeoverTitle => "MCP control",
        T::McpTakeoverPrompt => {
            "Another PReferZ window (port {0}) is under agent control. Switch control to this window?"
        }
        T::McpTakeoverNote => {
            "Taking over disconnects the other window's MCP control (it drops to standby); agent calls it is running right now may be interrupted."
        }
        T::McpTakeoverConfirm => "Take over here",
        T::McpTakeoverDecline => "Stay on standby",
        T::FlashMcpAutoClaimed => "Previous MCP window is gone - this window took over",
        T::FlashMcpLostToOther => {
            "Another window took over MCP control; this window is on standby"
        }
        T::FlashMcpTookOver => "MCP control switched to this window (port {0})",
        T::FlashGrouped => "Grouped",
        T::FlashUngrouped => "Ungrouped",
        T::MenuGroup => "Group ({0})",
        T::MenuDuplicate => "Duplicate ({0})",
        T::MenuUngroup => "Ungroup ({0})",
        T::MenuConvertToPolyline => "Convert to polyline",
        T::FlashConvertedToPolyline => "Converted to polyline (route baked as vertices)",
        T::StyleRough => "Hand-drawn",
        T::SloppinessOff => "Off",
        T::SloppinessArchitect => "Architect",
        T::SloppinessArtist => "Artist",
        T::SloppinessCartoonist => "Cartoonist",
        T::StyleTextBackground => "Background",
        T::StyleGrayscale => "Grayscale",
        T::PaletteColors => "Colors",
        T::PaletteShades => "Shades",
        T::PaletteHex => "Hex code",
        T::PaletteMore => "More colors",
        T::PaletteFollowShape => "Follow shape",
        T::StyleTextColor => "Text color",
        T::TextColorFollowingStroke => "Following stroke color",
        T::StyleFontLabel => "Font",
        T::StyleFontSize => "Font size",
        T::FontNormal => "Normal",
        T::FontHandwriting => "Handwritten",
        T::StyleAlignH => "H-Align",
        T::StyleAlignV => "V-Align",
        T::TextAlignLeft => "Left",
        T::TextAlignCenter => "Center",
        T::TextAlignRight => "Right",
        T::TextAlignTop => "Top",
        T::TextAlignMiddle => "Middle",
        T::TextAlignBottom => "Bottom",
        T::FramePresetLabel => "Aspect / paper",
        T::FramePresetPick => "Choose preset...",
        T::Preset16x9 => "16:9",
        T::Preset16x10 => "16:10",
        T::Preset4x3 => "4:3",
        T::Preset3x2 => "3:2",
        T::Preset1x1 => "1:1",
        T::PresetA4Portrait => "A4 portrait",
        T::PresetA4Landscape => "A4 landscape",
        T::FlashFramePresetApplied => "Applied preset: {0}",
        T::SettingsFrameRatio => "Frame aspect ratio (global)",
        T::SettingsFrameRatioFree => "Free",
        T::SettingsFrameRatioCustom => "Custom...",
        T::PropsFollowGlobal => "Follow global ratio",
        T::PropsFollowGlobalRatio => "Follow global ratio ({0})",
        T::PropsFollowGlobalHint => "No global ratio set — configure it in Settings",
        T::FlashGlobalRatioApplied => "Global ratio applied to {0} frame(s)",
        T::ReadOnlyBanner => "Read-only · being edited in another window",
        T::ReadOnlyNoticeTitle => "Opened read-only",
        T::ReadOnlyNoticeBody => {
            "This file is open in another PReferZ window, so it was opened read-only here. You can still edit locally, but saving over the original file is blocked — use Save As to keep a copy."
        }
        T::ReadOnlyNoticeOk => "Got it",
        T::ReadOnlySaveBlockedTitle => "Read-only document",
        T::ReadOnlySaveBlockedBody => {
            "This file is being edited in another window, so it cannot be saved over the original. Use Save As to keep a copy, Discard changes to reload from disk, or Re-check after closing the other window."
        }
        T::ReadOnlyDiscard => "Discard changes",
        T::ReadOnlyRecheck => "Re-check",
        T::ReadOnlyUpgradeConflictTitle => "File changed on disk",
        T::ReadOnlyUpgradeConflictBody => {
            "Another window saved changes to this file while this window was read-only, and you also have local edits. Reload from disk (discarding local edits) or Save As to keep your version."
        }
        T::ReadOnlyReload => "Reload",
        T::FlashDocStillLocked => "Still being edited in another window — staying read-only",
        T::FlashDocWritable => "Document is now writable",
        T::DocSyncDirtyTitle => "File updated on disk",
        T::DocSyncDirtyBody => {
            "Another window saved newer content to this file, and this window has unsaved local edits. Reload (discarding local edits) or Save As to keep your copy."
        }
        T::DocSyncLater => "Later",
        T::FlashDocSynced => "Updated to the latest content",
        T::SaveConflictTitle => "File changed on disk",
        T::SaveConflictBody => {
            "This file was modified on disk after it was opened here (by another program, sync, or version control). Overwrite it with your version, Save As to keep a copy, or Discard && Reload to load the disk content."
        }
        T::SaveConflictOverwrite => "Overwrite",
        T::SaveConflictReload => "Discard && Reload",
        T::WindowTitleUntitled => "Untitled",
        T::WindowTitleReadOnly => "(Read-only)",
    }
}

fn translate_zh(key: T) -> &'static str {
    match key {
        // 右键菜单
        T::NewCanvas => "新建画布",
        T::OpenProject => "打开项目...",
        T::LoadImage => "载入图片...",
        T::PasteImage => "粘贴 ({0})",
        T::Save => "保存",
        T::SaveAs => "另存为...",
        T::ExportScene => "导出场景",
        T::ExportImagesToDir => "导出图片到目录",
        T::Copy => "复制 ({0})",
        T::Cut => "剪切 ({0})",
        T::DeleteSelected => "删除选中 ({0})",
        T::BringToFront => "置于顶层 ({0})",
        T::SendToBack => "置于底层 ({0})",
        T::MoveForward => "上移一层 ({0})",
        T::MoveBackward => "下移一层 ({0})",
        T::CropMode => "裁剪模式 ({0})",
        T::NormalizeSize => "归一化尺寸",
        T::Arrange => "排列",
        T::NormalizeByWidth => "按宽度",
        T::NormalizeByHeight => "按高度",
        T::NormalizeByArea => "按面积",
        T::ArrangeLinear => "线形",
        T::ArrangeGrid => "网格",
        T::ArrangeOptimal => "最优装箱",
        T::Settings => "设置...",
        T::About => "关于 PReferZ",
        T::FitToCanvas => "适应画布 ({0})",
        T::ZoomToSelection => "缩放到选区 ({0})",
        T::ResetZoom => "重置缩放",
        T::ZoomIn => "放大",
        T::ZoomOut => "缩小",
        T::ZoomHint => "左右拖动调整缩放，右键点击输入百分比",
        T::OpenHelp => "帮助（在新窗口打开内置帮助文档）",
        T::Exit => "退出",
        T::ToggleGrayscale => "切换灰度",
        T::CancelGrayscale => "取消灰度",
        T::ColorPickerMode => "取色器模式",
        T::ExitColorPicker => "退出取色器",
        // 导出子菜单
        T::ExportSelectionMenu => "导出当前选择为…",
        T::ExportImagesMenu => "导出图片到目录…",
        T::ExportSelectionDialog => "导出选区",
        T::ExportTransparentBg => "透明背景",
        T::ExportToPng => "PNG",
        T::ExportToJpg => "JPG",
        T::ExportToWebP => "WebP",
        T::ExportToSvg => "SVG",
        T::ExportCopyToClipboard => "复制到剪贴板",
        T::ExportFormatOriginal => "原格式",
        T::ExportImagesDialogTitle => "导出图片到目录",
        T::ExportImagesScopeAll => "全部图片",
        T::ExportImagesScopeSelected => "选中图片",
        T::ExportImagesScopeView => "视口内图片",
        T::ExportImagesChooseDir => "选择目录…",
        T::ExportImagesCancel => "取消",
        T::PasteAsDialogTitle => "粘贴为",
        T::MenuConvertFormat => "转换格式",
        T::MenuResetImage => "重置图片",
        T::TooltipResetImageHint => {
            "恢复完整图片，清除翻转、旋转与灰度并恢复 100% 不透明度（显示大小不变）"
        }
        T::FlashImagesReset => "已重置 {0} 张图片",
        T::FlashConverting => "正在转换图片…",
        T::FlashConvertInProgress => "上一批图片仍在转换中，请稍候…",
        T::FlashConvertedImages => "已转换 {0} 张图片",
        T::FlashNothingToConvert => "图片已是该格式",
        T::FlashConvertFailed => "格式转换失败",
        T::ExportSizeLabel => "尺寸 {0} × {1} px · 导出 {2} × {3} px",
        T::ExportScaleLabel => "倍率",
        T::FlashCopiedToClipboard => "图片已复制到剪贴板",
        // flash 消息
        T::FlashTextCreated => "已创建文本便签",
        T::FlashTextUpdated => "已更新文本便签",
        T::FlashUndo => "撤销",
        T::FlashRedo => "重做",
        T::FlashNewCanvas => "新建画布",
        T::FlashNoClipboardImage => "剪贴板中无图片",
        T::FlashNoClipboardContent => "剪贴板中没有可粘贴的图片、文件或文本",
        T::FlashCanvasEmptyNoExport => "画布为空，无需导出",
        T::FlashNoSelectionToExport => "无选中项可导出",
        T::FlashPixelDataNotReady => "图片像素数据未就绪，请稍后再试",
        T::FlashResetZoom => "重置缩放",
        T::FlashBroughtToFront => "置于顶层",
        T::FlashSentToBack => "置于底层",
        T::FlashMovedForward => "已上移一层",
        T::FlashMovedBackward => "已下移一层",
        T::FlashFitToCanvas => "适应画布",
        T::FlashZoomToSelection => "缩放到选中元素",
        T::FlashZoom100 => "缩放 100%",
        T::FlashNoSelection => "未选中元素",
        T::FlashFitRestore => "已恢复上一视图",
        T::FlashToggleGrayscale => "切换灰度",
        T::FlashCropNeedSingleImage => "裁剪需要选中单个图片",
        T::FlashCropImageOnly => "仅图片支持裁剪",
        T::FlashCropHint => "裁剪模式：拖拽角点 · {0} 应用 · {1} 取消",
        T::FlashCropNoChange => "裁剪未变化",
        T::FlashCropInvalidSize => "裁剪尺寸无效",
        T::FlashCropApplied => "已应用裁剪",
        T::FlashCropCancelled => "取消裁剪",
        T::FlashColorPickerMissed => "未命中图片",
        T::FlashColorPickerImageOnly => "仅图片支持采样",
        T::FlashColorPickerHint => "取色器模式：单击图片采样 · {0} 退出",
        T::ColorPickerPos => "位置",
        T::PureViewExitHint => "纯净视图：按 Tab 或 Esc 退出",
        T::FlashColorCopiedHex => "已复制色值 {0} 到剪贴板",
        T::MenuLockCanvas => "锁定画布",
        T::MenuUnlockCanvas => "解锁画布",
        T::TooltipLockCanvas => "锁定画布（防止误编辑）",
        T::FlashLockBlockedEditing => "请先完成或取消文字编辑 / 裁剪后再锁定画布",
        T::FlashCanvasLockedHint => "画布已锁定：左键拖动平移视图，按 Esc 或锁图标解锁",
        T::FlashCanvasLocked => "画布已锁定，编辑操作不可用",
        T::FlashNormalizeNeedMultiple => "归一化需要选中多个图片",
        T::FlashExportedTo => "已导出到",
        T::FlashExportImagesTo => "导出图片到",
        T::FlashPasteImage => "粘贴图片",
        T::FlashExportProgress => "导出",
        T::FlashExportImagesProgress => "导出图片到",
        T::FlashExportedNImages => "已导出",
        T::FlashExportFailed => "导出失败",
        T::FlashProcessing => "处理中...",
        T::FlashDuplicated => "已复制 {0} 个元素",
        T::FlashCopied => "已复制 {0} 项",
        T::FlashCut => "已剪切 {0} 项",
        T::FlashSaved => "已保存: {0}",
        T::FlashSaveFailed => "保存失败: {0}",
        T::FlashOpened => "已打开: {0}",
        T::FlashOpenFailed => "打开失败: {0}",
        T::FlashHelpSpawnFailed => "启动帮助窗口失败: {0}",
        T::FlashImported => "已导入: {0}",
        T::FlashImportFailed => "导入失败 {0}: {1}",
        T::FlashClipboardFailed => "剪贴板访问失败: {0}",
        T::ProgressImportImage => "导入图片: {0}",
        T::ProgressOpenFile => "打开文件: {0}",
        T::ProgressSaveFile => "保存文件: {0}",
        T::FlashFlipH => "水平翻转",
        T::FlashFlipV => "垂直翻转",
        T::FlashTransform => "变换: 缩放=({0}, {1}) 旋转={2}°",
        T::FlashFontSize => "字号: {0}",
        T::FlashRotationReset => "旋转已复位",
        T::FlashMoved => "移动: ({0}, {1})",
        T::FlashDeleted => "已删除 {0} 项",
        T::FlashShapeCreated => "已创建图形",
        T::FlashLineCreated => "已创建直线",
        T::FlashArrowCreated => "已创建箭头",
        T::FlashFrameCreated => "已创建画框 #{0}",
        T::FlashFrameRenumbered => "画框编号 → #{0}",
        T::ChartChooserTitle => "检测到两列数据，粘贴为图表",
        T::ChartChooserBar => "柱状图",
        T::ChartChooserLine => "折线图",
        T::ChartChooserCancel => "取消",
        T::ChartChooserMore => "…还有 {0} 行",
        T::FlashChartCreated => "已创建图表",
        T::MenuMermaid => "Mermaid 图表…",
        T::MermaidTitle => "粘贴 mermaid 流程图代码",
        T::MermaidPlaceholder => {
            "支持：flowchart/graph TD|LR · id[标签] id(标签) id{标签} · a --> b"
        }
        T::MermaidGenerate => "生成",
        T::FlashMermaidParseFailed => "解析失败：{0}",
        T::FlashMermaidCreated => "已生成流程图：{0} 个节点、{1} 条边",
        T::MenuEditLink => "添加/编辑链接… ({0})",
        T::MenuRemoveLink => "移除链接",
        T::PropsSectionLink => "链接",
        T::LinkPlaceholder => "https://… 或本地文件/文件夹路径",
        T::LinkBrowseFile => "选择文件…",
        T::LinkBrowseFolder => "选择文件夹…",
        T::FlashLinkBrowser => "已在浏览器打开: {0}",
        T::FlashLinkNewWindow => "已在新窗口打开: {0}",
        T::FlashLinkOpened => "已在系统默认程序打开: {0}",
        T::FlashLinkBlocked => "出于安全原因已阻止打开: {0}",
        T::FlashLinkInvalid => "链接无效或目标不存在: {0}",
        T::FlashLinkRemoved => "已移除链接",
        T::SettingsAutosave => "自动保存",
        T::SettingsAutosaveEnabled => "启用自动保存",
        T::SettingsAutosaveInterval => "无操作间隔",
        T::UnitMinutes => "分钟",
        T::ProgressAutosave => "自动保存: {0}",
        T::AutosaveRestorePrompt => "检测到该文件有较新的自动保存备份，是否恢复？",
        T::AutosaveRestore => "恢复",
        T::AutosaveDismiss => "忽略",
        T::FlashAutosaveFailed => "自动保存失败: {0}",
        T::FlashNoSelectedImages => "无选中的图片项",
        T::FlashNoExportableImages => "无可导出的图片项",
        T::FlashArranged => "排列：{0}",
        T::FlashAligned => "对齐：{0}",
        T::FlashDistributed => "分布：{0}",
        T::FlashNormalized => "归一化尺寸: {0}",
        T::ArrangeModeLinear => "线形",
        T::ArrangeModeGrid => "网格",
        T::ArrangeModeOptimal => "最优装箱",
        // 欢迎页
        T::WelcomeTitle => "PReferZ",
        T::WelcomeRecentFiles => "最近文件",
        T::WelcomeHint => "左上菜单 → 新建 / 打开 / 保存 / 载入图片 · 右键 → 粘贴",
        // 设置面板
        T::SettingsTitle => "设置",
        T::AboutTitle => "关于",
        T::AboutVersion => "版本 {0}",
        T::AboutDescription => "图片参考聚合板 — 极简参考图画板",
        T::AboutRepository => "GitHub 仓库",
        T::AboutCheckUpdate => "检查更新",
        T::AboutChecking => "检查中…",
        T::AboutUpToDate => "已是最新版本。",
        T::AboutUpdateAvailable => "发现新版本：{0}",
        T::AboutDownload => "前往下载",
        T::AboutCheckFailed => "检查更新失败：{0}",
        T::AboutCopyDiagnostics => "复制诊断信息",
        T::AboutDonate => "支持 PReferZ",
        T::Feedback => "反馈与建议",
        T::FlashDiagnosticsCopied => "诊断信息已复制到剪贴板",
        T::SettingsDefaultStyle => "默认风格",
        T::DefaultStyleSketch => "草绘",
        T::DefaultStyleClean => "规整",
        T::SettingsArrange => "排列",
        T::SettingsSpacing => "间距",
        T::SettingsWindow => "窗口",
        T::SettingsAlwaysOnTop => "始终置顶",
        T::SettingsFrameless => "无边框悬浮模式",
        T::SettingsBgAlpha => "背景不透明度",
        T::SettingsCanvasBg => "画布背景",
        T::CanvasBgFollowTheme => "跟随主题",
        T::CanvasBgCustom => "自定义",
        T::SettingsCanvasCheckerboard => "透明棋盘格（查看 alpha 边缘）",
        T::SettingsLanguage => "语言",
        T::SettingsTheme => "主题",
        T::SettingsShortcuts => "快捷键",
        T::SettingsKeymapHint => "点击某一行右侧的快捷键，然后按下新的组合键。",
        T::SettingsKeymapCapturing => "请按下新的组合键…",
        T::SettingsKeymapUnbound => "未绑定",
        T::SettingsKeymapRestore => "恢复默认",
        T::SettingsKeymapConflict => "与「{0}」冲突，已覆盖",
        // 保存提示
        T::SavePromptMessage => "画布有未保存的修改，是否保存？",
        T::SavePromptSave => "保存",
        T::SavePromptDiscard => "放弃",
        T::SavePromptCancel => "取消",
        // 绘制工具/样式面板
        T::ToolSelect => "选择",
        T::ToolRectangle => "矩形",
        T::ToolEllipse => "椭圆",
        T::ToolDiamond => "菱形",
        T::ToolLine => "直线",
        T::ToolElbow => "直角箭头",
        T::ToolFrame => "画框",
        T::ToolPolygon => "多边形",
        T::ToolFreehand => "徒手",
        T::ToolText => "文字",
        T::FlashFreedrawCreated => "已绘制墨迹",
        T::PolygonTooFewPoints => "多边形至少需要 3 个顶点，已丢弃",
        T::PolygonCreated => "已创建多边形",
        T::Present => "幻灯片放映 ({0})",
        T::PresentNoFrames => "没有可演示的画框，请先创建画框（工具 ▢）。",
        T::StyleStrokeColor => "描边颜色",
        T::StyleStrokeWidth => "描边粗细",
        T::StyleDashLabel => "线型",
        T::StyleDashSolid => "实线",
        T::StyleDashDashed => "虚线",
        T::StyleDashDotted => "点线",
        T::StyleFillNone => "无填充",
        T::StyleFillLabel => "填充",
        T::StyleFillOpacity => "不透明度",
        T::OpMin => "透",
        T::OpLow => "低",
        T::OpMed => "中",
        T::OpHigh => "高",
        T::OpMax => "实",
        T::StyleFillSolid => "纯色",
        T::StyleFillHachure => "斜线",
        T::StyleFillCrossHatch => "交叉线",
        T::StyleFillZigzag => "之字线",
        T::StyleFillDots => "圆点",
        T::PropsDefaultsTitle => "新建元素默认样式",
        T::StyleClosed => "闭合",
        T::StyleArrowStart => "起点箭头",
        T::StyleArrowEnd => "终点箭头",
        T::StyleArrowNone => "无",
        T::StyleArrowArrow => "箭头",
        T::StyleArrowTriangle => "三角",
        T::StyleArrowTriangleOutline => "空心三角",
        T::StyleArrowDot => "圆点",
        T::StyleCurve => "边角",
        T::StyleCurveStraight => "尖角",
        T::StyleCurveCurved => "圆滑",
        T::StyleRoundness => "圆角",
        T::PropsSelectedCount => "已选 {0} 项",
        T::PropsMixedSelection => "选中了不同类型的元素，没有可批量编辑的共有属性",
        T::PropsMixedValue => "不一致",
        T::PropsSectionShape => "形状",
        T::PropsSectionFreedraw => "墨迹",
        T::PropsSectionText => "文字",
        T::PropsSectionPixmap => "图片",
        T::PixmapFormatLabel => "格式",
        T::PropsSectionFrame => "画框",
        T::PropsSectionCommon => "通用",
        T::PropsFrameNumber => "编号",
        T::PropsSectionAlign => "对齐",
        T::PropsSectionZOrder => "叠放",
        T::AlignLeft => "左对齐",
        T::AlignHCenter => "水平居中",
        T::AlignRight => "右对齐",
        T::AlignTop => "顶对齐",
        T::AlignVCenter => "垂直居中",
        T::AlignBottom => "底对齐",
        T::Distribute => "分布",
        T::DistributeHGap => "横向等距",
        T::DistributeHCenters => "横向等心",
        T::DistributeVGap => "纵向等距",
        T::DistributeVCenters => "纵向等心",
        T::FlashDistributeNeedThree => "分布需要至少 3 个元素",
        T::FlashSnappedToShape => "已吸附到图形边缘",
        T::FlashVertexDeleted => "已删除顶点",
        T::FlashVertexMinOpen => "开放折线至少保留 2 个顶点",
        T::FlashVertexMinClosed => "闭合多边形至少保留 3 个顶点",
        T::FlashPolygonClosed => "已闭合成多边形",
        T::FlashPolygonOpened => "已恢复开放",
        T::ThemeToggleHint => "切换明暗主题",
        T::StyleToggleToClean => "切换为规整（精确线条 + 黑体）",
        T::StyleToggleToSketch => "切换为草绘（手绘抖动 + 手写体）",
        T::McpActiveHint => "MCP 桥接中（端口 {0}）——agent 正控制本窗口，点击释放",
        T::McpStandbyHint => "MCP 待命——另一窗口正被控制，点击申请接管（其退出后本窗口自动接管）",
        T::McpDisabledHint => "MCP 已关闭——点击允许 agent 控制本窗口",
        T::McpTakeoverTitle => "MCP 控制权",
        T::McpTakeoverPrompt => {
            "另一个 PReferZ 窗口（端口 {0}）正被 agent 控制。要把控制权切到本窗口吗？"
        }
        T::McpTakeoverNote => {
            "接管会断开原窗口的 MCP 控制（转为待命）；它正在执行的 agent 调用可能中断。"
        }
        T::McpTakeoverConfirm => "接管本窗口",
        T::McpTakeoverDecline => "保持待命",
        T::FlashMcpAutoClaimed => "原 MCP 控制窗口已退出，本窗口已接管",
        T::FlashMcpLostToOther => "另一窗口已接管 MCP 控制，本窗口转为待命",
        T::FlashMcpTookOver => "MCP 控制已切到本窗口（端口 {0}）",
        T::FlashGrouped => "已编组",
        T::FlashUngrouped => "已解组",
        T::MenuGroup => "编组 ({0})",
        T::MenuDuplicate => "创建副本 ({0})",
        T::MenuUngroup => "解组 ({0})",
        T::MenuConvertToPolyline => "转为多段线",
        T::FlashConvertedToPolyline => "已转为多段线（路由固化为顶点）",
        T::StyleRough => "手绘风",
        T::SloppinessOff => "关闭",
        T::SloppinessArchitect => "建筑师",
        T::SloppinessArtist => "画师",
        T::SloppinessCartoonist => "卡通",
        T::StyleTextBackground => "背景",
        T::StyleGrayscale => "灰度",
        T::PaletteColors => "颜色",
        T::PaletteShades => "色阶",
        T::PaletteHex => "十六进制",
        T::PaletteMore => "更多颜色",
        T::PaletteFollowShape => "跟随形状",
        T::StyleTextColor => "文字颜色",
        T::TextColorFollowingStroke => "跟随边框色",
        T::StyleFontLabel => "字体",
        T::StyleFontSize => "字号",
        T::FontNormal => "黑体",
        T::FontHandwriting => "手写",
        T::StyleAlignH => "水平对齐",
        T::StyleAlignV => "垂直对齐",
        T::TextAlignLeft => "左",
        T::TextAlignCenter => "中",
        T::TextAlignRight => "右",
        T::TextAlignTop => "上",
        T::TextAlignMiddle => "中",
        T::TextAlignBottom => "下",
        T::FramePresetLabel => "比例 / 纸张",
        T::FramePresetPick => "选择预设…",
        T::Preset16x9 => "16:9",
        T::Preset16x10 => "16:10",
        T::Preset4x3 => "4:3",
        T::Preset3x2 => "3:2",
        T::Preset1x1 => "1:1",
        T::PresetA4Portrait => "A4 竖版",
        T::PresetA4Landscape => "A4 横版",
        T::FlashFramePresetApplied => "已套用预设：{0}",
        T::SettingsFrameRatio => "画框比例（全局）",
        T::SettingsFrameRatioFree => "自由",
        T::SettingsFrameRatioCustom => "自定义…",
        T::PropsFollowGlobal => "跟随全局比例",
        T::PropsFollowGlobalRatio => "跟随全局比例（{0}）",
        T::PropsFollowGlobalHint => "未设置全局比例——可在设置面板中配置",
        T::FlashGlobalRatioApplied => "全局比例已应用到 {0} 个画框",
        T::ReadOnlyBanner => "只读 · 另一窗口正在编辑",
        T::ReadOnlyNoticeTitle => "只读打开",
        T::ReadOnlyNoticeBody => {
            "该文件正在另一个 PReferZ 窗口中编辑，本窗口以只读方式打开。你仍可本地编辑，但保存回原文件会被拦截——可用「另存为」保存副本。"
        }
        T::ReadOnlyNoticeOk => "知道了",
        T::ReadOnlySaveBlockedTitle => "只读文档",
        T::ReadOnlySaveBlockedBody => {
            "该文件正被另一窗口编辑，无法保存回原文件。可「另存为」保存副本；可「放弃改动」重新载入磁盘内容；待另一窗口关闭后点「重新检测」升级为可写。"
        }
        T::ReadOnlyDiscard => "放弃改动",
        T::ReadOnlyRecheck => "重新检测",
        T::ReadOnlyUpgradeConflictTitle => "磁盘内容已更新",
        T::ReadOnlyUpgradeConflictBody => {
            "只读期间另一窗口已保存过该文件，而你又有本地改动。请选择：重新加载（丢弃本地改动）或另存为（保留你的版本）。"
        }
        T::ReadOnlyReload => "重新加载",
        T::FlashDocStillLocked => "该文件仍被另一窗口编辑，保持只读",
        T::FlashDocWritable => "已切换为可写",
        T::DocSyncDirtyTitle => "磁盘内容已更新",
        T::DocSyncDirtyBody => {
            "另一窗口已保存该文件的最新内容，而本窗口有未保存的本地改动。请选择：重新加载（丢弃本地改动）或另存为（保留你的版本）。"
        }
        T::DocSyncLater => "稍后",
        T::FlashDocSynced => "已同步到最新内容",
        T::SaveConflictTitle => "文件已被外部修改",
        T::SaveConflictBody => {
            "该文件在本窗口打开后已被外部修改（其他程序、同步工具或版本控制）。可选择：覆盖保存（用本窗口内容覆盖磁盘）、另存为（保留你的版本）或放弃并重载（丢弃本地改动并载入磁盘内容）。"
        }
        T::SaveConflictOverwrite => "覆盖保存",
        T::SaveConflictReload => "放弃并重载",
        T::WindowTitleUntitled => "未命名",
        T::WindowTitleReadOnly => "[只读]",
    }
}

/// 快捷键设置面板里的动作名。与 [`crate::keymap::Action`] 一一对应——
/// 新增动作必须在这里补两语文案，否则面板会显示 `?Action`。
pub fn action_label(lang: Lang, action: Action) -> &'static str {
    use Action::*;
    match lang {
        Lang::En => match action {
            NewCanvas => "New canvas",
            OpenProject => "Open project",
            LoadImage => "Load image",
            Save => "Save",
            SaveAs => "Save as",
            Quit => "Quit",
            CloseWindow => "Close window",
            ExportSelection => "Export selection",
            Undo => "Undo",
            Redo => "Redo",
            Paste => "Paste from clipboard",
            PasteAs => "Paste as (PNG/JPG/WebP)",
            Copy => "Copy selection",
            Cut => "Cut selection",
            DeleteSelected => "Delete selection",
            SelectAll => "Select all",
            DeselectAll => "Deselect all",
            FitToScreen => "Fit to canvas",
            ZoomToSelection => "Zoom to selection",
            Zoom100 => "Zoom to 100%",
            TogglePresent => "Toggle slideshow",
            ToolSelect => "Tool: select",
            ToolRect => "Tool: rectangle",
            ToolEllipse => "Tool: ellipse",
            ToolDiamond => "Tool: diamond",
            ToolLine => "Tool: line",
            ToolElbow => "Tool: elbow connector",
            ToolFrame => "Tool: frame",
            ToolPolygon => "Tool: polygon",
            ToolFreehand => "Tool: freedraw",
            ToolText => "Tool: text",
            Crop => "Crop mode",
            ColorPicker => "Color picker",
            ContextMenu => "Show context menu",
            PresentNext => "Slideshow: next",
            PresentPrev => "Slideshow: previous",
            PresentFirst => "Slideshow: first",
            PresentLast => "Slideshow: last",
            Cancel => "Cancel (crop / tool / picker)",
            Confirm => "Confirm (apply crop)",
            EditText => "Edit text of selection",
            DuplicateInPlace => "Duplicate in place",
            Group => "Group selection",
            Ungroup => "Ungroup selection",
            AddConnectedShape => "Flowchart: add connected shape",
            NavigateConnected => "Flowchart: navigate along connections",
            BringToFront => "Bring to front",
            SendToBack => "Send to back",
            MoveForward => "Move forward one layer",
            MoveBackward => "Move backward one layer",
            ToggleToolbar => "Toggle toolbar",
            TogglePropsPanel => "Toggle properties panel",
            ToggleFullscreen => "Toggle fullscreen",
            TogglePureView => "Toggle distraction-free view",
            ToggleCanvasLock => "Lock/unlock canvas",
            EditLink => "Add/edit element link",
        },
        Lang::Zh => match action {
            NewCanvas => "新建画布",
            OpenProject => "打开项目",
            LoadImage => "载入图片",
            Save => "保存",
            SaveAs => "另存为",
            Quit => "退出应用",
            CloseWindow => "关闭窗口",
            ExportSelection => "导出选中区域",
            Undo => "撤销",
            Redo => "重做",
            Paste => "从剪贴板粘贴",
            PasteAs => "粘贴为（PNG/JPG/WebP）",
            Copy => "复制选中项",
            Cut => "剪切选中项",
            DeleteSelected => "删除选中",
            SelectAll => "全选",
            DeselectAll => "取消全选",
            FitToScreen => "适应画布",
            ZoomToSelection => "缩放到选中",
            Zoom100 => "缩放 100%",
            TogglePresent => "切换幻灯片放映",
            ToolSelect => "工具：选择",
            ToolRect => "工具：矩形",
            ToolEllipse => "工具：椭圆",
            ToolDiamond => "工具：菱形",
            ToolLine => "工具：直线",
            ToolElbow => "工具：直角箭头",
            ToolFrame => "工具：画框",
            ToolPolygon => "工具：多边形",
            ToolFreehand => "工具：徒手绘制",
            ToolText => "工具：文字",
            Crop => "进入裁剪模式",
            ColorPicker => "切换取色器",
            ContextMenu => "显示右键菜单",
            PresentNext => "放映：下一页",
            PresentPrev => "放映：上一页",
            PresentFirst => "放映：首页",
            PresentLast => "放映：末页",
            Cancel => "取消（裁剪 / 工具 / 取色器）",
            Confirm => "确认（应用裁剪）",
            EditText => "编辑选中项的文字",
            DuplicateInPlace => "原位复制",
            Group => "编组选中项",
            Ungroup => "解组选中项",
            AddConnectedShape => "流程图：添加连接图形",
            NavigateConnected => "流程图：沿连接导航",
            BringToFront => "置于顶层",
            SendToBack => "置于底层",
            MoveForward => "上移一层",
            MoveBackward => "下移一层",
            ToggleToolbar => "切换工具栏显隐",
            TogglePropsPanel => "切换属性栏显隐",
            ToggleFullscreen => "切换全屏",
            TogglePureView => "切换纯净视图（隐藏全部浮动界面）",
            ToggleCanvasLock => "锁定/解锁画布",
            EditLink => "添加/编辑元素链接",
        },
    }
}

#[cfg(test)]
mod tests {
    /// 英文表不允许出现 CJK 字符。
    ///
    /// `translate_en` 的穷尽 `match` 只能保证「每个 key 都有 entry」，保证不了
    /// 「entry 真是英文」——历史上 flash / 进度条文案直接写死在 `preferz_app.rs`
    /// 里（`已保存: ...`），切到 EN 界面照样弹中文。这里扫自身源码补上这道闸，
    /// 行内 `//` 注释（大量中文说明）不计入检查。
    #[test]
    fn english_table_contains_no_cjk() {
        let src = include_str!("i18n.rs");
        let after = src
            .split_once("fn translate_en(key: T) -> &'static str {")
            .expect("translate_en 应存在")
            .1;
        let body = after
            .split_once("\nfn ")
            .expect("translate_en 之后应有下一个 fn")
            .0;
        let bad: Vec<&str> = body
            .lines()
            .map(|line| line.split("//").next().unwrap_or(""))
            .filter(|code| {
                code.chars().any(|c| {
                    matches!(
                        c,
                        '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{ff00}'..='\u{ffef}'
                    )
                })
            })
            .map(str::trim)
            .collect();
        assert!(
            bad.is_empty(),
            "英文表含中文文案（切 EN 界面会漏出中文）: {bad:?}"
        );
    }
}
