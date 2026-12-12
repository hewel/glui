use std::thread;

use anyhow::{Result, anyhow};
use vello::low_level::{FullShaders, ShaderId};
use vello::wgpu::{self, ComputePipeline, Device};
use vello_shaders::{ComputeShader, SHADERS};

pub(super) struct Pipeline {
    pub compute: ComputePipeline,
    pub layout: wgpu::BindGroupLayout,
}

fn compile(device: &Device, shader: &ComputeShader<'_>) -> Pipeline {
    // Keep wgpu's runtime bounds checks: an over-budget workgroup can still
    // issue writes before the shader's overflow flag stops the next stage.
    let label = Some(shader.name.as_ref());
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label,
        source: wgpu::ShaderSource::Wgsl(shader.wgsl.code.clone()),
    });
    let compute = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label,
        layout: None,
        module: &module,
        entry_point: None,
        // The Vello kernels initialize their own shared storage.
        compilation_options: wgpu::PipelineCompilationOptions {
            zero_initialize_workgroup_memory: false,
            ..Default::default()
        },
        cache: None,
    });
    Pipeline {
        layout: compute.get_bind_group_layout(0),
        compute,
    }
}

pub(super) fn build(device: &Device) -> Result<(FullShaders, Vec<Pipeline>)> {
    let mut sources = Vec::new();
    let mut add = |shader| {
        let id = ShaderId(sources.len());
        sources.push(shader);
        id
    };
    let shaders = FullShaders {
        fine_msaa16: Some(add(SHADERS.fine_msaa16)),
        fine_msaa8: None,
        fine_area: None,
        pathtag_is_cpu: false,
        pathtag_reduce: add(SHADERS.pathtag_reduce),
        pathtag_reduce2: add(SHADERS.pathtag_reduce2),
        pathtag_scan1: add(SHADERS.pathtag_scan1),
        pathtag_scan: add(SHADERS.pathtag_scan_small),
        pathtag_scan_large: add(SHADERS.pathtag_scan_large),
        bbox_clear: add(SHADERS.bbox_clear),
        flatten: add(SHADERS.flatten),
        draw_reduce: add(SHADERS.draw_reduce),
        draw_leaf: add(SHADERS.draw_leaf),
        clip_reduce: add(SHADERS.clip_reduce),
        clip_leaf: add(SHADERS.clip_leaf),
        binning: add(SHADERS.binning),
        tile_alloc: add(SHADERS.tile_alloc),
        path_count_setup: add(SHADERS.path_count_setup),
        path_count: add(SHADERS.path_count),
        backdrop: add(SHADERS.backdrop_dyn),
        coarse: add(SHADERS.coarse),
        path_tiling_setup: add(SHADERS.path_tiling_setup),
        path_tiling: add(SHADERS.path_tiling),
    };
    let threads = vello::RendererOptions::default()
        .num_init_threads
        .or_else(|| thread::available_parallelism().ok())
        .map_or(1, |n| n.get().min(4));
    let pipelines = if threads == 1 {
        sources.iter().map(|s| compile(device, s)).collect()
    } else {
        thread::scope(|scope| -> Result<Vec<Pipeline>> {
            let mut workers = Vec::new();
            for chunk in sources.chunks(sources.len().div_ceil(threads)) {
                workers.push(thread::Builder::new().spawn_scoped(scope, move || {
                    chunk.iter().map(|s| compile(device, s)).collect::<Vec<_>>()
                })?);
            }
            let mut pipelines = Vec::with_capacity(sources.len());
            for worker in workers {
                pipelines.extend(
                    worker
                        .join()
                        .map_err(|_| anyhow!("Vello pipeline compilation failed"))?,
                );
            }
            Ok(pipelines)
        })?
    };
    Ok((shaders, pipelines))
}
