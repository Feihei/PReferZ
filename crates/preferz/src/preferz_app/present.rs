//! present — 从 preferz_app 拆出的视图/交互方法段（架构整固 Step 3b）。
//! 方法体逐字搬迁；`use super::*;` 取 mod.rs 的模块级词汇与私有项（子模块可访问父模块私有）。
use super::*;

use preferz_core::rpc::{PresentAction, PresentReply};

impl PReferZApp {
    /// 可演示的画框 id 快照（编号升序，宽高均 ≥ 10 画布 px）。
    /// 进入演示与 `present` op 的状态查询共用同一判定。
    pub(crate) fn present_slide_ids(&self) -> Vec<ItemId> {
        self.session
            .scene
            .frames_by_number()
            .into_iter()
            .filter(|id| {
                self.session.scene.get_item(id).is_some_and(|it| {
                    let s = it.base_size();
                    s.x >= 10.0 && s.y >= 10.0
                })
            })
            .collect()
    }

    /// 当前演示状态（`index` 为 1 基页码；未激活时 0，`count` 仍给可用页数）。
    pub(crate) fn present_status(&self) -> PresentReply {
        match &self.app_mode {
            AppMode::Present { slides, index, .. } => PresentReply {
                active: true,
                index: index + 1,
                count: slides.len(),
            },
            AppMode::Edit => PresentReply {
                active: false,
                index: 0,
                count: self.present_slide_ids().len(),
            },
        }
    }

    /// X2 `present` op：MCP / 脚本驱动的演示控制，与键盘 `F5` / PageUp/PageDown 同源
    /// （`start` = `enter_present`、`exit` = `exit_present`、翻页 = `present_goto`）。
    pub(crate) fn present_control(
        &mut self,
        ctx: &egui::Context,
        action: PresentAction,
    ) -> Result<PresentReply, String> {
        let active = matches!(self.app_mode, AppMode::Present { .. });
        match action {
            PresentAction::Status => {}
            PresentAction::Start => {
                if !active {
                    self.enter_present(ctx);
                    if !matches!(self.app_mode, AppMode::Present { .. }) {
                        return Err("cannot start the presentation: no frame is at least 10x10 \
canvas px"
                            .to_string());
                    }
                }
            }
            PresentAction::Exit => {
                if active {
                    self.exit_present(ctx);
                }
            }
            PresentAction::Next | PresentAction::Prev | PresentAction::Goto(_) => {
                let PresentReply { index, count, .. } = self.present_status();
                if !active {
                    return Err(
                        "presentation is not active; call present with action 'start' first"
                            .to_string(),
                    );
                }
                let page = match action {
                    PresentAction::Next => (index + 1).min(count),
                    PresentAction::Prev => index.saturating_sub(1).max(1),
                    PresentAction::Goto(page) => {
                        if page > count {
                            return Err(format!("'index' must be between 1 and {count}"));
                        }
                        page
                    }
                    _ => unreachable!("only Next/Prev/Goto reach here"),
                };
                // 首尾页再翻是 no-op（`present_goto` 内部对越界与同页都是空操作）。
                if page != index {
                    self.present_goto(page - 1, ctx);
                }
            }
        }
        Ok(self.present_status())
    }

    /// 进入演示：收集尺寸达标的画框快照（按编号升序）+ 预计算成员，记录视口，进入全屏。
    pub(crate) fn enter_present(&mut self, ctx: &egui::Context) {
        let slides: Vec<ItemId> = self.present_slide_ids();
        if slides.is_empty() {
            self.flash(t(self.lang, T::PresentNoFrames));
            return;
        }
        // 进入时预计算每帧成员快照（翻页不重算）。
        let members: Vec<Vec<ItemId>> = slides
            .iter()
            .map(|id| self.session.scene.frame_members(*id))
            .collect();
        let saved_pan = self.session.viewport.pan;
        let saved_zoom = self.session.viewport.zoom;
        self.app_mode = AppMode::Present {
            slides,
            members,
            index: 0,
            saved_pan,
            saved_zoom,
        };
        self.present_anim = None;
        self.drag = DragState::Idle;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
        ctx.request_repaint();
    }

    /// 退出演示：恢复视口与窗口（全屏关闭）。
    pub(crate) fn exit_present(&mut self, ctx: &egui::Context) {
        if let AppMode::Present {
            saved_pan,
            saved_zoom,
            ..
        } = &self.app_mode
        {
            self.session.viewport.pan = *saved_pan;
            self.session.viewport.zoom = *saved_zoom;
        }
        self.app_mode = AppMode::Edit;
        self.present_anim = None;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        ctx.request_repaint();
    }

    /// 计算 Present 模式下把 `frame_rect` 适配到 `screen_rect` 的目标视口 `(zoom, pan)`。
    /// 按渲染标准和设计取 95% 填充；fit 为一次性精确赋值，不钳制 min/max
    /// （与 `fit_to_content` 同策）：画框过大也要完整呈现，过小也不钳上限。
    pub(crate) fn present_compute_fit(
        &self,
        screen_rect: egui::Rect,
        frame_rect: CanvasRect,
    ) -> (f32, CanvasVector) {
        let fw = frame_rect.width().max(1.0);
        let fh = frame_rect.height().max(1.0);
        let sw = screen_rect.width().max(1.0);
        let sh = screen_rect.height().max(1.0);
        let zoom = (sw / fw).min(sh / fh) * 0.95;
        (zoom, frame_rect.center().to_vector())
    }

    /// 每帧把视口渐进趋近目标（翻页过渡 / Present 实时适配 DPI）。
    pub(crate) fn present_apply_fit(
        &mut self,
        ctx: &egui::Context,
        screen_rect: egui::Rect,
        frame_rect: CanvasRect,
    ) {
        let (tz, tp) = match self.present_anim {
            Some(t) => t,
            None => self.present_compute_fit(screen_rect, frame_rect),
        };
        if self.present_anim.is_some() {
            // 指数插值，约 200ms 收敛
            let dt = ctx.input(|i| i.unstable_dt).clamp(0.0, 0.05);
            let k = 1.0 - (-dt / 0.18).exp();
            self.session.viewport.zoom += (tz - self.session.viewport.zoom) * k;
            self.session.viewport.pan.x += (tp.x - self.session.viewport.pan.x) * k;
            self.session.viewport.pan.y += (tp.y - self.session.viewport.pan.y) * k;
            let pan_close = (self.session.viewport.pan - tp).length() < 0.5;
            if (self.session.viewport.zoom - tz).abs() < 0.001 && pan_close {
                self.session.viewport.zoom = tz;
                self.session.viewport.pan = tp;
                self.present_anim = None;
            } else {
                ctx.request_repaint();
            }
        } else {
            self.session.viewport.zoom = tz;
            self.session.viewport.pan = tp;
        }
    }

    pub(crate) fn present_slide_count(&self) -> usize {
        match &self.app_mode {
            AppMode::Present { slides, .. } => slides.len(),
            AppMode::Edit => 0,
        }
    }

    pub(crate) fn present_goto(&mut self, idx: usize, ctx: &egui::Context) {
        let (slides, index) = match &self.app_mode {
            AppMode::Present { slides, index, .. } => (slides.clone(), *index),
            AppMode::Edit => return,
        };
        let n = slides.len();
        if n <= 1 {
            return;
        }
        let idx = idx.min(n - 1);
        if idx == index {
            return;
        }
        if let AppMode::Present { index: slot, .. } = &mut self.app_mode {
            *slot = idx;
        }
        if let Some(frame) = self.session.scene.get_item(&slides[idx]) {
            let (z, p) = self.present_compute_fit(ctx.content_rect(), frame.bounding_rect());
            self.present_anim = Some((z, p));
        }
        ctx.request_repaint();
    }

    pub(crate) fn render_present(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        let (slides, members, index) = match &self.app_mode {
            AppMode::Present {
                slides,
                members,
                index,
                ..
            } => (slides.clone(), members.clone(), *index),
            AppMode::Edit => return,
        };
        if slides.is_empty() {
            return;
        }
        let screen_rect = ctx.content_rect();
        self.session.viewport.set_screen_rect_egui(screen_rect);

        let Some(frame) = self.session.scene.get_item(&slides[index]) else {
            return;
        };
        let frame_rect = frame.bounding_rect();
        self.present_apply_fit(ctx, screen_rect, frame_rect);
        let frame_screen_rect = self.session.viewport.canvas_rect_to_egui(frame_rect);
        // 演示模式同样跑文字测量（P0）：进演示后 viewport.zoom 变了，自由文本的
        // 字形按 `font_size × zoom` 渲染，边框/裁剪矩形必须同步（此前只有编辑
        // 路径测量，演示下 measured_size 可能是打开文件后未测的估算值）。
        self.update_text_measured_sizes(ctx);

        // 画布背景跟随主题（D2）；Present 为不透明演示背景。
        let present_bg = self.theme.canvas_bg(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(egui::Color32::from_rgb(
                present_bg[0],
                present_bg[1],
                present_bg[2],
            )))
            .show(ui, |ui| {
                let original_clip = ui.clip_rect();
                // 只绘制当前帧成员，且裁剪到帧矩形，形成独立"幻灯片"画布。
                ui.set_clip_rect(frame_screen_rect);
                for id in &members[index] {
                    let Some(item) = self.session.scene.get_item(id).cloned() else {
                        continue;
                    };
                    let cull = self
                        .session
                        .viewport
                        .canvas_rect_to_egui(item.bounding_rect());
                    if screen_rect.intersects(cull) {
                        self.draw_item_visual(ui, &item, None);
                    }
                }
                ui.set_clip_rect(original_clip);
            });

        // 页码指示（右下角）
        egui::Area::new(egui::Id::unique("present_page_indicator"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-28.0, -20.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let label = format!("{} / {}", index + 1, slides.len());
                // 页码颜色随主题反色（Light 下浅灰背景上需深色字）。
                let page_text_color = if self.theme.is_dark(ctx) {
                    egui::Color32::from_gray(210)
                } else {
                    egui::Color32::from_gray(40)
                };
                ui.label(egui::RichText::new(label).size(16.0).color(page_text_color));
            });
    }

    pub(crate) fn handle_present_input(&mut self, ctx: &egui::Context) {
        let n = self.present_slide_count();
        let index = match &self.app_mode {
            AppMode::Present { index, .. } => *index,
            AppMode::Edit => return,
        };

        // 退出：取消键 / 再次按演示切换键 / Esc 硬兜底（与 cancel_pressed 同策略）
        let exit = self.keymap.pressed(Action::Cancel, ctx)
            || self.keymap.pressed(Action::TogglePresent, ctx)
            || ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if exit {
            self.exit_present(ctx);
            return;
        }

        let mut delta: i32 = 0;
        if self.keymap.pressed(Action::PresentNext, ctx) {
            delta = 1;
        } else if self.keymap.pressed(Action::PresentPrev, ctx) {
            delta = -1;
        }
        if self.keymap.pressed(Action::PresentFirst, ctx) {
            delta = i32::MIN;
        } else if self.keymap.pressed(Action::PresentLast, ctx) {
            delta = i32::MAX;
        }
        let scroll = ctx.input(|i| i.smooth_scroll_delta).y;
        if scroll != 0.0 {
            // Present 模式滚轮 = 翻页（滚轮向下 → 下一页）
            delta = if scroll < 0.0 { 1 } else { -1 };
        }
        if delta != 0 {
            let target = (index as i32 + delta).clamp(0, n as i32 - 1) as usize;
            self.present_goto(target, ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_with_frames(frames: &[(u32, f32, f32)]) -> PReferZApp {
        let mut app = PReferZApp::new();
        for (number, w, h) in frames {
            app.session.push(Box::new(AddItem::new(Item::new_frame(
                *number,
                (*w, *h),
                0.0,
                0.0,
                None,
            ))));
        }
        app
    }

    /// X2 `present` op 的会话语义：无画框报错、start/next/prev/goto 的 1 基页码、
    /// 首尾 no-op、越界报错、exit 还原进入前视口、未激活时翻页报错。
    #[test]
    fn present_control_start_exit_navigate_and_status() {
        let ctx = egui::Context::default();

        // 空文档：start 报错、状态 0 页、未激活时翻页报错
        let mut app = PReferZApp::new();
        let err = app.present_control(&ctx, PresentAction::Start).unwrap_err();
        assert!(err.contains("no frame is at least 10x10"), "{err}");
        let status = app.present_control(&ctx, PresentAction::Status).unwrap();
        assert!(!status.active && status.index == 0 && status.count == 0);
        let err = app.present_control(&ctx, PresentAction::Next).unwrap_err();
        assert!(err.contains("not active"), "{err}");

        // 三张达标画框 + 一张过小的（被忽略）
        let mut app = app_with_frames(&[(1, 800.0, 600.0), (2, 400.0, 300.0), (3, 200.0, 200.0)]);
        app.session.push(Box::new(AddItem::new(Item::new_frame(
            4,
            (5.0, 5.0),
            0.0,
            0.0,
            None,
        ))));
        let status = app.present_control(&ctx, PresentAction::Status).unwrap();
        assert!(!status.active && status.index == 0 && status.count == 3);

        // 进入：第 1 页；重复 start 幂等
        let status = app.present_control(&ctx, PresentAction::Start).unwrap();
        assert!(status.active && status.index == 1 && status.count == 3);
        let status = app.present_control(&ctx, PresentAction::Start).unwrap();
        assert!(status.active && status.index == 1 && status.count == 3);

        // 翻页：末页 next / 首页 prev 都是 no-op
        let idx = |app: &mut PReferZApp, a| app.present_control(&ctx, a).unwrap().index;
        assert_eq!(idx(&mut app, PresentAction::Next), 2);
        assert_eq!(idx(&mut app, PresentAction::Next), 3);
        assert_eq!(idx(&mut app, PresentAction::Next), 3);
        assert_eq!(idx(&mut app, PresentAction::Prev), 2);
        assert_eq!(idx(&mut app, PresentAction::Prev), 1);
        assert_eq!(idx(&mut app, PresentAction::Prev), 1);

        // goto：1 基页码；越界报错且页码不变
        assert_eq!(idx(&mut app, PresentAction::Goto(3)), 3);
        let err = app
            .present_control(&ctx, PresentAction::Goto(4))
            .unwrap_err();
        assert!(err.contains("between 1 and 3"), "{err}");
        assert_eq!(idx(&mut app, PresentAction::Status), 3);

        // exit：还原进入前视口，状态回到未激活；重复 exit 幂等
        app.present_control(&ctx, PresentAction::Exit).unwrap();
        app.session.viewport.pan = CanvasVector::new(12.0, -34.0);
        app.session.viewport.zoom = 2.0;
        app.present_control(&ctx, PresentAction::Start).unwrap();
        let status = app.present_control(&ctx, PresentAction::Exit).unwrap();
        assert!(!status.active && status.index == 0 && status.count == 3);
        assert!((app.session.viewport.zoom - 2.0).abs() < 1e-6);
        assert!((app.session.viewport.pan.x - 12.0).abs() < 1e-6);
        assert!((app.session.viewport.pan.y + 34.0).abs() < 1e-6);
        assert!(
            !app.present_control(&ctx, PresentAction::Exit)
                .unwrap()
                .active
        );
    }
}
