use std::borrow::Cow;
use std::sync::Arc;

use iced::mouse;
use iced::wgpu;
use iced::widget::shader::{self, Pipeline, Primitive, Program, Viewport};
use iced::{Color, Element, Length, Rectangle};

use crate::app::message::Message;

/// Decoded RGBA8 wallpaper / GIF frame ready for zero-copy upload into the GPU Dual Kawase pipeline.
#[derive(Debug)]
pub struct BackgroundPixels {
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Visual mode for the GPU backdrop shader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackdropShaderMode {
    /// Smooth drifting ambient gradients derived from the active cover art's dominant color.
    CoverColors,
    /// User-supplied wallpaper image / GIF frame processed through GPU Dual Kawase blur.
    Image,
}

const KAWASE_WGSL: &str = r#"
struct PassUniform {
    // xy = texel size of source texture (1/w, 1/h), z = kawase offset, w = unused
    texel_offset: vec4<f32>,
};

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;
@group(0) @binding(2) var<uniform> pass_u: PassUniform;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    var uvs = array<vec2<f32>, 3>(
        vec2<f32>(0.0, 1.0),
        vec2<f32>(2.0, 1.0),
        vec2<f32>(0.0, -1.0),
    );
    var out: VsOut;
    out.pos = vec4<f32>(positions[idx], 0.0, 1.0);
    out.uv = uvs[idx];
    return out;
}

@fragment
fn fs_downsample(in: VsOut) -> @location(0) vec4<f32> {
    let hp = pass_u.texel_offset.xy * pass_u.texel_offset.z;
    var sum = textureSample(src_tex, src_sampler, in.uv) * 4.0;
    sum = sum + textureSample(src_tex, src_sampler, in.uv - hp);
    sum = sum + textureSample(src_tex, src_sampler, in.uv + hp);
    sum = sum + textureSample(src_tex, src_sampler, in.uv + vec2<f32>(hp.x, -hp.y));
    sum = sum + textureSample(src_tex, src_sampler, in.uv - vec2<f32>(hp.x, -hp.y));
    return sum / 8.0;
}

@fragment
fn fs_upsample(in: VsOut) -> @location(0) vec4<f32> {
    let hp = pass_u.texel_offset.xy * pass_u.texel_offset.z;
    var sum = textureSample(src_tex, src_sampler, in.uv + vec2<f32>(-hp.x * 2.0, 0.0));
    sum = sum + textureSample(src_tex, src_sampler, in.uv + vec2<f32>(-hp.x, hp.y)) * 2.0;
    sum = sum + textureSample(src_tex, src_sampler, in.uv + vec2<f32>(0.0, hp.y * 2.0));
    sum = sum + textureSample(src_tex, src_sampler, in.uv + vec2<f32>(hp.x, hp.y)) * 2.0;
    sum = sum + textureSample(src_tex, src_sampler, in.uv + vec2<f32>(hp.x * 2.0, 0.0));
    sum = sum + textureSample(src_tex, src_sampler, in.uv + vec2<f32>(hp.x, -hp.y)) * 2.0;
    sum = sum + textureSample(src_tex, src_sampler, in.uv + vec2<f32>(0.0, -hp.y * 2.0));
    sum = sum + textureSample(src_tex, src_sampler, in.uv + vec2<f32>(-hp.x, -hp.y)) * 2.0;
    return sum / 12.0;
}
"#;

const COMPOSITE_WGSL: &str = r#"
struct CompositeUniform {
    // x = viewport w, y = viewport h, z = image w, w = image h
    dims: vec4<f32>,
    // rgb = theme base background, a = dimming amount (0..0.95)
    base_dim: vec4<f32>,
    // rgb = cover accent color, a = mode (0.0 = CoverColors, 1.0 = Image)
    accent_mode: vec4<f32>,
    // x = anim time, y = is_light (0/1), z = glass_active (0/1), w = normalized blur (0..1)
    extra: vec4<f32>,
};

@group(0) @binding(0) var blurred_tex: texture_2d<f32>;
@group(0) @binding(1) var blurred_sampler: sampler;
@group(0) @binding(2) var<uniform> u: CompositeUniform;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    var uvs = array<vec2<f32>, 3>(
        vec2<f32>(0.0, 1.0),
        vec2<f32>(2.0, 1.0),
        vec2<f32>(0.0, -1.0),
    );
    var out: VsOut;
    out.pos = vec4<f32>(positions[idx], 0.0, 1.0);
    out.uv = uvs[idx];
    return out;
}

@fragment
fn fs_composite(in: VsOut) -> @location(0) vec4<f32> {
    let vp = max(u.dims.xy, vec2<f32>(1.0, 1.0));
    let img = max(u.dims.zw, vec2<f32>(1.0, 1.0));
    let base_rgb = u.base_dim.rgb;
    let dim_amt = clamp(u.base_dim.a, 0.0, 0.96);
    let accent = u.accent_mode.rgb;
    let use_image = u.accent_mode.a > 0.5;
    let t = u.extra.x * 0.16;
    let is_light = u.extra.y > 0.5;
    let glass_on = u.extra.z > 0.5;
    let blur_n = clamp(u.extra.w, 0.0, 1.0);

    var col = base_rgb;

    if (use_image) {
        // Aspect-preserving cover-fit UV mapping so wallpapers never stretch.
        let vp_aspect = vp.x / vp.y;
        let img_aspect = img.x / img.y;
        var uv = in.uv;
        if (vp_aspect > img_aspect) {
            let scale = img_aspect / vp_aspect;
            uv.y = (uv.y - 0.5) * scale + 0.5;
        } else {
            let scale = vp_aspect / img_aspect;
            uv.x = (uv.x - 0.5) * scale + 0.5;
        }
        let sampled = textureSample(blurred_tex, blurred_sampler, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0))).rgb;
        let scrim = select(vec3<f32>(0.03, 0.03, 0.04), vec3<f32>(0.96, 0.96, 0.97), is_light);
        col = mix(sampled, scrim, dim_amt);
    } else {
        // Smooth drifting cover-color ambient mesh gradients whose focus & spread respond directly
        // to `blur_n` (0 = crisp luminous orbs, 1 = ultra-soft diffused frosted glass mist).
        let p1 = vec2<f32>(0.24 + sin(t * 0.9) * 0.14, 0.22 + cos(t * 0.7) * 0.12);
        let p2 = vec2<f32>(0.78 + cos(t * 0.8) * 0.14, 0.72 + sin(t * 1.0) * 0.14);
        let p3 = vec2<f32>(0.55 + sin(t * 0.6 + 2.0) * 0.16, 0.35 + cos(t * 0.9 + 1.0) * 0.14);

        let sharpness = mix(11.0, 1.5, blur_n);
        let w1 = exp(-dot(in.uv - p1, in.uv - p1) * sharpness);
        let w2 = exp(-dot(in.uv - p2, in.uv - p2) * (sharpness * 0.92));
        let w3 = exp(-dot(in.uv - p3, in.uv - p3) * (sharpness * 1.25));

        let accent_warm = clamp(accent * vec3<f32>(1.14, 0.95, 0.88), vec3<f32>(0.0), vec3<f32>(1.0));
        let accent_cool = clamp(accent.bgr * 0.72 + accent * 0.28, vec3<f32>(0.0), vec3<f32>(1.0));

        let base_strength = select(0.46, 0.28, is_light) * select(1.0, 1.22, glass_on);
        let strength = base_strength * (1.0 - dim_amt * 0.58);
        col = mix(base_rgb, accent, clamp(w1 * strength, 0.0, 0.72));
        col = mix(col, accent_cool, clamp(w2 * strength * 0.88, 0.0, 0.62));
        col = mix(col, accent_warm, clamp(w3 * strength * 0.55, 0.0, 0.48));
    }

    return vec4<f32>(col, 1.0);
}
"#;

/// Renders the GPU Dual-Kawase blurred wallpaper or drifting cover-color backdrop behind the app shell.
#[allow(clippy::too_many_arguments)]
pub fn backdrop<'a>(
    mode: BackdropShaderMode,
    pixels: Option<Arc<BackgroundPixels>>,
    blur_px: f32,
    dim_amount: f32,
    base_bg: Color,
    accent: Color,
    anim_time: f32,
    is_light: bool,
    glass_enabled: bool,
) -> Element<'a, Message> {
    shader::Shader::new(GlassBackdropProgram {
        mode,
        pixels,
        blur_px: blur_px.clamp(0.0, 36.0),
        dim_amount: dim_amount.clamp(0.0, 0.95),
        base_bg,
        accent,
        anim_time,
        is_light,
        glass_enabled,
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

struct GlassBackdropProgram {
    mode: BackdropShaderMode,
    pixels: Option<Arc<BackgroundPixels>>,
    blur_px: f32,
    dim_amount: f32,
    base_bg: Color,
    accent: Color,
    anim_time: f32,
    is_light: bool,
    glass_enabled: bool,
}

impl Program<Message> for GlassBackdropProgram {
    type State = ();
    type Primitive = GlassBackdropPrimitive;

    fn draw(
        &self,
        _state: &Self::State,
        _cursor: mouse::Cursor,
        _bounds: Rectangle,
    ) -> Self::Primitive {
        GlassBackdropPrimitive {
            mode: self.mode,
            pixels: self.pixels.clone(),
            blur_px: self.blur_px,
            dim_amount: self.dim_amount,
            base_bg: [self.base_bg.r, self.base_bg.g, self.base_bg.b],
            accent: [self.accent.r, self.accent.g, self.accent.b],
            anim_time: self.anim_time,
            is_light: self.is_light,
            glass_enabled: self.glass_enabled,
        }
    }
}

#[derive(Debug)]
pub struct GlassBackdropPrimitive {
    mode: BackdropShaderMode,
    pixels: Option<Arc<BackgroundPixels>>,
    blur_px: f32,
    dim_amount: f32,
    base_bg: [f32; 3],
    accent: [f32; 3],
    anim_time: f32,
    is_light: bool,
    glass_enabled: bool,
}

struct OffscreenTarget {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
}

impl OffscreenTarget {
    fn new(device: &wgpu::Device, label: &str, width: u32, height: u32, copy_dst: bool) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        let mut usage =
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT;
        if copy_dst {
            usage |= wgpu::TextureUsages::COPY_DST;
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            _texture: texture,
            view,
            width: w,
            height: h,
        }
    }
}

pub struct GlassBackdropPipeline {
    downsample_pipeline: wgpu::RenderPipeline,
    upsample_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    composite_uniform: wgpu::Buffer,
    composite_bind_group: wgpu::BindGroup,
    fallback_tex: OffscreenTarget,
    src_tex: Option<OffscreenTarget>,
    mip1: Option<OffscreenTarget>,
    mip2: Option<OffscreenTarget>,
    mip3: Option<OffscreenTarget>,
    up2: Option<OffscreenTarget>,
    up1: Option<OffscreenTarget>,
    cached_generation: u64,
    cached_blur_bucket: u32,
    cached_img_dims: [f32; 2],
    has_blurred_image: bool,
    composite_bound_blurred: Option<bool>,
}

impl GlassBackdropPipeline {
    fn rebuild_composite_bind_group(&mut self, device: &wgpu::Device, use_blurred: bool) {
        let view = if use_blurred {
            self.up1
                .as_ref()
                .map(|t| &t.view)
                .or_else(|| self.src_tex.as_ref().map(|t| &t.view))
                .unwrap_or(&self.fallback_tex.view)
        } else {
            self.src_tex
                .as_ref()
                .map(|t| &t.view)
                .unwrap_or(&self.fallback_tex.view)
        };
        self.composite_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sona_glass_composite_bg"),
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.composite_uniform.as_entire_binding(),
                },
            ],
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn run_kawase_pass(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        src_view: &wgpu::TextureView,
        src_w: u32,
        src_h: u32,
        dst_view: &wgpu::TextureView,
        offset: f32,
    ) {
        let pass_data: [f32; 4] = [
            1.0 / src_w.max(1) as f32,
            1.0 / src_h.max(1) as f32,
            offset,
            0.0,
        ];
        let mut bytes = [0u8; 16];
        for (i, v) in pass_data.iter().enumerate() {
            bytes[i * 4..(i + 1) * 4].copy_from_slice(&v.to_ne_bytes());
        }
        let pass_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sona_kawase_pass_u"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: true,
        });
        {
            let mut slice = pass_buf.slice(..).get_mapped_range_mut();
            slice.copy_from_slice(&bytes);
        }
        pass_buf.unmap();

        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sona_kawase_pass_bg"),
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(src_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: pass_buf.as_entire_binding(),
                },
            ],
        });

        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("sona_kawase_rp"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: dst_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        rp.set_pipeline(pipeline);
        rp.set_bind_group(0, &bg, &[]);
        rp.draw(0..3, 0..1);
    }

    /// Recomputes Dual Kawase offscreen blur passes strictly when wallpaper pixels or blur strength changed.
    fn upload_and_blur(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pixels: &BackgroundPixels,
        blur_px: f32,
    ) {
        let w = pixels.width.max(1);
        let h = pixels.height.max(1);
        if pixels.rgba.len() != (w as usize) * (h as usize) * 4 {
            return;
        }

        let need_realloc = self
            .src_tex
            .as_ref()
            .is_none_or(|t| t.width != w || t.height != h);
        if need_realloc {
            self.src_tex = Some(OffscreenTarget::new(device, "sona_bg_src", w, h, true));
            self.mip1 = Some(OffscreenTarget::new(
                device,
                "sona_bg_mip1",
                (w / 2).max(1),
                (h / 2).max(1),
                false,
            ));
            self.mip2 = Some(OffscreenTarget::new(
                device,
                "sona_bg_mip2",
                (w / 4).max(1),
                (h / 4).max(1),
                false,
            ));
            self.mip3 = Some(OffscreenTarget::new(
                device,
                "sona_bg_mip3",
                (w / 8).max(1),
                (h / 8).max(1),
                false,
            ));
            self.up2 = Some(OffscreenTarget::new(
                device,
                "sona_bg_up2",
                (w / 4).max(1),
                (h / 4).max(1),
                false,
            ));
            self.up1 = Some(OffscreenTarget::new(
                device,
                "sona_bg_up1",
                (w / 2).max(1),
                (h / 2).max(1),
                false,
            ));
        }

        if let Some(src) = &self.src_tex {
            queue.write_texture(
                src._texture.as_image_copy(),
                &pixels.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
        }

        self.cached_img_dims = [w as f32, h as f32];
        self.has_blurred_image = true;

        if blur_px <= 0.5 {
            if need_realloc || self.composite_bound_blurred != Some(false) {
                self.rebuild_composite_bind_group(device, false);
                self.composite_bound_blurred = Some(false);
            }
            return;
        }

        let offset = (0.65 + blur_px * 0.14).clamp(0.65, 4.5);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("sona_dual_kawase_encoder"),
        });

        if let (Some(src), Some(m1), Some(m2), Some(m3), Some(u2), Some(u1)) = (
            self.src_tex.as_ref(),
            self.mip1.as_ref(),
            self.mip2.as_ref(),
            self.mip3.as_ref(),
            self.up2.as_ref(),
            self.up1.as_ref(),
        ) {
            // Downsample cascade: src -> 1/2 -> 1/4 (-> 1/8 for strong blur)
            self.run_kawase_pass(
                device,
                &mut encoder,
                &self.downsample_pipeline,
                &src.view,
                src.width,
                src.height,
                &m1.view,
                offset,
            );
            self.run_kawase_pass(
                device,
                &mut encoder,
                &self.downsample_pipeline,
                &m1.view,
                m1.width,
                m1.height,
                &m2.view,
                offset,
            );
            if blur_px > 9.0 {
                self.run_kawase_pass(
                    device,
                    &mut encoder,
                    &self.downsample_pipeline,
                    &m2.view,
                    m2.width,
                    m2.height,
                    &m3.view,
                    offset,
                );
                self.run_kawase_pass(
                    device,
                    &mut encoder,
                    &self.upsample_pipeline,
                    &m3.view,
                    m3.width,
                    m3.height,
                    &u2.view,
                    offset,
                );
                self.run_kawase_pass(
                    device,
                    &mut encoder,
                    &self.upsample_pipeline,
                    &u2.view,
                    u2.width,
                    u2.height,
                    &u1.view,
                    offset,
                );
            } else {
                self.run_kawase_pass(
                    device,
                    &mut encoder,
                    &self.upsample_pipeline,
                    &m2.view,
                    m2.width,
                    m2.height,
                    &u1.view,
                    offset,
                );
            }
        }

        queue.submit([encoder.finish()]);
        if need_realloc || self.composite_bound_blurred != Some(true) {
            self.rebuild_composite_bind_group(device, true);
            self.composite_bound_blurred = Some(true);
        }
    }
}

impl Pipeline for GlassBackdropPipeline {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let kawase_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sona_kawase_shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(KAWASE_WGSL)),
        });
        let comp_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sona_glass_composite_shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(COMPOSITE_WGSL)),
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sona_glass_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let pl_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sona_glass_pl_layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });

        let make_pass =
            |label: &str, module: &wgpu::ShaderModule, fs: &str, fmt: wgpu::TextureFormat| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&pl_layout),
                    vertex: wgpu::VertexState {
                        module,
                        entry_point: Some("vs_main"),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        buffers: &[],
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module,
                        entry_point: Some(fs),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: fmt,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview: None,
                    cache: None,
                })
            };

        let downsample_pipeline = make_pass(
            "sona_kawase_down",
            &kawase_mod,
            "fs_downsample",
            wgpu::TextureFormat::Rgba8Unorm,
        );
        let upsample_pipeline = make_pass(
            "sona_kawase_up",
            &kawase_mod,
            "fs_upsample",
            wgpu::TextureFormat::Rgba8Unorm,
        );
        let composite_pipeline = make_pass("sona_glass_comp", &comp_mod, "fs_composite", format);

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sona_glass_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let composite_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sona_glass_composite_u"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let fallback_tex = OffscreenTarget::new(device, "sona_glass_fallback", 1, 1, true);
        queue.write_texture(
            fallback_tex._texture.as_image_copy(),
            &[11u8, 11, 12, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );

        let composite_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sona_glass_composite_init_bg"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&fallback_tex.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: composite_uniform.as_entire_binding(),
                },
            ],
        });

        Self {
            downsample_pipeline,
            upsample_pipeline,
            composite_pipeline,
            bgl,
            sampler,
            composite_uniform,
            composite_bind_group,
            fallback_tex,
            src_tex: None,
            mip1: None,
            mip2: None,
            mip3: None,
            up2: None,
            up1: None,
            cached_generation: 0,
            cached_blur_bucket: u32::MAX,
            cached_img_dims: [1.0, 1.0],
            has_blurred_image: false,
            composite_bound_blurred: None,
        }
    }
}

impl Primitive for GlassBackdropPrimitive {
    type Pipeline = GlassBackdropPipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
        let blur_bucket = (self.blur_px * 2.0).round() as u32;
        if let Some(pixels) = &self.pixels
            && (pixels.generation != pipeline.cached_generation
                || blur_bucket != pipeline.cached_blur_bucket)
        {
            pipeline.upload_and_blur(device, queue, pixels, self.blur_px);
            pipeline.cached_generation = pixels.generation;
            pipeline.cached_blur_bucket = blur_bucket;
        }

        let use_image = self.mode == BackdropShaderMode::Image && pipeline.has_blurred_image;
        let data: [f32; 16] = [
            bounds.width.max(1.0),
            bounds.height.max(1.0),
            pipeline.cached_img_dims[0],
            pipeline.cached_img_dims[1],
            self.base_bg[0],
            self.base_bg[1],
            self.base_bg[2],
            self.dim_amount,
            self.accent[0],
            self.accent[1],
            self.accent[2],
            if use_image { 1.0 } else { 0.0 },
            self.anim_time,
            if self.is_light { 1.0 } else { 0.0 },
            if self.glass_enabled { 1.0 } else { 0.0 },
            (self.blur_px / 32.0).clamp(0.0, 1.0),
        ];
        let mut bytes = [0u8; 64];
        for (i, v) in data.iter().enumerate() {
            bytes[i * 4..(i + 1) * 4].copy_from_slice(&v.to_ne_bytes());
        }
        queue.write_buffer(&pipeline.composite_uniform, 0, &bytes);
    }

    fn draw(&self, pipeline: &Self::Pipeline, render_pass: &mut wgpu::RenderPass<'_>) -> bool {
        render_pass.set_pipeline(&pipeline.composite_pipeline);
        render_pass.set_bind_group(0, &pipeline.composite_bind_group, &[]);
        render_pass.draw(0..3, 0..1);
        true
    }
}

/// Decodes a local image file off-thread into bounded RGBA8 [`BackgroundPixels`] (max 1920×1080).
pub fn decode_background_image_file(
    path: &std::path::Path,
    generation: u64,
) -> Option<Arc<BackgroundPixels>> {
    let bytes = std::fs::read(path).ok()?;
    decode_background_image_bytes(&bytes, generation)
}

/// Decodes raw image bytes off-thread into bounded RGBA8 [`BackgroundPixels`] (max 1920×1080).
pub fn decode_background_image_bytes(
    bytes: &[u8],
    generation: u64,
) -> Option<Arc<BackgroundPixels>> {
    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    let resized = if w > 1920 || h > 1080 {
        img.resize(1920, 1080, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let (rw, rh) = rgba.dimensions();
    Some(Arc::new(BackgroundPixels {
        generation,
        width: rw,
        height: rh,
        rgba: rgba.into_raw(),
    }))
}
