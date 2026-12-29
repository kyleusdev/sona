use std::borrow::Cow;

use iced::mouse;
use iced::wgpu;
use iced::widget::shader::{self, Pipeline, Primitive, Program, Viewport};
use iced::{Color, Element, Length, Rectangle};

use crate::app::message::Message;

const DOT_BLOB_WGSL: &str = r#"
struct Uniforms {
    // x = logical width, y = logical height, z = time (s), w = audio energy (0..1)
    params: vec4<f32>,
    // rgb = dot color, a = overall opacity
    color: vec4<f32>,
    // x = cell spacing in logical px, y = center X (0..1), z = center Y (0..1), w = scale factor
    grid_cfg: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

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

fn hash2(p: vec2<f32>) -> f32 {
    let h = dot(p, vec2<f32>(127.1, 311.7));
    return fract(sin(h) * 43758.5453123);
}

fn noise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let uu = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, uu.x), mix(c, d, uu.x), uu.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var val = 0.0;
    var amp = 0.55;
    var freq = 1.0;
    for (var i = 0; i < 3; i = i + 1) {
        val = val + amp * noise2(p * freq);
        freq = freq * 2.03;
        amp = amp * 0.5;
    }
    return val;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let size = max(u.params.xy, vec2<f32>(1.0, 1.0));
    let time = u.params.z;
    let energy = clamp(u.params.w, 0.0, 1.0);
    let cell = max(u.grid_cfg.x, 4.0);

    // Logical pixel coordinates inside the hero widget.
    let px = in.uv * size;
    let cell_idx = floor(px / cell);
    let cell_center = (cell_idx + 0.5) * cell;
    let local = (px - cell_center) / (cell * 0.5);

    // Normalized coordinates centered on the right-side hero sculpture.
    let blob_center = vec2<f32>(size.x * u.grid_cfg.y, size.y * u.grid_cfg.z);
    let min_dim = min(size.x, size.y);
    let radius_scale = max(min_dim * 0.44, 62.0);
    let rel = (cell_center - blob_center) / radius_scale;

    // Two softly orbiting metaball lobes + 2D FBM noise morphing with time and audio RMS.
    let t = time * 0.45;
    let pulse = 1.0 + energy * 0.24;

    let lobe_a = vec2<f32>(-0.34 + sin(t * 0.9) * 0.14, -0.10 + cos(t * 0.7) * 0.14);
    let lobe_b = vec2<f32>( 0.34 + cos(t * 0.8) * 0.15,  0.08 + sin(t * 1.1) * 0.14);
    let lobe_c = vec2<f32>( 0.02 + sin(t * 0.6 + 1.5) * 0.12, 0.28 + cos(t * 0.9) * 0.10);

    let d1 = length(rel - lobe_a);
    let d2 = length(rel - lobe_b);
    let d3 = length(rel - lobe_c);

    // Smooth metaball potential field.
    let metaball = (0.42 * pulse) / (d1 * d1 + 0.16)
                 + (0.40 * pulse) / (d2 * d2 + 0.17)
                 + (0.28 * pulse) / (d3 * d3 + 0.20);

    let n = fbm(rel * 1.45 + vec2<f32>(t * 0.55, -t * 0.42));
    let field = metaball * (0.76 + 0.44 * n) - 1.58;

    // Gentle edge fade so dots never hard-clip on top/bottom/right borders.
    let edge_x = smoothstep(0.0, 0.18, in.uv.x) * smoothstep(1.0, 0.92, in.uv.x);
    let edge_y = smoothstep(0.0, 0.12, in.uv.y) * smoothstep(1.0, 0.88, in.uv.y);
    let density = clamp(smoothstep(-0.38, 1.35, field), 0.0, 1.0) * edge_x * edge_y;

    if (density < 0.02) {
        discard;
    }

    // Halftone dot radius in normalized cell space (0..0.86) with crisp AA edge.
    let dot_r = mix(0.14, 0.84, pow(density, 0.82));
    let dist = length(local);
    let aa = 2.0 / (cell * max(u.grid_cfg.w, 1.0));
    let circle_mask = 1.0 - smoothstep(dot_r - aa, dot_r + aa, dist);

    let alpha = circle_mask * mix(0.16, 1.0, density) * u.color.a;
    if (alpha < 0.005) {
        discard;
    }

    return vec4<f32>(u.color.rgb, alpha);
}
"#;

/// GPU WGSL halftone dot-matrix morphing blob rendered in the Home hero.
pub fn view<'a>(
    phase: f32,
    rms_energy: f32,
    color: Color,
    opacity: f32,
) -> Element<'a, Message> {
    shader::Shader::new(HeroDotBlobProgram {
        phase,
        rms_energy: rms_energy.clamp(0.0, 1.0),
        color,
        opacity: opacity.clamp(0.0, 1.0),
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

struct HeroDotBlobProgram {
    phase: f32,
    rms_energy: f32,
    color: Color,
    opacity: f32,
}

impl Program<Message> for HeroDotBlobProgram {
    type State = ();
    type Primitive = DotBlobPrimitive;

    fn draw(
        &self,
        _state: &Self::State,
        _cursor: mouse::Cursor,
        _bounds: Rectangle,
    ) -> Self::Primitive {
        DotBlobPrimitive {
            phase: self.phase,
            rms_energy: self.rms_energy,
            rgba: [self.color.r, self.color.g, self.color.b, self.opacity],
        }
    }
}

#[derive(Debug)]
pub struct DotBlobPrimitive {
    phase: f32,
    rms_energy: f32,
    rgba: [f32; 4],
}

pub struct DotBlobPipeline {
    pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

impl Pipeline for DotBlobPipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sona_hero_dot_blob_shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(DOT_BLOB_WGSL)),
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sona_hero_dot_blob_uniforms"),
            size: 48, // 3 x vec4<f32>
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sona_hero_dot_blob_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sona_hero_dot_blob_bg"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sona_hero_dot_blob_layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sona_hero_dot_blob_pipeline"),
            layout: Some(&layout),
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
            bind_group,
        }
    }
}

impl Primitive for DotBlobPrimitive {
    type Pipeline = DotBlobPipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let cell_px = if bounds.width > 900.0 { 7.5 } else { 7.0 };
        let center_x = if bounds.width > 820.0 { 0.80 } else { 0.78 };
        let data: [f32; 12] = [
            bounds.width.max(1.0),
            bounds.height.max(1.0),
            self.phase,
            self.rms_energy,
            self.rgba[0],
            self.rgba[1],
            self.rgba[2],
            self.rgba[3],
            cell_px,
            center_x,
            0.50,
            viewport.scale_factor().max(1.0),
        ];
        let mut bytes = [0u8; 48];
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
