//! Persistent reusable `wgpu` pipelines, growable vertex/index buffers, and
//! per-slot uniform/bind-group resources for zero-allocation steady-state frames.
use super::shaders::STAGE_ALL_WGSL;
use rune::wgpu;
use std::collections::HashMap;

pub(super) const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;

/// Write `&[f32]` directly into a reusable byte scratch buffer without per-frame allocations.
pub(super) fn write_f32_buf(
    queue: &wgpu::Queue,
    buf: &wgpu::Buffer,
    data: &[f32],
    scratch: &mut Vec<u8>,
) {
    scratch.clear();
    scratch.reserve(data.len() * 4);
    for &v in data {
        scratch.extend_from_slice(&v.to_le_bytes());
    }
    if !scratch.is_empty() {
        queue.write_buffer(buf, 0, scratch);
    }
}

/// Persistent GPU vertex/index buffer that grows geometrically on demand and
/// updates in-place via `queue.write_buffer` on subsequent frames.
pub(super) struct GrowableBuf {
    buf: Option<wgpu::Buffer>,
    cap_bytes: u64,
    pub count: u32,
    usage: wgpu::BufferUsages,
    label: &'static str,
}

impl GrowableBuf {
    pub fn new(usage: wgpu::BufferUsages, label: &'static str) -> Self {
        Self {
            buf: None,
            cap_bytes: 0,
            count: 0,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            label,
        }
    }

    pub fn upload_f32(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        data: &[f32],
        elems_per_item: usize,
        scratch: &mut Vec<u8>,
    ) {
        if data.is_empty() {
            self.count = 0;
            return;
        }
        scratch.clear();
        scratch.reserve(data.len() * 4);
        for &v in data {
            scratch.extend_from_slice(&v.to_le_bytes());
        }
        self.upload_raw(device, queue, scratch, (data.len() / elems_per_item) as u32);
    }

    pub fn upload_u32(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        data: &[u32],
        scratch: &mut Vec<u8>,
    ) {
        if data.is_empty() {
            self.count = 0;
            return;
        }
        scratch.clear();
        scratch.reserve(data.len() * 4);
        for &v in data {
            scratch.extend_from_slice(&v.to_le_bytes());
        }
        self.upload_raw(device, queue, scratch, data.len() as u32);
    }

    fn upload_raw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bytes: &[u8],
        item_count: u32,
    ) {
        let needed = ((bytes.len().max(16) as u64) + 3) & !3;
        if self.buf.is_none() || needed > self.cap_bytes {
            let next_cap = needed.max(self.cap_bytes.saturating_mul(3) / 2).max(256);
            let aligned = (next_cap + 3) & !3;
            self.buf = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: aligned,
                usage: self.usage,
                mapped_at_creation: false,
            }));
            self.cap_bytes = aligned;
        }
        if let Some(ref buf) = self.buf {
            queue.write_buffer(buf, 0, bytes);
        }
        self.count = item_count;
    }

    pub fn buffer(&self) -> Option<&wgpu::Buffer> {
        if self.count == 0 {
            None
        } else {
            self.buf.as_ref()
        }
    }
}

pub(super) struct BgGpuTexture {
    pub version: u64,
    pub _tex: wgpu::Texture,
    pub view: wgpu::TextureView,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct GridKey {
    pub show_grid: bool,
    pub ground_height_bits: u32,
    pub ground_opacity_bits: u32,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct GeomKey {
    pub scene_version: u64,
    pub selected: Option<String>,
    pub show_cameras: bool,
    pub show_skeleton: bool,
    pub show_trajectories: bool,
    pub show_height_guide: bool,
    pub draft_len: usize,
}

pub(super) struct SlotTarget {
    pub width: u32,
    pub height: u32,
    pub rendered_key: (u64, u64),
    pub geom_key: Option<GeomKey>,
    pub grid_key: Option<GridKey>,
    pub sky_bg_ver: u64,
    pub _color_tex: wgpu::Texture,
    pub color_view: wgpu::TextureView,
    pub _depth_tex: wgpu::Texture,
    pub depth_view: wgpu::TextureView,
    pub blit_uniform: wgpu::Buffer,
    pub blit_bg: wgpu::BindGroup,
    pub sky_ubuf: wgpu::Buffer,
    pub sky_bg: wgpu::BindGroup,
    pub mesh_ubuf_norm: wgpu::Buffer,
    pub mesh_bg_norm: wgpu::BindGroup,
    pub mesh_ubuf_sel: wgpu::Buffer,
    pub mesh_bg_sel: wgpu::BindGroup,
    pub shadow_ubuf: wgpu::Buffer,
    pub shadow_bg: wgpu::BindGroup,
    pub shadow_norm_count: u32,
    pub shadow_sel_count: u32,
    pub line_ubuf: wgpu::Buffer,
    pub line_bg: wgpu::BindGroup,
    pub gizmo_ubuf: wgpu::Buffer,
    pub gizmo_bg: wgpu::BindGroup,
    pub norm_vb: GrowableBuf,
    pub norm_ib: GrowableBuf,
    pub sel_vb: GrowableBuf,
    pub sel_ib: GrowableBuf,
    pub grid_vb: GrowableBuf,
    pub line_vb: GrowableBuf,
    pub gizmo_tri_vb: GrowableBuf,
    pub gizmo_line_vb: GrowableBuf,
}

pub(super) struct Pipelines {
    pub sky_bgl: wgpu::BindGroupLayout,
    pub sky_pipe: wgpu::RenderPipeline,
    pub mesh_bgl: wgpu::BindGroupLayout,
    pub mesh_pipe: wgpu::RenderPipeline,
    pub shadow_bgl: wgpu::BindGroupLayout,
    pub shadow_pipe: wgpu::RenderPipeline,
    pub line_bgl: wgpu::BindGroupLayout,
    pub line_pipe: wgpu::RenderPipeline,
    pub gizmo_line_pipe: wgpu::RenderPipeline,
    pub gizmo_mesh_pipe: wgpu::RenderPipeline,
    pub blit_bgl: wgpu::BindGroupLayout,
    pub blit_shader: wgpu::ShaderModule,
    pub blit_layout: wgpu::PipelineLayout,
    pub blit_pipes: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    pub sampler: wgpu::Sampler,
    pub fallback_tex: BgGpuTexture,
}

impl Pipelines {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        wgpu::register_wgsl_compiler();
        let uniform_entry = |binding: u32, vis: wgpu::ShaderStages| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: vis,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let samp_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("stage3d_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let fallback_tex = upload_rgba_texture(device, queue, 1, 1, &[24, 26, 30, 255], 0);

        // Single consolidated WGSL shader module compiled ONCE on cold open (5x fewer Naga compiles)
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("stage3d_all"),
            source: wgpu::ShaderSource::Wgsl(STAGE_ALL_WGSL.into()),
        });
        let sky_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stage3d_sky_bgl"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                tex_entry(1),
                samp_entry(2),
            ],
        });
        let sky_layouts = [Some(&sky_bgl)];
        let sky_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stage3d_sky_pl"),
            bind_group_layouts: &sky_layouts,
            immediate_size: 0,
        });
        let sky_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("stage3d_sky_pipe"),
            layout: Some(&sky_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_sky"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(depth_state(false, wgpu::CompareFunction::Always)),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_sky"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: OFFSCREEN_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let mesh_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stage3d_mesh_bgl"),
            entries: &[uniform_entry(3, wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let mesh_layouts = [Some(&mesh_bgl)];
        let mesh_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stage3d_mesh_pl"),
            bind_group_layouts: &mesh_layouts,
            immediate_size: 0,
        });
        let mesh_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4];
        let mesh_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("stage3d_mesh_pipe"),
            layout: Some(&mesh_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_mesh"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 40,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &mesh_attrs,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(depth_state(true, wgpu::CompareFunction::Less)),
            multisample: Default::default(),
            fragment: Some(alpha_fragment(&shader, "fs_mesh")),
            multiview_mask: None,
            cache: None,
        });

        let shadow_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stage3d_shadow_bgl"),
            entries: &[uniform_entry(4, wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let shadow_layouts = [Some(&shadow_bgl)];
        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stage3d_shadow_pl"),
            bind_group_layouts: &shadow_layouts,
            immediate_size: 0,
        });
        let stencil_once = wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::Equal,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op: wgpu::StencilOperation::IncrementClamp,
        };
        let shadow_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("stage3d_shadow_pipe"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 40,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &mesh_attrs,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState {
                    front: stencil_once,
                    back: stencil_once,
                    read_mask: 0xFF,
                    write_mask: 0xFF,
                },
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: Default::default(),
            fragment: Some(alpha_fragment(&shader, "fs_shadow")),
            multiview_mask: None,
            cache: None,
        });

        let line_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stage3d_line_bgl"),
            entries: &[uniform_entry(5, wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let line_layouts = [Some(&line_bgl)];
        let line_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stage3d_line_pl"),
            bind_group_layouts: &line_layouts,
            immediate_size: 0,
        });
        let line_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4];
        let mk_line_pipe =
            |label: &str, topo: wgpu::PrimitiveTopology, cmp: wgpu::CompareFunction| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&line_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_line"),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: 28,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &line_attrs,
                        })],
                    },
                    primitive: wgpu::PrimitiveState {
                        topology: topo,
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(depth_state(false, cmp)),
                    multisample: Default::default(),
                    fragment: Some(alpha_fragment(&shader, "fs_line")),
                    multiview_mask: None,
                    cache: None,
                })
            };
        let line_pipe = mk_line_pipe(
            "stage3d_line_pipe",
            wgpu::PrimitiveTopology::LineList,
            wgpu::CompareFunction::LessEqual,
        );
        let gizmo_line_pipe = mk_line_pipe(
            "stage3d_gizmo_line_pipe",
            wgpu::PrimitiveTopology::LineList,
            wgpu::CompareFunction::Always,
        );
        let gizmo_mesh_pipe = mk_line_pipe(
            "stage3d_gizmo_mesh_pipe",
            wgpu::PrimitiveTopology::TriangleList,
            wgpu::CompareFunction::Always,
        );

        let blit_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stage3d_blit_bgl"),
            entries: &[
                uniform_entry(6, wgpu::ShaderStages::VERTEX_FRAGMENT),
                tex_entry(7),
                samp_entry(8),
            ],
        });
        let blit_shader = shader;
        let blit_layouts = [Some(&blit_bgl)];
        let blit_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stage3d_blit_pl"),
            bind_group_layouts: &blit_layouts,
            immediate_size: 0,
        });

        Self {
            sky_bgl,
            sky_pipe,
            mesh_bgl,
            mesh_pipe,
            shadow_bgl,
            shadow_pipe,
            line_bgl,
            line_pipe,
            gizmo_line_pipe,
            gizmo_mesh_pipe,
            blit_bgl,
            blit_shader,
            blit_layout,
            blit_pipes: HashMap::new(),
            sampler,
            fallback_tex,
        }
    }

    pub fn blit_pipeline(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> &wgpu::RenderPipeline {
        self.blit_pipes.entry(format).or_insert_with(|| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("stage3d_blit_pipe"),
                layout: Some(&self.blit_layout),
                vertex: wgpu::VertexState {
                    module: &self.blit_shader,
                    entry_point: Some("vs_blit"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.blit_shader,
                    entry_point: Some("fs_blit"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        })
    }
}

fn depth_state(write: bool, compare: wgpu::CompareFunction) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH_FORMAT,
        depth_write_enabled: Some(write),
        depth_compare: Some(compare),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    }
}

fn alpha_fragment<'a>(
    module: &'a wgpu::ShaderModule,
    entry: &'static str,
) -> wgpu::FragmentState<'a> {
    wgpu::FragmentState {
        module,
        entry_point: Some(entry),
        compilation_options: Default::default(),
        targets: &[Some(wgpu::ColorTargetState {
            format: OFFSCREEN_FORMAT,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })],
    }
}

pub(super) fn upload_rgba_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
    rgba: &[u8],
    version: u64,
) -> BgGpuTexture {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("stage3d_bg_tex"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: OFFSCREEN_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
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
    let view = tex.create_view(&Default::default());
    BgGpuTexture {
        version,
        _tex: tex,
        view,
    }
}

fn create_uniform(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

pub(super) fn create_sky_bg(
    device: &wgpu::Device,
    pipes: &Pipelines,
    sky_ubuf: &wgpu::Buffer,
    bg_view: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("stage3d_sky_bg"),
        layout: &pipes.sky_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: sky_ubuf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(bg_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&pipes.sampler),
            },
        ],
    })
}

pub(super) fn create_slot_target(
    device: &wgpu::Device,
    pipes: &Pipelines,
    width: u32,
    height: u32,
    bg_tex: Option<&BgGpuTexture>,
) -> SlotTarget {
    let color_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("stage3d_slot_color"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: OFFSCREEN_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let color_view = color_tex.create_view(&Default::default());
    let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("stage3d_slot_depth"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_view = depth_tex.create_view(&Default::default());

    let blit_uniform = create_uniform(device, "stage3d_blit_u", 32);
    let blit_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("stage3d_blit_bg"),
        layout: &pipes.blit_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 6,
                resource: blit_uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: wgpu::BindingResource::TextureView(&color_view),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: wgpu::BindingResource::Sampler(&pipes.sampler),
            },
        ],
    });

    let sky_ubuf = create_uniform(device, "stage3d_sky_u", 24 * 4);
    let (sky_bg_ver, bg_view) =
        bg_tex.map_or((0, &pipes.fallback_tex.view), |b| (b.version, &b.view));
    let sky_bg = create_sky_bg(device, pipes, &sky_ubuf, bg_view);

    let mesh_ubuf_norm = create_uniform(device, "stage3d_mesh_un", 44 * 4);
    let mesh_bg_norm = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("stage3d_mesh_bgn"),
        layout: &pipes.mesh_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 3,
            resource: mesh_ubuf_norm.as_entire_binding(),
        }],
    });
    let mesh_ubuf_sel = create_uniform(device, "stage3d_mesh_us", 44 * 4);
    let mesh_bg_sel = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("stage3d_mesh_bgs"),
        layout: &pipes.mesh_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 3,
            resource: mesh_ubuf_sel.as_entire_binding(),
        }],
    });
    let shadow_ubuf = create_uniform(device, "stage3d_shadow_u", 24 * 4);
    let shadow_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("stage3d_shadow_bg"),
        layout: &pipes.shadow_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 4,
            resource: shadow_ubuf.as_entire_binding(),
        }],
    });

    let line_ubuf = create_uniform(device, "stage3d_line_u", 20 * 4);
    let line_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("stage3d_line_bg"),
        layout: &pipes.line_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 5,
            resource: line_ubuf.as_entire_binding(),
        }],
    });
    let gizmo_ubuf = create_uniform(device, "stage3d_gizmo_u", 20 * 4);
    let gizmo_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("stage3d_gizmo_bg"),
        layout: &pipes.line_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 5,
            resource: gizmo_ubuf.as_entire_binding(),
        }],
    });

    SlotTarget {
        width,
        height,
        rendered_key: (u64::MAX, u64::MAX),
        geom_key: None,
        grid_key: None,
        sky_bg_ver,
        _color_tex: color_tex,
        color_view,
        _depth_tex: depth_tex,
        depth_view,
        blit_uniform,
        blit_bg,
        sky_ubuf,
        sky_bg,
        mesh_ubuf_norm,
        mesh_bg_norm,
        mesh_ubuf_sel,
        mesh_bg_sel,
        shadow_ubuf,
        shadow_bg,
        shadow_norm_count: 0,
        shadow_sel_count: 0,
        line_ubuf,
        line_bg,
        gizmo_ubuf,
        gizmo_bg,
        norm_vb: GrowableBuf::new(wgpu::BufferUsages::VERTEX, "stage3d_norm_vb"),
        norm_ib: GrowableBuf::new(wgpu::BufferUsages::INDEX, "stage3d_norm_ib"),
        sel_vb: GrowableBuf::new(wgpu::BufferUsages::VERTEX, "stage3d_sel_vb"),
        sel_ib: GrowableBuf::new(wgpu::BufferUsages::INDEX, "stage3d_sel_ib"),
        grid_vb: GrowableBuf::new(wgpu::BufferUsages::VERTEX, "stage3d_grid_vb"),
        line_vb: GrowableBuf::new(wgpu::BufferUsages::VERTEX, "stage3d_line_vb"),
        gizmo_tri_vb: GrowableBuf::new(wgpu::BufferUsages::VERTEX, "stage3d_gizmo_tri_vb"),
        gizmo_line_vb: GrowableBuf::new(wgpu::BufferUsages::VERTEX, "stage3d_gizmo_line_vb"),
    }
}
