//! G3 大图显示纹理 LOD：预览纹理（≤2048）常显，放大到预览分辨率不够用时按屏幕像素
//! 在后台线程重采样生成高清纹理替换显示；缩小回低倍率自动切回预览纹理。
//!
//! 设计要点：
//! - `texture_cache` 里始终放基础预览纹理句柄不动（保证 offscreen 导出以 `texture_cache`
//!   句柄 id 作 key 的索引完全一致）；高清句柄单独放在 `self.lod.hires` 里，渲染处
//!   非灰度 Pixmap 优先查 `display_texture_for_pixmap`（高清优先、回退预览）。
//! - 重采样输入直接取 `rgba_pixel_cache` 的 `Arc<Vec<u8>>`（克隆 Arc 零拷贝进后台线程，
//!   后台内再展开像素），不重复解码文件字节，且与预览纹理像素来源完全一致。
//! - ~150ms 防抖（连续缩放时不发任务）+ 最多 `MAX_HIRES_IN_FLIGHT` 个并发后台任务 +
//!   每帧最多替换 `MAX_HIRES_UPLOADS_PER_TICK` 张纹理 + 总显存字节预算 LRU 淘汰。
//! - 灰度图仍走 `grayscale_texture_cache`（G4 预览尺寸灰度），不参与高清替换。

use super::{preview_dims, PReferZApp};
use preferz_core::ItemKind;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub(crate) const MAX_HIRES_TEXTURE_DIM: u32 = 4096;
pub(crate) const HIRES_UPGRADE_RATIO: f32 = 1.25;
pub(crate) const HIRES_REVERT_RATIO: f32 = 1.15;
pub(crate) const HIRES_DEBOUNCE: Duration = Duration::from_millis(150);
const MAX_HIRES_IN_FLIGHT: usize = 2;
const MAX_HIRES_UPLOADS_PER_TICK: usize = 1;
/// 高清纹理显存预算（RGBA 字节，默认 ~384MB，超出按最久未用淘汰回预览纹理）。
pub(crate) const MAX_HIRES_BUDGET_BYTES: usize = 384 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LodDecision {
    NeedUpgrade(u32, u32),
    RevertToPreview,
    Keep,
}

/// 由屏幕物理像素尺寸（已乘 zoom 与 device_pixel_ratio）与 crop UV 跨度计算理想原图纹理尺寸。
/// 最长边封顶 `min(orig_long, max_tex_dim)`，保持原图宽高比。
pub(crate) fn desired_hires_dims(
    orig_w: u32,
    orig_h: u32,
    screen_w_px: f32,
    screen_h_px: f32,
    u_span: f32,
    v_span: f32,
    max_tex_dim: u32,
) -> (u32, u32) {
    if orig_w == 0 || orig_h == 0 {
        return (1, 1);
    }
    let u = u_span.clamp(0.01, 1.0);
    let v = v_span.clamp(0.01, 1.0);
    // quad 在屏幕上显示的是 crop 子区；要 1:1 采样则全图纹理宽需满足 want_w * u >= screen_w_px
    let need_w = (screen_w_px.max(1.0) / u) as f64;
    let need_h = (screen_h_px.max(1.0) / v) as f64;
    let cap_w = orig_w.min(max_tex_dim) as f64;
    let cap_h = orig_h.min(max_tex_dim) as f64;
    let scale = (need_w / orig_w as f64)
        .max(need_h / orig_h as f64)
        .min(cap_w / orig_w as f64)
        .min(cap_h / orig_h as f64)
        .min(1.0);
    let tw = ((orig_w as f64 * scale).round() as u32).clamp(1, orig_w.min(max_tex_dim));
    let th = ((orig_h as f64 * scale).round() as u32).clamp(1, orig_h.min(max_tex_dim));
    (tw, th)
}

/// 带迟滞的 LOD 决策：当前分辨率相对需求不足 `1.25×` 时升级；当前已是高清且需求回落到
/// 预览分辨率 `1.15×` 以内时切回预览；其余保持现状（防抖与来回缩放不抖动）。
pub(crate) fn lod_decision(
    cur_w: u32,
    cur_h: u32,
    prev_w: u32,
    prev_h: u32,
    want_w: u32,
    want_h: u32,
) -> LodDecision {
    let cur_long = cur_w.max(cur_h) as f32;
    let prev_long = prev_w.max(prev_h) as f32;
    let want_long = want_w.max(want_h) as f32;
    if cur_long > prev_long * 1.01 && want_long < prev_long * HIRES_REVERT_RATIO {
        return LodDecision::RevertToPreview;
    }
    if want_long > cur_long * HIRES_UPGRADE_RATIO {
        return LodDecision::NeedUpgrade(want_w, want_h);
    }
    LodDecision::Keep
}

pub(crate) fn hires_entry_bytes(w: u32, h: u32) -> usize {
    (w as usize) * (h as usize) * 4
}

struct InFlightHires {
    rx: mpsc::Receiver<(u32, u32, Vec<u8>)>,
}

struct HiresEntry {
    w: u32,
    h: u32,
    handle: egui::TextureHandle,
    last_used_frame: u64,
}

#[derive(Default)]
pub(crate) struct DisplayLodState {
    hires: HashMap<u64, HiresEntry>,
    in_flight: HashMap<u64, InFlightHires>,
    last_wanted: HashMap<u64, (u32, u32)>,
    debounce_since: Option<Instant>,
    frame: u64,
}

impl DisplayLodState {
    fn clear(&mut self) {
        self.hires.clear();
        self.in_flight.clear();
        self.last_wanted.clear();
        self.debounce_since = None;
    }

    fn remove(&mut self, tex_id: u64) {
        self.hires.remove(&tex_id);
        self.last_wanted.remove(&tex_id);
    }
}

impl PReferZApp {
    /// 非灰度 Pixmap 显示纹理：有已上传的高清纹理用高清，否则用 2048 预览纹理。
    pub(crate) fn display_texture_for_pixmap(&self, tex_id: u64) -> Option<&egui::TextureHandle> {
        self.lod
            .hires
            .get(&tex_id)
            .map(|e| &e.handle)
            .or_else(|| self.texture_cache.get(&tex_id))
    }

    pub(crate) fn clear_lod_textures(&mut self) {
        self.lod.clear();
    }

    pub(crate) fn remove_lod_texture(&mut self, tex_id: u64) {
        self.lod.remove(tex_id);
    }

    /// 每帧在 `update()` 中调用一次：轮询后台结果上传（每帧限 1 张）、回退低倍率高清图、
    /// 按显存预算淘汰，并在缩放静止 150ms 后为放大项派发后台重采样任务。
    pub(crate) fn tick_display_texture_lod(&mut self, ctx: &egui::Context) {
        self.lod.frame += 1;
        let frame = self.lod.frame;
        let ppp = ctx.pixels_per_point().max(0.1);
        let zoom = self.session.viewport.zoom;
        let vp_screen = self.session.viewport.screen_rect;

        // 1) 收集当前可见、非灰度 Pixmap 的需求目标
        let mut wanted_upgrade: HashMap<u64, (u32, u32)> = HashMap::new();
        let mut seen_tids: HashSet<u64> = HashSet::new();

        for item in &self.session.scene.items {
            let ItemKind::Pixmap {
                texture_id,
                crop,
                grayscale,
                ..
            } = &item.kind
            else {
                continue;
            };
            if *grayscale {
                continue;
            }
            let tid = *texture_id;
            let Some(&(orig_w, orig_h)) = self.rgba_size_cache.get(&tid) else {
                continue;
            };
            if orig_w == 0 || orig_h == 0 {
                continue;
            }
            let prev_dims = preview_dims(orig_w, orig_h, super::MAX_DISPLAY_TEXTURE_DIM);
            if !seen_tids.insert(tid) {
                continue;
            }
            let bbox = item.bounding_rect();
            let srect = self.session.viewport.canvas_to_screen_rect(bbox);
            if !srect.intersects(&vp_screen) {
                continue;
            }
            let bw = item.base_size().x.max(1.0);
            let bh = item.base_size().y.max(1.0);
            let (u_span, v_span) = match crop {
                Some(c) => (c.width.max(1.0) / bw, c.height.max(1.0) / bh),
                None => (1.0, 1.0),
            };
            let screen_w_px = srect.width().abs() * zoom * ppp;
            let screen_h_px = srect.height().abs() * zoom * ppp;
            let want = desired_hires_dims(
                orig_w,
                orig_h,
                screen_w_px,
                screen_h_px,
                u_span,
                v_span,
                MAX_HIRES_TEXTURE_DIM,
            );
            let cur = self
                .lod
                .hires
                .get(&tid)
                .map(|e| (e.w, e.h))
                .unwrap_or(prev_dims);
            match lod_decision(cur.0, cur.1, prev_dims.0, prev_dims.1, want.0, want.1) {
                LodDecision::NeedUpgrade(w, h) => {
                    wanted_upgrade.insert(tid, (w, h));
                }
                LodDecision::RevertToPreview => {
                    self.lod.hires.remove(&tid);
                    ctx.request_repaint();
                }
                LodDecision::Keep => {}
            }
        }

        // 标记本帧仍可见的 hi-res 最近使用帧（预算淘汰优先踢不可见项）
        for tid in &seen_tids {
            if let Some(e) = self.lod.hires.get_mut(tid) {
                e.last_used_frame = frame;
            }
        }

        // 显存预算淘汰：按 last_used_frame 升序（最久未用在前）删到预算内为止
        let mut total_bytes: usize = self
            .lod
            .hires
            .values()
            .map(|e| hires_entry_bytes(e.w, e.h))
            .sum();
        if total_bytes > MAX_HIRES_BUDGET_BYTES {
            let mut order: Vec<(u64, bool, u64)> = self
                .lod
                .hires
                .iter()
                .map(|(tid, e)| (*tid, seen_tids.contains(tid), e.last_used_frame))
                .collect();
            order.sort_by_key(|(tid, visible, last)| (!visible, *last, *tid));
            for (tid, _, _) in order {
                if total_bytes <= MAX_HIRES_BUDGET_BYTES {
                    break;
                }
                if let Some(e) = self.lod.hires.remove(&tid) {
                    total_bytes = total_bytes.saturating_sub(hires_entry_bytes(e.w, e.h));
                    ctx.request_repaint();
                }
            }
        }

        // 2) 轮询后台重采样结果：每帧最多上传 MAX_HIRES_UPLOADS_PER_TICK 张（配额满不取消息留到下帧），
        //    过期/不再需要的结果直接丢弃
        let mut done_ids: Vec<u64> = Vec::new();
        let mut uploaded_this_tick = 0usize;
        for (tid, job) in &self.lod.in_flight {
            if uploaded_this_tick >= MAX_HIRES_UPLOADS_PER_TICK {
                break;
            }
            match job.rx.try_recv() {
                Ok((w, h, rgba)) => {
                    done_ids.push(*tid);
                    // 尺寸仍符合当前需求（或需求回落到迟滞带但仍缺高清图）时才接收；
                    // 切文档/清纹理后 texture_cache 不存在对应预览句柄则直接丢弃，防串档。
                    let matches_target = wanted_upgrade
                        .get(tid)
                        .is_none_or(|&(ww, wh)| (ww, wh) == (w, h));
                    if matches_target
                        && self.texture_cache.contains_key(tid)
                        && !self.lod.hires.contains_key(tid)
                    {
                        uploaded_this_tick += 1;
                        let ci = egui::ColorImage::from_rgba_unmultiplied(
                            [w as usize, h as usize],
                            &rgba,
                        );
                        let handle = ctx.load_texture(
                            format!("img_hires_{}_{}", tid, frame),
                            ci,
                            Default::default(),
                        );
                        self.lod.hires.insert(
                            *tid,
                            HiresEntry {
                                w,
                                h,
                                handle,
                                last_used_frame: frame,
                            },
                        );
                        ctx.request_repaint();
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    done_ids.push(*tid);
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        for tid in done_ids {
            self.lod.in_flight.remove(&tid);
        }

        // 3) 150ms 防抖：需求集合发生变化时重置计时，静止后再派发后台任务
        if self.lod.last_wanted != wanted_upgrade {
            self.lod.last_wanted = wanted_upgrade.clone();
            self.lod.debounce_since = Some(Instant::now());
            return;
        }
        if wanted_upgrade.is_empty() || self.lod.in_flight.len() >= MAX_HIRES_IN_FLIGHT {
            return;
        }
        let settled = self
            .lod
            .debounce_since
            .is_some_and(|t| t.elapsed() >= HIRES_DEBOUNCE);
        if !settled {
            ctx.request_repaint();
            return;
        }

        for (tid, &(tw, th)) in &wanted_upgrade {
            if self.lod.in_flight.len() >= MAX_HIRES_IN_FLIGHT {
                break;
            }
            if self.lod.in_flight.contains_key(tid) || self.lod.hires.contains_key(tid) {
                continue;
            }
            let Some(rgba_arc) = self.rgba_pixel_cache.get(tid).cloned() else {
                continue;
            };
            let Some(&(w, h)) = self.rgba_size_cache.get(tid) else {
                continue;
            };
            if (w as usize) * (h as usize) * 4 != rgba_arc.len() || (w == tw && h == th) {
                continue;
            }
            let (tx, rx) = mpsc::channel();
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                let result = (|| {
                    let img = image::RgbaImage::from_raw(w, h, (*rgba_arc).clone())?;
                    let out = image::imageops::resize(
                        &img,
                        tw,
                        th,
                        image::imageops::FilterType::Triangle,
                    );
                    Some((tw, th, out.into_raw()))
                })();
                if let Some((ow, oh, raw)) = result {
                    let _ = tx.send((ow, oh, raw));
                }
                ctx2.request_repaint();
            });
            self.lod.in_flight.insert(*tid, InFlightHires { rx });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{desired_hires_dims, hires_entry_bytes, lod_decision, LodDecision};

    #[test]
    fn desired_hires_dims_respects_crop_span_and_caps() {
        // 4000×4000 原图，屏幕需求折算超原图但不超过原图尺寸（不放大超原图，保持 4000）
        let (w, h) = desired_hires_dims(4000, 4000, 3000.0, 1500.0, 0.5, 0.25, 4096);
        assert_eq!((w, h), (4000, 4000));
        // 8000×6000 大图，屏幕需求折算 > 4096 → 封顶 4096 且保持 4:3 宽高比
        let (wc, hc) = desired_hires_dims(8000, 6000, 6000.0, 4500.0, 0.5, 0.5, 4096);
        assert_eq!((wc, hc), (4096, 3072));
        // 屏幕需要 1500px，u_span=0.5 → 全图需 3000px
        let (w2, h2) = desired_hires_dims(6000, 3000, 1500.0, 375.0, 0.5, 0.5, 4096);
        assert_eq!((w2, h2), (3000, 1500));
        // 原图小于需求时不放大超过原图尺寸
        let (w3, h3) = desired_hires_dims(2000, 1000, 5000.0, 2500.0, 1.0, 1.0, 4096);
        assert_eq!((w3, h3), (2000, 1000));
    }

    #[test]
    fn lod_decision_hysteresis_avoids_thrash() {
        // 当前是 2048 预览，需求 2200 (< 2048*1.25=2560) → 保持预览
        assert_eq!(
            lod_decision(2048, 1024, 2048, 1024, 2200, 1100),
            LodDecision::Keep
        );
        // 需求 2600 (> 2560) → 升级
        assert_eq!(
            lod_decision(2048, 1024, 2048, 1024, 2600, 1300),
            LodDecision::NeedUpgrade(2600, 1300)
        );
        // 当前已升到 3000，需求回落到 2300（> 2048*1.15=2355? 2300 < 2355）→ 切回预览
        assert_eq!(
            lod_decision(3000, 1500, 2048, 1024, 2300, 1150),
            LodDecision::RevertToPreview
        );
        // 当前 3000，需求 2500（仍在预览 1.15×~1.25× 迟滞带内）→ 保持高清不抖
        assert_eq!(
            lod_decision(3000, 1500, 2048, 1024, 2500, 1250),
            LodDecision::Keep
        );
        assert_eq!(hires_entry_bytes(4096, 2048), 4096 * 2048 * 4);
    }
}
