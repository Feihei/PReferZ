//! text_edit — 从 preferz_app 拆出的视图/交互方法段（架构整固 Step 3b）。
//! 方法体逐字搬迁；`use super::*;` 取 mod.rs 的模块级词汇与私有项（子模块可访问父模块私有）。
use super::render::{layout_text, text_layout_params};
use super::*;
use std::hash::{Hash, Hasher};

/// 文字测量缓存键（P0）：一次排版结果的**全部输入**。
///
/// 与上帧键相等且 `measured_size` 非空 → 跳过排版；否则重排并回写。
/// 旧实现把正确性寄托在"每个写入路径都记得清 `measured_size = None`"上，
/// 但面板改字号/字体族走连续编辑预览（直接改字段）+ `skip_first_redo`
/// （不跑 `set_text_style`），永远不清缓存，边框因此停在创建时的尺寸。
/// 键控后任何写入路径（面板、拖动预览、RPC、undo/redo、加载迁移）都自动重测。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TextMeasureKey {
    /// 内容哈希（仅作同进程逐帧比较；不进存档、不跨进程解释）。
    content_hash: u64,
    /// 量化后的屏幕字号（`TextLayoutParams::font_id.size` 的位模式）。
    screen_font_bits: u32,
    /// 字体族（0 = Normal，1 = Handwriting）。
    family: u8,
    /// 换行宽位模式（0 = 自由文本不换行；绑定文本恒 ≥ 20）。
    wrap_bits: u32,
}

/// 内容哈希（逐帧对比用，仅要求同内容同值；不跨进程稳定）。
fn hash_content(content: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    content.hash(&mut h);
    h.finish()
}

/// 进入「编辑已有文字」时预置全选选区：直接输入即可整段替换，不必先手动
/// Ctrl+A / 逐字删（Enter 改形状内绑定文字的主要场景）。
///
/// egui 0.37 的 `TextEdit` 没有 `select_all_on_focus` builder 开关，改走
/// `TextEditState`：与 `request_focus` **同帧**写入 cursor range，`ui.add`
/// 结束时的 state 落盘之后由这里覆盖，下一帧渲染即显示整段高亮。若等
/// `gained_focus()` 再设，会多空一帧（焦点变更在帧末才生效）。
///
/// 只对非空 buffer 生效（新建文本为空，选中无意义）。
fn select_all_on_focus(ctx: &egui::Context, response: &egui::Response, buffer: &str) {
    if buffer.is_empty() {
        return;
    }
    let mut state = egui::TextEdit::load_state(ctx, response.id).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::select_all_str(buffer)));
    egui::TextEdit::store_state(ctx, response.id, state);
}

/// 文本编辑框的「换行」快捷键：Ctrl+Enter（macOS ⌘+Enter）。
///
/// egui 0.38 的 `TextEdit::return_key` 决定哪个组合插入换行：默认 `NONE+Enter`。
/// 改成 `COMMAND+Enter` 后，裸 Enter 既不插换行也不失焦（builder.rs 的 return_key
/// 分支不匹配），由业务层检测后提交；Ctrl+Enter 由 TextEdit 自己插入 `\n`。
fn text_newline_shortcut() -> egui::KeyboardShortcut {
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Enter)
}

/// 消费本帧的裸 Enter 并返回是否命中（提交键）。
///
/// 必须从 `InputState` 里消费掉：`render_text_editor` 先于 `handle_shortcuts` 执行，
/// 提交后 `editing_text` 已清空，若事件还在，同帧 `Action::EditText` 会用同一次
/// Enter 重新进入编辑。`consume_key` 按 `matches_logically` 匹配（忽略 Shift/Alt），
/// 所以 Shift+Enter / Alt+Enter 也走提交；Ctrl+Enter 的 modifiers 不匹配，保留给换行。
fn take_plain_enter(ctx: &egui::Context) -> bool {
    ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
}

impl PReferZApp {
    /// 在画布落点起一段**自由文本**（plan #22：文字工具的落点手势）。
    /// 取代旧的「双击空白 / 双击线 → 新建文本便签」——新建文本从此只有工具入口。
    pub(crate) fn begin_free_text_at(&mut self, canvas_pos: CanvasPoint) {
        if self.editing_text.is_some() {
            return;
        }
        self.editing_text = Some(EditingText {
            editing_item_id: None,
            canvas_pos,
            buffer: String::new(),
            font_size: 24.0,
            // 新建文字颜色跟随当前主题默认描边色（与 default_stroke 同步翻转）。
            color: self.default_stroke.color,
            first_frame: true,
            container_id: None,
            // 默认风格总开关（草绘预设 → 手写体）。
            font_family: self.default_font_family,
        });
    }

    /// 对指定 item 开启文本编辑（Excalidraw 语义），双击与 Enter 快捷键共用：
    /// - `Text` item → 编辑其内容；
    /// - 封闭 `Shape` → 编辑已有绑定文本，没有则新建一个空的；
    /// - 其它（图片 / 未闭合折线 / 画框）→ 不处理并返回 false，由调用方兜底。
    ///
    /// 已在编辑中时直接返回 true（不打断当前输入）。
    pub(crate) fn start_text_edit(&mut self, id: ItemId) -> bool {
        if self.editing_text.is_some() {
            return true;
        }
        let Some(kind) = self.session.scene.get_item(&id).map(|it| it.kind.clone()) else {
            return false;
        };
        match kind {
            ItemKind::Text {
                content,
                font_size,
                color,
                container_id,
                font_family,
                ..
            } => {
                let canvas_pos = self
                    .session
                    .scene
                    .get_item(&id)
                    .map(|it| it.transform.pos)
                    .map(|p| CanvasPoint::new(p.x, p.y))
                    .unwrap_or_else(|| CanvasPoint::new(f32::MIN, f32::MIN));
                self.editing_text = Some(EditingText {
                    editing_item_id: Some(id),
                    canvas_pos,
                    buffer: content,
                    font_size,
                    color,
                    first_frame: true,
                    container_id,
                    font_family,
                });
            }
            ref k if is_text_container(k) => {
                let center = self
                    .session
                    .scene
                    .get_item(&id)
                    .map(|it| it.bounding_rect().center())
                    .map(|p| CanvasPoint::new(p.x, p.y));
                let Some(center) = center else {
                    return false;
                };
                let existing = self.session.scene.texts_bound_to(id).into_iter().next();
                // 新建绑定文字时初值取容器描边色（默认"跟随边框"，创建即观感正确）。
                let container_stroke = self
                    .session
                    .scene
                    .get_item(&id)
                    .and_then(|it| match &it.kind {
                        ItemKind::Shape { stroke, .. } => Some(stroke.color),
                        _ => None,
                    })
                    .unwrap_or([255; 4]);
                // 已有绑定文本 → 编辑；否则提交时才写入容器 id 新建一个
                let (editing_item_id, buffer, font_size, color, font_family) =
                    match existing.and_then(|tid| self.session.scene.get_item(&tid)) {
                        Some(it) => match &it.kind {
                            ItemKind::Text {
                                content,
                                font_size,
                                color,
                                font_family,
                                ..
                            } => (existing, content.clone(), *font_size, *color, *font_family),
                            _ => (
                                None,
                                String::new(),
                                18.0,
                                container_stroke,
                                // 默认风格总开关（草绘预设 → 手写体）。
                                self.default_font_family,
                            ),
                        },
                        None => (
                            None,
                            String::new(),
                            18.0,
                            container_stroke,
                            // 默认风格总开关（草绘预设 → 手写体）。
                            self.default_font_family,
                        ),
                    };
                self.editing_text = Some(EditingText {
                    editing_item_id,
                    canvas_pos: center,
                    buffer,
                    font_size,
                    color,
                    first_frame: true,
                    container_id: Some(id),
                    font_family,
                });
            }
            _ => return false,
        }
        true
    }

    /// 选中项恰好一个时返回其 id（多选返回 None，此时不做"编辑文本"这类单选语义的操作）。
    pub(crate) fn single_selected_id(&self) -> Option<ItemId> {
        if self.session.scene.selection.len() == 1 {
            self.session.scene.selection.iter().next().copied()
        } else {
            None
        }
    }

    /// 测量所有 Text item 的实际排版尺寸并写入 `measured_size`（P0：键控缓存）。
    ///
    /// 每帧对每个 Text 计算 [`TextMeasureKey`]（内容 + 内容哈希、量化后屏幕字号、
    /// 字体族、换行宽）并与上帧缓存键比较：相等且 `measured_size` 仍在 → 跳过；
    /// 否则用与渲染同一个 `text_layout_params` + `layout_text` 重排。边框/命中
    /// 因此恒等于渲染字形，且**不依赖任何写入路径手工清缓存**。
    pub(crate) fn update_text_measured_sizes(&mut self, ctx: &egui::Context) {
        let zoom = self.session.viewport.zoom;
        let mut updates: Vec<(ItemId, (f32, f32))> = Vec::new();
        let mut next_keys: HashMap<ItemId, TextMeasureKey> =
            HashMap::with_capacity(self.text_measure_cache.len());

        for item in &self.session.scene.items {
            let ItemKind::Text {
                content,
                font_size,
                measured_size,
                container_id,
                font_family,
                ..
            } = &item.kind
            else {
                continue;
            };
            // 与渲染同一筛选：容器存在才按绑定文本换行；容器已丢失退化为自由文本。
            let container_screen_width = container_id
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
                        .width()
                });
            let params = text_layout_params(*font_size, *font_family, zoom, container_screen_width);
            // P2：Text 的 `transform.scale` 恒为 (1,1)（字号是唯一尺寸源），
            // measured_size 直接就是画布尺寸，无需再除回 scale。
            let key = TextMeasureKey {
                content_hash: hash_content(content),
                screen_font_bits: params.font_id.size.to_bits(),
                family: u8::from(*font_family == FontFamily::Handwriting),
                wrap_bits: params.wrap.unwrap_or(0.0).to_bits(),
            };
            if measured_size.is_some() && self.text_measure_cache.get(&item.id) == Some(&key) {
                next_keys.insert(item.id, key);
                continue;
            }
            let galley = layout_text(ctx, content, &params, egui::Color32::WHITE);
            let size = galley.size();
            updates.push((item.id, (size.x / zoom, size.y / zoom)));
            next_keys.insert(item.id, key);
        }
        for (id, (w, h)) in updates {
            if let Some(item) = self.session.scene.get_item_mut(&id) {
                if let ItemKind::Text { measured_size, .. } = &mut item.kind {
                    let next = Some((w, h));
                    if *measured_size != next {
                        *measured_size = next;
                    }
                }
            }
        }
        // 整表替换：已删除 item 的陈旧键自然淘汰。
        self.text_measure_cache = next_keys;
    }

    /// 渲染文本便签编辑 overlay（spec L243 P2-5）    /// 创建中的文本不在 scene 中；Enter/失焦时提交（非空→AddItem），Esc 取消
    pub(crate) fn render_text_editor(&mut self, ctx: &egui::Context) {
        let mut edit = match self.editing_text.take() {
            Some(e) => e,
            None => return,
        };
        let screen_pos = self.session.viewport.canvas_to_pos2(edit.canvas_pos);
        // 绑定文本：获取容器屏幕矩形，用于居中 + 定宽（换行）。
        let container_screen_rect = edit.container_id.and_then(|cid| {
            self.session.scene.get_item(&cid).map(|it| {
                self.session
                    .viewport
                    .canvas_rect_to_egui(it.bounding_rect())
            })
        });
        let mut commit = false;
        let mut cancel = false;

        // 编辑 overlay 的字体族跟随 item 的 font_family
        let font_id = if edit.font_family == FontFamily::Handwriting {
            egui::FontId::new(
                edit.font_size,
                egui::FontFamily::Name(HANDWRITING_FONT_FAMILY.into()),
            )
        } else {
            egui::FontId::proportional(edit.font_size)
        };

        let mut area =
            egui::Area::new(egui::Id::unique("text_edit_area")).order(egui::Order::Foreground);
        if let Some(r) = container_screen_rect {
            // 绑定文本：居中于容器（先按预估高度定位，渲染后再由 min_width 撑开）。
            let w = (r.width() - 16.0).max(60.0);
            let est_h = edit.font_size.max(16.0) * 2.0 + 16.0;
            area = area.fixed_pos(r.center() - egui::vec2(w / 2.0, est_h / 2.0));
        } else {
            area = area.fixed_pos(screen_pos);
        }
        area.show(ctx, |ui| {
            // 弹层背景跟随主题（D2）：去掉硬编码暗色 fill，用 Frame::popup 的主题默认。
            // 文本色存基色，编辑框内按当前主题变换后显示（与画布终稿一致）。
            let [er, eg, eb, ea] =
                preferz_core::color_space::themed_rgba(edit.color, ui.visuals().dark_mode);
            let edit_text_color = egui::Color32::from_rgba_premultiplied(er, eg, eb, ea);
            let frame = egui::Frame::popup(ui.style()).stroke(egui::Stroke::new(
                1.0_f32,
                egui::Color32::from_rgb(100, 200, 255),
            ));
            frame.show(ui, |ui| {
                if let Some(r) = container_screen_rect {
                    // 绑定文本编辑：宽度受容器约束，支持换行，居中。
                    let w = (r.width() - 16.0).max(60.0);
                    ui.set_min_width(w);
                    let response = ui.add(
                        egui::TextEdit::multiline(&mut edit.buffer)
                            .desired_width(w)
                            .hint_text("输入文本...")
                            .font(font_id.clone())
                            .text_color(edit_text_color)
                            .return_key(text_newline_shortcut()),
                    );
                    if edit.first_frame {
                        // 焦点延迟请求：文字工具在按下沿起编辑框，同一击的释放沿会被
                        // egui 0.36 分类为对画布的 click——get_response 的
                        // surrender_focus_on::Clicks 分支会把焦点从所有「已聚焦但未
                        // hover」的 widget 剥走 → TextEdit 失焦 → 空内容提交 → 编辑框
                        // 闪没（单击创建失败；拖拽因不构成 click 而幸存）。故推迟到
                        // 指针释放且本次 click 分类结束后的帧再请求焦点。
                        let click_pending =
                            ctx.input(|i| i.pointer.any_down() || i.pointer.any_click());
                        if !click_pending {
                            response.request_focus();
                            // 编辑已有文字 → 默认全选，直接输入即整段替换。
                            select_all_on_focus(ui.ctx(), &response, &edit.buffer);
                            edit.first_frame = false;
                        }
                    }
                    let submit_enter = response.has_focus() && take_plain_enter(ui.ctx());
                    if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                        cancel = true;
                    } else if submit_enter || response.lost_focus() {
                        commit = true;
                    }
                } else {
                    ui.set_min_width(120.0);
                    // 自由文本与绑定文本同一套编辑语义：多行编辑 + Enter 提交 /
                    // Ctrl+Enter 换行。layouter 禁用软换行（画布自由文本是
                    // layout_no_wrap，只按硬换行 \n 断行），否则编辑态会按编辑框
                    // 宽度折行、提交后画布不折行，所见非所得。
                    let mut layouter =
                        |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _wrap_width: f32| {
                            let row_height = ui.fonts_mut(|f| f.row_height(&font_id));
                            let line_height = row_height + ui.spacing().extra_text_line_spacing;
                            let mut job = egui::text::LayoutJob::simple(
                                buf.as_str().to_owned(),
                                font_id.clone(),
                                edit_text_color,
                                f32::INFINITY,
                            );
                            job.keep_trailing_whitespace = true;
                            for section in &mut job.sections {
                                section.format.line_height = Some(line_height);
                            }
                            ui.fonts_mut(|f| f.layout_job(job))
                        };
                    let response = ui.add(
                        egui::TextEdit::multiline(&mut edit.buffer)
                            .desired_width(160.0)
                            .hint_text("输入文本...")
                            .font(font_id.clone())
                            .text_color(edit_text_color)
                            .return_key(text_newline_shortcut())
                            .layouter(&mut layouter),
                    );
                    if edit.first_frame {
                        // 同上：焦点延迟请求，躲开同一次点击释放沿的 surrender_focus
                        let click_pending =
                            ctx.input(|i| i.pointer.any_down() || i.pointer.any_click());
                        if !click_pending {
                            response.request_focus();
                            // 编辑已有文字 → 默认全选，直接输入即整段替换。
                            select_all_on_focus(ui.ctx(), &response, &edit.buffer);
                            edit.first_frame = false;
                        }
                    }
                    let submit_enter = response.has_focus() && take_plain_enter(ui.ctx());
                    if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                        cancel = true;
                    } else if submit_enter || response.lost_focus() {
                        commit = true;
                    }
                }
            });
        });

        if cancel {
            self.editing_text = None;
            return;
        }
        if commit {
            match edit.editing_item_id {
                None => {
                    // 创建模式：空内容丢弃，非push AddItem
                    if !edit.buffer.trim().is_empty() {
                        // 字体族取编辑会话初值（= 默认风格总开关推导的档位）；
                        // 旧路径工厂写死 Normal，从未把 overlay 用的 font_family 落到 item 上。
                        let item = match edit.container_id {
                            Some(cid) => Item::new_text_in(
                                edit.buffer,
                                edit.canvas_pos.x,
                                edit.canvas_pos.y,
                                edit.font_size,
                                edit.color,
                                cid,
                            )
                            .with_font_family(edit.font_family),
                            None => Item::new_text(
                                edit.buffer,
                                edit.canvas_pos.x,
                                edit.canvas_pos.y,
                                edit.font_size,
                                edit.color,
                            )
                            .with_font_family(edit.font_family),
                        };
                        self.push_cmd(Box::new(AddItem::new(item)));
                        self.flash(t(self.lang, T::FlashTextCreated).to_string());
                    }
                }
                Some(id) => {
                    // 编辑模式：空内容不修改原 item（避免误删）；非空且变化push EditTextContent
                    if !edit.buffer.trim().is_empty() {
                        let old_content = self.session.scene.get_item(&id).and_then(|item| {
                            if let ItemKind::Text { content, .. } = &item.kind {
                                Some(content.clone())
                            } else {
                                None
                            }
                        });
                        if let Some(old) = old_content {
                            if old != edit.buffer {
                                let cmd = EditTextContent::new(id, old, edit.buffer);
                                self.push_cmd(Box::new(cmd));
                                self.flash(t(self.lang, T::FlashTextUpdated).to_string());
                            }
                        }
                    }
                }
            }
            self.editing_text = None;
            return;
        }
        self.editing_text = Some(edit);
    }

    /// 画框编号编辑小窗（Phase D）。点击角标触发；Enter 提交（数字 only），
    /// 冲突时经 [`Scene::plan_frame_renumber`] 自动顺移，走 undo 命令。
    pub(crate) fn render_frame_number_editor(&mut self, ctx: &egui::Context) {
        let Some(frame_id) = self.editing_frame_number else {
            return;
        };
        let Some(frame) = self
            .session
            .scene
            .get_item(&frame_id)
            .filter(|it| it.is_frame())
        else {
            self.editing_frame_number = None;
            return;
        };
        let old_number = frame.frame_number().unwrap_or(1);
        let sr = self
            .session
            .viewport
            .canvas_rect_to_egui(frame.bounding_rect());
        let mut commit = false;
        let mut cancel = false;

        let mut buf = self.frame_number_buf.clone();
        egui::Area::new(egui::Id::unique("frame_number_edit_area"))
            .order(egui::Order::Foreground)
            .fixed_pos(sr.min)
            .show(ctx, |ui| {
                // 弹层背景跟随主题（D2）：去掉硬编码暗色 fill，用 Frame::popup 的主题默认。
                egui::Frame::popup(ui.style())
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        egui::Color32::from_rgb(100, 200, 255),
                    ))
                    .show(ui, |ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut buf)
                                .desired_width(40.0)
                                .hint_text("#")
                                .char_limit(6)
                                .font(egui::FontId::proportional(10.0)),
                        );
                        resp.request_focus();
                        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if esc {
                            cancel = true;
                        } else if enter || resp.lost_focus() {
                            commit = true;
                        }
                    });
            });
        self.frame_number_buf = buf;

        if cancel {
            self.editing_frame_number = None;
            return;
        }
        if !commit {
            return;
        }
        self.editing_frame_number = None;
        let Some(new_number) = self
            .frame_number_buf
            .trim()
            .parse::<u32>()
            .ok()
            .map(|n| n.max(1))
        else {
            return;
        };
        if new_number != old_number {
            let plan = self.session.scene.plan_frame_renumber(frame_id, new_number);
            let cmd = RenumberFrame::new(plan);
            self.push_cmd(Box::new(cmd));
            self.flash(fill(
                t(self.lang, T::FlashFrameRenumbered),
                &[new_number.to_string()],
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_raw_input() -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400.0, 200.0),
            )),
            ..Default::default()
        }
    }

    /// 预置选区必须覆盖整段文本（含 CJK；egui 的 CCursor 按字符而非字节计）。
    #[test]
    fn select_all_on_focus_covers_whole_buffer() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("preferz-select-all-test");
        let text = "旧文字 ABC";
        let mut out = ctx.run_ui(test_raw_input(), |ui| {
            let mut buffer = text.to_string();
            let response = ui.add(egui::TextEdit::multiline(&mut buffer).id(id));
            assert_eq!(response.id, id);
            select_all_on_focus(ui.ctx(), &response, &buffer);
        });
        // 无渲染器：字体图集等纹理增量无法上 GPU，显式清掉避免 Drop panic
        out.textures_delta.clear();

        let state = egui::TextEdit::load_state(&ctx, id).expect("state stored");
        let range = state.cursor.char_range().expect("selection set");
        assert_eq!(
            range,
            egui::text::CCursorRange::select_all_str(text),
            "编辑已有文字必须整段选中"
        );
    }

    /// 新建文本（空 buffer）不应凭空造选区。
    #[test]
    fn select_all_on_focus_skips_empty_buffer() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("preferz-select-all-empty-test");
        let mut out = ctx.run_ui(test_raw_input(), |ui| {
            let mut buffer = String::new();
            let response = ui.add(egui::TextEdit::multiline(&mut buffer).id(id));
            select_all_on_focus(ui.ctx(), &response, &buffer);
        });
        out.textures_delta.clear();

        if let Some(state) = egui::TextEdit::load_state(&ctx, id) {
            assert!(
                state.cursor.char_range().is_none_or(|r| r.is_empty()),
                "新建文本不应预置全选"
            );
        }
    }

    fn test_ctx_with_fonts() -> egui::Context {
        let ctx = egui::Context::default();
        // 与 启动路径一致：装上应用字体（思源黑体 / 851 手写体）
        ctx.set_fonts(crate::app_font_definitions());
        ctx
    }

    /// 跑一帧测量（包在 `run_ui` 里：字体布局需要已注册的字体与有效 pass）。
    fn measure_frame(app: &mut PReferZApp, ctx: &egui::Context) {
        let mut out = ctx.run_ui(test_raw_input(), |ui| {
            app.update_text_measured_sizes(ui.ctx());
        });
        // 无渲染器：字体图集等纹理增量无法上 GPU，显式清掉避免 Drop panic
        out.textures_delta.clear();
    }

    fn measured_size_of(app: &PReferZApp, id: ItemId) -> (f32, f32) {
        match &app.session.scene.get_item(&id).expect("item 存在").kind {
            ItemKind::Text { measured_size, .. } => measured_size.expect("应已测出尺寸"),
            _ => panic!("expected Text"),
        }
    }

    /// 回归 P0「自由文本边框停在创建时尺寸」：面板改字号走连续编辑预览
    /// （`apply_continuous` 直接改 `font_size`，**不清** `measured_size`），
    /// 随后结算命令又因 `skip_first_redo` 不跑 `set_text_style`。
    /// 键控测量后：即使没人清缓存，下一帧也必须按新字号重测并让边框跟上。
    #[test]
    fn free_text_border_follows_font_size_without_cache_clear() {
        use preferz_core::item::Item;
        let ctx = test_ctx_with_fonts();
        let mut app = PReferZApp::new();
        let item = Item::new_text(
            "Hello 文字".to_string(),
            100.0,
            100.0,
            24.0,
            [20, 20, 20, 255],
        );
        let id = item.id;
        app.session.scene.add_item(item);

        measure_frame(&mut app, &ctx);
        let m1 = measured_size_of(&app, id);

        // 模拟面板改字号：直接改字段（与 apply_continuous 预览一致），不清缓存
        if let ItemKind::Text { font_size, .. } =
            &mut app.session.scene.get_item_mut(&id).unwrap().kind
        {
            *font_size = 72.0;
        }
        measure_frame(&mut app, &ctx);
        let m2 = measured_size_of(&app, id);
        assert!(
            m2.0 > m1.0 * 2.0 && m2.1 > m1.1 * 2.0,
            "字号 24→72 后边框应跟随变大: m1={m1:?} m2={m2:?}"
        );
        let rect = app.session.scene.get_item(&id).unwrap().bounding_rect();
        assert!(
            (rect.width() - m2.0).abs() < 0.01 && (rect.height() - m2.1).abs() < 0.01,
            "bounding_rect 应等于重测后的文字尺寸（scale=1）: rect={rect:?} m2={m2:?}"
        );

        // 直接改内容（不经 EditTextContent，即不清 measured_size）也要自动重测
        if let ItemKind::Text { content, .. } =
            &mut app.session.scene.get_item_mut(&id).unwrap().kind
        {
            *content = "Hello 文字 加长很多很多".to_string();
        }
        measure_frame(&mut app, &ctx);
        let m3 = measured_size_of(&app, id);
        assert!(
            m3.0 > m2.0 + 10.0,
            "内容变长后边框应跟随变宽: m2={m2:?} m3={m3:?}"
        );

        // 改回去应回到初始尺寸（键再次变化 → 重测，不是粘住旧值）
        if let ItemKind::Text {
            content, font_size, ..
        } = &mut app.session.scene.get_item_mut(&id).unwrap().kind
        {
            *content = "Hello 文字".to_string();
            *font_size = 24.0;
        }
        measure_frame(&mut app, &ctx);
        let m4 = measured_size_of(&app, id);
        assert_eq!(m4, m1, "改回原字号与内容应得到与首帧一致的尺寸");
    }

    /// 绑定文本：字号变化后按容器宽重新换行，尺寸随行数增长（同一键控路径）。
    #[test]
    fn bound_text_reflows_on_font_size_change() {
        use preferz_core::item::Item;
        let ctx = test_ctx_with_fonts();
        let mut app = PReferZApp::new();
        app.session
            .viewport
            .set_screen_rect_egui(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            ));
        let rect = Item::new_shape(
            ShapeType::Rectangle,
            (200.0, 120.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let cid = rect.id;
        app.session.scene.add_item(rect);
        let text = Item::new_text_in(
            "这是一段绑定到矩形的比较长的文字需要按容器宽度换行".to_string(),
            100.0,
            60.0,
            18.0,
            [20, 20, 20, 255],
            cid,
        );
        let tid = text.id;
        app.session.scene.add_item(text);

        measure_frame(&mut app, &ctx);
        let m1 = measured_size_of(&app, tid);
        assert!(
            m1.0 <= 190.0,
            "绑定文本应按容器宽度换行（不超出容器宽）: m1={m1:?}"
        );

        if let ItemKind::Text { font_size, .. } =
            &mut app.session.scene.get_item_mut(&tid).unwrap().kind
        {
            *font_size = 36.0;
        }
        measure_frame(&mut app, &ctx);
        let m2 = measured_size_of(&app, tid);
        assert!(
            m2.1 > m1.1 + 20.0,
            "字号 18→36 后绑定文本应换更多行、高度显著增长: m1={m1:?} m2={m2:?}"
        );
    }
}
