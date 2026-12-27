//! wgpu render callback and persistent GPU resources for the viewport.
//!
//! GPU resources live in `egui_wgpu::CallbackResources` and are installed once
//! from the eframe creation context. `CallbackTrait::paint` draws in the same
//! render pass as egui with `draw_indexed`; no indirect draws, LOD, frustum
//! culling, or GPU ID-buffer picking are used.

use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, RenderState, ScreenDescriptor};
use eframe::wgpu;
use eframe::wgpu::util::DeviceExt;
use egui::epaint::PaintCallbackInfo;

use super::Highlight;
use super::scene::RenderScene;

const VIEWPORT_SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    render: vec4<f32>,
    range: vec4<f32>,
};

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct VertexOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
};

struct ResultVertexOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) scalar: f32,
};

@vertex
fn vs_main(@location(0) position: vec3<f32>) -> VertexOut {
    var out: VertexOut;
    out.world_position = position;
    out.clip_position = uniforms.view_proj * vec4<f32>(position, 1.0);
    return out;
}

@vertex
fn vs_result(
    @location(0) base: vec3<f32>,
    @location(1) scalar: f32,
    @location(2) displacement: vec3<f32>,
) -> ResultVertexOut {
    var out: ResultVertexOut;
    let deformed = base + uniforms.render.x * displacement;
    out.clip_position = uniforms.view_proj * vec4<f32>(deformed, 1.0);
    out.scalar = scalar;
    return out;
}

fn contour_color(t: f32) -> vec3<f32> {
    let c = clamp(t, 0.0, 1.0) * 3.0;
    if c < 1.0 {
        return mix(vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(0.0, 1.0, 1.0), c);
    }
    if c < 2.0 {
        return mix(vec3<f32>(0.0, 1.0, 1.0), vec3<f32>(1.0, 1.0, 0.0), c - 1.0);
    }
    return mix(
        vec3<f32>(1.0, 1.0, 0.0),
        vec3<f32>(1.0, 0.0, 0.0),
        clamp(c - 2.0, 0.0, 1.0),
    );
}

@fragment
fn fs_result(in: ResultVertexOut) -> @location(0) vec4<f32> {
    let span = uniforms.range.y - uniforms.range.x;
    let t = select(
        0.5,
        (in.scalar - uniforms.range.x) / span,
        abs(span) > 1.0e-20,
    );
    return vec4<f32>(contour_color(t), 1.0);
}

@fragment
fn fs_mesh(in: VertexOut) -> @location(0) vec4<f32> {
    let face_normal = normalize(cross(dpdx(in.world_position), dpdy(in.world_position)));
    let light_dir = normalize(vec3<f32>(0.35, -0.5, 0.8));
    let diffuse = abs(dot(face_normal, light_dir));
    let shaded = 0.32 + 0.68 * diffuse;
    let base_color = vec3<f32>(0.36, 0.55, 0.78);
    return vec4<f32>(base_color * shaded, 1.0);
}

@fragment
fn fs_highlight(_in: VertexOut) -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 0.55, 0.16, 1.0);
}

@fragment
fn fs_highlight_dashed(@builtin(position) frag_coord: vec4<f32>) -> @location(0) vec4<f32> {
    let dash = fract((frag_coord.x + frag_coord.y) / 12.0);
    if dash > 0.55 {
        discard;
    }
    return vec4<f32>(1.0, 0.55, 0.16, 1.0);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct GpuVertex {
    position: [f32; 3],
}

impl GpuVertex {
    const ATTRIBUTES: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![0 => Float32x3];

    const LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &Self::ATTRIBUTES,
    };
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    render: [f32; 4],
    range: [f32; 4],
}

const SCALAR_ATTRIBUTES: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![1 => Float32];
const SCALAR_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: std::mem::size_of::<f32>() as wgpu::BufferAddress,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &SCALAR_ATTRIBUTES,
};

const DISPLACEMENT_ATTRIBUTES: [wgpu::VertexAttribute; 1] =
    wgpu::vertex_attr_array![2 => Float32x3];
const DISPLACEMENT_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: std::mem::size_of::<[f32; 3]>() as wgpu::BufferAddress,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &DISPLACEMENT_ATTRIBUTES,
};

#[derive(Clone)]
pub(crate) struct ResultRenderData {
    pub result_revision: u64,
    pub field_revision: u64,
    pub displacement: Arc<Vec<[f32; 3]>>,
    pub scalar_values: Arc<Vec<f32>>,
    pub deform_factor: f32,
    pub color_range: [f32; 2],
}

/// Frame data carried by the egui paint callback. Cheap to clone: scene
/// topology and cached result buffers are shared through `Arc`; camera changes
/// only replace the matrix.
#[derive(Clone)]
pub(crate) struct ViewportCallback {
    pub revision: u64,
    pub scene: Arc<RenderScene>,
    pub view_proj: [[f32; 4]; 4],
    pub highlight: Highlight,
    pub result: Option<ResultRenderData>,
}

impl CallbackTrait for ViewportCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(gpu) = callback_resources.get_mut::<ViewportGpu>() {
            gpu.sync(device, queue, self);
        }
        Vec::new()
    }

    fn paint(
        &self,
        info: PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &CallbackResources,
    ) {
        let Some(gpu) = callback_resources.get::<ViewportGpu>() else {
            return;
        };
        let viewport = info.viewport_in_pixels();
        let clip = info.clip_rect_in_pixels();
        let screen_width = i32::try_from(info.screen_size_px[0]).unwrap_or(i32::MAX);
        let screen_height = i32::try_from(info.screen_size_px[1]).unwrap_or(i32::MAX);
        let left = viewport.left_px.max(clip.left_px).max(0);
        let top = viewport.top_px.max(clip.top_px).max(0);
        let right = (viewport.left_px + viewport.width_px)
            .min(clip.left_px + clip.width_px)
            .min(screen_width);
        let bottom = (viewport.top_px + viewport.height_px)
            .min(clip.top_px + clip.height_px)
            .min(screen_height);
        if right <= left || bottom <= top {
            return;
        }
        render_pass.set_scissor_rect(
            left as u32,
            top as u32,
            (right - left) as u32,
            (bottom - top) as u32,
        );
        gpu.draw(render_pass);
    }
}

pub(crate) struct ViewportGpu {
    mesh_pipeline: wgpu::RenderPipeline,
    result_pipeline: wgpu::RenderPipeline,
    highlight_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    occluded_line_pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    vertex_buffer: Option<wgpu::Buffer>,
    triangle_index_buffer: Option<wgpu::Buffer>,
    triangle_index_count: u32,
    result_displacement_buffer: Option<wgpu::Buffer>,
    result_scalar_buffer: Option<wgpu::Buffer>,
    result_scalar_count: u32,
    result_active: bool,
    highlight_triangle_buffer: Option<wgpu::Buffer>,
    highlight_triangle_count: u32,
    highlight_line_buffer: Option<wgpu::Buffer>,
    highlight_line_count: u32,
    loaded_revision: Option<u64>,
    displacement_key: Option<(u64, u64)>,
    scalar_key: Option<(u64, u64, u64)>,
    highlight_key: Option<(u64, Highlight)>,
}

impl ViewportGpu {
    fn new(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
        sample_count: u32,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viewport_shader"),
            source: wgpu::ShaderSource::Wgsl(VIEWPORT_SHADER.into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("viewport_bind_group_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("viewport_pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewport_uniforms"),
            size: std::mem::size_of::<Uniforms>() as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("viewport_bind_group"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let create_pipeline = |label: &str,
                               vertex_entry: &str,
                               buffers: &[Option<wgpu::VertexBufferLayout<'static>>],
                               topology: wgpu::PrimitiveTopology,
                               fragment_entry: &str,
                               depth_write: bool,
                               depth_compare: wgpu::CompareFunction,
                               bias: wgpu::DepthBiasState|
         -> wgpu::RenderPipeline {
            let depth_stencil = depth_format.map(|format| wgpu::DepthStencilState {
                format,
                depth_write_enabled: Some(depth_write),
                depth_compare: Some(depth_compare),
                stencil: wgpu::StencilState::default(),
                bias,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex_entry),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil,
                multisample: wgpu::MultisampleState {
                    count: sample_count,
                    ..wgpu::MultisampleState::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment_entry),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let mesh_pipeline = create_pipeline(
            "viewport_mesh_pipeline",
            "vs_main",
            &[Some(GpuVertex::LAYOUT)],
            wgpu::PrimitiveTopology::TriangleList,
            "fs_mesh",
            true,
            wgpu::CompareFunction::Less,
            wgpu::DepthBiasState::default(),
        );
        let result_buffers = [
            Some(GpuVertex::LAYOUT),
            Some(SCALAR_LAYOUT),
            Some(DISPLACEMENT_LAYOUT),
        ];
        let result_pipeline = create_pipeline(
            "viewport_result_pipeline",
            "vs_result",
            &result_buffers,
            wgpu::PrimitiveTopology::TriangleList,
            "fs_result",
            true,
            wgpu::CompareFunction::Less,
            wgpu::DepthBiasState::default(),
        );
        let highlight_pipeline = create_pipeline(
            "viewport_highlight_pipeline",
            "vs_main",
            &[Some(GpuVertex::LAYOUT)],
            wgpu::PrimitiveTopology::TriangleList,
            "fs_highlight",
            false,
            wgpu::CompareFunction::LessEqual,
            wgpu::DepthBiasState {
                constant: -1,
                slope_scale: -1.0,
                clamp: 0.0,
            },
        );
        let line_pipeline = create_pipeline(
            "viewport_line_pipeline",
            "vs_main",
            &[Some(GpuVertex::LAYOUT)],
            wgpu::PrimitiveTopology::LineList,
            "fs_highlight",
            false,
            wgpu::CompareFunction::LessEqual,
            wgpu::DepthBiasState::default(),
        );
        let occluded_line_pipeline = create_pipeline(
            "viewport_occluded_line_pipeline",
            "vs_main",
            &[Some(GpuVertex::LAYOUT)],
            wgpu::PrimitiveTopology::LineList,
            "fs_highlight_dashed",
            false,
            wgpu::CompareFunction::Greater,
            wgpu::DepthBiasState::default(),
        );

        Self {
            mesh_pipeline,
            result_pipeline,
            highlight_pipeline,
            line_pipeline,
            occluded_line_pipeline,
            uniform_buffer,
            bind_group,
            vertex_buffer: None,
            triangle_index_buffer: None,
            triangle_index_count: 0,
            result_displacement_buffer: None,
            result_scalar_buffer: None,
            result_scalar_count: 0,
            result_active: false,
            highlight_triangle_buffer: None,
            highlight_triangle_count: 0,
            highlight_line_buffer: None,
            highlight_line_count: 0,
            loaded_revision: None,
            displacement_key: None,
            scalar_key: None,
            highlight_key: None,
        }
    }

    fn sync(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, frame: &ViewportCallback) {
        let (deform_factor, color_range) = match &frame.result {
            Some(result) => (result.deform_factor, result.color_range),
            None => (0.0, [0.0, 1.0]),
        };
        queue.write_buffer(
            &self.uniform_buffer,
            0,
            bytemuck::bytes_of(&Uniforms {
                view_proj: frame.view_proj,
                render: [deform_factor, 0.0, 0.0, 0.0],
                range: [color_range[0], color_range[1], 0.0, 0.0],
            }),
        );

        let limits = device.limits();
        if self.loaded_revision != Some(frame.revision) {
            let positions_bytes =
                (frame.scene.positions.len() * std::mem::size_of::<GpuVertex>()) as u64;
            let indices_bytes =
                (frame.scene.triangle_indices.len() * std::mem::size_of::<u32>()) as u64;
            if positions_bytes > limits.max_buffer_size || indices_bytes > limits.max_buffer_size {
                self.vertex_buffer = None;
                self.triangle_index_buffer = None;
                self.triangle_index_count = 0;
                self.result_displacement_buffer = None;
                self.result_scalar_buffer = None;
                self.result_scalar_count = 0;
                self.result_active = false;
                self.highlight_triangle_buffer = None;
                self.highlight_triangle_count = 0;
                self.highlight_line_buffer = None;
                self.highlight_line_count = 0;
                self.loaded_revision = Some(frame.revision);
                self.displacement_key = None;
                self.scalar_key = None;
                self.highlight_key = Some((frame.revision, frame.highlight));
                return;
            }
            self.vertex_buffer = if frame.scene.positions.is_empty() {
                None
            } else {
                Some(
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("viewport_positions"),
                        contents: bytemuck::cast_slice(&frame.scene.positions),
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    }),
                )
            };
            self.triangle_index_buffer = create_index_buffer(
                device,
                "viewport_triangle_indices",
                &frame.scene.triangle_indices,
            );
            self.triangle_index_count =
                u32::try_from(frame.scene.triangle_indices.len()).unwrap_or(u32::MAX);
            self.loaded_revision = Some(frame.revision);
            self.result_displacement_buffer = None;
            self.result_scalar_buffer = None;
            self.result_scalar_count = 0;
            self.result_active = false;
            self.displacement_key = None;
            self.scalar_key = None;
            self.highlight_key = None;
        }

        self.result_active = false;
        if let Some(result) = &frame.result {
            let displacement_key = (frame.revision, result.result_revision);
            if self.displacement_key != Some(displacement_key) {
                let bytes = (result.displacement.len() * std::mem::size_of::<[f32; 3]>()) as u64;
                self.result_displacement_buffer =
                    if result.displacement.is_empty() || bytes > limits.max_buffer_size {
                        None
                    } else {
                        Some(
                            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                label: Some("viewport_result_displacement"),
                                contents: bytemuck::cast_slice(result.displacement.as_slice()),
                                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                            }),
                        )
                    };
                self.displacement_key = Some(displacement_key);
            }

            let scalar_key = (
                frame.revision,
                result.result_revision,
                result.field_revision,
            );
            if self.scalar_key != Some(scalar_key) {
                let bytes = (result.scalar_values.len() * std::mem::size_of::<f32>()) as u64;
                if result.scalar_values.is_empty() || bytes > limits.max_buffer_size {
                    self.result_scalar_buffer = None;
                    self.result_scalar_count = 0;
                } else {
                    self.result_scalar_buffer = Some(device.create_buffer_init(
                        &wgpu::util::BufferInitDescriptor {
                            label: Some("viewport_result_scalars"),
                            contents: bytemuck::cast_slice(result.scalar_values.as_slice()),
                            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        },
                    ));
                    self.result_scalar_count =
                        u32::try_from(result.scalar_values.len()).unwrap_or(u32::MAX);
                }
                self.scalar_key = Some(scalar_key);
            }

            self.result_active = self.result_displacement_buffer.is_some()
                && self.result_scalar_buffer.is_some()
                && self.result_scalar_count > 0;
        }

        let highlight_key = (frame.revision, frame.highlight);
        if self.highlight_key != Some(highlight_key) {
            let (triangles, lines): (&[u32], &[u32]) = match frame.highlight {
                Highlight::PhysicalGroup(index) => (
                    frame
                        .scene
                        .group_triangles
                        .get(index)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]),
                    frame
                        .scene
                        .group_lines
                        .get(index)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]),
                ),
                Highlight::None | Highlight::Node(_) => (&[], &[]),
            };
            self.highlight_triangle_buffer =
                create_index_buffer(device, "viewport_highlight_triangles", triangles);
            self.highlight_triangle_count = u32::try_from(triangles.len()).unwrap_or(u32::MAX);
            self.highlight_line_buffer =
                create_index_buffer(device, "viewport_highlight_lines", lines);
            self.highlight_line_count = u32::try_from(lines.len()).unwrap_or(u32::MAX);
            self.highlight_key = Some(highlight_key);
        }
    }

    fn draw(&self, render_pass: &mut wgpu::RenderPass<'static>) {
        render_pass.set_bind_group(0, &self.bind_group, &[]);
        let Some(vertex_buffer) = &self.vertex_buffer else {
            return;
        };
        if let Some(index_buffer) = &self.triangle_index_buffer
            && self.triangle_index_count > 0
        {
            if self.result_active
                && let (Some(scalars), Some(displacement)) =
                    (&self.result_scalar_buffer, &self.result_displacement_buffer)
            {
                render_pass.set_pipeline(&self.result_pipeline);
                render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                render_pass.set_vertex_buffer(1, scalars.slice(..));
                render_pass.set_vertex_buffer(2, displacement.slice(..));
                render_pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                render_pass.draw_indexed(0..self.triangle_index_count, 0, 0..1);
            } else {
                render_pass.set_pipeline(&self.mesh_pipeline);
                render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                render_pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                render_pass.draw_indexed(0..self.triangle_index_count, 0, 0..1);
            }
        }
        if let Some(index_buffer) = &self.highlight_triangle_buffer
            && self.highlight_triangle_count > 0
        {
            render_pass.set_pipeline(&self.highlight_pipeline);
            render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            render_pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.draw_indexed(0..self.highlight_triangle_count, 0, 0..1);
        }
        if let Some(index_buffer) = &self.highlight_line_buffer
            && self.highlight_line_count > 0
        {
            render_pass.set_pipeline(&self.line_pipeline);
            render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            render_pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.draw_indexed(0..self.highlight_line_count, 0, 0..1);
            render_pass.set_pipeline(&self.occluded_line_pipeline);
            render_pass.draw_indexed(0..self.highlight_line_count, 0, 0..1);
        }
    }
}

fn create_index_buffer(
    device: &wgpu::Device,
    label: &str,
    indices: &[u32],
) -> Option<wgpu::Buffer> {
    if indices.is_empty() {
        return None;
    }
    Some(
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(indices),
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        }),
    )
}

/// Install GPU resources into the eframe render state. Called once from the
/// native application creation context; keeps wgpu details out of `main`.
pub(crate) fn install_gpu(render_state: &RenderState, depth_buffer_bits: u8, multisampling: u16) {
    let depth_format = egui_wgpu::depth_format_from_bits(depth_buffer_bits, 0);
    let sample_count = if multisampling == 0 {
        1
    } else {
        u32::from(multisampling)
    };
    let gpu = ViewportGpu::new(
        &render_state.device,
        render_state.target_format,
        depth_format,
        sample_count,
    );
    render_state
        .renderer
        .write()
        .callback_resources
        .insert::<ViewportGpu>(gpu);
}

#[cfg(test)]
mod tests {
    use rust_fem::mesh::structured_quad;

    use super::super::camera::Camera;
    use super::super::scene::Scene;
    use super::*;

    #[test]
    #[ignore = "requires a GPU adapter; run with cargo test -p rust-fem-gui --offline -- --ignored viewport_gpu_draws_mesh_offscreen"]
    fn viewport_gpu_draws_mesh_offscreen() {
        use std::time::Duration;

        let instance = wgpu::Instance::default();
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .expect("wgpu adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .expect("wgpu device");

        let target_format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let depth_format = wgpu::TextureFormat::Depth24Plus;
        let mut gpu = ViewportGpu::new(&device, target_format, Some(depth_format), 1);

        let mesh = structured_quad(1, 1, 1.0, 1.0, true);
        let scene = Scene::from_mesh(&mesh);
        let camera = Camera::initial(scene.bounds, 2, 1.0);
        let node_count = mesh.nodes.len();
        let result = ResultRenderData {
            result_revision: 1,
            field_revision: 1,
            displacement: Arc::new(vec![[0.0, 0.0, 0.0]; node_count]),
            scalar_values: Arc::new(
                (0..node_count)
                    .map(|index| index as f32 / (node_count.max(2) - 1) as f32)
                    .collect(),
            ),
            deform_factor: 0.0,
            color_range: [0.0, 1.0],
        };
        let frame = ViewportCallback {
            revision: 1,
            scene: Arc::clone(&scene.render),
            view_proj: camera.view_projection_matrix(1.0).to_cols_f32(),
            highlight: Highlight::PhysicalGroup(4),
            result: Some(result),
        };
        gpu.sync(&device, &queue, &frame);

        let width = 256u32;
        let height = 256u32;
        let color_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viewport_smoke_color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_view = color_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viewport_smoke_depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: depth_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("viewport_smoke_encoder"),
        });
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("viewport_smoke_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &color_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                })
                .forget_lifetime();
            pass.set_viewport(0.0, 0.0, width as f32, height as f32, 0.0, 1.0);
            gpu.draw(&mut pass);
        }

        let bytes_per_row = width * 4;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewport_smoke_readback"),
            size: (bytes_per_row * height) as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &color_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll");
        rx.recv_timeout(Duration::from_secs(10))
            .expect("map callback")
            .expect("map ok");
        let pixels = slice.get_mapped_range().expect("mapped range");
        let any_lit = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] > 0 || pixel[1] > 0 || pixel[2] > 0);
        assert!(any_lit, "viewport render should produce non-black pixels");
    }
}
