//! wgpu render callback and persistent GPU resources for the viewport.
//!
//! GPU resources live in `egui_wgpu::CallbackResources` and are installed once
//! from the eframe creation context. `CallbackTrait::paint` draws in the same
//! render pass as egui with `draw_indexed`; no indirect draws, LOD, frustum
//! culling, or GPU ID-buffer picking are used.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use bytemuck::{Pod, Zeroable};
use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, RenderState, ScreenDescriptor};
use eframe::wgpu;
use eframe::wgpu::util::DeviceExt;
use egui::epaint::PaintCallbackInfo;

use super::Highlight;
use super::scene::RenderScene;
use crate::gpu_budget::GPU_CHUNK_LIMIT_BYTES;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GpuBufferError {
    BufferLimit {
        resource: &'static str,
        required_bytes: u64,
        limit_bytes: u64,
    },
    TooFewVertexBuffers {
        required: u32,
        limit: u32,
    },
    InvalidData {
        resource: &'static str,
        detail: &'static str,
    },
    AllocationFailed {
        resource: &'static str,
        bytes: u64,
    },
}

impl GpuBufferError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::BufferLimit { .. } => "GPU_BUFFER_LIMIT",
            Self::TooFewVertexBuffers { .. } => "GPU_VERTEX_BUFFER_LIMIT",
            Self::InvalidData { .. } => "GPU_BUFFER_INVALID",
            Self::AllocationFailed { .. } => "GPU_ALLOCATION_FAILED",
        }
    }

    pub(crate) fn message(&self) -> String {
        match self {
            Self::BufferLimit {
                resource,
                required_bytes,
                limit_bytes,
            } => format!(
                "Viewport GPU buffer '{resource}' requires {required_bytes} bytes, exceeding limit {limit_bytes} bytes"
            ),
            Self::TooFewVertexBuffers { required, limit } => format!(
                "Viewport GPU pipelines require {required} vertex buffers, but device limit is {limit}"
            ),
            Self::InvalidData { resource, detail } => {
                format!("Viewport GPU buffer '{resource}' is invalid: {detail}")
            }
            Self::AllocationFailed { resource, bytes } => {
                format!("Viewport GPU allocation failed for '{resource}' ({bytes} bytes)")
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GpuUploadPlan {
    pub chunk_limit_bytes: u64,
    pub node_chunks: usize,
    pub index_chunks: usize,
    pub packed_batches: bool,
}

fn chunk_count(total: usize, capacity: usize) -> usize {
    if total == 0 {
        0
    } else {
        total.div_ceil(capacity)
    }
}

fn index_chunk_capacity(chunk_limit_bytes: u64) -> Result<usize, GpuBufferError> {
    let capacity = (chunk_limit_bytes / std::mem::size_of::<u32>() as u64) as usize;
    let capacity = capacity - (capacity % 3);
    if capacity < 3 {
        return Err(GpuBufferError::BufferLimit {
            resource: "triangle indices",
            required_bytes: 3 * std::mem::size_of::<u32>() as u64,
            limit_bytes: chunk_limit_bytes,
        });
    }
    Ok(capacity)
}

fn node_chunk_capacity(chunk_limit_bytes: u64, with_result: bool) -> Result<usize, GpuBufferError> {
    let position_capacity = chunk_limit_bytes / std::mem::size_of::<[f32; 3]>() as u64;
    if position_capacity < 3 {
        return Err(GpuBufferError::BufferLimit {
            resource: "positions",
            required_bytes: 3 * std::mem::size_of::<[f32; 3]>() as u64,
            limit_bytes: chunk_limit_bytes,
        });
    }
    let mut capacity = position_capacity as usize;
    if with_result {
        let scalar_capacity = chunk_limit_bytes / std::mem::size_of::<f32>() as u64;
        let displacement_capacity = chunk_limit_bytes / std::mem::size_of::<[f32; 3]>() as u64;
        if scalar_capacity == 0 {
            return Err(GpuBufferError::BufferLimit {
                resource: "result scalars",
                required_bytes: std::mem::size_of::<f32>() as u64,
                limit_bytes: chunk_limit_bytes,
            });
        }
        if displacement_capacity == 0 {
            return Err(GpuBufferError::BufferLimit {
                resource: "result displacements",
                required_bytes: std::mem::size_of::<[f32; 3]>() as u64,
                limit_bytes: chunk_limit_bytes,
            });
        }
        capacity = capacity
            .min(scalar_capacity as usize)
            .min(displacement_capacity as usize);
    }
    Ok(capacity)
}

/// Plan GPU buffer chunking using the conservative 64 MiB single-buffer
/// threshold and the device buffer/vertex-buffer limits.
pub(crate) fn plan_gpu_upload(
    node_count: usize,
    index_count: usize,
    with_result: bool,
    max_buffer_size: u64,
    max_vertex_buffers: u32,
) -> Result<GpuUploadPlan, GpuBufferError> {
    plan_gpu_upload_with_chunk_limit(
        node_count,
        index_count,
        with_result,
        max_buffer_size,
        max_vertex_buffers,
        GPU_CHUNK_LIMIT_BYTES,
    )
}

fn plan_gpu_upload_with_chunk_limit(
    node_count: usize,
    index_count: usize,
    with_result: bool,
    max_buffer_size: u64,
    max_vertex_buffers: u32,
    chunk_limit_bytes: u64,
) -> Result<GpuUploadPlan, GpuBufferError> {
    let required_vertex_buffers = if with_result { 3 } else { 1 };
    if max_vertex_buffers < required_vertex_buffers {
        return Err(GpuBufferError::TooFewVertexBuffers {
            required: required_vertex_buffers,
            limit: max_vertex_buffers,
        });
    }
    if !index_count.is_multiple_of(3) {
        return Err(GpuBufferError::InvalidData {
            resource: "triangle indices",
            detail: "index count must be divisible by 3",
        });
    }
    let chunk_limit_bytes = chunk_limit_bytes.min(max_buffer_size);
    let node_capacity = node_chunk_capacity(chunk_limit_bytes, with_result)?;
    let _index_capacity = if index_count > 0 {
        Some(index_chunk_capacity(chunk_limit_bytes)?)
    } else {
        None
    };
    let node_chunks = chunk_count(node_count, node_capacity);
    let index_capacity = _index_capacity.unwrap_or(1);
    let index_chunks = chunk_count(index_count, index_capacity);
    Ok(GpuUploadPlan {
        chunk_limit_bytes,
        node_chunks,
        index_chunks,
        packed_batches: node_chunks > 1,
    })
}

struct PackedBatchData {
    positions: Vec<[f32; 3]>,
    scalars: Option<Vec<f32>>,
    displacement: Option<Vec<[f32; 3]>>,
    indices: Vec<u32>,
}

fn pack_triangle_batches(
    positions: &[[f32; 3]],
    triangle_indices: &[u32],
    scalars: Option<&[f32]>,
    displacement: Option<&[[f32; 3]]>,
    node_capacity: usize,
    index_capacity: usize,
) -> Vec<PackedBatchData> {
    let mut batches = Vec::new();
    let mut node_map: HashMap<usize, u32> = HashMap::new();
    let mut batch_positions = Vec::new();
    let mut batch_scalars = scalars.map(|_| Vec::new());
    let mut batch_displacement = displacement.map(|_| Vec::new());
    let mut batch_indices = Vec::new();

    let flush = |batches: &mut Vec<PackedBatchData>,
                 node_map: &mut HashMap<usize, u32>,
                 batch_positions: &mut Vec<[f32; 3]>,
                 batch_scalars: &mut Option<Vec<f32>>,
                 batch_displacement: &mut Option<Vec<[f32; 3]>>,
                 batch_indices: &mut Vec<u32>| {
        if batch_indices.is_empty() {
            return;
        }
        batches.push(PackedBatchData {
            positions: std::mem::take(batch_positions),
            scalars: batch_scalars.as_mut().map(std::mem::take),
            displacement: batch_displacement.as_mut().map(std::mem::take),
            indices: std::mem::take(batch_indices),
        });
        node_map.clear();
    };

    for triangle in triangle_indices.as_chunks::<3>().0 {
        let valid = triangle
            .iter()
            .all(|&node| (node as usize) < positions.len());
        if !valid {
            continue;
        }
        let mut new_nodes = 0usize;
        for (slot, &node) in triangle.iter().enumerate() {
            let node = node as usize;
            let duplicate_in_triangle = triangle[..slot]
                .iter()
                .any(|&previous| previous as usize == node);
            if !node_map.contains_key(&node) && !duplicate_in_triangle {
                new_nodes += 1;
            }
        }
        if !batch_indices.is_empty()
            && (batch_positions.len() + new_nodes > node_capacity
                || batch_indices.len() + 3 > index_capacity)
        {
            flush(
                &mut batches,
                &mut node_map,
                &mut batch_positions,
                &mut batch_scalars,
                &mut batch_displacement,
                &mut batch_indices,
            );
        }
        for &node in triangle {
            let node = node as usize;
            let local = if let Some(&local) = node_map.get(&node) {
                local
            } else {
                let local = batch_positions.len() as u32;
                node_map.insert(node, local);
                batch_positions.push(positions[node]);
                if let Some(batch_scalars) = &mut batch_scalars
                    && let Some(scalars) = scalars
                    && let Some(&value) = scalars.get(node)
                {
                    batch_scalars.push(value);
                }
                if let Some(batch_displacement) = &mut batch_displacement
                    && let Some(displacement) = displacement
                    && let Some(&value) = displacement.get(node)
                {
                    batch_displacement.push(value);
                }
                local
            };
            batch_indices.push(local);
        }
    }
    flush(
        &mut batches,
        &mut node_map,
        &mut batch_positions,
        &mut batch_scalars,
        &mut batch_displacement,
        &mut batch_indices,
    );
    batches
}

fn create_buffer_checked(
    device: &wgpu::Device,
    label: &'static str,
    bytes: &[u8],
    usage: wgpu::BufferUsages,
    max_buffer_size: u64,
) -> Result<wgpu::Buffer, GpuBufferError> {
    let required = bytes.len() as u64;
    if required > max_buffer_size {
        return Err(GpuBufferError::BufferLimit {
            resource: label,
            required_bytes: required,
            limit_bytes: max_buffer_size,
        });
    }
    if required > GPU_CHUNK_LIMIT_BYTES {
        return Err(GpuBufferError::BufferLimit {
            resource: label,
            required_bytes: required,
            limit_bytes: GPU_CHUNK_LIMIT_BYTES,
        });
    }
    let created = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytes,
            usage,
        })
    }));
    created.map_err(|_| GpuBufferError::AllocationFailed {
        resource: label,
        bytes: required,
    })
}

fn build_index_buffers(
    device: &wgpu::Device,
    label: &'static str,
    indices: &[u32],
    primitive_indices: usize,
    chunk_limit_bytes: u64,
    max_buffer_size: u64,
) -> Result<Vec<GpuIndexBuffer>, GpuBufferError> {
    if indices.is_empty() {
        return Ok(Vec::new());
    }
    let raw_capacity = (chunk_limit_bytes / std::mem::size_of::<u32>() as u64) as usize;
    let capacity = raw_capacity - (raw_capacity % primitive_indices.max(1));
    if capacity < primitive_indices.max(1) {
        return Err(GpuBufferError::BufferLimit {
            resource: label,
            required_bytes: primitive_indices as u64 * std::mem::size_of::<u32>() as u64,
            limit_bytes: chunk_limit_bytes,
        });
    }
    let mut buffers = Vec::with_capacity(indices.len().div_ceil(capacity));
    for chunk in indices.chunks(capacity) {
        let count = u32::try_from(chunk.len()).map_err(|_| GpuBufferError::BufferLimit {
            resource: label,
            required_bytes: u64::MAX,
            limit_bytes: chunk_limit_bytes,
        })?;
        buffers.push(GpuIndexBuffer {
            buffer: create_buffer_checked(
                device,
                label,
                bytemuck::cast_slice(chunk),
                wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                max_buffer_size,
            )?,
            count,
        });
    }
    Ok(buffers)
}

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
    pub gpu_error: Arc<Mutex<Option<GpuBufferError>>>,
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
            let outcome = gpu.sync(device, queue, self);
            if let Ok(mut slot) = self.gpu_error.lock() {
                *slot = outcome.err();
            }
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

struct GpuIndexBuffer {
    buffer: wgpu::Buffer,
    count: u32,
}

struct GpuChunkedBatch {
    position_buffer: wgpu::Buffer,
    scalar_buffer: Option<wgpu::Buffer>,
    displacement_buffer: Option<wgpu::Buffer>,
    index_buffer: GpuIndexBuffer,
    has_result: bool,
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
    index_buffers: Vec<GpuIndexBuffer>,
    result_displacement_buffer: Option<wgpu::Buffer>,
    result_scalar_buffer: Option<wgpu::Buffer>,
    result_scalar_count: u32,
    result_active: bool,
    highlight_triangle_buffers: Vec<GpuIndexBuffer>,
    highlight_line_buffers: Vec<GpuIndexBuffer>,
    chunked_batches: Vec<GpuChunkedBatch>,
    chunked_key: Option<(u64, u64, u64, bool)>,
    loaded_revision: Option<u64>,
    displacement_key: Option<(u64, u64)>,
    scalar_key: Option<(u64, u64, u64)>,
    highlight_key: Option<(u64, Highlight)>,
    #[cfg(test)]
    chunk_limit_override: Option<u64>,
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
            index_buffers: Vec::new(),
            result_displacement_buffer: None,
            result_scalar_buffer: None,
            result_scalar_count: 0,
            result_active: false,
            highlight_triangle_buffers: Vec::new(),
            highlight_line_buffers: Vec::new(),
            chunked_batches: Vec::new(),
            chunked_key: None,
            loaded_revision: None,
            displacement_key: None,
            scalar_key: None,
            highlight_key: None,
            #[cfg(test)]
            chunk_limit_override: None,
        }
    }

    fn upload_plan(
        &self,
        node_count: usize,
        index_count: usize,
        with_result: bool,
        max_buffer_size: u64,
        max_vertex_buffers: u32,
    ) -> Result<GpuUploadPlan, GpuBufferError> {
        #[cfg(test)]
        {
            plan_gpu_upload_with_chunk_limit(
                node_count,
                index_count,
                with_result,
                max_buffer_size,
                max_vertex_buffers,
                self.chunk_limit_override.unwrap_or(GPU_CHUNK_LIMIT_BYTES),
            )
        }
        #[cfg(not(test))]
        {
            plan_gpu_upload(
                node_count,
                index_count,
                with_result,
                max_buffer_size,
                max_vertex_buffers,
            )
        }
    }

    fn sync(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &ViewportCallback,
    ) -> Result<(), GpuBufferError> {
        let limits = device.limits();
        let max_buffer_size = limits.max_buffer_size;
        let with_result = frame.result.is_some();
        let plan = self.upload_plan(
            frame.scene.positions.len(),
            frame.scene.triangle_indices.len(),
            with_result,
            max_buffer_size,
            limits.max_vertex_buffers,
        )?;
        let chunk_limit = plan.chunk_limit_bytes;
        let mesh_changed = self.loaded_revision != Some(frame.revision);

        if mesh_changed && plan.packed_batches {
            // Build every batch into local buffers first; any error leaves the
            // previous scene untouched.
            let batches = build_chunked_batches(device, frame, chunk_limit, max_buffer_size)?;
            self.vertex_buffer = None;
            self.index_buffers.clear();
            self.result_displacement_buffer = None;
            self.result_scalar_buffer = None;
            self.result_scalar_count = 0;
            self.result_active = false;
            self.highlight_triangle_buffers.clear();
            self.highlight_line_buffers.clear();
            self.chunked_batches = batches;
            self.chunked_key = Some(batch_key(frame));
            self.highlight_key = Some((frame.revision, frame.highlight));
            self.loaded_revision = Some(frame.revision);
            self.displacement_key = None;
            self.scalar_key = None;
        } else if mesh_changed {
            let node_count = frame.scene.positions.len();
            let vertex_buffer = if frame.scene.positions.is_empty() {
                None
            } else {
                Some(create_buffer_checked(
                    device,
                    "viewport_positions",
                    bytemuck::cast_slice(&frame.scene.positions),
                    wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    max_buffer_size,
                )?)
            };
            let index_buffers = build_index_buffers(
                device,
                "viewport_triangle_indices",
                &frame.scene.triangle_indices,
                3,
                chunk_limit,
                max_buffer_size,
            )?;
            let mut displacement_buffer = None;
            let mut scalar_buffer = None;
            let mut scalar_count = 0;
            if let Some(result) = &frame.result {
                if result.displacement.len() != node_count
                    || result.scalar_values.len() != node_count
                {
                    return Err(GpuBufferError::InvalidData {
                        resource: "result buffers",
                        detail: "displacement/scalar lengths must match node count",
                    });
                }
                if !result.displacement.is_empty() {
                    displacement_buffer = Some(create_buffer_checked(
                        device,
                        "viewport_result_displacement",
                        bytemuck::cast_slice(result.displacement.as_slice()),
                        wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        max_buffer_size,
                    )?);
                }
                if !result.scalar_values.is_empty() {
                    scalar_buffer = Some(create_buffer_checked(
                        device,
                        "viewport_result_scalars",
                        bytemuck::cast_slice(result.scalar_values.as_slice()),
                        wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        max_buffer_size,
                    )?);
                    scalar_count = u32::try_from(result.scalar_values.len()).map_err(|_| {
                        GpuBufferError::BufferLimit {
                            resource: "viewport_result_scalars",
                            required_bytes: u64::MAX,
                            limit_bytes: max_buffer_size,
                        }
                    })?;
                }
            }
            let (highlight_triangles, highlight_lines) =
                build_highlight_buffers(device, frame, chunk_limit, max_buffer_size)?;
            self.vertex_buffer = vertex_buffer;
            self.index_buffers = index_buffers;
            self.result_displacement_buffer = displacement_buffer;
            self.result_scalar_buffer = scalar_buffer;
            self.result_scalar_count = scalar_count;
            self.result_active = frame.result.is_some()
                && self.result_displacement_buffer.is_some()
                && self.result_scalar_buffer.is_some()
                && self.result_scalar_count > 0;
            self.highlight_triangle_buffers = highlight_triangles;
            self.highlight_line_buffers = highlight_lines;
            self.chunked_batches.clear();
            self.chunked_key = None;
            self.highlight_key = Some((frame.revision, frame.highlight));
            self.loaded_revision = Some(frame.revision);
            self.displacement_key = frame
                .result
                .as_ref()
                .map(|result| (frame.revision, result.result_revision));
            self.scalar_key = frame.result.as_ref().map(|result| {
                (
                    frame.revision,
                    result.result_revision,
                    result.field_revision,
                )
            });
        }

        if plan.packed_batches {
            let key = batch_key(frame);
            if self.chunked_key != Some(key) {
                let batches = build_chunked_batches(device, frame, chunk_limit, max_buffer_size)?;
                self.chunked_batches = batches;
                self.chunked_key = Some(key);
                self.result_active = false;
            }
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
            return Ok(());
        }

        if let Some(result) = &frame.result {
            let node_count = frame.scene.positions.len();
            if result.displacement.len() != node_count || result.scalar_values.len() != node_count {
                return Err(GpuBufferError::InvalidData {
                    resource: "result buffers",
                    detail: "displacement/scalar lengths must match node count",
                });
            }
            let displacement_key = (frame.revision, result.result_revision);
            let scalar_key = (
                frame.revision,
                result.result_revision,
                result.field_revision,
            );
            let need_displacement = self.displacement_key != Some(displacement_key);
            let need_scalar = self.scalar_key != Some(scalar_key);
            let mut new_displacement = None;
            let mut new_scalar = None;
            let mut new_scalar_count = self.result_scalar_count;
            if need_displacement && !result.displacement.is_empty() {
                new_displacement = Some(create_buffer_checked(
                    device,
                    "viewport_result_displacement",
                    bytemuck::cast_slice(result.displacement.as_slice()),
                    wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    max_buffer_size,
                )?);
            }
            if need_scalar {
                if result.scalar_values.is_empty() {
                    new_scalar_count = 0;
                } else {
                    new_scalar = Some(create_buffer_checked(
                        device,
                        "viewport_result_scalars",
                        bytemuck::cast_slice(result.scalar_values.as_slice()),
                        wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        max_buffer_size,
                    )?);
                    new_scalar_count = u32::try_from(result.scalar_values.len()).map_err(|_| {
                        GpuBufferError::BufferLimit {
                            resource: "viewport_result_scalars",
                            required_bytes: u64::MAX,
                            limit_bytes: max_buffer_size,
                        }
                    })?;
                }
            }
            if need_displacement {
                self.result_displacement_buffer = new_displacement;
                self.displacement_key = Some(displacement_key);
            }
            if need_scalar {
                self.result_scalar_buffer = new_scalar;
                self.result_scalar_count = new_scalar_count;
                self.scalar_key = Some(scalar_key);
            }
            self.result_active = self.result_displacement_buffer.is_some()
                && self.result_scalar_buffer.is_some()
                && self.result_scalar_count > 0;
        } else {
            self.result_displacement_buffer = None;
            self.result_scalar_buffer = None;
            self.result_scalar_count = 0;
            self.result_active = false;
            self.displacement_key = None;
            self.scalar_key = None;
        }

        let highlight_key = (frame.revision, frame.highlight);
        if self.highlight_key != Some(highlight_key) {
            let (triangles, lines) =
                build_highlight_buffers(device, frame, chunk_limit, max_buffer_size)?;
            self.highlight_triangle_buffers = triangles;
            self.highlight_line_buffers = lines;
            self.highlight_key = Some(highlight_key);
        }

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
        Ok(())
    }

    fn draw(&self, render_pass: &mut wgpu::RenderPass<'static>) {
        render_pass.set_bind_group(0, &self.bind_group, &[]);
        if !self.chunked_batches.is_empty() {
            for batch in &self.chunked_batches {
                if batch.has_result
                    && let (Some(scalars), Some(displacement)) =
                        (&batch.scalar_buffer, &batch.displacement_buffer)
                {
                    render_pass.set_pipeline(&self.result_pipeline);
                    render_pass.set_vertex_buffer(0, batch.position_buffer.slice(..));
                    render_pass.set_vertex_buffer(1, scalars.slice(..));
                    render_pass.set_vertex_buffer(2, displacement.slice(..));
                    render_pass.set_index_buffer(
                        batch.index_buffer.buffer.slice(..),
                        wgpu::IndexFormat::Uint32,
                    );
                    render_pass.draw_indexed(0..batch.index_buffer.count, 0, 0..1);
                } else {
                    render_pass.set_pipeline(&self.mesh_pipeline);
                    render_pass.set_vertex_buffer(0, batch.position_buffer.slice(..));
                    render_pass.set_index_buffer(
                        batch.index_buffer.buffer.slice(..),
                        wgpu::IndexFormat::Uint32,
                    );
                    render_pass.draw_indexed(0..batch.index_buffer.count, 0, 0..1);
                }
            }
            return;
        }
        let Some(vertex_buffer) = &self.vertex_buffer else {
            return;
        };
        if !self.index_buffers.is_empty() {
            if self.result_active
                && let (Some(scalars), Some(displacement)) =
                    (&self.result_scalar_buffer, &self.result_displacement_buffer)
            {
                render_pass.set_pipeline(&self.result_pipeline);
                render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                render_pass.set_vertex_buffer(1, scalars.slice(..));
                render_pass.set_vertex_buffer(2, displacement.slice(..));
                for index_buffer in &self.index_buffers {
                    render_pass
                        .set_index_buffer(index_buffer.buffer.slice(..), wgpu::IndexFormat::Uint32);
                    render_pass.draw_indexed(0..index_buffer.count, 0, 0..1);
                }
            } else {
                render_pass.set_pipeline(&self.mesh_pipeline);
                render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                for index_buffer in &self.index_buffers {
                    render_pass
                        .set_index_buffer(index_buffer.buffer.slice(..), wgpu::IndexFormat::Uint32);
                    render_pass.draw_indexed(0..index_buffer.count, 0, 0..1);
                }
            }
        }
        if !self.highlight_triangle_buffers.is_empty() {
            render_pass.set_pipeline(&self.highlight_pipeline);
            render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            for index_buffer in &self.highlight_triangle_buffers {
                render_pass
                    .set_index_buffer(index_buffer.buffer.slice(..), wgpu::IndexFormat::Uint32);
                render_pass.draw_indexed(0..index_buffer.count, 0, 0..1);
            }
        }
        if !self.highlight_line_buffers.is_empty() {
            render_pass.set_pipeline(&self.line_pipeline);
            render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            for index_buffer in &self.highlight_line_buffers {
                render_pass
                    .set_index_buffer(index_buffer.buffer.slice(..), wgpu::IndexFormat::Uint32);
                render_pass.draw_indexed(0..index_buffer.count, 0, 0..1);
            }
            render_pass.set_pipeline(&self.occluded_line_pipeline);
            for index_buffer in &self.highlight_line_buffers {
                render_pass
                    .set_index_buffer(index_buffer.buffer.slice(..), wgpu::IndexFormat::Uint32);
                render_pass.draw_indexed(0..index_buffer.count, 0, 0..1);
            }
        }
    }
}

fn batch_key(frame: &ViewportCallback) -> (u64, u64, u64, bool) {
    let has_result = frame.result.is_some();
    let (result_revision, field_revision) = frame
        .result
        .as_ref()
        .map(|result| (result.result_revision, result.field_revision))
        .unwrap_or((0, 0));
    (frame.revision, result_revision, field_revision, has_result)
}

fn build_highlight_buffers(
    device: &wgpu::Device,
    frame: &ViewportCallback,
    chunk_limit_bytes: u64,
    max_buffer_size: u64,
) -> Result<(Vec<GpuIndexBuffer>, Vec<GpuIndexBuffer>), GpuBufferError> {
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
    Ok((
        build_index_buffers(
            device,
            "viewport_highlight_triangles",
            triangles,
            3,
            chunk_limit_bytes,
            max_buffer_size,
        )?,
        build_index_buffers(
            device,
            "viewport_highlight_lines",
            lines,
            2,
            chunk_limit_bytes,
            max_buffer_size,
        )?,
    ))
}

fn build_chunked_batches(
    device: &wgpu::Device,
    frame: &ViewportCallback,
    chunk_limit_bytes: u64,
    max_buffer_size: u64,
) -> Result<Vec<GpuChunkedBatch>, GpuBufferError> {
    let with_result = frame.result.is_some();
    if let Some(result) = &frame.result
        && (result.displacement.len() != frame.scene.positions.len()
            || result.scalar_values.len() != frame.scene.positions.len())
    {
        return Err(GpuBufferError::InvalidData {
            resource: "result buffers",
            detail: "displacement/scalar lengths must match node count",
        });
    }
    let node_capacity = node_chunk_capacity(chunk_limit_bytes, with_result)?;
    let index_capacity = index_chunk_capacity(chunk_limit_bytes)?;
    let packed = pack_triangle_batches(
        &frame.scene.positions,
        &frame.scene.triangle_indices,
        frame
            .result
            .as_ref()
            .map(|result| result.scalar_values.as_slice()),
        frame
            .result
            .as_ref()
            .map(|result| result.displacement.as_slice()),
        node_capacity,
        index_capacity,
    );
    let mut batches = Vec::with_capacity(packed.len());
    for data in packed {
        let position_buffer = create_buffer_checked(
            device,
            "viewport_batch_positions",
            bytemuck::cast_slice(&data.positions),
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            max_buffer_size,
        )?;
        let (scalar_buffer, displacement_buffer) = match (&data.scalars, &data.displacement) {
            (Some(scalars), Some(displacement)) => (
                Some(create_buffer_checked(
                    device,
                    "viewport_batch_result_scalars",
                    bytemuck::cast_slice(scalars.as_slice()),
                    wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    max_buffer_size,
                )?),
                Some(create_buffer_checked(
                    device,
                    "viewport_batch_result_displacement",
                    bytemuck::cast_slice(displacement.as_slice()),
                    wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    max_buffer_size,
                )?),
            ),
            _ => (None, None),
        };
        let has_result = scalar_buffer.is_some() && displacement_buffer.is_some();
        let count = u32::try_from(data.indices.len()).map_err(|_| GpuBufferError::BufferLimit {
            resource: "viewport_batch_indices",
            required_bytes: u64::MAX,
            limit_bytes: max_buffer_size,
        })?;
        let index_buffer = GpuIndexBuffer {
            buffer: create_buffer_checked(
                device,
                "viewport_batch_indices",
                bytemuck::cast_slice(&data.indices),
                wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                max_buffer_size,
            )?,
            count,
        };
        batches.push(GpuChunkedBatch {
            position_buffer,
            scalar_buffer,
            displacement_buffer,
            index_buffer,
            has_result,
        });
    }
    Ok(batches)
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
            gpu_error: Arc::new(Mutex::new(None)),
        };
        gpu.sync(&device, &queue, &frame).unwrap();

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

    #[test]
    fn gpu_upload_plan_chunks_buffers_over_64_mib_and_checks_limits() {
        let limit = GPU_CHUNK_LIMIT_BYTES;
        let single_node_capacity = (limit / 12) as usize;
        let plan = plan_gpu_upload(
            single_node_capacity,
            index_chunk_capacity(limit).unwrap(),
            true,
            u64::MAX,
            8,
        )
        .unwrap();
        assert_eq!(plan.node_chunks, 1);
        assert_eq!(plan.index_chunks, 1);
        assert!(!plan.packed_batches);

        let index_capacity = (limit / 4) as usize;
        let index_capacity = index_capacity - index_capacity % 3;
        let plan = plan_gpu_upload(
            single_node_capacity + 1,
            index_capacity + 3,
            true,
            u64::MAX,
            8,
        )
        .unwrap();
        assert_eq!(plan.node_chunks, 2);
        assert_eq!(plan.index_chunks, 2);
        assert!(plan.packed_batches);
        assert_eq!(plan.chunk_limit_bytes, limit);

        let index_only = plan_gpu_upload(100, index_capacity + 3, false, u64::MAX, 1).unwrap();
        assert!(!index_only.packed_batches);
        assert_eq!(index_only.index_chunks, 2);

        let too_small = plan_gpu_upload(1, 3, true, 8, 8).unwrap_err();
        assert_eq!(too_small.code(), "GPU_BUFFER_LIMIT");
        assert!(too_small.message().contains("positions"));
        let no_slots = plan_gpu_upload(1, 3, true, u64::MAX, 2).unwrap_err();
        assert_eq!(no_slots.code(), "GPU_VERTEX_BUFFER_LIMIT");
        let bad_indices = plan_gpu_upload(1, 4, false, u64::MAX, 8).unwrap_err();
        assert_eq!(bad_indices.code(), "GPU_BUFFER_INVALID");
    }

    #[test]
    #[ignore = "local/release performance benchmark; requires GPU; run cargo test -p rust-fem-gui --release --offline large_mesh_benchmark -- --ignored --nocapture"]
    fn large_mesh_benchmark() {
        use std::time::Instant;

        use rust_fem::analysis::{AnalysisReport, AnalysisResult};

        use crate::results::{ResultCache, ResultField};
        use crate::viewport::Viewport;

        let nx = 316usize;
        let ny = 317usize;
        let domain_cells = nx * ny;
        assert_eq!(domain_cells, 100_172);
        let mesh = rust_fem::mesh::structured_quad(nx, ny, 1.0, 1.0, false);
        let prep_started = Instant::now();
        let prepared = crate::mesh_prepare::prepare_mesh_view(mesh, &mut |_| {});
        let prep_ms = prep_started.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(prepared.metrics.domain_element_count, domain_cells);
        let node_count = prepared.mesh.nodes.len();
        let triangle_count = prepared.scene.render.triangle_indices.len() / 3;
        let scene_arc = Arc::clone(&prepared.scene.render);
        let mut viewport = Viewport::new();
        viewport.set_prepared_mesh(2, prepared.scene);
        viewport.fit_view([800.0, 600.0]);

        let result = AnalysisResult {
            report: AnalysisReport {
                n_nodes: node_count,
                n_elements: domain_cells,
                n_total_dof: node_count * 2,
                n_free_dof: node_count * 2,
                relative_residual: 1e-12,
                equilibrium_rel_error: 1e-13,
                max_displacement_norm: 0.001,
                reaction_sum: [0.0; 3],
            },
            u_full: (0..node_count * 2)
                .map(|index| ((index % 2) as f64) * 0.001)
                .collect(),
            reaction_forces: vec![0.0; node_count * 2],
            nodal_von_mises: (0..node_count).map(|index| index as f64 * 1e-3).collect(),
        };
        let cache_started = Instant::now();
        let cache = ResultCache::prepare_all(2, &result);
        let cache_ms = cache_started.elapsed().as_secs_f64() * 1000.0;

        let mut max_switch_ms = 0.0_f64;
        for (index, field) in ResultField::fields_for_dim(2).iter().enumerate() {
            let cached = cache.cached(*field).unwrap();
            let started = Instant::now();
            viewport.set_result_frame(
                1,
                index as u64 + 1,
                Arc::clone(&cache.displacement),
                Arc::clone(&cached.values),
                1.0,
                [cached.min, cached.max],
            );
            max_switch_ms = max_switch_ms.max(started.elapsed().as_secs_f64() * 1000.0);
        }
        let active_field = ResultField::fields_for_dim(2)[0];
        let active = cache.cached(active_field).unwrap();
        let scale_started = Instant::now();
        viewport.set_result_frame(
            1,
            10,
            Arc::clone(&cache.displacement),
            Arc::clone(&active.values),
            2.0,
            [active.min, active.max],
        );
        let scale_ms = scale_started.elapsed().as_secs_f64() * 1000.0;

        let probe_node = node_count / 2;
        let screen = viewport
            .project_result_node(probe_node, [800.0, 600.0])
            .unwrap_or([400.0, 300.0]);
        let pick_started = Instant::now();
        let mut picks = 0usize;
        for _ in 0..20 {
            if viewport.pick_result_node(screen, [800.0, 600.0]).is_some() {
                picks += 1;
            }
        }
        let pick_ms = pick_started.elapsed().as_secs_f64() * 1000.0 / 20.0;
        assert!(picks > 0, "benchmark probe pick should hit a node");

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
        let width = 1280u32;
        let height = 800u32;
        let color_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("benchmark_color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let color_view = color_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("benchmark_depth"),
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
        let render_result = ResultRenderData {
            result_revision: 1,
            field_revision: 1,
            displacement: Arc::clone(&cache.displacement),
            scalar_values: Arc::clone(&active.values),
            deform_factor: 1.0,
            color_range: [active.min as f32, active.max as f32],
        };
        let gpu_error = Arc::new(Mutex::new(None));
        let render_once = |gpu: &mut ViewportGpu, viewport: &mut Viewport| {
            let frame = ViewportCallback {
                revision: 1,
                scene: Arc::clone(&scene_arc),
                view_proj: viewport
                    .camera
                    .view_projection_matrix(width as f64 / height as f64)
                    .to_cols_f32(),
                highlight: Highlight::None,
                result: Some(render_result.clone()),
                gpu_error: Arc::clone(&gpu_error),
            };
            gpu.sync(&device, &queue, &frame).unwrap();
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("benchmark_encoder"),
            });
            {
                let mut pass = encoder
                    .begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("benchmark_pass"),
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
            queue.submit(Some(encoder.finish()));
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("device poll");
        };
        for frame in 0..3 {
            match frame % 3 {
                0 => viewport.orbit(1.0, 0.5),
                1 => viewport.pan(0.5, 0.25, [width as f64, height as f64]),
                _ => viewport.zoom(0.1),
            }
            render_once(&mut gpu, &mut viewport);
        }
        let frames = 30usize;
        let render_started = Instant::now();
        for frame in 0..frames {
            match frame % 3 {
                0 => viewport.orbit(1.0, 0.5),
                1 => viewport.pan(0.5, 0.25, [width as f64, height as f64]),
                _ => viewport.zoom(0.1),
            }
            render_once(&mut gpu, &mut viewport);
        }
        let render_elapsed = render_started.elapsed();
        let fps = frames as f64 / render_elapsed.as_secs_f64();
        println!(
            "large_mesh_benchmark: domain_cells={domain_cells} nodes={node_count} triangles={triangle_count} prep_ms={prep_ms:.2} cache_ms={cache_ms:.2} field_switch_ms={max_switch_ms:.3} scale_ms={scale_ms:.3} pick_ms={pick_ms:.3} fps={fps:.1}"
        );
        assert!(
            prep_ms <= 500.0,
            "view preparation/BVH took {prep_ms:.2} ms"
        );
        assert!(
            max_switch_ms <= 100.0,
            "field switch took {max_switch_ms:.2} ms"
        );
        assert!(scale_ms <= 100.0, "scale change took {scale_ms:.2} ms");
        assert!(pick_ms <= 50.0, "node pick averaged {pick_ms:.2} ms");
        assert!(fps >= 30.0, "render loop achieved only {fps:.1} fps");
    }

    #[test]
    fn gpu_allocation_failure_has_structured_code_and_message() {
        let error = GpuBufferError::AllocationFailed {
            resource: "viewport_result_scalars",
            bytes: 4096,
        };
        assert_eq!(error.code(), "GPU_ALLOCATION_FAILED");
        assert!(error.message().contains("viewport_result_scalars"));
        assert!(error.message().contains("4096"));
    }

    #[test]
    fn packed_batches_preserve_all_triangles_with_bounded_local_nodes() {
        let positions = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [2.0, 0.0, 0.0],
        ];
        let indices = vec![0, 1, 2, 1, 3, 2, 3, 4, 2];
        let scalars = vec![0.0, 1.0, 2.0, 3.0, 4.0];
        let displacement = vec![[0.0, 0.0, 0.0]; 5];
        let batches = pack_triangle_batches(
            &positions,
            &indices,
            Some(&scalars),
            Some(&displacement),
            4,
            6,
        );
        assert!(batches.len() >= 2);
        let mut triangles = 0;
        for batch in &batches {
            assert!(batch.positions.len() <= 4);
            assert!(batch.indices.len() <= 6);
            assert_eq!(batch.indices.len() % 3, 0);
            assert!(
                batch
                    .indices
                    .iter()
                    .all(|&i| (i as usize) < batch.positions.len())
            );
            assert_eq!(batch.scalars.as_ref().unwrap().len(), batch.positions.len());
            assert_eq!(
                batch.displacement.as_ref().unwrap().len(),
                batch.positions.len()
            );
            triangles += batch.indices.len() / 3;
        }
        assert_eq!(triangles, indices.len() / 3);
    }

    #[allow(clippy::too_many_arguments)]
    fn render_nonblack(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        gpu: &mut ViewportGpu,
        frame: &ViewportCallback,
        target_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> bool {
        gpu.sync(device, queue, frame).unwrap();
        let color_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("chunked_smoke_color"),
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
            label: Some("chunked_smoke_depth"),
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
            label: Some("chunked_smoke_encoder"),
        });
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("chunked_smoke_pass"),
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
            label: Some("chunked_smoke_readback"),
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
        rx.recv_timeout(std::time::Duration::from_secs(10))
            .expect("map callback")
            .expect("map ok");
        let pixels = slice.get_mapped_range().expect("mapped range");
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] > 0 || pixel[1] > 0 || pixel[2] > 0)
    }

    #[test]
    #[ignore = "requires a GPU adapter; run with cargo test -p rust-fem-gui --offline -- --ignored viewport_gpu_chunked_paths_offscreen"]
    fn viewport_gpu_chunked_and_packed_paths_offscreen() {
        let instance = wgpu::Instance::default();
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .expect("wgpu adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .expect("wgpu device");
        let target_format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let depth_format = wgpu::TextureFormat::Depth24Plus;
        let width = 128u32;
        let height = 96u32;

        // Packed vertex-batch path (node/result buffers over the override) and
        // index chunks on a tiny mesh.
        let mesh = rust_fem::mesh::structured_quad(2, 2, 2.0, 2.0, false);
        let scene = Scene::from_mesh(&mesh);
        let camera = Camera::initial(scene.bounds, 2, 1.0);
        let node_count = mesh.nodes.len();
        let result = ResultRenderData {
            result_revision: 1,
            field_revision: 1,
            displacement: Arc::new(vec![[0.0, 0.0, 0.0]; node_count]),
            scalar_values: Arc::new((0..node_count).map(|i| i as f32).collect()),
            deform_factor: 0.0,
            color_range: [0.0, node_count as f32],
        };
        let gpu_error = Arc::new(Mutex::new(None));
        let frame = ViewportCallback {
            revision: 1,
            scene: Arc::clone(&scene.render),
            view_proj: camera.view_projection_matrix(1.0).to_cols_f32(),
            highlight: Highlight::PhysicalGroup(0),
            result: Some(result.clone()),
            gpu_error: Arc::clone(&gpu_error),
        };
        let mut packed_gpu = ViewportGpu::new(&device, target_format, Some(depth_format), 1);
        packed_gpu.chunk_limit_override = Some(36);
        packed_gpu.sync(&device, &queue, &frame).unwrap();
        assert!(
            !packed_gpu.chunked_batches.is_empty(),
            "small override should force packed batches"
        );
        assert!(packed_gpu.chunked_batches.len() > 1);
        assert!(render_nonblack(
            &device,
            &queue,
            &mut packed_gpu,
            &frame,
            target_format,
            depth_format,
            width,
            height
        ));

        // Index-only chunk path: one vertex buffer set, multiple index buffers
        // drawn with multiple draw_indexed calls.
        let mesh2 = rust_fem::mesh::structured_quad(3, 3, 3.0, 3.0, false);
        let scene2 = Scene::from_mesh(&mesh2);
        let camera2 = Camera::initial(scene2.bounds, 2, 1.0);
        let node_count2 = mesh2.nodes.len();
        let result2 = ResultRenderData {
            result_revision: 1,
            field_revision: 1,
            displacement: Arc::new(vec![[0.0, 0.0, 0.0]; node_count2]),
            scalar_values: Arc::new(vec![0.0; node_count2]),
            deform_factor: 0.0,
            color_range: [0.0, 1.0],
        };
        let frame2 = ViewportCallback {
            revision: 1,
            scene: Arc::clone(&scene2.render),
            view_proj: camera2.view_projection_matrix(1.0).to_cols_f32(),
            highlight: Highlight::None,
            result: Some(result2),
            gpu_error: Arc::clone(&gpu_error),
        };
        let mut index_gpu = ViewportGpu::new(&device, target_format, Some(depth_format), 1);
        index_gpu.chunk_limit_override = Some(192);
        index_gpu.sync(&device, &queue, &frame2).unwrap();
        assert!(index_gpu.chunked_batches.is_empty());
        assert_eq!(index_gpu.index_buffers.len(), 2);
        let old_revision = index_gpu.loaded_revision;
        let old_index_count = index_gpu.index_buffers.len();
        // A failing sync must preserve the previous scene buffers.
        index_gpu.chunk_limit_override = Some(8);
        assert!(index_gpu.sync(&device, &queue, &frame2).is_err());
        assert_eq!(index_gpu.loaded_revision, old_revision);
        assert_eq!(index_gpu.index_buffers.len(), old_index_count);
        index_gpu.chunk_limit_override = Some(192);
        assert!(render_nonblack(
            &device,
            &queue,
            &mut index_gpu,
            &frame2,
            target_format,
            depth_format,
            width,
            height
        ));
    }
}
