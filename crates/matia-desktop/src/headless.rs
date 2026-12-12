// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **无头 UI 光栅化器**：把 egui 的一帧（`FullOutput`）画成 RGBA8。
//!
//! # 为什么需要它
//!
//! 验收里有一条是「我没法看窗口，所以要让它在无头环境也能自检」。窗口截图需要
//! 一个真实的图形上下文（macOS 上还要 WindowServer 会话），CI/SSH 里未必有；
//! 一旦起不来，`--smoke-test` 就会挂在一个跟产品无关的地方。
//!
//! 所以这里做的是**同一帧的 CPU 版**：`app.rs::MatiaApp::ui` 是唯一 UI 代码，
//! 窗口与无头两个入口都调它，区别只在最后一步——
//!
//! ```text
//! 窗口：  eframe → glow (GPU)  → 屏幕
//! 无头：  egui::Context::run → tessellate → 本文件（三角形填充）→ PNG
//! ```
//!
//! 于是 PNG 里看到的版式、文字、状态栏就是窗口里的那一份，不是另画的示意图。
//!
//! # 实现边界（诚实清单）
//!
//! - 只实现 `Primitive::Mesh`；`Primitive::Callback`（自定义 GPU 回调）直接跳过
//!   —— 本壳一个都没用；
//! - 纹理采样用**最近邻**：egui 给文字/图片生成的 UV 都是 1:1 的，双线性在这里只会
//!   把字抹糊（真窗口里 GPU 也是这样关掉线性过滤的）；
//! - 混合按 epaint 的约定做**预乘 alpha 的 over**：`dst = src + dst × (1 − src.a)`，
//!   与 glow 后端的 shader 逐字等价；
//! - 不做多视口（`ViewportId` 只有一个），不做 scissor 之外的裁剪。

use std::collections::HashMap;

use eframe::egui;

use crate::pngout::Rgba;

/// 一张纹理（预乘 sRGBA8）。
struct Tex {
    width: usize,
    height: usize,
    px: Vec<[u8; 4]>,
}

impl Tex {
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        if self.width == 0 || self.height == 0 {
            return [1.0, 1.0, 1.0, 1.0];
        }
        let x = (u * self.width as f32).floor();
        let y = (v * self.height as f32).floor();
        let xi = x.clamp(0.0, (self.width - 1) as f32) as usize;
        let yi = y.clamp(0.0, (self.height - 1) as f32) as usize;
        let t = self
            .px
            .get(yi * self.width + xi)
            .copied()
            .unwrap_or([0, 0, 0, 0]);
        [
            t[0] as f32 / 255.0,
            t[1] as f32 / 255.0,
            t[2] as f32 / 255.0,
            t[3] as f32 / 255.0,
        ]
    }
}

/// 无头帧光栅化器：跨帧累积纹理（字形图集是**增量**更新的）。
#[derive(Default)]
pub(crate) struct FramePainter {
    textures: HashMap<egui::TextureId, Tex>,
    /// 已画的帧数（诊断用）
    frames: u64,
}

impl FramePainter {
    /// 新实例。
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// 纹理表里有多少张（诊断用：至少应有字形图集 + 画布两张）。
    pub(crate) fn texture_count(&self) -> usize {
        self.textures.len()
    }

    /// 已画帧数。
    pub(crate) fn frames(&self) -> u64 {
        self.frames
    }

    /// 把一帧画成 RGBA8（白底）。
    ///
    /// `out` 会被消费（`shapes` 被取走做三角化）；纹理增量在此之前**先**落到纹理表，
    /// 顺序与 epaint 文档要求一致（apply before painting, free after）。
    pub(crate) fn paint(
        &mut self,
        ctx: &egui::Context,
        out: &mut egui::FullOutput,
        width: u32,
        height: u32,
    ) -> Rgba {
        for (id, delta) in &out.textures_delta.set {
            self.apply_delta(*id, delta);
        }
        let shapes = std::mem::take(&mut out.shapes);
        let primitives = ctx.tessellate(shapes, out.pixels_per_point);
        self.frames = self.frames.saturating_add(1);

        let w = width as usize;
        let h = height as usize;
        let ppp = out.pixels_per_point;
        // 画布初值 = 纸白（本壳用浅色主题，未绘制区域就是白）
        let mut canvas = vec![1.0f32; w.saturating_mul(h) * 4];

        for cp in &primitives {
            if let egui::epaint::Primitive::Mesh(mesh) = &cp.primitive {
                self.draw_mesh(&mut canvas, w, h, cp.clip_rect, mesh, ppp);
            }
            // Primitive::Callback：本壳不用自定义 GPU 回调，跳过（见模块文档）
        }

        let mut data = Vec::with_capacity(w.saturating_mul(h) * 4);
        for px in canvas.chunks_exact(4) {
            // 预乘 → 直通（白底，alpha 恒 255）
            let r = (px[0] * 255.0).clamp(0.0, 255.0).round() as u8;
            let g = (px[1] * 255.0).clamp(0.0, 255.0).round() as u8;
            let b = (px[2] * 255.0).clamp(0.0, 255.0).round() as u8;
            data.extend_from_slice(&[r, g, b, 255]);
        }
        Rgba {
            width,
            height,
            data,
        }
    }

    /// 应用一条纹理增量（`pos = Some` 是局部更新：字形图集会不断长高）。
    fn apply_delta(&mut self, id: egui::TextureId, delta: &egui::epaint::ImageDelta) {
        let egui::ImageData::Color(img) = &delta.image;
        let [iw, ih] = img.size;
        let src: Vec<[u8; 4]> = img.pixels.iter().map(|c| c.to_array()).collect();
        match delta.pos {
            None => {
                self.textures.insert(
                    id,
                    Tex {
                        width: iw,
                        height: ih,
                        px: src,
                    },
                );
            }
            Some([ox, oy]) => {
                let Some(tex) = self.textures.get_mut(&id) else {
                    // 局部更新但没底图：当成整图处理（缺底图时这样最不坏）
                    self.textures.insert(
                        id,
                        Tex {
                            width: iw,
                            height: ih,
                            px: src,
                        },
                    );
                    return;
                };
                for row in 0..ih {
                    for col in 0..iw {
                        let (dx, dy) = (ox + col, oy + row);
                        if dx >= tex.width || dy >= tex.height {
                            continue;
                        }
                        if let (Some(px), Some(&s)) =
                            (tex.px.get_mut(dy * tex.width + dx), src.get(row * iw + col))
                        {
                            *px = s;
                        }
                    }
                }
            }
        }
    }

    /// 画一个 mesh（三角形填充 + 预乘 over 混合）。
    fn draw_mesh(
        &self,
        canvas: &mut [f32],
        w: usize,
        h: usize,
        clip: egui::Rect,
        mesh: &egui::Mesh,
        ppp: f32,
    ) {
        let tex = self.textures.get(&mesh.texture_id);
        let clip_x0 = ((clip.min.x * ppp).floor().max(0.0) as usize).min(w);
        let clip_y0 = ((clip.min.y * ppp).floor().max(0.0) as usize).min(h);
        let clip_x1 = ((clip.max.x * ppp).ceil().max(0.0) as usize).min(w);
        let clip_y1 = ((clip.max.y * ppp).ceil().max(0.0) as usize).min(h);
        if clip_x1 <= clip_x0 || clip_y1 <= clip_y0 {
            return;
        }

        for tri in mesh.indices.chunks_exact(3) {
            let (Some(v0), Some(v1), Some(v2)) = (
                mesh.vertices.get(tri[0] as usize),
                mesh.vertices.get(tri[1] as usize),
                mesh.vertices.get(tri[2] as usize),
            ) else {
                continue;
            };
            let p0 = (v0.pos.x * ppp, v0.pos.y * ppp);
            let p1 = (v1.pos.x * ppp, v1.pos.y * ppp);
            let p2 = (v2.pos.x * ppp, v2.pos.y * ppp);
            let det = (p1.1 - p2.1) * (p0.0 - p2.0) + (p2.0 - p1.0) * (p0.1 - p2.1);
            if !det.is_finite() || det.abs() < 1e-9 {
                continue; // 退化三角形
            }
            let min_x = p0.0.min(p1.0).min(p2.0).floor();
            let max_x = p0.0.max(p1.0).max(p2.0).ceil();
            let min_y = p0.1.min(p1.1).min(p2.1).floor();
            let max_y = p0.1.max(p1.1).max(p2.1).ceil();
            if !(min_x.is_finite() && max_x.is_finite() && min_y.is_finite() && max_y.is_finite()) {
                continue;
            }
            let x0 = (min_x.max(0.0) as usize).max(clip_x0);
            let y0 = (min_y.max(0.0) as usize).max(clip_y0);
            let x1 = ((max_x as i64 + 1).clamp(0, w as i64) as usize).min(clip_x1);
            let y1 = ((max_y as i64 + 1).clamp(0, h as i64) as usize).min(clip_y1);
            let c0 = v0.color.to_array();
            let c1 = v1.color.to_array();
            let c2 = v2.color.to_array();
            for py in y0..y1 {
                let sy = py as f32 + 0.5;
                for px in x0..x1 {
                    let sx = px as f32 + 0.5;
                    let b0 = ((p1.1 - p2.1) * (sx - p2.0) + (p2.0 - p1.0) * (sy - p2.1)) / det;
                    let b1 = ((p2.1 - p0.1) * (sx - p2.0) + (p0.0 - p2.0) * (sy - p2.1)) / det;
                    let b2 = 1.0 - b0 - b1;
                    if b0 < -1e-4 || b1 < -1e-4 || b2 < -1e-4 {
                        continue;
                    }
                    let u = b0 * v0.uv.x + b1 * v1.uv.x + b2 * v2.uv.x;
                    let v = b0 * v0.uv.y + b1 * v1.uv.y + b2 * v2.uv.y;
                    let texel = match tex {
                        Some(t) => t.sample(u, v),
                        // 未知纹理：按白点处理（egui 的 WHITE_UV 就是图集里那个白像素）
                        None => [1.0, 1.0, 1.0, 1.0],
                    };
                    let mut src = [0.0f32; 4];
                    for ch in 0..4 {
                        let ca =
                            (b0 * c0[ch] as f32 + b1 * c1[ch] as f32 + b2 * c2[ch] as f32) / 255.0;
                        src[ch] = ca * texel[ch];
                    }
                    let idx = (py * w + px) * 4;
                    let Some(dst) = canvas.get_mut(idx..idx + 4) else {
                        continue;
                    };
                    let inv = 1.0 - src[3];
                    for ch in 0..4 {
                        dst[ch] = src[ch] + dst[ch] * inv;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_frame_painter_draws_a_solid_quad() {
        // 一个满屏纯红四边形：画出来必须是红的（这条钉住三角形填充 + 混合方向）
        let mut painter = FramePainter::new();
        // 直接灌一张 1×1 白纹理（模拟图集里的白点）
        painter.textures.insert(
            egui::TextureId::Managed(0),
            Tex {
                width: 1,
                height: 1,
                px: vec![[255, 255, 255, 255]],
            },
        );
        let mut mesh = egui::Mesh::default();
        let red = egui::Color32::from_rgba_premultiplied(255, 0, 0, 255);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: egui::pos2(0.0, 0.0),
            uv: egui::pos2(0.0, 0.0),
            color: red,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: egui::pos2(4.0, 0.0),
            uv: egui::pos2(0.0, 0.0),
            color: red,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: egui::pos2(0.0, 2.0),
            uv: egui::pos2(0.0, 0.0),
            color: red,
        });
        mesh.indices.extend_from_slice(&[0, 1, 2]);
        let mut canvas = vec![1.0f32; 4 * 2 * 4];
        painter.draw_mesh(
            &mut canvas,
            4,
            2,
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(4.0, 2.0)),
            &mesh,
            1.0,
        );
        // 左上角像素必须是红（预乘 over 白底）
        let p = &canvas[0..4];
        assert!((p[0] - 1.0).abs() < 0.01, "红通道应为满：{p:?}");
        assert!(p[1] < 0.01 && p[2] < 0.01, "绿蓝应为 0：{p:?}");
        // 三角形是 (0,0)-(4,0)-(0,2)，斜边 y = 2 − x/2。
        // 像素中心 (0.5, 1.5)：0.5 处斜边到 y=1.75 → 在形内
        let inside = &canvas[4 * 4..4 * 4 + 4];
        assert!((inside[0] - 1.0).abs() < 0.01, "形内像素应为红：{inside:?}");
        // 像素中心 (3.5, 1.5)：3.5 处斜边只到 y=0.25 → 在形外，必须还是白
        let outside = &canvas[7 * 4..7 * 4 + 4]; // 像素 (3,1)
        assert!(
            outside[1] > 0.99 && outside[2] > 0.99,
            "斜边之外的像素必须保持白底（填充没越界）：{outside:?}"
        );
    }

    #[test]
    fn test_frame_painter_partial_texture_update_lands_in_place() {
        // 字形图集是增量长高的：局部更新必须按 pos 落点写回，而不是整图替换
        let mut painter = FramePainter::new();
        painter.textures.insert(
            egui::TextureId::Managed(1),
            Tex {
                width: 2,
                height: 2,
                px: vec![[0, 0, 0, 255]; 4],
            },
        );
        let img = egui::ColorImage::new(
            [1, 1],
            vec![egui::Color32::from_rgba_premultiplied(9, 9, 9, 255)],
        );
        let delta = egui::epaint::ImageDelta {
            image: egui::ImageData::Color(std::sync::Arc::new(img)),
            options: egui::TextureOptions::NEAREST,
            pos: Some([1, 1]),
        };
        painter.apply_delta(egui::TextureId::Managed(1), &delta);
        let tex = painter.textures.get(&egui::TextureId::Managed(1));
        assert!(tex.is_some(), "局部更新不得把纹理删掉");
        let Some(tex) = tex else { return };
        assert_eq!(tex.width, 2, "局部更新不得改变纹理尺寸");
        assert_eq!(
            tex.px.get(3).copied(),
            Some([9, 9, 9, 255]),
            "更新必须落在 (1,1)"
        );
        assert_eq!(
            tex.px.first().copied(),
            Some([0, 0, 0, 255]),
            "(0,0) 必须保持原值"
        );
    }
}
