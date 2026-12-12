//! Prototype sheets for Blood-styled badges and commit charts, rendered with rune-fx. Each sheet
//! shows one direction on GitHub's dark and light backgrounds: the four star tiers large and at
//! README size, and a 28-day commit chart at README size and enlarged. Throwaway: the chosen
//! direction moves into ../main.rs.
//!
//!   awesome-prototypes --out DIR
#![allow(dead_code)]

mod ui;

use rune::render::{Gpu, Offscreen, write_png};
use rune_fx::*;
use std::ops::Range;
use std::path::PathBuf;
use ui::{TextAtlas, UiInst, UiRenderer};



const W: f32 = 640.0;
const H: f32 = 360.0;
const S: f32 = 4.0;
const FMT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

// ------------------------------------------------------------------ scene builder

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Main,
    Mask,
    Src,
}

enum Op {
    Ui(Range<usize>),
    Fx(usize),
    Backdrop,
}

struct B<'a> {
    atlas: &'a mut TextAtlas,
    ui: Vec<UiInst>,
    mask: Vec<UiInst>,
    src: Vec<UiInst>,
    src_rect: Option<Rect>,
    layers: Vec<FxLayer>,
    slots: Vec<FxSlot>,
    ops: Vec<Op>,
    target: Target,
    t: f32,
    reduced: bool,
}

const SRC_PAD: f32 = 4.0;

impl<'a> B<'a> {
    fn new(atlas: &'a mut TextAtlas, t: f32, reduced: bool) -> B<'a> {
        B { atlas, ui: vec![], mask: vec![], src: vec![], src_rect: None, layers: vec![], slots: vec![], ops: vec![], target: Target::Main, t, reduced }
    }
    fn push(&mut self, mut u: UiInst) {
        match self.target {
            Target::Main => {
                u.vp = [W * S, H * S, 0.0, 0.0];
                let i = self.ui.len();
                self.ui.push(u);
                if let Some(Op::Ui(r)) = self.ops.last_mut() {
                    if r.end == i {
                        r.end = i + 1;
                        return;
                    }
                }
                self.ops.push(Op::Ui(i..i + 1));
            }
            Target::Mask => {
                u.vp = [W * S, H * S, 0.0, 0.0];
                self.mask.push(u);
            }
            Target::Src => {
                let r = self.src_rect.unwrap();
                u.rect[0] -= (r.x - SRC_PAD) * S;
                u.rect[1] -= (r.y - SRC_PAD) * S;
                u.vp = [(r.w + 2.0 * SRC_PAD) * S, (r.h + 2.0 * SRC_PAD) * S, 0.0, 0.0];
                self.src.push(u);
            }
        }
    }
    fn rect(&mut self, r: Rect, radius: f32, fill: [f32; 4], fill2: [f32; 4], border: [f32; 4], bw: f32) {
        self.push(UiInst {
            rect: [r.x * S, r.y * S, r.w * S, r.h * S],
            p: [radius * S, bw * S, 0.0, 0.0],
            fill,
            fill2,
            border,
            uv: [0.0; 4],
            vp: [0.0; 4],
        });
    }
    fn shadow(&mut self, r: Rect, radius: f32, sigma: f32, c: [f32; 4]) {
        self.push(UiInst {
            rect: [r.x * S, r.y * S, r.w * S, r.h * S],
            p: [radius * S, 0.0, 2.0, sigma * S],
            fill: c,
            fill2: c,
            border: [0.0; 4],
            uv: [0.0; 4],
            vp: [0.0; 4],
        });
    }
    /// Text with its baseline at y. Returns width in pt.
    fn text(&mut self, x: f32, y: f32, s: &str, size: f32, weight: u8, c: [f32; 4]) -> f32 {
        let r = self.atlas.get(s, size * S, weight);
        self.push(UiInst {
            rect: [x * S - 2.0, y * S - r.ascent, r.w, r.h],
            p: [0.0, 0.0, 1.0, 0.0],
            fill: c,
            fill2: c,
            border: [0.0; 4],
            uv: r.uv,
            vp: [0.0; 4],
        });
        r.w / S
    }
    fn text_w(&mut self, s: &str, size: f32, weight: u8) -> f32 {
        self.atlas.get(s, size * S, weight).w / S - 4.0 / S
    }
    fn text_c(&mut self, cx: f32, cy: f32, s: &str, size: f32, weight: u8, c: [f32; 4]) {
        let w = self.text_w(s, size, weight);
        self.text(cx - w * 0.5, cy + size * 0.36, s, size, weight, c);
    }
    fn fx(&mut self, l: FxLayer) {
        self.fx_with(l, FxSlot::default());
    }
    fn fx_with(&mut self, l: FxLayer, slot: FxSlot) {
        let l = l.at(if l.time == 0.0 { self.t } else { l.time }).reduced(self.reduced);
        self.ops.push(Op::Fx(self.layers.len()));
        self.layers.push(l);
        self.slots.push(slot);
    }
    fn backdrop(&mut self) {
        self.ops.push(Op::Backdrop);
    }
}


// ------------------------------------------------------------------ GPU

struct Ctx {
    device: wgpu::Device,
    queue: wgpu::Queue,
    ui: UiRenderer,
    fx: FxRenderer,
    atlas: TextAtlas,
    scene: wgpu::Texture,
    scene_view: wgpu::TextureView,
    backdrop: wgpu::Texture,
    backdrop_view: wgpu::TextureView,
    out: Offscreen,
    pyramid: MaskPyramid,
    src: Option<(wgpu::Texture, wgpu::TextureView, [u32; 2])>,
    resolve: wgpu::RenderPipeline,
    resolve_bg: wgpu::BindGroup,
    timestamps: bool,
    w: u32,
    h: u32,
}

fn tex(device: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> (wgpu::Texture, wgpu::TextureView) {
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    });
    let v = t.create_view(&Default::default());
    (t, v)
}

fn pass<'e>(enc: &'e mut wgpu::CommandEncoder, view: &'e wgpu::TextureView, clear: Option<wgpu::Color>, ts: Option<wgpu::RenderPassTimestampWrites<'e>>) -> wgpu::RenderPass<'e> {
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear), store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: ts,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

impl Ctx {
    fn new(w: u32, h: u32) -> Ctx {
        let Gpu { adapter, device, queue, .. } = Gpu::headless();
        let timestamps = device.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        eprintln!("adapter: {:?} timestamps={timestamps}", adapter.get_info().name);
        let ui = UiRenderer::new(&device, FMT);
        let fx = FxRenderer::new(&device, FMT, FxOptions { dither: false });
        let u = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
        let (scene, scene_view) = tex(&device, w, h, FMT, u);
        let (backdrop, backdrop_view) = tex(&device, w, h, FMT, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
        let out = Offscreen::with_format(&device, w, h, wgpu::TextureFormat::Rgba8Unorm);
        let pyramid = MaskPyramid::new(&device, w, h);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("resolve"),
            source: wgpu::ShaderSource::Wgsl(include_str!("resolve.wgsl").into()),
        });
        let resolve = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("resolve"),
            layout: None,
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_resolve"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::Rgba8Unorm, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let resolve_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &resolve.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&scene_view) }],
        });
        Ctx {
            device,
            queue,
            ui,
            fx,
            atlas: TextAtlas::new(),
            scene,
            scene_view,
            backdrop,
            backdrop_view,
            out,
            pyramid,
            src: None,
            resolve,
            resolve_bg,
            timestamps,
            w,
            h,
        }
    }

    fn render(&mut self, name: &str, t: f32, reduced: bool) -> Vec<u8> {
        let mut b = B::new(&mut self.atlas, t, reduced);
        scene(name, &mut b);
        let B { ui, mask, src, src_rect, layers, slots, ops, .. } = b;
        let mut all = ui;
        let mask_r = all.len()..all.len() + mask.len();
        all.extend_from_slice(&mask);
        let src_r = all.len()..all.len() + src.len();
        all.extend_from_slice(&src);
        self.ui.prepare(&self.device, &self.queue, &mut self.atlas, &all);
        if let Some(r) = src_rect {
            let sz = [((r.w + 2.0 * SRC_PAD) * S) as u32, ((r.h + 2.0 * SRC_PAD) * S) as u32];
            if self.src.as_ref().is_none_or(|s| s.2 != sz) {
                let (t, v) = tex(&self.device, sz[0], sz[1], FMT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
                self.src = Some((t, v, sz));
            }
        }
        let src_view = self.src.as_ref().map(|s| &s.1);
        let mut sources: Vec<&wgpu::TextureView> = vec![&self.pyramid.view];
        if let Some(v) = src_view {
            sources.push(v);
        }
        let frame = FxFrame { viewport: [self.w, self.h], scale: S, layers: &layers, backdrop: Some(&self.backdrop_view), sources: &sources };
        self.fx.prepare_with_slots(&self.device, &self.queue, &frame, &slots);

        let mut enc = self.device.create_command_encoder(&Default::default());
        if !mask.is_empty() {
            {
                let mut p = pass(&mut enc, &self.pyramid.levels[0], Some(wgpu::Color::TRANSPARENT), None);
                self.ui.draw(&mut p, mask_r.clone());
            }
            self.fx.build_mips(&self.device, &mut enc, &self.pyramid);
        }
        if let Some(s) = &self.src {
            if !src.is_empty() {
                let mut p = pass(&mut enc, &s.1, Some(wgpu::Color::TRANSPARENT), None);
                self.ui.draw(&mut p, src_r.clone());
            }
        }
        {
            let _ = pass(&mut enc, &self.scene_view, Some(wgpu::Color::TRANSPARENT), None);
        }
        for op in &ops {
            match op {
                Op::Ui(r) => {
                    let mut p = pass(&mut enc, &self.scene_view, None, None);
                    self.ui.draw(&mut p, r.clone());
                }
                Op::Fx(i) => {
                    self.fx.blur_backdrop(&self.device, &self.queue, &mut enc, &self.backdrop_view, *i);
                    let mut p = pass(&mut enc, &self.scene_view, None, None);
                    self.fx.draw_layer(&mut p, *i);
                }
                Op::Backdrop => {
                    enc.copy_texture_to_texture(self.scene.as_image_copy(), self.backdrop.as_image_copy(), wgpu::Extent3d { width: self.w, height: self.h, depth_or_array_layers: 1 });
                }
            }
        }
        {
            let mut p = pass(&mut enc, &self.out.view, Some(wgpu::Color::BLACK), None);
            p.set_pipeline(&self.resolve);
            p.set_bind_group(0, &self.resolve_bg, &[]);
            p.draw(0..3, 0..1);
        }
        self.out.copy(&mut enc);
        self.queue.submit([enc.finish()]);
        self.out.read(&self.device)
    }
}

// ------------------------------------------------------------------ prototypes

use ui::col;

const DARK: u32 = 0x0d1117;
const LIGHT: u32 = 0xffffff;
const RED: u32 = 0xdc1f3a;
/// A plausible month: quiet days, a few bursts, one 60-commit day that fills the chart.
const DAYS: [u32; 28] = [0, 0, 1, 3, 0, 0, 7, 12, 4, 0, 0, 2, 19, 30, 8, 0, 0, 1, 5, 44, 60, 22, 3, 0, 0, 9, 14, 6];
const COUNTS: [&str; 4] = ["7", "42", "930", "10.3k"];
const LABELS: [&str; 4] = ["under 10", "10+", "100+", "1k+"];

/// 0..1 on the README's log scale, where 60 commits fill the bar.
fn level(commits: u32) -> f32 {
    if commits == 0 { 0.0 } else { ((commits as f32).ln_1p() / 60f32.ln_1p()).min(1.0) }
}
/// Bar height at README size, pt: a 4 pt stub on quiet days, else 6..32.
fn bar_h(commits: u32) -> f32 {
    if commits == 0 { 4.0 } else { 6.0 + 26.0 * level(commits) }
}
fn mix_hex(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 0xff) as f32, ((b >> s) & 0xff) as f32);
        ((x + (y - x) * t).round() as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}
fn star_shape(x: f32, y: f32, size: f32) -> Shape {
    Shape { rect: Rect::new(x, y, size, size), radius: -0.5 * size / 20.0 }
}
/// Blood's mark: a drop, point up, `h` tall and centred on `cx`.
fn drop_shape(cx: f32, y: f32, h: f32) -> Shape {
    let w = h * 0.69;
    Shape { rect: Rect::new(cx - w * 0.5, y, w, h), radius: -100.0 - h * 0.05 }
}
/// A flat colour in any shape: a halftone whose ink and paper match.
fn flat(c: u32) -> HalftoneParams {
    HalftoneParams { ink: rgb(c), base: rgb(c), contrast: 0.0, ..HalftoneParams::print() }
}

trait Proto {
    fn name(&self) -> &'static str;
    /// A tier badge in the `size` pt box at (x, y).
    fn tier(&self, b: &mut B, x: f32, y: f32, size: f32, tier: usize, dark: bool);
    /// One day's bar standing on `bottom`; `s` scales README size (4 pt wide, 32 pt max).
    fn bar(&self, b: &mut B, x: f32, bottom: f32, s: f32, commits: u32, dark: bool);
    /// Anything behind a whole chart.
    fn chart_back(&self, _b: &mut B, _r: Rect, _dark: bool) {}
}

// 1. Drops: glossy plastic drops in Blood's mark, deepening from dried to arterial red.
struct Drops;
impl Proto for Drops {
    fn name(&self) -> &'static str { "1 · Drops" }
    fn tier(&self, b: &mut B, x: f32, y: f32, size: f32, tier: usize, _dark: bool) {
        let shape = drop_shape(x + size * 0.5, y, size);
        let color = [0x6b3a42, 0x8c1a2c, 0xc8182f, 0xff2b47][tier];
        if tier == 3 {
            b.fx(Fx::glow(GlowParams { style: GlowStyle::Soft, color: rgb(0xff2b47), radius: size * 0.3, intensity: 0.8, ..Default::default() }).on(shape));
        }
        b.fx(Fx::fill(PlasticParams { color: rgb(color), roughness: 0.12, dome: 0.4, bevel: size * 0.16, angle: -0.5 }).on(shape));
    }
    fn bar(&self, b: &mut B, x: f32, bottom: f32, s: f32, commits: u32, _dark: bool) {
        let w = 4.0 * s;
        if commits == 0 {
            let h = 5.5 * s;
            b.fx(Fx::fill(PlasticParams { color: rgb(0x8c1a2c), roughness: 0.12, dome: 0.4, bevel: 1.2 * s, angle: -0.5 }).on(drop_shape(x + w * 0.5, bottom - h, h)));
            return;
        }
        let h = bar_h(commits) * s;
        let color = mix_hex(0x8c1a2c, 0xff2b47, level(commits));
        b.fx(Fx::fill(PlasticParams { color: rgb(color), roughness: 0.12, dome: 0.3, bevel: 3.2 * s, angle: -0.5 }).on(Shape::rounded(x, bottom - h, w, h, w * 0.5)));
    }
}

// 2. Molten: liquid-metal stars in the classic medal metals, bars cast in red chrome.
struct Molten;
impl Proto for Molten {
    fn name(&self) -> &'static str { "2 · Molten" }
    fn tier(&self, b: &mut B, x: f32, y: f32, size: f32, tier: usize, _dark: bool) {
        let base = [LiquidMetalParams::gunmetal(), LiquidMetalParams::rose(), LiquidMetalParams::chrome(), LiquidMetalParams::gold()][tier];
        b.fx(Fx::fill(LiquidMetalParams { bevel: size * 0.22, flow: 0.4, scale: size * 3.0, ..base }.anchor(FillAnchor::Element)).on(star_shape(x, y, size)));
    }
    fn bar(&self, b: &mut B, x: f32, bottom: f32, s: f32, commits: u32, _dark: bool) {
        let (w, h) = (4.0 * s, bar_h(commits) * s);
        // A calm, shallow surface, so the studio's dark floor doesn't streak thin bars black.
        let metal = LiquidMetalParams { tint: rgb(0xff5a6e), light: rgb(0xfff4f5), bevel: 1.6 * s, dome: 0.25, flow: 0.1, contrast: 0.8, iridescence: 0.0, ..LiquidMetalParams::chrome() };
        b.fx(Fx::fill(metal).on(Shape::rounded(x, bottom - h, w, h, w * 0.5)));
    }
}

// 3. Neon: red neon tubes on black glass plates, brighter with every tier and every commit.
struct Neon;
impl Neon {
    fn plate(b: &mut B, r: Rect, radius: f32) {
        b.rect(r, radius, col(0x0b0b0d, 1.0), col(0x141417, 1.0), col(0x2c2c33, 1.0), 0.75);
    }
}
impl Proto for Neon {
    fn name(&self) -> &'static str { "3 · Neon" }
    fn tier(&self, b: &mut B, x: f32, y: f32, size: f32, tier: usize, _dark: bool) {
        Neon::plate(b, Rect::new(x - size * 0.12, y - size * 0.12, size * 1.24, size * 1.24), size * 0.24);
        let inset = size * 0.14;
        let core = [0x8a2030, 0xff6070, 0xffb0ba, 0xffffff][tier];
        let glow = GlowParams {
            style: GlowStyle::Neon,
            color: rgb(RED),
            core: rgb(core),
            radius: size * 0.22,
            intensity: [0.35, 0.65, 1.0, 1.6][tier],
            hot: [0.15, 0.4, 0.7, 1.0][tier],
            ..Default::default()
        };
        b.fx(Fx::glow(glow).on(star_shape(x + inset, y + inset, size - 2.0 * inset)));
    }
    fn chart_back(&self, b: &mut B, r: Rect, _dark: bool) {
        Neon::plate(b, Rect::new(r.x - 6.0, r.y - 6.0, r.w + 12.0, r.h + 12.0), 6.0);
    }
    fn bar(&self, b: &mut B, x: f32, bottom: f32, s: f32, commits: u32, _dark: bool) {
        let (w, h) = (4.0 * s, bar_h(commits) * s);
        let r = Rect::new(x, bottom - h, w, h);
        if commits == 0 {
            b.rect(r, w * 0.5, col(RED, 0.35), col(RED, 0.35), [0.0; 4], 0.0);
            return;
        }
        let k = level(commits);
        b.fx(Fx::glow(GlowParams { style: GlowStyle::Soft, color: rgb(RED), radius: 3.0 * s, intensity: 0.25 + 0.9 * k, ..Default::default() }).on(Shape::rounded(x, bottom - h, w, h, w * 0.5)));
        b.rect(r, w * 0.5, col(mix_hex(0xff4d63, 0xffd0d6, k), 1.0), col(RED, 1.0), [0.0; 4], 0.0);
    }
}

// 4. Vials: glass tubes filled with blood; a tier is how full its vial is, a bar how full its day was.
struct Vials;
impl Vials {
    fn vial(b: &mut B, r: Rect, fill: f32, s: f32) {
        let glass_edge = col(0x8b949e, 0.9);
        b.rect(r, r.w * 0.5, col(0xffffff, 0.08), col(0xffffff, 0.03), glass_edge, (0.5 * s).max(0.5));
        let inset = (0.75 * s).max(0.75);
        let inner = Rect::new(r.x + inset, r.y + inset, r.w - 2.0 * inset, r.h - 2.0 * inset);
        if fill > 0.0 {
            let lh = (inner.h * fill).max(inner.w);
            let liquid = Shape::rounded(inner.x, inner.y + inner.h - lh, inner.w, lh, inner.w * 0.5);
            b.fx(Fx::fill(PlasticParams { color: rgb(0xb3122c), roughness: 0.1, dome: 0.3, bevel: inner.w * 0.6, angle: -0.5 }).on(liquid));
        }
        // The glass's highlight, over the blood.
        b.rect(Rect::new(r.x + r.w * 0.22, r.y + r.h * 0.1, (r.w * 0.14).max(0.5), r.h * 0.55), r.w, col(0xffffff, 0.45), col(0xffffff, 0.0), [0.0; 4], 0.0);
    }
}
impl Proto for Vials {
    fn name(&self) -> &'static str { "4 · Vials" }
    fn tier(&self, b: &mut B, x: f32, y: f32, size: f32, tier: usize, _dark: bool) {
        let w = size * 0.36;
        let cx = x + size * 0.5;
        let s = size / 20.0;
        b.rect(Rect::new(cx - w * 0.5 - 0.5 * s, y, w + s, size * 0.12), 0.8 * s, col(0x30363d, 1.0), col(0x1f242b, 1.0), [0.0; 4], 0.0);
        Vials::vial(b, Rect::new(cx - w * 0.5, y + size * 0.08, w, size * 0.92), [0.25, 0.5, 0.75, 1.0][tier], s);
    }
    fn bar(&self, b: &mut B, x: f32, bottom: f32, s: f32, commits: u32, _dark: bool) {
        let fill = if commits == 0 { 0.0 } else { bar_h(commits) / 32.0 };
        Vials::vial(b, Rect::new(x, bottom - 32.0 * s, 4.0 * s, 32.0 * s), fill, s);
    }
}

// 5. Print: blood-lang.org's brutalist poster look. Halftone stickers with hard shadows; the
//    screen fills in tier by tier until the top tier is solid red.
struct Print;
impl Proto for Print {
    fn name(&self) -> &'static str { "5 · Print" }
    fn tier(&self, b: &mut B, x: f32, y: f32, size: f32, tier: usize, dark: bool) {
        // A die-cut sticker: an ink keyline round the paper, so it holds its edge on white too.
        let k = size * 0.05;
        let paper = 0xf4efe6;
        b.fx(Fx::fill(flat(0x111111)).on(star_shape(x - k, y - k, size + 2.0 * k)));
        b.fx(Fx::fill(flat(paper)).on(star_shape(x, y, size)));
        let inset = size * 0.1;
        let screen = HalftoneParams {
            input: FillInput::Linear,
            ink: rgb(RED),
            base: rgb(paper),
            cell: size * 0.13,
            contrast: 0.0,
            bias: [0.6, 0.2, -0.25, -1.0][tier],
            ..HalftoneParams::print()
        };
        b.fx(Fx::fill(screen).on(star_shape(x + inset, y + inset, size - 2.0 * inset)));
    }
    fn bar(&self, b: &mut B, x: f32, bottom: f32, s: f32, commits: u32, dark: bool) {
        let (w, h) = (4.0 * s, if commits == 0 { 3.0 * s } else { bar_h(commits) * s });
        let shadow = if dark { 0x000000 } else { 0x111111 };
        b.fx(Fx::fill(flat(shadow)).on(Shape::rounded(x + 0.8 * s, bottom - h + 0.8 * s, w, h, 0.4 * s)));
        if commits == 0 {
            b.fx(Fx::fill(flat(0x5a0d18)).on(Shape::rounded(x, bottom - h, w, h, 0.4 * s)));
            return;
        }
        let screen = HalftoneParams {
            input: FillInput::Linear,
            ink: rgb(RED),
            base: rgb(0x5a0d18),
            cell: 2.0 * s,
            ramp_angle: -std::f32::consts::FRAC_PI_2,
            contrast: 1.4,
            bias: -0.3,
            ..HalftoneParams::print()
        };
        b.fx(Fx::fill(screen).on(Shape::rounded(x, bottom - h, w, h, 0.4 * s)));
    }
}

fn protos() -> Vec<Box<dyn Proto>> {
    vec![Box::new(Drops), Box::new(Molten), Box::new(Neon), Box::new(Vials), Box::new(Print)]
}

thread_local! {
    static CURRENT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn chart(p: &dyn Proto, b: &mut B, x: f32, bottom: f32, s: f32, dark: bool) {
    p.chart_back(b, Rect::new(x, bottom - 32.0 * s, (27.0 * 6.0 + 4.0) * s, 32.0 * s), dark);
    for (day, &commits) in DAYS.iter().enumerate() {
        p.bar(b, x + day as f32 * 6.0 * s, bottom, s, commits, dark);
    }
}

fn scene(_name: &str, b: &mut B) {
    let all = protos();
    let p = all[CURRENT.with(|c| c.get())].as_ref();
    for (panel, dark) in [(0.0, true), (320.0, false)] {
        let bg = if dark { DARK } else { LIGHT };
        let (ink, muted) = if dark { (0xe6edf3, 0x7d8590) } else { (0x1f2328, 0x59636e) };
        b.rect(Rect::new(panel, 0.0, 320.0, H), 0.0, col(bg, 1.0), col(bg, 1.0), [0.0; 4], 0.0);
        b.text(panel + 16.0, 24.0, p.name(), 12.0, 2, col(ink, 1.0));
        let theme = if dark { "dark" } else { "light" };
        let tw = b.text_w(theme, 9.0, 0);
        b.text(panel + 304.0 - tw, 24.0, theme, 9.0, 0, col(muted, 1.0));
        for tier in 0..4 {
            let x = panel + 28.0 + tier as f32 * 76.0;
            p.tier(b, x, 40.0, 40.0, tier, dark);
            b.text_c(x + 20.0, 96.0, LABELS[tier], 9.0, 0, col(muted, 1.0));
            p.tier(b, x, 112.0, 20.0, tier, dark);
            b.text(x + 26.0, 127.0, COUNTS[tier], 11.0, 2, col(ink, 1.0));
        }
        b.text(panel + 16.0, 150.0, "README size", 9.0, 0, col(muted, 1.0));
        chart(p, b, panel + 24.0, 196.0, 1.0, dark);
        b.text(panel + 16.0, 226.0, "enlarged", 9.0, 0, col(muted, 1.0));
        chart(p, b, panel + 15.0, 336.0, 1.75, dark);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.iter().position(|a| a == "--out").and_then(|i| args.get(i + 1)).map_or_else(|| PathBuf::from("build/prototypes"), PathBuf::from);
    std::fs::create_dir_all(&out).unwrap();
    let mut ctx = Ctx::new((W * S) as u32, (H * S) as u32);
    for (i, p) in protos().iter().enumerate() {
        CURRENT.with(|c| c.set(i));
        let px = ctx.render("prototype", 0.0, false);
        let name = p.name().split(" · ").nth(1).unwrap_or("prototype").to_lowercase();
        let path = out.join(format!("{}-{name}.png", i + 1));
        write_png(&path, ctx.w, ctx.h, &px).unwrap();
        eprintln!("wrote {}", path.display());
    }
}
