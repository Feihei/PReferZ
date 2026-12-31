//! context_menu — 主菜单（☰）与右键菜单（从 preferz_app 拆出的视图/交互方法段）。
//! `use super::*;` 取 mod.rs 的模块级词汇与私有项（子模块可访问父模块私有）。
use super::*;

impl PReferZApp {
    /// 在屏幕位置 `pos` 打开右键菜单（P0 命中语义）。
    ///
    /// - 命中元素：若它（按组扩展后）未完全在选区内，则替换选区为它；弹元素菜单。
    /// - 命中空白：保留当前选区（对齐 Excalidraw，不因打开菜单丢选区）；弹画布菜单。
    pub(crate) fn open_context_menu_at(&mut self, pos: egui::Pos2) {
        let hit_id = interaction::get_item_at(pos, &self.session.scene, &self.session.viewport)
            .map(|item| item.id);
        match hit_id {
            Some(id) => {
                let hit_ids = self.session.scene.expand_to_groups(&[id]);
                let fully_selected = hit_ids
                    .iter()
                    .all(|hid| self.session.scene.selection.contains(hid));
                if !fully_selected {
                    self.session.scene.deselect_all();
                    for hid in hit_ids {
                        self.session.scene.select(hid);
                    }
                }
                self.context_menu_kind = ContextMenuKind::Element;
            }
            None => {
                self.context_menu_kind = ContextMenuKind::Canvas;
            }
        }
        self.context_menu_open = true;
        self.context_menu_pos = pos;
    }

    /// 渲染左上角 ☰ 主菜单（P1）：文档 / 应用级操作的集中入口。
    ///
    /// 对齐 Excalidraw 的主菜单 + 右键分层：新建/打开/保存/导出/设置/关于/退出
    /// 不再塞进右键菜单；主菜单按钮独立于工具栏，工具栏隐藏时仍可用。
    pub(crate) fn render_main_menu(&mut self, ctx: &egui::Context) {
        let has_selection = !self.session.scene.selection.is_empty();
        egui::Area::new(egui::Id::unique("main_menu"))
            .anchor(
                egui::Align2::LEFT_TOP,
                egui::vec2(chrome::BAR_MARGIN, chrome::BAR_MARGIN),
            )
            .order(egui::Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                chrome::floating_bar_frame(ui.style()).show(ui, |ui| {
                    chrome::use_tint_hover(ui);
                    let (response, _) = egui::menu::MenuButton::from_button(
                        egui::Button::new("")
                            .min_size(egui::vec2(chrome::TOOL_BTN_SIZE, chrome::TOOL_BTN_SIZE)),
                    )
                    .ui(ui, |ui| {
                        ui.set_min_width(200.0);
                        self.render_main_menu_items(ui, ctx, has_selection);
                    });
                    // 手绘三横线（☰ 字形不在内嵌字体 cmap 里，painter 画保证
                    // 与工具图标风格一致）。
                    let c = response.rect.center();
                    let color = ui.style().interact(&response).text_color();
                    for dy in [-5.0_f32, 0.0, 5.0] {
                        ui.painter().line_segment(
                            [
                                egui::pos2(c.x - 7.0, c.y + dy),
                                egui::pos2(c.x + 7.0, c.y + dy),
                            ],
                            egui::Stroke::new(1.5_f32, color),
                        );
                    }
                });
            });
    }

    /// 主菜单条目（文档 / 应用级操作）。
    fn render_main_menu_items(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        has_selection: bool,
    ) {
        // 画布锁开关置顶：锁定时也能第一时间从这里解锁
        let lock_key = if self.canvas_locked {
            T::MenuUnlockCanvas
        } else {
            T::MenuLockCanvas
        };
        if ui
            .button(self.shortcut_hint(lock_key, &[Action::ToggleCanvasLock]))
            .clicked()
        {
            self.toggle_canvas_lock();
            return;
        }
        if self.canvas_locked {
            // 锁定态精简主菜单：只给纯视图与非修改项（不提供导入/新建/设置/粘贴等入口）
            ui.separator();
            if ui
                .button(self.shortcut_hint(T::FitToCanvas, &[Action::FitToScreen]))
                .clicked()
            {
                self.fit_to_screen();
            }
            ui.separator();
            if ui
                .button(format!("\u{2139} {}", t(self.lang, T::About)))
                .clicked()
            {
                self.about_open = true;
            }
            if ui
                .button(format!("\u{274C} {}", t(self.lang, T::Exit)))
                .clicked()
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        if ui
            .button(format!("\u{1F195} {}", t(self.lang, T::NewCanvas)))
            .clicked()
        {
            self.new_canvas(ctx);
        }
        if ui
            .button(format!("\u{1F4C2} {}", t(self.lang, T::OpenProject)))
            .clicked()
        {
            self.open_project_file(ctx);
        }
        if ui
            .button(format!("\u{1F4BE} {}", t(self.lang, T::Save)))
            .clicked()
        {
            self.save_file(ctx);
        }
        if ui
            .button(format!("\u{1F4C4} {}", t(self.lang, T::SaveAs)))
            .clicked()
        {
            self.save_file_as(ctx);
        }
        ui.separator();
        if ui
            .button(format!("\u{1F5BC} {}", t(self.lang, T::LoadImage)))
            .clicked()
        {
            self.import_image_file(ctx);
        }
        // 导出直接展开为两个扁平条目（不再折叠子菜单）：
        // ① 合成图（走 Ctrl+Shift+E 对话框，无选中=全部）
        // ② 逐张图片到目录（范围在弹窗里选 全部/选中/视口内）
        if ui.button(t(self.lang, T::ExportSelectionMenu)).clicked() {
            if self.session.scene.items.is_empty() {
                self.flash(t(self.lang, T::FlashCanvasEmptyNoExport).to_string());
            } else {
                self.open_export_selection_dialog();
            }
        }
        if ui.button(t(self.lang, T::ExportImagesMenu)).clicked() {
            if self.session.scene.items.is_empty() {
                self.flash(t(self.lang, T::FlashCanvasEmptyNoExport).to_string());
            } else {
                self.export_images_dialog = Some(ExportImagesDialogState {
                    scope: if has_selection {
                        ExportScope::Selection
                    } else {
                        ExportScope::All
                    },
                    format: DirExportFormat::Png,
                });
            }
        }
        if ui
            .button(format!("\u{1F537} {}", t(self.lang, T::MenuMermaid)))
            .clicked()
        {
            self.mermaid_open = true;
        }
        ui.separator();
        if ui
            .button(format!(
                "\u{25B6} {}",
                self.shortcut_hint(T::Present, &[Action::TogglePresent])
            ))
            .clicked()
        {
            self.enter_present(ctx);
        }
        ui.separator();
        if ui
            .button(format!("\u{1F527} {}", t(self.lang, T::Settings)))
            .clicked()
        {
            self.settings_open = true;
        }
        if ui
            .button(format!("\u{1F4AC} {}", t(self.lang, T::Feedback)))
            .clicked()
        {
            super::link::open_url_in_browser(&super::link::feedback_url());
            ui.close();
        }
        if ui
            .button(format!("\u{2139} {}", t(self.lang, T::About)))
            .clicked()
        {
            self.about_open = true;
        }
        if ui
            .button(format!("\u{274C} {}", t(self.lang, T::Exit)))
            .clicked()
        {
            // 触发 close_requested 流程；dirty 时由 update 顶部检测弹保存提示
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub(crate) fn render_context_menu(&mut self, ctx: &egui::Context) {
        let menu_id = egui::Id::unique("context_menu");
        let pos = self.context_menu_pos;
        let has_selection = !self.session.scene.selection.is_empty();
        let is_element_menu = self.context_menu_kind == ContextMenuKind::Element;
        let primary_pressed = ctx.input(|i| i.pointer.primary_pressed());
        let pointer_pos = ctx.input(|i| i.pointer.latest_pos());

        // egui::Area + 手动按钮。返回菜rect 用于检测点击外部（B4
        let area_response = egui::Area::new(menu_id)
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                let frame = egui::Frame::popup(ui.style());
                frame.show(ui, |ui| {
                    ui.set_max_width(190.0);
                    if self.canvas_locked {
                        if ui.button(t(self.lang, T::MenuUnlockCanvas)).clicked() {
                            self.set_canvas_locked(false);
                            self.context_menu_open = false;
                        }
                        if ui
                            .button(self.shortcut_hint(T::FitToCanvas, &[Action::FitToScreen]))
                            .clicked()
                        {
                            self.fit_to_screen();
                            self.context_menu_open = false;
                        }
                        return;
                    }
                    if is_element_menu && has_selection {
                        self.render_element_menu_items(ui, ctx);
                    } else {
                        self.render_canvas_menu_items(ui, ctx);
                    }
                });
                ui.min_rect()
            });

        // 点击菜单外部 关闭菜单（修 B4
        if primary_pressed {
            if let Some(p) = pointer_pos {
                if !area_response.inner.contains(p) {
                    self.context_menu_open = false;
                }
            }
        }
    }

    /// 画布空白处右键菜单：只保留画布级操作（粘贴）。
    /// 视图/模式项已迁到左下 HUD（适应画布）与工具栏开关组（取色器）。
    fn render_canvas_menu_items(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // 粘贴：与 Ctrl+V 同一分发（CB1 序号仲裁内部缓冲与系统剪贴板优先级）
        if ui
            .button(format!(
                "\u{1F4CB} {}",
                self.shortcut_hint(T::PasteImage, &[Action::Paste])
            ))
            .clicked()
        {
            self.paste_at_pointer(ctx);
            self.context_menu_open = false;
        }
        // 粘贴为（Ctrl+Alt+C）：选择存储格式后从系统剪贴板粘贴
        if ui
            .button(format!(
                "\u{1F4CB} {}",
                self.shortcut_hint(T::PasteAsDialogTitle, &[Action::PasteAs])
            ))
            .clicked()
        {
            self.paste_as_open = true;
            self.context_menu_open = false;
        }
    }

    /// 元素右键菜单：仅保留选中项上下文操作。
    /// 结构：剪贴板 | 对象操作 | 链接（单选）| 图片（单图）| 多选批量 | 删除（收底）。
    fn render_element_menu_items(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // —— 剪贴板：剪切 / 复制 / 粘贴 / 创建副本（粘贴与 Ctrl+V 同源）——
        if ui
            .button(format!(
                "\u{2702} {}",
                self.shortcut_hint(T::Cut, &[Action::Cut])
            ))
            .clicked()
        {
            self.cut_selected();
            self.context_menu_open = false;
        }
        if ui
            .button(format!(
                "\u{1F4CB} {}",
                self.shortcut_hint(T::Copy, &[Action::Copy])
            ))
            .clicked()
        {
            self.copy_selected();
            self.context_menu_open = false;
        }
        if ui
            .button(format!(
                "\u{1F4CB} {}",
                self.shortcut_hint(T::PasteImage, &[Action::Paste])
            ))
            .clicked()
        {
            self.paste_at_pointer(ctx);
            self.context_menu_open = false;
        }
        // 创建副本（Ctrl+D）：就地复制并偏移，不经过剪贴板
        if ui
            .button(format!(
                "\u{1F4D1} {}",
                self.shortcut_hint(T::MenuDuplicate, &[Action::DuplicateInPlace])
            ))
            .clicked()
        {
            self.duplicate_in_place();
            self.context_menu_open = false;
        }
        ui.separator();

        // —— 对象操作：编组 / 解组 / 转多段线 / 层级 ——
        // 编组/解组（plan #13）：编组需 ≥2 项；解组需选区内有已编组项
        if self.session.scene.selection.len() >= 2
            && ui
                .button(format!(
                    "\u{1F510} {}",
                    self.shortcut_hint(T::MenuGroup, &[Action::Group])
                ))
                .clicked()
        {
            self.group_selected();
            self.context_menu_open = false;
        }
        let has_grouped = self.session.scene.selection.iter().any(|id| {
            self.session
                .scene
                .get_item(id)
                .is_some_and(|it| it.group_id.is_some())
        });
        if has_grouped
            && ui
                .button(format!(
                    "\u{1F513} {}",
                    self.shortcut_hint(T::MenuUngroup, &[Action::Ungroup])
                ))
                .clicked()
        {
            self.ungroup_selected();
            self.context_menu_open = false;
        }
        // elbow → 多段线烘焙（plan #24 DP-3）：当前路由固化为自由
        // 顶点（视觉不变），此后顶点自由可编辑。仅选区内含 elbow 时显示。
        if self.selected_elbow_count() > 0
            && ui
                .button(format!(
                    "\u{2796} {}",
                    t(self.lang, T::MenuConvertToPolyline)
                ))
                .clicked()
        {
            self.convert_elbows_to_polyline();
            self.context_menu_open = false;
        }
        // z-order：Frame 恒在最底，选区全为 Frame 时禁用
        let reorderable = self.session.scene.selection.iter().any(|id| {
            !self
                .session
                .scene
                .get_item(id)
                .is_some_and(|i| i.is_frame())
        });
        if ui
            .add_enabled(
                reorderable,
                egui::Button::new(format!(
                    "\u{23EB} {}",
                    self.shortcut_hint(T::BringToFront, &[Action::BringToFront])
                )),
            )
            .clicked()
        {
            self.bring_to_front();
            self.context_menu_open = false;
        }
        if ui
            .add_enabled(
                reorderable,
                egui::Button::new(format!(
                    "\u{2191} {}",
                    self.shortcut_hint(T::MoveForward, &[Action::MoveForward])
                )),
            )
            .clicked()
        {
            self.move_forward();
            self.context_menu_open = false;
        }
        if ui
            .add_enabled(
                reorderable,
                egui::Button::new(format!(
                    "\u{2193} {}",
                    self.shortcut_hint(T::MoveBackward, &[Action::MoveBackward])
                )),
            )
            .clicked()
        {
            self.move_backward();
            self.context_menu_open = false;
        }
        if ui
            .add_enabled(
                reorderable,
                egui::Button::new(format!(
                    "\u{23EC} {}",
                    self.shortcut_hint(T::SendToBack, &[Action::SendToBack])
                )),
            )
            .clicked()
        {
            self.send_to_back();
            self.context_menu_open = false;
        }
        ui.separator();

        // —— 元素超链接（plan #6 / H4）：恰选中 1 项时提供编辑入口，
        //    已有链接再给「移除」。与 Excalidraw actionLink 谓词一致。 ——
        if self.session.scene.selection.len() == 1 {
            let id = *self
                .session
                .scene
                .selection
                .iter()
                .next()
                .expect("len == 1");
            let has_link = self
                .session
                .scene
                .get_item(&id)
                .is_some_and(|it| it.link.is_some());
            if ui
                .button(format!(
                    "\u{1F517} {}",
                    self.shortcut_hint(T::MenuEditLink, &[Action::EditLink])
                ))
                .clicked()
            {
                self.focus_link_input(ctx);
                self.context_menu_open = false;
            }
            if has_link
                && ui
                    .button(format!("\u{2716} {}", t(self.lang, T::MenuRemoveLink)))
                    .clicked()
            {
                self.remove_selected_link();
                self.context_menu_open = false;
            }
            ui.separator();
        }

        // —— Phase 5：灰度/裁剪（仅 Pixmap 单选时） ——
        if self.selected_pixmap_count() == 1 {
            let is_gray = self.selected_pixmap_grayscale();
            let gray_label = if is_gray {
                format!("\u{1F3A8} {}", t(self.lang, T::CancelGrayscale))
            } else {
                format!("\u{1F3A8} {}", t(self.lang, T::ToggleGrayscale))
            };
            if ui.button(gray_label).clicked() {
                self.toggle_grayscale_selected();
                self.context_menu_open = false;
            }
            if ui
                .button(format!(
                    "\u{1F4CF} {}",
                    self.shortcut_hint(T::CropMode, &[Action::Crop])
                ))
                .clicked()
            {
                self.enter_crop_mode();
                self.context_menu_open = false;
            }
            ui.separator();
        }

        // —— 图片格式转换：选中 ≥1 个 Pixmap（后台重编码，可撤销）——
        if self.selected_pixmap_count() >= 1 {
            let can_convert = !self.bg_ops.convert_in_progress();
            ui.menu_button(
                format!("\u{1F5BC} {}", t(self.lang, T::MenuConvertFormat)),
                |ui| {
                    for (format, key) in [
                        (ExportFormat::Png, T::ExportToPng),
                        (ExportFormat::Jpeg, T::ExportToJpg),
                        (ExportFormat::WebP, T::ExportToWebP),
                    ] {
                        if ui
                            .add_enabled(can_convert, egui::Button::new(t(self.lang, key)))
                            .clicked()
                        {
                            self.start_convert_selected(ctx, format);
                            self.context_menu_open = false;
                        }
                    }
                },
            );
            // 重置图片：恢复所有可无损恢复的属性（完整原图/翻转/旋转/透明度/灰度），
            // 无可重置项时禁用；多选各自围绕自身中心处理并合成一条 undo。
            let can_reset = self.selected_pixmaps_need_reset();
            let hint = t(self.lang, T::TooltipResetImageHint);
            if ui
                .add_enabled(
                    can_reset,
                    egui::Button::new(format!("\u{1F504} {}", t(self.lang, T::MenuResetImage))),
                )
                .on_hover_text(hint)
                .on_disabled_hover_text(hint)
                .clicked()
            {
                self.reset_selected_pixmaps();
                self.context_menu_open = false;
            }
            ui.separator();
        }

        // —— 多选批量操作：归一化尺寸（Pixmap ≥2） / 排列对齐分布（≥2） ——
        let multi_pixmap = self.selected_pixmap_count() >= 2;
        let multi_any = self.session.scene.selection.len() >= 2;
        if multi_pixmap {
            ui.menu_button(
                format!("\u{1F4D0} {}", t(self.lang, T::NormalizeSize)),
                |ui| {
                    if ui.button(t(self.lang, T::NormalizeByWidth)).clicked() {
                        self.normalize_selected(preferz_core::commands::NormalizeMode::Width);
                        self.context_menu_open = false;
                    }
                    if ui.button(t(self.lang, T::NormalizeByHeight)).clicked() {
                        self.normalize_selected(preferz_core::commands::NormalizeMode::Height);
                        self.context_menu_open = false;
                    }
                    if ui.button(t(self.lang, T::NormalizeByArea)).clicked() {
                        self.normalize_selected(preferz_core::commands::NormalizeMode::Area);
                        self.context_menu_open = false;
                    }
                },
            );
        }
        if multi_any {
            ui.menu_button(format!("\u{1F9ED} {}", t(self.lang, T::Arrange)), |ui| {
                if ui.button(t(self.lang, T::ArrangeLinear)).clicked() {
                    self.arrange_selected(ArrangeMode::Linear);
                    self.context_menu_open = false;
                }
                if ui.button(t(self.lang, T::ArrangeGrid)).clicked() {
                    self.arrange_selected(ArrangeMode::Grid);
                    self.context_menu_open = false;
                }
                if ui.button(t(self.lang, T::ArrangeOptimal)).clicked() {
                    self.arrange_selected(ArrangeMode::Optimal);
                    self.context_menu_open = false;
                }
                // 对齐 / 分布（plan #6）：与属性栏同一套动作
                ui.separator();
                ui.menu_button(
                    format!("\u{21D4} {}", t(self.lang, T::PropsSectionAlign)),
                    |ui| {
                        for (mode, key) in [
                            (AlignMode::Left, T::AlignLeft),
                            (AlignMode::HCenter, T::AlignHCenter),
                            (AlignMode::Right, T::AlignRight),
                            (AlignMode::Top, T::AlignTop),
                            (AlignMode::VCenter, T::AlignVCenter),
                            (AlignMode::Bottom, T::AlignBottom),
                        ] {
                            if ui.button(t(self.lang, key)).clicked() {
                                self.align_selected(mode);
                                self.context_menu_open = false;
                            }
                        }
                    },
                );
                ui.menu_button(format!("\u{22EF} {}", t(self.lang, T::Distribute)), |ui| {
                    let enabled = self.session.scene.selection.len() >= 3;
                    for (axis, dist_mode, key) in [
                        (
                            DistributeAxis::Horizontal,
                            DistributeMode::Gap,
                            T::DistributeHGap,
                        ),
                        (
                            DistributeAxis::Horizontal,
                            DistributeMode::Centers,
                            T::DistributeHCenters,
                        ),
                        (
                            DistributeAxis::Vertical,
                            DistributeMode::Gap,
                            T::DistributeVGap,
                        ),
                        (
                            DistributeAxis::Vertical,
                            DistributeMode::Centers,
                            T::DistributeVCenters,
                        ),
                    ] {
                        let resp = ui.add_enabled(enabled, egui::Button::new(t(self.lang, key)));
                        if resp.clicked() {
                            self.distribute_selected(axis, dist_mode);
                            self.context_menu_open = false;
                        } else if !enabled {
                            resp.on_disabled_hover_text(t(self.lang, T::FlashDistributeNeedThree));
                        }
                    }
                });
            });
        }
        if multi_pixmap || multi_any {
            ui.separator();
        }

        // —— 破坏性操作收底（对齐 Excalidraw，避免夹在复制/剪切旁误触） ——
        if ui
            .button(format!(
                "\u{1F5D1} {}",
                self.shortcut_hint(T::DeleteSelected, &[Action::DeleteSelected])
            ))
            .clicked()
        {
            self.delete_selected();
            self.context_menu_open = false;
        }
    }
}
