use std::borrow::Cow;
use std::sync::Arc;

use iced::mouse;
use iced::wgpu;
use iced::widget::shader::{self, Pipeline, Primitive, Program, Viewport};
use iced::{Color, Element, Event, Length, Rectangle};

use crate::app::message::Message;
use crate::storage::config::{EffectQuality, ParticleMode};
use crate::ui::shaders::glass::BackgroundPixels;

const PARTICLES_WGSL: &str = r#"
struct Uniforms {
    // x = logical width, y = logical height, z = time (s), w = mode (1=Rain, 2=Snow, 3=Dust)
    params: vec4<f32>,
    // x = cursor_nx (-1..1), y = cursor_ny (-1..1), z = density (0..1), w = particle_count
    motion: vec4<f32>,
    // rgb = tint color, a = base opacity
    tint: vec4<f32>,
    // x = use_custom_tex (0 or 1), y = parallax_enabled (0 or 1), z = scale_factor, w = unused
    flags: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var p_tex: texture_2d<f32>;
@group(0) @binding(2) var p_smp: sampler;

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

fn hash1(n: f32) -> f32 {
    return fract(sin(n * 127.1 + 311.7) * 43758.5453123);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let size = max(u.params.xy, vec2<f32>(1.0, 1.0));
    let time = u.params.z;
    let mode = u.params.w;
    let count = i32(clamp(u.motion.w, 1.0, 72.0));
    let px = in.uv * size;

    let parallax = select(vec2<f32>(0.0, 0.0), u.motion.xy * 26.0, u.flags.y > 0.5);
    let custom_tex = u.flags.x > 0.5;

    var accum_rgb = vec3<f32>(0.0, 0.0, 0.0);
    var accum_a = 0.0;

    for (var i: i32 = 0; i < 72; i = i + 1) {
        if (i >= count) {
            break;
        }
        let fi = f32(i);
        let r0 = hash1(fi * 1.13 + 0.7);
        let r1 = hash1(fi * 2.41 + 5.3);
        let r2 = hash1(fi * 3.89 + 11.9);
        let depth = mix(0.35, 1.0, r2);

        var cx = 0.0;
        var cy = 0.0;
        var half_sz = 4.0;

        if (mode < 1.5) {
            // Rain: slanted high-speed streaks
            let speed = mix(340.0, 620.0, depth);
            let fall = fract(r1 + (time * speed) / (size.y + 80.0));
            cy = fall * (size.y + 80.0) - 40.0;
            cx = fract(r0 + fall * 0.14 + (parallax.x * depth) / size.x) * size.x;
            half_sz = mix(10.0, 18.0, depth);
        } else if (mode < 2.5) {
            // Snow: soft drifting flakes with gentle sinusoidal sway
            let speed = mix(36.0, 82.0, depth);
            let fall = fract(r1 + (time * speed) / (size.y + 60.0));
            cy = fall * (size.y + 60.0) - 30.0;
            let sway = sin(time * (0.8 + r0 * 1.4) + fi) * (18.0 * depth);
            cx = fract(r0 + (sway + parallax.x * depth) / size.x) * size.x;
            half_sz = mix(3.0, 8.0, depth);
        } else {
            // Dust: slow luminous floating motes
            let drift_y = sin(time * (0.28 + r1 * 0.35) + fi * 1.7) * 28.0;
            let drift_x = cos(time * (0.22 + r0 * 0.30) + fi * 2.3) * 34.0;
            cx = fract(r0 + (drift_x + parallax.x * depth) / size.x) * size.x;
            cy = fract(r1 + (drift_y + parallax.y * depth - time * 8.0 * depth) / size.y) * size.y;
            half_sz = mix(2.2, 6.0, depth);
        }

        if (custom_tex) {
            let spr_half = mix(10.0, 22.0, depth);
            let d = px - vec2<f32>(cx, cy);
            if (abs(d.x) <= spr_half && abs(d.y) <= spr_half) {
                let suv = (d / (spr_half * 2.0)) + vec2<f32>(0.5, 0.5);
                let sample_c = textureSampleLevel(p_tex, p_smp, suv, 0.0);
                let a = sample_c.a * u.tint.a * mix(0.45, 0.92, depth);
                accum_rgb = accum_rgb + sample_c.rgb * a;
                accum_a = min(1.0, accum_a + a);
            }
        } else if (mode < 1.5) {
            // Crisp tilted rain streak
            let d = px - vec2<f32>(cx, cy);
            // Rotate slightly (~8 degrees)
            let rx = d.x * 0.99 - d.y * 0.14;
            let ry = d.x * 0.14 + d.y * 0.99;
            if (abs(rx) < 2.2 && abs(ry) < half_sz) {
                let line_x = 1.0 - smoothstep(0.45, 1.35, abs(rx));
                let line_y = 1.0 - smoothstep(half_sz * 0.25, half_sz, abs(ry));
                let a = line_x * line_y * u.tint.a * mix(0.28, 0.72, depth);
                accum_rgb = accum_rgb + u.tint.rgb * a;
                accum_a = min(1.0, accum_a + a);
            }
        } else {
            // Soft bokeh circle for snow / dust
            let d = px - vec2<f32>(cx, cy);
            let dist = length(d);
            if (dist < half_sz) {
                let core = 1.0 - smoothstep(half_sz * 0.22, half_sz, dist);
                let twinkle = select(
                    1.0,
                    0.55 + 0.45 * sin(time * (1.2 + r2 * 2.0) + fi),
                    mode >= 2.5
                );
                let a = core * twinkle * u.tint.a * mix(0.25, 0.78, depth);
                accum_rgb = accum_rgb + u.tint.rgb * a;
                accum_a = min(1.0, accum_a + a);
            }
        }
    }

    if (accum_a < 0.004) {
        discard;
    }

    let final_rgb = accum_rgb / max(accum_a, 0.001);
    return vec4<f32>(final_rgb, clamp(accum_a, 0.0, 0.92));
}
"#;

/// Single-pass GPU WGSL ambient particle layer (`Rain`, `Snow`, `Dust`, or custom Media Library
/// particle sprites) with local zero-message cursor parallax.
#[allow(clippy::too_many_arguments)]
pub fn overlay<'a>(
    mode: ParticleMode,
    density: f32,
    parallax: bool,
    quality: EffectQuality,
    time: f32,
    tint: Color,
    custom_sprite: Option<Arc<BackgroundPixels>>,
) -> Element<'a, Message> {
    shader::Shader::new(ParticlesProgram {
        mode,
        density: density.clamp(0.1, 1.0),
        parallax,
        quality,
        time,
        tint,
        custom_sprite,
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

struct ParticlesProgram {
    mode: ParticleMode,
    density: f32,
    parallax: bool,
    quality: EffectQuality,
    time: f32,
    tint: Color,
    custom_sprite: Option<Arc<BackgroundPixels>>,
}

#[derive(Default)]
struct ParticlesState {
    cursor_norm: [f32; 2],
}

impl Program<Message> for ParticlesProgram {
    type State = ParticlesState;
    type Primitive = ParticlesPrimitive;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Option<iced::widget::Action<Message>> {
        if self.parallax
            && let Event::Mouse(mouse::Event::CursorMoved { position }) = event
            && bounds.width > 1.0
            && bounds.height > 1.0
        {
            let nx = ((position.x - bounds.x) / bounds.width * 2.0 - 1.0).clamp(-1.0, 1.0);
            let ny = ((position.y - bounds.y) / bounds.height * 2.0 - 1.0).clamp(-1.0, 1.0);
            state.cursor_norm = [nx, ny];
        }
        None
    }

    fn draw(
        &self,
        state: &Self::State,
        _cursor: mouse::Cursor,
        _bounds: Rectangle,
    ) -> Self::Primitive {
        let mode_f = match self.mode {
            ParticleMode::Off => 0.0,
            ParticleMode::Rain => 1.0,
            ParticleMode::Snow => 2.0,
            ParticleMode::Dust => 3.0,
        };
        let max_count = match self.quality {
            EffectQuality::High => 68.0,
            EffectQuality::Eco => 30.0,
            EffectQuality::Off => 0.0,
        };
        let count = (max_count * self.density).clamp(8.0, 72.0);
        ParticlesPrimitive {
            mode_f,
            time: self.time,
            cursor_norm: state.cursor_norm,
            density: self.density,
            count,
            parallax: self.parallax,
            tint: [self.tint.r, self.tint.g, self.tint.b, self.tint.a],
            custom_sprite: self.custom_sprite.clone(),
        }
    }
}

#[derive(Debug)]
pub struct ParticlesPrimitive {
    mode_f: f32,
    time: f32,
    cursor_norm: [f32; 2],
    density: f32,
    count: f32,
    parallax: bool,
    tint: [f32; 4],
    custom_sprite: Option<Arc<BackgroundPixels>>,
}

pub struct ParticlesPipeline {
    pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    bind_group: wgpu::BindGroup,
    _sprite_tex: wgpu::Texture,
    uploaded_gen: u64,
}

impl Pipeline for ParticlesPipeline {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sona_particles_shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(PARTICLES_WGSL)),
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sona_particles_uniforms"),
            size: 64, // 4 x vec4<f32>
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sona_particles_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let dummy_tex = create_rgba_tex(device, queue, 1, 1, &[255, 255, 255, 255]);
        let dummy_view = dummy_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sona_particles_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let bind_group = build_bg(device, &bgl, &uniform_buffer, &dummy_view, &sampler);

        let pl_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sona_particles_layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sona_particles_pipeline"),
            layout: Some(&pl_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
            cache: None,
        });

        Self {
            pipeline,
            uniform_buffer,
            bgl,
            sampler,
            bind_group,
            _sprite_tex: dummy_tex,
            uploaded_gen: 0,
        }
    }
}

impl Primitive for ParticlesPrimitive {
    type Pipeline = ParticlesPipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let use_custom = if let Some(sprite) = &self.custom_sprite {
            if sprite.generation != pipeline.uploaded_gen
                && sprite.width > 0
                && sprite.height > 0
                && sprite.rgba.len() == (sprite.width as usize * sprite.height as usize * 4)
            {
                let tex = create_rgba_tex(
                    device,
                    queue,
                    sprite.width,
                    sprite.height,
                    &sprite.rgba,
                );
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                pipeline.bind_group = build_bg(
                    device,
                    &pipeline.bgl,
                    &pipeline.uniform_buffer,
                    &view,
                    &pipeline.sampler,
                );
                pipeline._sprite_tex = tex;
                pipeline.uploaded_gen = sprite.generation;
            }
            1.0_f32
        } else {
            0.0_f32
        };

        let data: [f32; 16] = [
            bounds.width.max(1.0),
            bounds.height.max(1.0),
            self.time,
            self.mode_f,
            self.cursor_norm[0],
            self.cursor_norm[1],
            self.density,
            self.count,
            self.tint[0],
            self.tint[1],
            self.tint[2],
            self.tint[3],
            use_custom,
            if self.parallax { 1.0 } else { 0.0 },
            viewport.scale_factor().max(1.0),
            0.0,
        ];
        let mut bytes = [0u8; 64];
        for (i, v) in data.iter().enumerate() {
            bytes[i * 4..(i + 1) * 4].copy_from_slice(&v.to_ne_bytes());
        }
        queue.write_buffer(&pipeline.uniform_buffer, 0, &bytes);
    }

    fn draw(&self, pipeline: &Self::Pipeline, render_pass: &mut wgpu::RenderPass<'_>) -> bool {
        render_pass.set_pipeline(&pipeline.pipeline);
        render_pass.set_bind_group(0, &pipeline.bind_group, &[]);
        render_pass.draw(0..3, 0..1);
        true
    }
}

fn create_rgba_tex(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> wgpu::Texture {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sona_particle_sprite"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        tex.as_image_copy(),
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width.max(1) * 4),
            rows_per_image: Some(height.max(1)),
        },
        wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
    );
    tex
}

fn build_bg(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    uniform_buffer: &wgpu::Buffer,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sona_particles_bg"),
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}
