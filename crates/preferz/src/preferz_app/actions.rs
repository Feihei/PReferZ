//! actions — 从 preferz_app 拆出的方法段（架构整固 Step 3c）。方法体逐字搬迁。
//! `use super::*;` 取 mod.rs 的模块级词汇与私有项（子模块可访问父模块私有）。
use super::*;

impl PReferZApp {
    /// 编组选中项（plan #13，`Ctrl+G`）。G1 单组：已属别组的项自动换组；
    /// 少于 2 项不动作（单元素编组无意义）。
    pub(crate) fn group_selected(&mut self) {
        let selected: Vec<ItemId> = self.session.scene.selection.iter().cloned().collect();
        if selected.len() < 2 {
            return;
        }
        let Some(cmd) = SetGroup::group(&self.session.scene, &selected) else {
            return;
        };
        self.push_cmd(Box::new(cmd));
        self.flash(t(self.lang, T::FlashGrouped).to_string());
    }

    /// 解组选中项（plan #13，`Ctrl+Shift+G`）。G3：只清选中项的组 id，
    /// 未被解组的其余同组成员保持编组。
    pub(crate) fn ungroup_selected(&mut self) {
        let selected: Vec<ItemId> = self.session.scene.selection.iter().cloned().collect();
        if selected.is_empty() {
            return;
        }
        let Some(cmd) = SetGroup::ungroup(&self.session.scene, &selected) else {
            return;
        };
        self.push_cmd(Box::new(cmd));
        self.flash(t(self.lang, T::FlashUngrouped).to_string());
    }

    pub(crate) fn delete_selected(&mut self) {
        // 容器联动：删除封闭形状时连带删除其绑定文本（Phase C/Step 3）。
        let base_ids: Vec<ItemId> = self.session.scene.selection.iter().cloned().collect();
        if base_ids.is_empty() {
            return;
        }
        let mut ids: Vec<ItemId> = base_ids.clone();
        for sid in &base_ids {
            ids.extend(self.session.scene.texts_bound_to(*sid));
        }
        ids.sort();
        ids.dedup();
        // 先快照被删 Pixmap 的 texture_id（命令执行后 item 就查不到了）
        let deleted_tex_ids: Vec<u64> = ids
            .iter()
            .filter_map(|id| self.session.scene.get_item(id))
            .filter_map(|it| match &it.kind {
                ItemKind::Pixmap { texture_id, .. } => Some(*texture_id),
                _ => None,
            })
            .collect();
        // DeleteItems 命令（修 S1/W8），undo 已支持快照恢复（P1-3
        let cmd = DeleteItems::new(ids.clone());
        self.push_cmd(Box::new(cmd));
        self.session.scene.selection.clear();
        self.flash(fill(
            t(self.lang, T::FlashDeleted),
            &[ids.len().to_string()],
        ));
        // 纹理驱逐（修 .issues #1 删副本后原件变灰方块）：
        // - 副本与原件共享同一 texture_id，删除后只要场景里仍有 item 引用该纹理
        //   就不能驱逐——否则其余引用者立刻变灰方块、裁剪/取色等编辑功能一并失效；
        // - 场景无引用时也只驱逐 GPU 纹理句柄，保留字节/像素缓存：undo 恢复 item 后
        //   `ensure_pixmap_textures` 按 rgba 缓存懒重建纹理，保存 sqlar 仍需原始字节。
        for tid in deleted_tex_ids {
            let still_used = self.session.scene.items.iter().any(
                |it| matches!(&it.kind, ItemKind::Pixmap { texture_id, .. } if *texture_id == tid),
            );
            if !still_used {
                self.texture_cache.remove(&tid);
                self.grayscale_texture_cache.remove(&tid);
                self.remove_lod_texture(tid);
            }
        }
    }

    /// 原位复制选中项（plan.md 快赢项 #11，Excalidraw 同款 `Ctrl+D`）。
    /// 选区带容器联动（封闭形状的绑定文本；画框不连带成员），副本偏移 10px 画布避免完全重叠；
    /// 副本已经入场景，push `AddItems(preview_applied=true)`，一次 undo 撤掉整个复制。
    pub(crate) fn duplicate_in_place(&mut self) {
        let selected: Vec<ItemId> = self.session.scene.selection.iter().cloned().collect();
        if selected.is_empty() {
            return;
        }
        // 容器联动：封闭形状的绑定文本。画框不连带成员（构图工具语义，
        // 与拖拽一致；整体复制需先与成员编组）。
        let mut collected = selected.clone();
        for sid in &selected {
            collected.extend(self.session.scene.texts_bound_to(*sid));
        }
        collected.sort();
        collected.dedup();
        let dups = self
            .session
            .scene
            .duplicate_items(&collected, CanvasVector::new(10.0, 10.0));
        let n = dups.len();
        if n == 0 {
            return;
        }
        for dup in &dups {
            self.session.scene.add_item(dup.clone());
        }
        // 选区切到副本
        self.session.scene.deselect_all();
        for dup in &dups {
            self.session.scene.select(dup.id);
        }
        self.push_cmd(Box::new(AddItems::new(dups).with_preview_applied(true)));
        self.flash(fill(t(self.lang, T::FlashDuplicated), &[n.to_string()]));
    }

    /// 复制选中项到剪贴板（`Ctrl+C`）。容器联动与 [`Self::duplicate_in_place`]
    /// 一致（封闭形状的绑定文本；画框不连带成员）。分流：
    /// - 选区恰为**单张图片**时，同时把 RGBA 像素写入系统剪贴板（可粘到外部应用）；
    /// - 所有元素 / 多选 / 单选形状文字都会写入跨实例自定义剪贴板格式（Windows，
    ///   见 [`crate::clipboard_items`]），可供另一 PReferZ 实例完整粘贴；
    /// - 应用内缓冲 `clipboard_items` 照旧，需要图片形式走「导出选区」。
    pub(crate) fn copy_selected(&mut self) {
        let selected: Vec<ItemId> = self.session.scene.selection.iter().cloned().collect();
        if selected.is_empty() {
            return;
        }
        // 容器联动与拖拽 / Ctrl+D 一致（封闭形状的绑定文本；画框不连带成员）
        let mut collected = selected.clone();
        for sid in &selected {
            collected.extend(self.session.scene.texts_bound_to(*sid));
        }
        collected.sort();
        collected.dedup();
        // 存原位置快照；粘贴时才分配新 id 并重定位
        let items: Vec<Item> = collected
            .iter()
            .filter_map(|id| self.session.scene.get_item(id).cloned())
            .collect();
        self.store_copied_items(items);
    }

    /// 把已收集好的元素快照写入应用内剪贴板缓冲（`Ctrl+C` 与 MCP `copy` 共用），
    /// 并写入跨实例自定义格式（T4，Windows）与单张图片时的系统位图；
    /// 采样 CB1 令牌、弹复制提示；不改选区/文档/undo。
    pub(crate) fn store_copied_items(&mut self, items: Vec<Item>) {
        let n = items.len();
        if n == 0 {
            return;
        }
        // 单张图片 → 系统剪贴板位图（可粘到外部应用；多选 / 非图片不走此路）
        let mut bitmap_written = false;
        if n == 1 {
            if let Some(item) = items.first() {
                if matches!(item.kind, ItemKind::Pixmap { .. }) {
                    bitmap_written = self.copy_pixmap_to_system_clipboard(item);
                }
            }
        }
        // 跨实例剪贴板（T4）：先把位图写好，再追加自定义格式并保留位图；
        // 没有位图时先清空旧系统内容再写（避免外部应用粘出上一次的旧位图/文本）。
        if let Some(payload) = self.encode_clipboard_payload(&items) {
            if !crate::clipboard_items::write_payload(&payload, bitmap_written) {
                log::debug!("跨实例剪贴板自定义格式写入失败（非 Windows 或剪贴板被占用）");
            }
        }
        self.clipboard_items = items;
        // CB1：在写系统剪贴板之后采样令牌——我们自己写系统剪贴板也会推进令牌
        // （采样时同步排空本窗口 WM_CLIPBOARDUPDATE，不会把自写通知留到下次粘贴误判）。
        // 后续粘贴若令牌未变说明外部没动过剪贴板 → 内部缓冲优先；变了则系统优先。
        self.clipboard_token_at_copy = crate::clipboard_token::clipboard_change_token();
        self.flash(fill(t(self.lang, T::FlashCopied), &[n.to_string()]));
    }

    /// 收集 `items` 引用到的图片字节并编码为跨实例剪贴板载荷（T4）。
    /// 图片字节优先取 `image_data_cache` 的原始存储字节；缺失时回退用 RGBA
    /// 缓存重新编码 PNG，保证粘贴端总能解码出图。同一 `texture_id` 只打包一次。
    pub(crate) fn encode_clipboard_payload(&self, items: &[Item]) -> Option<Vec<u8>> {
        let mut tids: Vec<u64> = items
            .iter()
            .filter_map(|it| match &it.kind {
                ItemKind::Pixmap { texture_id, .. } => Some(*texture_id),
                _ => None,
            })
            .collect();
        tids.sort_unstable();
        tids.dedup();
        let mut images: Vec<(u64, Arc<Vec<u8>>)> = Vec::with_capacity(tids.len());
        for tid in tids {
            let bytes = self.image_bytes(tid).or_else(|| {
                let rgba = self.rgba_pixel_cache.get(&tid)?;
                let &(w, h) = self.rgba_size_cache.get(&tid)?;
                encode_rgba_to_bytes(rgba, w, h, ExportFormat::Png)
                    .ok()
                    .map(Arc::new)
            });
            if let Some(bytes) = bytes {
                images.push((tid, bytes));
            }
        }
        crate::clipboard_items::encode_payload(
            items,
            images.iter().map(|(tid, bytes)| (*tid, bytes.as_slice())),
        )
    }

    /// 剪切选中项（`Ctrl+X`）：同 [`Self::copy_selected`] 分流 + 删除选中
    /// （删除走 undo stack，一次 undo 恢复）。
    pub(crate) fn cut_selected(&mut self) {
        let had_selection = !self.session.scene.selection.is_empty();
        self.copy_selected();
        // copy_selected 里清不掉选区；仅在实际复制到内容后删除。
        // 复制失败（选区空）时 delete_selected 自身也会空转，无需回滚缓冲。
        if had_selection && !self.clipboard_items.is_empty() {
            self.delete_selected();
            self.flash(fill(
                t(self.lang, T::FlashCut),
                &[self.clipboard_items.len().to_string()],
            ));
        }
    }

    /// 把单张 Pixmap **画布上可见的像素**（crop UV 子区 + flip 镜像，CB4）写入系统剪贴板。
    /// 未裁剪且无翻转时零拷贝借用缓存；像素缓存缺失或剪贴板打开失败时静默降级——
    /// 内部缓冲与跨实例自定义格式已存，应用内 Ctrl+V / 跨实例粘贴仍可用。
    /// 返回是否成功写入位图（写入成功时 `store_copied_items` 只追加自定义格式不清空剪贴板）。
    fn copy_pixmap_to_system_clipboard(&mut self, item: &Item) -> bool {
        let ItemKind::Pixmap { texture_id, .. } = &item.kind else {
            return false;
        };
        let Some(rgba) = self.rgba_pixel_cache.get(texture_id) else {
            return false;
        };
        let Some(&(w, h)) = self.rgba_size_cache.get(texture_id) else {
            return false;
        };
        let Some((width, height, bytes)) = visible_pixmap_rgba(item, (w, h), rgba.as_slice())
        else {
            return false;
        };
        let Ok(mut clipboard) = arboard::Clipboard::new() else {
            return false;
        };
        // set_image 同步把像素拷进 Win32 全局内存后才返回；未裁剪无翻转走 Cow::Borrowed 零拷贝。
        clipboard
            .set_image(arboard::ImageData {
                width,
                height,
                bytes,
            })
            .is_ok()
    }

    /// 粘贴应用内剪贴板缓冲（Ctrl+V 的内部路径）。以缓冲内容包围盒**中心**对齐
    /// 鼠标位置整体平移，分配新 id（`duplicate_items` 复用：组结构 / 容器绑定
    /// 映射语义与 Ctrl+D 一致），选区切到副本，一条 undo 可撤。
    /// 返回是否实际粘贴。
    pub(crate) fn paste_internal(&mut self, mouse: Option<egui::Pos2>) -> bool {
        if self.clipboard_items.is_empty() {
            return false;
        }
        // 缓冲的包围盒中心（原位置快照）
        let mut ids: Vec<ItemId> = self.clipboard_items.iter().map(|it| it.id).collect();
        ids.sort();
        ids.dedup();
        let mut min = CanvasPoint::new(f32::MAX, f32::MAX);
        let mut max = CanvasPoint::new(f32::MIN, f32::MIN);
        for it in &self.clipboard_items {
            let r = it.bounding_rect();
            min.x = min.x.min(r.min().x);
            min.y = min.y.min(r.min().y);
            max.x = max.x.max(r.max().x);
            max.y = max.y.max(r.max().y);
        }
        if min.x > max.x {
            return false;
        }
        let center = CanvasPoint::new((min.x + max.x) / 2.0, (min.y + max.y) / 2.0);
        let target = match mouse {
            Some(p) => self.session.viewport.pos2_to_canvas(p),
            // 无指针位置（极少见）：原位偏移，同 Ctrl+D
            None => center + CanvasVector::new(10.0, 10.0),
        };
        let offset = target - center;
        // 临时 Scene 才能调 duplicate_items（它按 id 从 items 查原件）。
        // 缓冲快照不持旧场景引用，仅借其 id 查询。
        let mut probe = Scene::default();
        for it in &self.clipboard_items {
            probe.add_item(it.clone());
        }
        let dups = probe.duplicate_items(&ids, offset);
        if dups.is_empty() {
            return false;
        }
        for dup in &dups {
            self.session.scene.add_item(dup.clone());
        }
        self.session.scene.deselect_all();
        for dup in &dups {
            self.session.scene.select(dup.id);
        }
        let n = dups.len();
        // 副本已手动入场景（同 duplicate_in_place），push 时跳过首次 redo——
        // 否则命令 redo 再加一遍：同 id 两份重叠，点击一个两个都被选中。
        self.push_cmd(Box::new(AddItems::new(dups).with_preview_applied(true)));
        self.flash(fill(t(self.lang, T::FlashDuplicated), &[n.to_string()]));
        true
    }

    /// plan #7：流程图节点创建（`Ctrl+方向`，单选矩形/椭圆/菱形时）。沿该向
    /// 克隆一个**同源同风格**节点（不复制绑定文字），并连一条两端绑定的**直箭头**
    /// （本仓库无 elbow）：anchor=各自朝向对方的边中点、初始端点即该锚点画布位置，
    /// 与 `resolve_bindings` 重算结果一致，后续移动形状箭头自动跟随。按下即提交：
    /// 新节点+箭头 `AddItems` 一条 undo，选区跳新节点。前提不满足静默（对齐 Excalidraw）。
    ///
    /// 落位（对齐 Excalidraw `placeCluster`，见 [`flowchart::place_node`]）：**主轴**
    /// 永远固定在源边界外 [`FLOWCHART_GAP`]（不随邻居外推），**交叉轴**在该列带内把
    /// 新节点滑到离源中心最近的空位——同向已有下一节点时自动错开成**分叉**，不再与
    /// 邻居或其后续节点重叠。障碍集取与源同连通子图的节点（[`Self::connected_flowchart_rects`]）。
    pub(crate) fn add_connected_shape(&mut self, dir: FlowDir) {
        let Some(src_id) = self.single_selected_id() else {
            return;
        };
        let (w, h, stroke) = match self.session.scene.get_item(&src_id) {
            Some(item) => match &item.kind {
                ItemKind::Shape {
                    shape_type,
                    base_size,
                    stroke,
                    ..
                } if !matches!(shape_type, ShapeType::Polyline | ShapeType::Elbow) => {
                    (base_size.0, base_size.1, *stroke)
                }
                _ => return,
            },
            None => return,
        };
        let src_rect = match self.session.scene.get_item(&src_id) {
            Some(item) => item.bounding_rect(),
            None => return,
        };
        // 障碍 = 与源同连通子图的其它节点包围盒；主轴恒相对源、交叉轴滑到最近空位。
        let obstacles = self.connected_flowchart_rects(src_id);
        let cdir = match dir {
            FlowDir::Right => flowchart::FlowDir::Right,
            FlowDir::Left => flowchart::FlowDir::Left,
            FlowDir::Up => flowchart::FlowDir::Up,
            FlowDir::Down => flowchart::FlowDir::Down,
        };
        let target =
            flowchart::place_node(src_rect, cdir, FLOWCHART_GAP, FLOWCHART_GAP, &obstacles);
        let offset = target - src_rect.min();
        // duplicate_items：新 uuid（手绘抖动由 id 派生自动不同）、未编组化、
        // 不含绑定文字（只复制传入的 id）——正合克隆节点语义。
        let mut dups = self.session.scene.duplicate_items(&[src_id], offset);
        let Some(dup) = dups.pop() else { return };
        let new_id = dup.id;
        let src_anchor = edge_anchor_local(dir, w, h);
        let dup_anchor = edge_anchor_local(dir.opposite(), w, h);
        let s = match self.session.scene.get_item(&src_id) {
            Some(item) => item.local_point_to_canvas(src_anchor),
            None => return,
        };
        let d = dup.local_point_to_canvas(dup_anchor);
        // 箭头：两点局部坐标对齐 AABB 左上角（与 finish_create_shape 同惯例）。
        // 流程图连接箭头默认走 elbow 连接器（plan #24 独立类型）：分叉时自动正交
        // 路由，比斜线更接近 Excalidraw elbow arrow 观感；两端共线时退化为直线。
        let min = CanvasPoint::new(s.x.min(d.x), s.y.min(d.y));
        let mut arrow = Item::new_elbow(
            vec![(s.x - min.x, s.y - min.y), (d.x - min.x, d.y - min.y)],
            ((d.x - s.x).abs(), (d.y - s.y).abs()),
            None,
            Some(ArrowHeadStyle::Arrow),
            min.x,
            min.y,
            stroke,
        )
        // 默认风格总开关：克隆分叉的箭头与其他新建元素保持同档手绘风。
        .with_sloppiness(self.default_sloppiness);
        if let ItemKind::Shape {
            start_binding,
            end_binding,
            elbow_axis,
            ..
        } = &mut arrow.kind
        {
            *start_binding = Some(EndpointBinding {
                target: src_id,
                anchor: Some(src_anchor),
            });
            *end_binding = Some(EndpointBinding {
                target: new_id,
                anchor: Some(dup_anchor),
            });
            // 创建即锁定取向（plan #21 DP-B）：锚点在源节点 dir 侧边缘，连线沿
            // 该边法线进出；后续拖动节点无论 Δ 关系如何翻转走向不变。
            *elbow_axis = Some(elbow_axis_from_anchor((w, h), src_anchor));
        }
        let added = vec![dup.clone(), arrow.clone()];
        self.session.scene.add_item(dup);
        self.session.scene.add_item(arrow); // 递增 z：箭头压在新节点上（Excalidraw 同款顺序）
        self.session.scene.deselect_all();
        self.session.scene.select(new_id);
        self.push_cmd(Box::new(AddItems::new(added).with_preview_applied(true)));
    }

    /// plan #7 / 验收反馈 #7-2：找 `id` 在 `dir` 方向的**直连**邻居——某条
    /// Polyline 两端绑定恰一端=当前、另一端目标中心落在 `dir` 主轴前方且
    /// 交叉轴不越过主轴，取主轴距离最近者。返回（邻居 id, 邻居包围盒）。
    pub(crate) fn find_connected_neighbor(
        &self,
        id: ItemId,
        dir: FlowDir,
    ) -> Option<(ItemId, CanvasRect)> {
        let cur_center = self.session.scene.get_item(&id)?.bounding_rect().center();
        let mut best: Option<(ItemId, f32, CanvasRect)> = None; // (邻居, 主轴距离, rect)
        for item in &self.session.scene.items {
            let ItemKind::Shape {
                shape_type: ShapeType::Polyline | ShapeType::Elbow,
                start_binding,
                end_binding,
                ..
            } = &item.kind
            else {
                continue;
            };
            // 只走两端都有绑定的完整连接；自环跳过。
            let nb = match (start_binding, end_binding) {
                (Some(b0), Some(b1)) if b0.target == id && b1.target != id => b1.target,
                (Some(b0), Some(b1)) if b1.target == id && b0.target != id => b0.target,
                _ => continue,
            };
            let nb_rect = match self.session.scene.get_item(&nb) {
                Some(neighbor) => neighbor.bounding_rect(),
                None => continue,
            };
            let delta = nb_rect.center() - cur_center;
            let (prim, orth) = match dir {
                FlowDir::Right => (delta.x, delta.y),
                FlowDir::Left => (-delta.x, delta.y),
                FlowDir::Down => (delta.y, delta.x),
                FlowDir::Up => (-delta.y, delta.x),
            };
            if prim > 0.0 && prim >= orth.abs() && best.is_none_or(|(_, bd, _)| prim < bd) {
                best = Some((nb, prim, nb_rect));
            }
        }
        best.map(|(nb, _, rect)| (nb, rect))
    }

    /// plan #7：与 `id` 处于同一**连通流程图**的所有节点包围盒（不含 `id` 自身），
    /// 沿两端绑定的 Polyline 双向 BFS（对齐 Excalidraw `getConnectedFlowchartNodes`，
    /// #8518）。供 [`add_connected_shape`] 作交叉轴避让的障碍集。
    fn connected_flowchart_rects(&self, id: ItemId) -> Vec<CanvasRect> {
        use std::collections::HashSet;
        let mut visited: HashSet<ItemId> = HashSet::from([id]);
        let mut queue: Vec<ItemId> = vec![id];
        let mut out: Vec<CanvasRect> = Vec::new();
        while let Some(cur) = queue.pop() {
            for item in &self.session.scene.items {
                let ItemKind::Shape {
                    shape_type: ShapeType::Polyline | ShapeType::Elbow,
                    start_binding,
                    end_binding,
                    ..
                } = &item.kind
                else {
                    continue;
                };
                // 两端都有绑定的完整连接才算一条边；自环跳过。
                let nb = match (start_binding, end_binding) {
                    (Some(b0), Some(b1)) if b0.target == cur && b1.target != cur => b1.target,
                    (Some(b0), Some(b1)) if b1.target == cur && b0.target != cur => b0.target,
                    _ => continue,
                };
                if visited.insert(nb) {
                    if let Some(rect) = self.session.scene.get_item(&nb).map(|i| i.bounding_rect())
                    {
                        out.push(rect);
                    }
                    queue.push(nb);
                }
            }
        }
        out
    }

    /// plan #7：沿连接箭头导航（`Alt+方向`）。跳选区到 `dir` 方向的直连邻居
    /// （组按 #13 点击语义整组展开）。无命令——导航不进 undo（与 Excalidraw 一致）。
    pub(crate) fn navigate_connected(&mut self, dir: FlowDir) {
        let Some(cur_id) = self.single_selected_id() else {
            return;
        };
        if let Some((nb, _)) = self.find_connected_neighbor(cur_id, dir) {
            self.session.scene.deselect_all();
            for hid in self.session.scene.expand_to_groups(&[nb]) {
                self.session.scene.select(hid);
            }
        }
    }

    pub(crate) fn bring_to_front(&mut self) {
        let ids = self.reorderable_selected_ids();
        if ids.is_empty() {
            return;
        }
        let cmd = ReorderItems::new(ids, true);
        self.push_cmd(Box::new(cmd));
        self.flash(t(self.lang, T::FlashBroughtToFront).to_string());
    }

    pub(crate) fn send_to_back(&mut self) {
        let ids = self.reorderable_selected_ids();
        if ids.is_empty() {
            return;
        }
        let cmd = ReorderItems::new(ids, false);
        self.push_cmd(Box::new(cmd));
        self.flash(t(self.lang, T::FlashSentToBack).to_string());
    }

    pub(crate) fn move_forward(&mut self) {
        let ids = self.reorderable_selected_ids();
        if ids.is_empty() {
            return;
        }
        let cmd = ReorderRelative::new(ids, true);
        self.push_cmd(Box::new(cmd));
        self.flash(t(self.lang, T::FlashMovedForward).to_string());
    }

    pub(crate) fn move_backward(&mut self) {
        let ids = self.reorderable_selected_ids();
        if ids.is_empty() {
            return;
        }
        let cmd = ReorderRelative::new(ids, false);
        self.push_cmd(Box::new(cmd));
        self.flash(t(self.lang, T::FlashMovedBackward).to_string());
    }

    /// 选区中可调整 z-order 的 item ids（排除 Frame，保持恒在最底），按 z 升序
    /// 排列以保持选区内相对顺序（修复 HashSet 迭代顺序不确定导致多选置顶顺序随机化）。
    fn reorderable_selected_ids(&self) -> Vec<ItemId> {
        let mut ids: Vec<ItemId> = self
            .session
            .scene
            .selection
            .iter()
            .copied()
            .filter(|id| {
                !self
                    .session
                    .scene
                    .get_item(id)
                    .is_some_and(|i| i.is_frame())
            })
            .collect();
        ids.sort_by_key(|id| self.session.scene.get_item(id).map_or(0, |i| i.z));
        ids
    }

    /// 计算把 `content_rect` 适配到当前视口（90% 填充）的目标 (zoom, pan)，
    /// 与 [`ViewportState::fit_to_content`] 同公式（同样不钳制 min/max，fit 是
    /// 一次性精确赋值）。用于判断"当前是否已是该内容的适配视图"，从而支持
    /// 双击图片在"适配↔上一视图"间切换（.issues #2）。
    pub(crate) fn compute_fit(&self, content_rect: CanvasRect) -> (f32, CanvasVector) {
        let content_w = content_rect.width().max(1.0);
        let content_h = content_rect.height().max(1.0);
        let screen_w = self.session.viewport.screen_rect.width().max(1.0);
        let screen_h = self.session.viewport.screen_rect.height().max(1.0);
        let scale = (screen_w / content_w).min(screen_h / content_h) * 0.9;
        (scale, content_rect.center().to_vector())
    }

    pub(crate) fn fit_to_screen(&mut self) {
        // 「全部内容 AABB 并集」决策归 core（Scene::content_bounding_rect）；
        // app 只负责视口动作与提示。None ⟺ 空场景 → 重置视口。
        match self.session.scene.content_bounding_rect() {
            Some(b) => self.session.viewport.fit_to_content(b),
            None => self.session.viewport.reset(),
        }
        self.flash(t(self.lang, T::FlashFitToCanvas).to_string());
    }

    /// Shift+2：缩放视口到选中元素（Excalidraw 同款 Zoom to selection）。
    /// 无选中时仅 flash 提示，不做任何视口变更。
    pub(crate) fn zoom_to_selection(&mut self) {
        if self.session.scene.selection.is_empty() {
            self.flash(t(self.lang, T::FlashNoSelection).to_string());
            return;
        }
        // 「选区 AABB 并集」决策归 core（Scene::selection_bounding_rect）。
        if let Some(b) = self.session.scene.selection_bounding_rect() {
            self.session.viewport.fit_to_content(b);
            self.flash(t(self.lang, T::FlashZoomToSelection).to_string());
        }
    }

    // ─────────── Phase 5 辅助方法 ───────────

    /// 当前选中 Pixmap item 数量
    pub(crate) fn selected_pixmap_count(&self) -> usize {
        self.session
            .scene
            .selection
            .iter()
            .filter_map(|id| self.session.scene.get_item(id))
            .filter(|it| matches!(it.kind, ItemKind::Pixmap { .. }))
            .count()
    }

    /// 选区内 elbow 连接器数量（右键菜单「转为多段线」的显隐条件，plan #24 DP-3）。
    pub(crate) fn selected_elbow_count(&self) -> usize {
        self.session
            .scene
            .selection
            .iter()
            .filter_map(|id| self.session.scene.get_item(id))
            .filter(|it| {
                matches!(
                    it.kind,
                    ItemKind::Shape {
                        shape_type: ShapeType::Elbow,
                        ..
                    }
                )
            })
            .count()
    }

    /// 选区内全部 elbow 连接器烘焙为多段线（plan #24 DP-3）：每条一条
    /// `ConvertElbowToPolyline`（当前路由固化为自由顶点，视觉不变），逐条入 undo 栈。
    pub(crate) fn convert_elbows_to_polyline(&mut self) {
        let ids: Vec<ItemId> = self
            .session
            .scene
            .selection
            .iter()
            .copied()
            .filter(|id| {
                self.session.scene.get_item(id).is_some_and(|it| {
                    matches!(
                        it.kind,
                        ItemKind::Shape {
                            shape_type: ShapeType::Elbow,
                            ..
                        }
                    )
                })
            })
            .collect();
        let mut converted = 0usize;
        for id in ids {
            if let Some(cmd) = ConvertElbowToPolyline::build(&self.session.scene, id) {
                self.push_cmd(Box::new(cmd));
                converted += 1;
            }
        }
        if converted > 0 {
            self.flash(t(self.lang, T::FlashConvertedToPolyline).to_string());
        }
    }

    /// 单Pixmap grayscale 状态（用于右键菜单文案）
    pub(crate) fn selected_pixmap_grayscale(&self) -> bool {
        for id in &self.session.scene.selection {
            if let Some(item) = self.session.scene.get_item(id) {
                if let ItemKind::Pixmap { grayscale, .. } = &item.kind {
                    return *grayscale;
                }
            }
        }
        false
    }

    /// mermaid 输入弹窗（plan #9）：多行文本框 + 语法提示 + 生成/取消。
    /// 解析失败不关窗（保留输入供修改），错误经 flash 指出行号。
    pub(crate) fn render_mermaid_window(&mut self, ctx: &egui::Context) {
        let mut generate = false;
        let mut close = false;
        egui::Window::new("mermaid_input")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_max_width(480.0);
                ui.vertical_centered(|ui| {
                    ui.label(t(self.lang, T::MermaidTitle));
                });
                ui.add_space(6.0);
                let edit = egui::TextEdit::multiline(&mut self.mermaid_buf)
                    .desired_rows(6)
                    .desired_width(440.0)
                    .code_editor();
                ui.add(edit);
                ui.add_space(4.0);
                ui.small(t(self.lang, T::MermaidPlaceholder));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(t(self.lang, T::MermaidGenerate)).clicked() {
                        generate = true;
                    }
                    if ui.button(t(self.lang, T::ChartChooserCancel)).clicked() {
                        close = true;
                    }
                });
            });
        if generate {
            self.generate_mermaid_flowchart(ctx);
        } else if close {
            self.mermaid_open = false;
        }
    }

    /// 解析 mermaid 文本并生成分层布局的流程图（plan #9；#17 C 起边改 Elbow）：
    /// 节点=矩形/椭圆/菱形 + 绑定文字；边=两端 `EndpointBinding` 绑定的
    /// Elbow 连接器（`Scene::elbow_route_local` 派生正交路由，锚点=双方相对的
    /// 边中点）；整批 `AddItems` 一条
    /// undo，生成后全选。落点=视口中心（整体包围盒居中，同图片导入惯例）。
    pub(crate) fn generate_mermaid_flowchart(&mut self, ctx: &egui::Context) {
        let src = std::mem::take(&mut self.mermaid_buf);
        let fc = match parse_mermaid_flowchart(&src) {
            Ok(fc) => fc,
            Err(e) => {
                // 保留输入供修改
                self.mermaid_buf = src;
                self.flash(fill(t(self.lang, T::FlashMermaidParseFailed), &[e]));
                return;
            }
        };
        let layout = layout_flowchart(&fc);
        // 布局包围盒 → 整体居中到视口中心
        let (mut bx0, mut by0, mut bx1, mut by1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for ln in &layout {
            bx0 = bx0.min(ln.x);
            by0 = by0.min(ln.y);
            bx1 = bx1.max(ln.x + ln.w);
            by1 = by1.max(ln.y + ln.h);
        }
        let center = self
            .session
            .viewport
            .screen_to_canvas(self.session.viewport.screen_rect.center());
        let (off_x, off_y) = (center.x - (bx0 + bx1) / 2.0, center.y - (by0 + by1) / 2.0);

        let stroke = self.default_stroke;
        // 建项逻辑下沉在 core（`build_flowchart_items`）：GUI 与 CLI/MCP 的
        // `add_mermaid` 工具共用同一套节点/边/绑定映射，风格由本侧默认样式传入。
        let style = FlowchartStyle {
            stroke,
            sloppiness: self.default_sloppiness,
            font_family: self.default_font_family,
            label_font_size: 18.0,
        };
        let built = build_flowchart_items(&fc, &layout, (off_x, off_y), &style);
        let added: Vec<Item> = built.items;
        let node_ids: Vec<ItemId> = built.node_ids;

        let node_count = fc.nodes.len();
        let edge_count = fc.edges.len();
        for it in &added {
            self.session.scene.add_item(it.clone());
        }
        self.session.scene.deselect_all();
        for id in &node_ids {
            self.session.scene.select(*id);
        }
        self.push_cmd(Box::new(AddItems::new(added).with_preview_applied(true)));
        self.mermaid_open = false;
        self.flash(fill(
            t(self.lang, T::FlashMermaidCreated),
            &[node_count.to_string(), edge_count.to_string()],
        ));
        ctx.request_repaint();
    }

    /// 切换选中 Pixmap item 的灰度标志（spec §2.2 灰度）
    pub(crate) fn toggle_grayscale_selected(&mut self) {
        // 收集 (id, old_gray) 后再处理，避免借用冲突
        let targets: Vec<(ItemId, bool)> = self
            .session
            .scene
            .selection
            .iter()
            .filter_map(|id| {
                self.session
                    .scene
                    .get_item(id)
                    .and_then(|it| match &it.kind {
                        ItemKind::Pixmap { grayscale, .. } => Some((*id, *grayscale)),
                        _ => None,
                    })
            })
            .collect();
        for (id, old) in targets {
            let cmd = SetPixmapProps::new(id).with_grayscale(old, !old);
            self.push_cmd(Box::new(cmd));
        }
        self.flash(t(self.lang, T::FlashToggleGrayscale).to_string());
    }

    /// 选中项中是否至少有一张 Pixmap 存在可重置的属性偏离（供右键菜单置灰判断）。
    pub(crate) fn selected_pixmaps_need_reset(&self) -> bool {
        self.session.scene.selection.iter().any(|id| {
            self.session
                .scene
                .get_item(id)
                .is_some_and(|it| it.pixmap_needs_reset())
        })
    }

    /// 右键「重置图片」：对所有选中且需要重置的 Pixmap 一次性恢复所有可无损恢复的属性——
    /// 完整原图（`crop = None`）、清除翻转、旋转归正、不透明度 100%、灰度关闭；
    /// 显示尺寸缩放与存储字节格式不动（详见 `Item::reset_pixmap_transform`）。
    ///
    /// 每张图生成 `CropItems`（原子写 `crop` + 完整 `transform`）与必要的
    /// `SetPixmapProps`（opacity / grayscale），全部打包成**一条 `MultiCommand`**，
    /// 一次 Ctrl+Z 全量回滚。若被重置图正处于裁剪模式中，同步退出裁剪模式防止旧
    /// 裁剪框被误应用。
    pub(crate) fn reset_selected_pixmaps(&mut self) {
        struct PendingReset {
            id: ItemId,
            old_crop: Option<CropRect>,
            old_transform: preferz_core::Transform,
            new_transform: preferz_core::Transform,
            old_opacity: Option<f32>,
            old_grayscale: Option<bool>,
        }

        let mut pending: Vec<PendingReset> = Vec::new();
        for id in &self.session.scene.selection {
            let Some(item) = self.session.scene.get_item(id) else {
                continue;
            };
            if !item.pixmap_needs_reset() {
                continue;
            }
            let Some(new_transform) = item.reset_pixmap_transform() else {
                continue;
            };
            let (old_opacity, old_grayscale, old_crop) = match &item.kind {
                ItemKind::Pixmap {
                    opacity,
                    grayscale,
                    crop,
                    ..
                } => (
                    ((*opacity - 1.0).abs() > 1e-6).then_some(*opacity),
                    (*grayscale).then_some(true),
                    *crop,
                ),
                _ => continue,
            };
            pending.push(PendingReset {
                id: *id,
                old_crop,
                old_transform: item.transform,
                new_transform,
                old_opacity,
                old_grayscale,
            });
        }
        if pending.is_empty() {
            return;
        }

        let reset_ids: HashSet<ItemId> = pending.iter().map(|p| p.id).collect();
        if self
            .crop_mode
            .as_ref()
            .is_some_and(|cm| reset_ids.contains(&cm.item_id))
        {
            self.crop_mode = None;
        }

        let n = pending.len();
        let mut cmds: Vec<Box<dyn Command>> = Vec::new();
        for p in pending {
            cmds.push(Box::new(CropItems::new(
                p.id,
                p.old_crop,
                None,
                p.old_transform,
                p.new_transform,
            )));
            if p.old_opacity.is_some() || p.old_grayscale.is_some() {
                let mut c = SetPixmapProps::new(p.id);
                if let Some(old) = p.old_opacity {
                    c = c.with_opacity(old, 1.0);
                }
                if let Some(old) = p.old_grayscale {
                    c = c.with_grayscale(old, false);
                }
                cmds.push(Box::new(c));
            }
        }
        let cmd: Box<dyn Command> = if cmds.len() == 1 {
            cmds.pop().expect("len == 1")
        } else {
            Box::new(MultiCommand::new(cmds))
        };
        self.push_cmd(cmd);
        self.flash(fill(t(self.lang, T::FlashImagesReset), &[n.to_string()]));
    }

    /// 进入裁剪模式（spec §2.2 裁剪）    /// 选中单个 Pixmap 时，初始crop 矩形为当crop 或整个图片
    pub(crate) fn enter_crop_mode(&mut self) {
        if self.session.scene.selection.len() != 1 {
            self.flash(t(self.lang, T::FlashCropNeedSingleImage).to_string());
            return;
        }
        let id = *self.session.scene.selection.iter().next().unwrap();
        let (original_size, current_crop) = match self.session.scene.get_item(&id) {
            Some(item) => match &item.kind {
                ItemKind::Pixmap {
                    original_size,
                    crop,
                    ..
                } => (*original_size, *crop),
                _ => {
                    self.flash(t(self.lang, T::FlashCropImageOnly).to_string());
                    return;
                }
            },
            None => return,
        };
        let rect = current_crop.unwrap_or(CropRect::new(
            0.0,
            0.0,
            original_size.0 as f32,
            original_size.1 as f32,
        ));
        self.crop_mode = Some(CropMode {
            item_id: id,
            rect,
            dragging: None,
            original: current_crop,
        });
        self.flash(self.shortcut_hint(T::FlashCropHint, &[Action::Confirm, Action::Cancel]));
    }

    /// 应用裁剪：push CropItems 命令并退出裁剪模式。
    ///
    /// 裁剪后 item 的边框（canvas_corners）应正好落在裁剪框在画布上的位置，
    /// 因此同步调整 transform.scale 与 transform.pos。几何计算收敛在 core 的
    /// Item::transform_after_crop（可单测），本函数只负责校验与命令封装：
    /// - new_scale = old_scale × (crop / 当前可见区域)，不是除以整图尺寸
    /// - new_pos 使新的局部原点对齐到 crop 左上角的画布位置（含旋转/翻转）
    pub(crate) fn apply_crop(&mut self) {
        let crop_state = match self.crop_mode.take() {
            Some(c) => c,
            None => return,
        };
        let original = crop_state.original;
        let new_crop = Some(crop_state.rect);
        // 若与原值相同则不 push 命令
        if original == new_crop {
            self.flash(t(self.lang, T::FlashCropNoChange).to_string());
            return;
        }

        let item_id = crop_state.item_id;
        let c = crop_state.rect;
        if c.width < 1.0 || c.height < 1.0 {
            self.flash(t(self.lang, T::FlashCropInvalidSize).to_string());
            return;
        }
        // 新 transform 交给 core 计算：以「当前可见区域」为基准而非整图尺寸，
        // 否则对已裁剪过的图片二次裁剪会再缩小一次（旋转下表现为图片错位）。
        let new_transform = match self.session.scene.get_item(&item_id) {
            Some(item) => match item.transform_after_crop(c) {
                Some(t) => t,
                None => {
                    self.flash(t(self.lang, T::FlashCropInvalidSize).to_string());
                    return;
                }
            },
            None => return,
        };

        // old_transform（再次取，因为上面的clone item
        let old_transform = match self.session.scene.get_item(&item_id) {
            Some(item) => item.transform,
            None => return,
        };

        let cmd = CropItems::new(item_id, original, new_crop, old_transform, new_transform);
        self.push_cmd(Box::new(cmd));
        self.flash(t(self.lang, T::FlashCropApplied).to_string());
    }

    /// 取消裁剪：恢复原 crop 并退出裁剪模式
    pub(crate) fn cancel_crop(&mut self) {
        self.crop_mode = None;
        self.flash(t(self.lang, T::FlashCropCancelled).to_string());
    }

    /// 检测鼠标是否命中裁剪手柄（4 个角点）
    /// 命中裁剪手柄：手柄位于旋转后的裁剪框 4 角，跟随 item 一起旋转。
    pub(crate) fn crop_handle_hit_test(&self, screen_pos: egui::Pos2) -> Option<CropHandle> {
        let crop_state = self.crop_mode.as_ref()?;
        let item = self.session.scene.get_item(&crop_state.item_id)?;
        // crop_corners 走完整 local_to_canvas（含旋转），手柄因此跟随图片一起转
        let crop_quad = item
            .crop_corners(crop_state.rect)?
            .map(|p| self.session.viewport.canvas_to_pos2(p));
        let handle_size = TransformHandles::handle_size() * 2.0;
        // 角点顺序：TL → TR → BR → BL
        let handles = [
            (CropHandle::TopLeft, crop_quad[0]),
            (CropHandle::TopRight, crop_quad[1]),
            (CropHandle::BottomRight, crop_quad[2]),
            (CropHandle::BottomLeft, crop_quad[3]),
        ];
        for (h, p) in handles {
            let r = egui::Rect::from_center_size(p, egui::Vec2::splat(handle_size));
            if r.contains(screen_pos) {
                return Some(h);
            }
        }
        None
    }

    /// 裁剪角点悬停时的缩放光标（未命中返回 `None`）。
    ///
    /// 按**屏幕空间**的对角线方向选 ↖↘ / ↗↙：裁剪框随图片旋转后，局部角点标签
    /// （TopLeft 等）与视觉方位不再对应，不能按标签硬编码方向。
    pub(crate) fn crop_hover_cursor(&self, screen_pos: egui::Pos2) -> Option<egui::CursorIcon> {
        let handle = self.crop_handle_hit_test(screen_pos)?;
        let crop_state = self.crop_mode.as_ref()?;
        let item = self.session.scene.get_item(&crop_state.item_id)?;
        let quad = item
            .crop_corners(crop_state.rect)?
            .map(|p| self.session.viewport.canvas_to_pos2(p));
        // crop_corners 角点顺序：TL → TR → BR → BL
        let (i, j) = match handle {
            CropHandle::TopLeft => (0, 2),
            CropHandle::TopRight => (1, 3),
            CropHandle::BottomRight => (2, 0),
            CropHandle::BottomLeft => (3, 1),
        };
        Some(diagonal_resize_cursor(quad[i], quad[j]))
    }

    /// 拖拽裁剪手柄时更新 crop 矩形（屏幕坐标 → 原图像素坐标）。
    pub(crate) fn update_crop_drag(&mut self, screen_pos: egui::Pos2, handle: CropHandle) {
        // 先取一份 crop_state，避免 &mut self.crop_mode 与 &self.session.scene 借用冲突
        let (item_id, mut rect) = match self.crop_mode.as_ref() {
            Some(c) => (c.item_id, c.rect),
            None => return,
        };
        let item = match self.session.scene.get_item(&item_id) {
            Some(i) => i.clone(),
            None => return,
        };
        let (base_w, base_h) = match item.original_pixel_size() {
            Some(s) => s,
            None => return,
        };

        // 屏幕 → 画布 → 原图像素：走 item 变换的逆变换，旋转下同样正确
        // （旧的 AABB 线性映射在旋转下会算出错误的像素位置）。
        let canvas_pos = self.session.viewport.pos2_to_canvas(screen_pos);
        let (raw_px, raw_py) = match item.canvas_to_crop_pixel(canvas_pos) {
            Some(p) => p,
            None => return,
        };
        // 拖到图外时由 clamp_to 兜底，这里只防 NaN/Inf 传入后续运算
        let px = if raw_px.is_finite() { raw_px } else { 0.0 };
        let py = if raw_py.is_finite() { raw_py } else { 0.0 };

        match handle {
            CropHandle::TopLeft => {
                let new_x = px.min(rect.x + rect.width - 1.0);
                let new_y = py.min(rect.y + rect.height - 1.0);
                rect.width = rect.x + rect.width - new_x;
                rect.height = rect.y + rect.height - new_y;
                rect.x = new_x;
                rect.y = new_y;
            }
            CropHandle::TopRight => {
                let new_y = py.min(rect.y + rect.height - 1.0);
                rect.width = (px - rect.x).max(1.0);
                rect.height = rect.y + rect.height - new_y;
                rect.y = new_y;
            }
            CropHandle::BottomLeft => {
                let new_x = px.min(rect.x + rect.width - 1.0);
                rect.width = rect.x + rect.width - new_x;
                rect.x = new_x;
                rect.height = (py - rect.y).max(1.0);
            }
            CropHandle::BottomRight => {
                rect.width = (px - rect.x).max(1.0);
                rect.height = (py - rect.y).max(1.0);
            }
        }
        rect = rect.clamp_to(base_w, base_h);

        if let Some(c) = self.crop_mode.as_mut() {
            c.rect = rect;
        }
    }

    /// 颜色采样：在 Pixmap 上的鼠标位置读取像素 RGB（spec §2.2 颜色采样）
    pub(crate) fn pick_color_at(&mut self, screen_pos: egui::Pos2) {
        let hit = interaction::get_item_at(screen_pos, &self.session.scene, &self.session.viewport);
        let item = match hit {
            Some(it) => it,
            None => {
                self.flash(t(self.lang, T::FlashColorPickerMissed).to_string());
                return;
            }
        };
        let texture_id = match &item.kind {
            ItemKind::Pixmap { texture_id, .. } => *texture_id,
            _ => {
                self.flash(t(self.lang, T::FlashColorPickerImageOnly).to_string());
                return;
            }
        };
        // 鼠标 item 局部坐标（未翻转的 [0, base_w]×[0, base_h] 空间，与渲染 mesh 顶点一致）
        let inv = match item.local_to_canvas().inverse() {
            Some(m) => m,
            None => return,
        };
        let canvas_pos = self.session.viewport.pos2_to_canvas(screen_pos);
        let local = inv.transform_point(canvas_pos);
        let (w, h) = match self.rgba_size_cache.get(&texture_id) {
            Some(s) => *s,
            None => return,
        };
        let rgba = match self.rgba_pixel_cache.get(&texture_id) {
            Some(b) => b,
            None => return,
        };
        if let Some((px, py, [r, g, b, a])) =
            pixmap_sample_pixel(item, local.x, local.y, (w, h), rgba.as_slice())
        {
            self.color_sample = Some(ColorSample {
                r,
                g,
                b,
                a,
                screen_pos,
                px,
                py,
            });
            // E5：采样后自动把 #RRGGBB 写入系统剪贴板，并记录写入后的剪贴板令牌，
            // 供 paste_system_text 识别「刚复制的色值」防紧接 Ctrl+V 粘成色值文本便签。
            let hex = format!("#{r:02X}{g:02X}{b:02X}");
            if let Ok(mut clipboard) = arboard::Clipboard::new() {
                if clipboard.set().text(hex.clone()).is_ok() {
                    self.last_copied_color_hex = crate::clipboard_token::clipboard_change_token()
                        .map(|tok| (hex.clone(), tok));
                    self.flash(fill(t(self.lang, T::FlashColorCopiedHex), &[hex]));
                }
            }
        }
    }

    /// 批量排列选中 item（spec §2.2 批量操作）
    pub(crate) fn arrange_selected(&mut self, mode: ArrangeMode) {
        // 临时把选中项作为整体排
        let spacing = self.arrange_spacing;
        // 复制一个仅包含选中项的子场景，传给 plan_arrange
        let mut sub = Scene::new();
        let selected_items: Vec<Item> = self
            .session
            .scene
            .selection
            .iter()
            .filter_map(|id| self.session.scene.get_item(id).cloned())
            .collect();
        for it in selected_items {
            sub.add_item_preserve_z(it);
        }
        if sub.items.is_empty() {
            return;
        }
        let moves = plan_arrange(&sub, mode, spacing);
        if moves.is_empty() {
            return;
        }
        let cmd = ArrangeItems::new(moves).with_preview_applied(false);
        self.push_cmd(Box::new(cmd));
        let mode_name = match mode {
            ArrangeMode::Linear => T::ArrangeModeLinear,
            ArrangeMode::Grid => T::ArrangeModeGrid,
            ArrangeMode::Optimal => T::ArrangeModeOptimal,
        };
        self.flash(fill(
            t(self.lang, T::FlashArranged),
            &[t(self.lang, mode_name).to_string()],
        ));
    }

    /// 多元素对齐（plan #6）。参考系 = 选区包围盒；命令复用 `ArrangeItems` 入 undo 栈。
    pub(crate) fn align_selected(&mut self, mode: AlignMode) {
        let ids: Vec<ItemId> = self.session.scene.selection.iter().copied().collect();
        if ids.len() < 2 {
            return;
        }
        let moves = plan_align(&self.session.scene, &ids, mode);
        if moves.is_empty() {
            return; // 已经在位：不产生无意义 undo 条目
        }
        self.push_cmd(Box::new(
            ArrangeItems::new(moves).with_preview_applied(false),
        ));
        let name = match mode {
            AlignMode::Left => T::AlignLeft,
            AlignMode::HCenter => T::AlignHCenter,
            AlignMode::Right => T::AlignRight,
            AlignMode::Top => T::AlignTop,
            AlignMode::VCenter => T::AlignVCenter,
            AlignMode::Bottom => T::AlignBottom,
        };
        self.flash(fill(
            t(self.lang, T::FlashAligned),
            &[t(self.lang, name).to_string()],
        ));
    }

    /// 多元素分布（plan #6）。首尾元素不动，中间按 `mode` 均分；要求 ≥3 项。
    pub(crate) fn distribute_selected(&mut self, axis: DistributeAxis, mode: DistributeMode) {
        let ids: Vec<ItemId> = self.session.scene.selection.iter().copied().collect();
        if ids.len() < 3 {
            self.flash(t(self.lang, T::FlashDistributeNeedThree).to_string());
            return;
        }
        let moves = plan_distribute(&self.session.scene, &ids, axis, mode);
        if moves.is_empty() {
            return;
        }
        self.push_cmd(Box::new(
            ArrangeItems::new(moves).with_preview_applied(false),
        ));
        let name = match (axis, mode) {
            (DistributeAxis::Horizontal, DistributeMode::Gap) => T::DistributeHGap,
            (DistributeAxis::Horizontal, DistributeMode::Centers) => T::DistributeHCenters,
            (DistributeAxis::Vertical, DistributeMode::Gap) => T::DistributeVGap,
            (DistributeAxis::Vertical, DistributeMode::Centers) => T::DistributeVCenters,
        };
        self.flash(fill(
            t(self.lang, T::FlashDistributed),
            &[t(self.lang, name).to_string()],
        ));
    }

    /// 归一化选中 Pixmap item 尺寸（spec §2.2 归一化尺寸）
    pub(crate) fn normalize_selected(&mut self, mode: preferz_core::commands::NormalizeMode) {
        let ids: Vec<ItemId> = self
            .session
            .scene
            .selection
            .iter()
            .filter_map(|id| {
                self.session
                    .scene
                    .get_item(id)
                    .and_then(|it| match &it.kind {
                        ItemKind::Pixmap { .. } => Some(*id),
                        _ => None,
                    })
            })
            .collect();
        if ids.len() < 2 {
            self.flash(t(self.lang, T::FlashNormalizeNeedMultiple).to_string());
            return;
        }
        // target = 首个选中 Pixmap 的当前
        let target = ids.first().and_then(|id| {
            self.session
                .scene
                .get_item(id)
                .and_then(|it| match &it.kind {
                    ItemKind::Pixmap { original_size, .. } => {
                        let ow = original_size.0 as f32;
                        let oh = original_size.1 as f32;
                        match mode {
                            preferz_core::commands::NormalizeMode::Width => {
                                Some(it.transform.scale.x * ow)
                            }
                            preferz_core::commands::NormalizeMode::Height => {
                                Some(it.transform.scale.y * oh)
                            }
                            preferz_core::commands::NormalizeMode::Area => {
                                Some(it.transform.scale.x * it.transform.scale.y * ow * oh)
                            }
                        }
                    }
                    _ => None,
                })
        });
        let target = match target {
            Some(t) => t,
            None => return,
        };
        let cmd = NormalizeItems::new(ids, mode, target);
        self.push_cmd(Box::new(cmd));
        let mode_name = match mode {
            preferz_core::commands::NormalizeMode::Width => t(self.lang, T::NormalizeByWidth),
            preferz_core::commands::NormalizeMode::Height => t(self.lang, T::NormalizeByHeight),
            preferz_core::commands::NormalizeMode::Area => t(self.lang, T::NormalizeByArea),
        };
        self.flash(fill(
            t(self.lang, T::FlashNormalized),
            &[mode_name.to_string()],
        ));
    }
}

/// 按 `render.rs` 渲染 mesh 的 UV 映射在 item 局部坐标 `(local_x, local_y)` 处采样原图像素（G5）。
///
/// 与 `Item::local_to_canvas` / `render.rs` 的约定完全一致：
/// - `local` 是 `local_to_canvas().inverse()` 求得的未翻转局部坐标，quad 范围为 `[0, base_w]×[0, base_h]`；
///   flip 由 `local_to_canvas` 交换几何顶点位置实现、UV 不翻转，所以这里用逆变换后的 `local` 即可，不再额外翻转；
/// - crop 只改 UV 子矩形：局部比例 `t = local / base_size` 线性映射进 `[u_min, u_max]×[v_min, v_max]`。
///
/// 返回 `(原图像素列 px, 行 py, [r, g, b, a])`；点在 quad 外或缓存尺寸不符时返回 `None`。
pub(crate) fn pixmap_sample_pixel(
    item: &Item,
    local_x: f32,
    local_y: f32,
    rgba_size: (u32, u32),
    rgba: &[u8],
) -> Option<(u32, u32, [u8; 4])> {
    let ItemKind::Pixmap { crop, .. } = &item.kind else {
        return None;
    };
    let (w, h) = rgba_size;
    if w == 0 || h == 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
        return None;
    }
    let bw = item.base_size().x.max(1.0);
    let bh = item.base_size().y.max(1.0);
    if local_x < 0.0 || local_x > bw || local_y < 0.0 || local_y > bh {
        return None;
    }
    let (u_min, u_max, v_min, v_max) = match crop {
        Some(c) => (
            (c.x / bw).clamp(0.0, 1.0),
            ((c.x + c.width) / bw).clamp(0.0, 1.0),
            (c.y / bh).clamp(0.0, 1.0),
            ((c.y + c.height) / bh).clamp(0.0, 1.0),
        ),
        None => (0.0, 1.0, 0.0, 1.0),
    };
    let u = u_min + (local_x / bw).clamp(0.0, 1.0) * (u_max - u_min);
    let v = v_min + (local_y / bh).clamp(0.0, 1.0) * (v_max - v_min);
    let px = ((u * w as f32).floor() as i64).clamp(0, i64::from(w) - 1) as u32;
    let py = ((v * h as f32).floor() as i64).clamp(0, i64::from(h) - 1) as u32;
    let idx = (usize::try_from(py).ok()? * w as usize + usize::try_from(px).ok()?) * 4;
    Some((
        px,
        py,
        [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]],
    ))
}

/// E5 防自伤判定：系统剪贴板文本是否是取色器「刚刚自动复制」的那条色值 HEX，且自复制后
/// 剪贴板令牌未再变化（外部没复制过别的东西）。
/// 要求 `cur_token` 为 `Some` 且等于记录的令牌；外部复制了同字符串（令牌变化）或令牌不可用时不跳过。
pub(crate) fn should_ignore_just_copied_color_text(
    text: &str,
    last: Option<(&str, crate::clipboard_token::ClipboardToken)>,
    cur_token: Option<crate::clipboard_token::ClipboardToken>,
) -> bool {
    let Some((hex, saved_tok)) = last else {
        return false;
    };
    if cur_token != Some(saved_tok) {
        return false;
    }
    text.trim().eq_ignore_ascii_case(hex)
}

/// 提取单张 Pixmap 在画布上**可见的像素区域**（CB4：crop UV 子区 + flip_h/v 镜像），
/// 供单图复制写系统剪贴板 `set_image` 使用。
///
/// - UV 子区公式与 `render.rs` 的 mesh UV、`pixmap_sample_pixel` 完全一致：
///   `crop` 以原图像素为单位、按 `base_size` 归一后映射到 RGBA 缓存像素坐标（`round` 取整到像素边界）。
/// - `flip_h`/`flip_v` 由 `local_to_canvas` 交换局部顶点实现，因此屏幕上看到的左右/上下
///   与未翻转局部坐标相反；导出位图按屏幕方向排布，故对应行/列做镜像。
/// - **零拷贝快路径**：裁剪区即整图（含无 crop）且无翻转时返回 `Cow::Borrowed`。
/// - 裁剪越界或退化（映射后为空矩形）时回退整图，避免写出 0 尺寸的空白剪贴板。
/// - 不烘焙 `rotation`/`grayscale`/`opacity`：剪贴板写位图而非画布快照；应用内 `Ctrl+V`
///   因 CB1 剪贴板令牌未变仍优先走内部缓冲，完整属性不丢。
pub(crate) fn visible_pixmap_rgba<'a>(
    item: &Item,
    rgba_size: (u32, u32),
    rgba: &'a [u8],
) -> Option<(usize, usize, std::borrow::Cow<'a, [u8]>)> {
    let ItemKind::Pixmap { crop, .. } = &item.kind else {
        return None;
    };
    let (w, h) = rgba_size;
    let (w_us, h_us) = (w as usize, h as usize);
    if w == 0 || h == 0 || rgba.len() < w_us * h_us * 4 {
        return None;
    }
    let (flip_h, flip_v) = (item.transform.flip_h, item.transform.flip_v);
    let (mut x0, mut y0, mut x1, mut y1) = (0u32, 0u32, w, h);
    if let Some(c) = crop {
        let bw = item.base_size().x.max(1.0);
        let bh = item.base_size().y.max(1.0);
        let u_min = (c.x / bw).clamp(0.0, 1.0);
        let u_max = ((c.x + c.width) / bw).clamp(0.0, 1.0);
        let v_min = (c.y / bh).clamp(0.0, 1.0);
        let v_max = ((c.y + c.height) / bh).clamp(0.0, 1.0);
        let cx0 = (u_min * w as f32).round() as i64;
        let cx1 = (u_max * w as f32).round() as i64;
        let cy0 = (v_min * h as f32).round() as i64;
        let cy1 = (v_max * h as f32).round() as i64;
        if cx1 > cx0
            && cy1 > cy0
            && cx0 >= 0
            && cy0 >= 0
            && cx1 <= i64::from(w)
            && cy1 <= i64::from(h)
        {
            x0 = cx0 as u32;
            y0 = cy0 as u32;
            x1 = cx1 as u32;
            y1 = cy1 as u32;
        }
    }
    let (pw, ph) = (x1 - x0, y1 - y0);
    if x0 == 0 && y0 == 0 && pw == w && ph == h && !flip_h && !flip_v {
        return Some((
            w_us,
            h_us,
            std::borrow::Cow::Borrowed(&rgba[..w_us * h_us * 4]),
        ));
    }
    let (pw_us, ph_us) = (pw as usize, ph as usize);
    let mut out = vec![0u8; pw_us * ph_us * 4];
    for oy in 0..ph_us {
        let sy = y0 as usize + if flip_v { ph_us - 1 - oy } else { oy };
        if !flip_h {
            let src = (sy * w_us + x0 as usize) * 4;
            let dst = oy * pw_us * 4;
            out[dst..dst + pw_us * 4].copy_from_slice(&rgba[src..src + pw_us * 4]);
        } else {
            for ox in 0..pw_us {
                let sx = x0 as usize + (pw_us - 1 - ox);
                let src = (sy * w_us + sx) * 4;
                let dst = (oy * pw_us + ox) * 4;
                out[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
            }
        }
    }
    Some((pw_us, ph_us, std::borrow::Cow::Owned(out)))
}

#[cfg(test)]
mod tests {
    use super::{
        pixmap_sample_pixel, should_ignore_just_copied_color_text, visible_pixmap_rgba, Item,
        ItemKind,
    };
    use preferz_core::item::{CropRect, ItemLocalSpace};
    use preferz_core::spaces::CanvasPoint;
    type ItemLocalPoint = euclid::Point2D<f32, ItemLocalSpace>;

    /// 构造 4×4 象限纯色图（左上红、右上绿、左下蓝、右下黄），
    /// 每个象限内部还有编号像素以区分局部位置。
    fn quadrant_rgba() -> (u32, u32, Vec<u8>) {
        let (w, h) = (16u32, 16u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let col = if x < w / 2 && y < h / 2 {
                    [255, 0, 0, 255]
                } else if x >= w / 2 && y < h / 2 {
                    [0, 255, 0, 255]
                } else if x < w / 2 && y >= h / 2 {
                    [0, 0, 255, 255]
                } else {
                    [255, 255, 0, 255]
                };
                let i = ((y * w + x) * 4) as usize;
                buf[i..i + 4].copy_from_slice(&col);
            }
        }
        (w, h, buf)
    }

    fn sample_via_canvas(
        item: &Item,
        local_x: f32,
        local_y: f32,
        rgba_size: (u32, u32),
        rgba: &[u8],
    ) -> Option<(u32, u32, [u8; 4])> {
        let canvas_pt = item
            .local_to_canvas()
            .transform_point(ItemLocalPoint::new(local_x, local_y));
        let back = item
            .local_to_canvas()
            .inverse()?
            .transform_point(CanvasPoint::new(canvas_pt.x, canvas_pt.y));
        pixmap_sample_pixel(item, back.x, back.y, rgba_size, rgba)
    }

    #[test]
    fn cropped_pixmap_samples_crop_uv_subrect_not_full_image() {
        let (w, h, rgba) = quadrant_rgba();
        // 原图 16×16，裁剪左上红象限 [0..8]×[0..8] 内的一小块 [4..8]×[4..8]；
        // transform.scale 同步缩到 crop 比例（crop 宽高 / 原图宽高）
        let mut item = Item::new_pixmap(1, None, (16, 16), 100.0, 50.0, 4.0 / 16.0, 4.0 / 16.0);
        if let ItemKind::Pixmap { crop, .. } = &mut item.kind {
            *crop = Some(CropRect::new(4.0, 4.0, 4.0, 4.0));
        }

        // quad 左上角（local 0,0）对应原图像素 (4,4) 红；右下方向 3/4 处对应原图 (7,7) 红；
        // 右下角 local (16,16) 对应 u_max=(4+4)/16=0.5 → floor(0.5*16)=8（像素 8 已属绿象限，取 0.99 验证红）
        let top_left = sample_via_canvas(&item, 0.0, 0.0, (w, h), &rgba).expect("inside");
        assert_eq!((top_left.0, top_left.1, top_left.2[0]), (4, 4, 255));
        let near_br = sample_via_canvas(&item, 15.8, 15.8, (w, h), &rgba).expect("inside");
        assert_eq!(near_br.2, [255, 0, 0, 255]);
        assert_eq!(
            (near_br.0, near_br.1),
            (7, 7),
            "裁剪右下内部应落在原图 (7,7)，旧实现会错取全图比例"
        );

        // 裁剪到右上绿象限 [8..16]×[0..8]，quad 中心应取到原图绿象限像素而非全图中心边界
        if let ItemKind::Pixmap { crop, .. } = &mut item.kind {
            *crop = Some(CropRect::new(8.0, 0.0, 8.0, 8.0));
        }
        let center = sample_via_canvas(&item, 8.0, 8.0, (w, h), &rgba).expect("center");
        assert_eq!(center.2, [0, 255, 0, 255]);
        assert_eq!((center.0, center.1), (12, 4));

        // quad 外返回 None
        assert!(pixmap_sample_pixel(&item, -0.5, 1.0, (w, h), &rgba).is_none());
        assert!(pixmap_sample_pixel(&item, 1.0, 16.5, (w, h), &rgba).is_none());
    }

    #[test]
    fn cropped_pixmap_sampling_matches_mesh_with_flip_and_rotation() {
        let (w, h, rgba) = quadrant_rgba();
        let mut item = Item::new_pixmap(1, None, (16, 16), 30.0, -20.0, 0.5, 0.5);
        if let ItemKind::Pixmap { crop, .. } = &mut item.kind {
            *crop = Some(CropRect::new(8.0, 8.0, 8.0, 8.0)); // 右下黄象限
        }
        for (fh, fv, rot) in [
            (false, false, 0.0),
            (true, false, 0.0),
            (false, true, 0.0),
            (true, true, 0.4),
            (false, false, 0.7),
        ] {
            item.transform.flip_h = fh;
            item.transform.flip_v = fv;
            item.transform.rotation = rot;
            // 局部未翻转空间：左上靠内 (1,1) 和右下靠内 (15,15) 在 UV 上都在 crop 黄象限内部；
            // 验证几何顶点 canvas_corners() 映射与像素一致：通过 local_to_canvas 正向构造点再逆变换回来
            for (lx, ly) in [(0.8, 0.8), (8.0, 8.0), (15.2, 15.2)] {
                let got = sample_via_canvas(&item, lx, ly, (w, h), &rgba)
                    .unwrap_or_else(|| panic!("inside quad for {lx},{ly}"));
                assert_eq!(got.2, [255, 255, 0, 255], "flip=({fh},{fv}) rot={rot}");
            }
            // flip_h 后，画布局部右侧顶点（local_to_canvas(0,0) 对应 local x=0）采样 u_min（黄），
            // 交换后 quad 左外边界以外的点仍应拒绝（用 bbox 内未翻转 local 验证）
            let canvas_left = item
                .local_to_canvas()
                .transform_point(ItemLocalPoint::new(0.0, 0.0));
            let inv = item.local_to_canvas().inverse().unwrap();
            let p_local = inv.transform_point(canvas_left);
            let sampled = pixmap_sample_pixel(&item, p_local.x, p_local.y, (w, h), &rgba).unwrap();
            assert_eq!(sampled.2, [255, 255, 0, 255]);
        }
    }

    /// 生成 R=x、G=y、B=0、A=255 的坐标编码图，像素来源位置一目了然。
    fn coord_rgba(w: u32, h: u32) -> Vec<u8> {
        let mut v = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                v[i..i + 4].copy_from_slice(&[x as u8, y as u8, 0, 255]);
            }
        }
        v
    }

    fn out_px(out: &[u8], width: usize, ox: usize, oy: usize) -> [u8; 4] {
        let i = (oy * width + ox) * 4;
        [out[i], out[i + 1], out[i + 2], out[i + 3]]
    }

    #[test]
    fn cb4_uncropped_or_full_crop_without_flip_borrows_zero_copy() {
        let rgba = coord_rgba(16, 16);
        let mut item = Item::new_pixmap(1, None, (16, 16), 0.0, 0.0, 1.0, 1.0);
        let (w, h, cow) = visible_pixmap_rgba(&item, (16, 16), &rgba).unwrap();
        assert_eq!((w, h), (16, 16));
        assert!(matches!(cow, std::borrow::Cow::Borrowed(_)));

        if let ItemKind::Pixmap { crop, .. } = &mut item.kind {
            *crop = Some(CropRect::new(0.0, 0.0, 16.0, 16.0));
        }
        let (_, _, cow_full) = visible_pixmap_rgba(&item, (16, 16), &rgba).unwrap();
        assert!(matches!(cow_full, std::borrow::Cow::Borrowed(_)));

        // 越界退化裁剪回退整图而非空位图
        if let ItemKind::Pixmap { crop, .. } = &mut item.kind {
            *crop = Some(CropRect::new(30.0, 30.0, 5.0, 5.0));
        }
        let (w2, h2, cow_fallback) = visible_pixmap_rgba(&item, (16, 16), &rgba).unwrap();
        assert_eq!((w2, h2), (16, 16));
        assert!(matches!(cow_fallback, std::borrow::Cow::Borrowed(_)));
    }

    #[test]
    fn cb4_crop_and_flip_extracts_exact_source_pixels_and_matches_canvas_view() {
        let rgba = coord_rgba(16, 16);
        let mut item = Item::new_pixmap(1, None, (16, 16), 10.0, 20.0, 1.0, 1.0);

        for (flip_h, flip_v) in [(false, false), (true, false), (false, true), (true, true)] {
            item.transform.flip_h = flip_h;
            item.transform.flip_v = flip_v;
            if let ItemKind::Pixmap { crop, .. } = &mut item.kind {
                *crop = Some(CropRect::new(4.0, 2.0, 6.0, 4.0)); // x∈[4,10), y∈[2,6)
            }
            let (ow, oh, bytes) = visible_pixmap_rgba(&item, (16, 16), &rgba).unwrap();
            assert_eq!((ow, oh), (6, 4));
            assert!(matches!(bytes, std::borrow::Cow::Owned(_)));

            let (left_x, right_x) = if flip_h { (9, 4) } else { (4, 9) };
            let (top_y, bot_y) = if flip_v { (5, 2) } else { (2, 5) };
            assert_eq!(out_px(&bytes, ow, 0, 0), [left_x, top_y, 0, 255]);
            assert_eq!(out_px(&bytes, ow, 5, 0), [right_x, top_y, 0, 255]);
            assert_eq!(out_px(&bytes, ow, 0, 3), [left_x, bot_y, 0, 255]);
            assert_eq!(out_px(&bytes, ow, 5, 3), [right_x, bot_y, 0, 255]);

            // 与画布实际渲染交叉验证：屏幕 AABB 上 (ox,oy) 处的画布点经逆变换采样
            // （render.rs 同款 UV 映射），必须等于导出位图对应像素（rotation=0 正立）。
            let corners = item.canvas_corners();
            let (mut min_x, mut min_y, mut max_x, mut max_y) =
                (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for c in corners {
                min_x = min_x.min(c.x);
                min_y = min_y.min(c.y);
                max_x = max_x.max(c.x);
                max_y = max_y.max(c.y);
            }
            let inv = item.local_to_canvas().inverse().unwrap();
            for oy in 0..oh {
                for ox in 0..ow {
                    let cx = min_x + (ox as f32 + 0.5) / ow as f32 * (max_x - min_x);
                    let cy = min_y + (oy as f32 + 0.5) / oh as f32 * (max_y - min_y);
                    let local = inv.transform_point(CanvasPoint::new(cx, cy));
                    let (_, _, expected) =
                        pixmap_sample_pixel(&item, local.x, local.y, (16, 16), &rgba).unwrap();
                    assert_eq!(
                        out_px(&bytes, ow, ox, oy),
                        expected,
                        "屏幕位置 ({ox},{oy}) 与导出像素不一致 (flip_h={flip_h}, flip_v={flip_v})"
                    );
                }
            }
        }
    }

    #[test]
    fn e5_just_copied_color_text_guard_respects_token_and_case() {
        use crate::clipboard_token::ClipboardToken;
        let tok1 = ClipboardToken {
            seq: 100,
            updates: 3,
        };
        let tok2 = ClipboardToken {
            seq: 101,
            updates: 4,
        };
        let last = Some(("#1A2B3C", tok1));

        // 刚复制且令牌未变：忽略大小写与首尾空白都应跳过文本便签
        assert!(should_ignore_just_copied_color_text(
            "#1A2B3C",
            last,
            Some(tok1)
        ));
        assert!(should_ignore_just_copied_color_text(
            "  #1a2b3c\n",
            last,
            Some(tok1)
        ));
        // 不同文本不跳过
        assert!(!should_ignore_just_copied_color_text(
            "#FFFFFF",
            last,
            Some(tok1)
        ));
        assert!(!should_ignore_just_copied_color_text(
            "hello",
            last,
            Some(tok1)
        ));
        // 令牌已变（外部复制过）→ 即使是同样的 hex 也正常粘为文本
        assert!(!should_ignore_just_copied_color_text(
            "#1A2B3C",
            last,
            Some(tok2)
        ));
        // 令牌不可用（None）→ 不启用跳过守卫防误伤
        assert!(!should_ignore_just_copied_color_text("#1A2B3C", last, None));
        assert!(!should_ignore_just_copied_color_text(
            "#1A2B3C",
            None,
            Some(tok1)
        ));
    }

    #[test]
    fn encode_clipboard_payload_packs_cached_image_bytes_with_rgba_png_fallback() {
        use crate::clipboard_items::decode_payload;
        use crate::preferz_app::PReferZApp;
        use preferz_core::item::Item;

        let mut app = PReferZApp::new();
        // 图 1：走原始存储字节快路径
        app.store_image_bytes(1, std::sync::Arc::new(vec![1u8, 2, 3]));
        // 图 2：只有 RGBA 缓存（无原始字节）→ 回退编码 PNG
        app.rgba_pixel_cache
            .insert(2, std::sync::Arc::new([9, 8, 7, 255].repeat(4)));
        app.rgba_size_cache.insert(2, (2, 2));

        let items = vec![
            Item::new_pixmap(1, None, (2, 2), 0.0, 0.0, 1.0, 1.0),
            Item::new_pixmap(2, None, (2, 2), 10.0, 0.0, 1.0, 1.0),
        ];
        let encoded = app.encode_clipboard_payload(&items).expect("payload");
        let decoded = decode_payload(&encoded).expect("decode");
        assert_eq!(decoded.items.len(), 2);
        assert_eq!(decoded.images.len(), 2);
        assert_eq!(decoded.images[0], (1, vec![1u8, 2, 3]));
        let (tid, png) = &decoded.images[1];
        assert_eq!(*tid, 2);
        let img = image::load_from_memory(png).expect("fallback png decodes");
        assert_eq!((img.width(), img.height()), (2, 2));
        assert_eq!(img.to_rgba8().into_vec(), [9, 8, 7, 255].repeat(4));
    }
}
