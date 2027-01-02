//! Exact Vulkan 1.0 physical graphics limits ABI.
//! Source: Khronos VkPhysicalDeviceProperties / VkPhysicalDeviceLimits.
//! Return only capability fields needed for ordinary owned graphics.
use super::{Handle,Library,VkVoidFunction};
use crate::GpuError;
use crate::native_device::VulkanDeviceLimits;

#[repr(C)]
struct RawLimits{
    max_image_1d:u32,max_image_2d:u32,max_image_3d:u32,max_image_cube:u32,max_image_layers:u32,
    max_texel_buffer_elements:u32,max_uniform_buffer_range:u32,max_storage_buffer_range:u32,
    max_push_constants_size:u32,max_memory_allocation_count:u32,max_sampler_allocation_count:u32,
    buffer_image_granularity:u64,sparse_address_space_size:u64,
    max_bound_descriptor_sets:u32,max_per_stage_descriptor_samplers:u32,
    max_per_stage_descriptor_uniform_buffers:u32,max_per_stage_descriptor_storage_buffers:u32,
    max_per_stage_descriptor_sampled_images:u32,max_per_stage_descriptor_storage_images:u32,
    max_per_stage_descriptor_input_attachments:u32,max_per_stage_resources:u32,
    max_descriptor_set_samplers:u32,max_descriptor_set_uniform_buffers:u32,
    max_descriptor_set_uniform_buffers_dynamic:u32,max_descriptor_set_storage_buffers:u32,
    max_descriptor_set_storage_buffers_dynamic:u32,max_descriptor_set_sampled_images:u32,
    max_descriptor_set_storage_images:u32,max_descriptor_set_input_attachments:u32,
    max_vertex_input_attributes:u32,max_vertex_input_bindings:u32,
    max_vertex_input_attribute_offset:u32,max_vertex_input_binding_stride:u32,max_vertex_output_components:u32,
    max_tessellation_generation_level:u32,max_tessellation_patch_size:u32,
    max_tessellation_control_per_vertex_input_components:u32,max_tessellation_control_per_vertex_output_components:u32,
    max_tessellation_control_per_patch_output_components:u32,max_tessellation_control_total_output_components:u32,
    max_tessellation_evaluation_input_components:u32,max_tessellation_evaluation_output_components:u32,
    max_geometry_shader_invocations:u32,max_geometry_input_components:u32,max_geometry_output_components:u32,
    max_geometry_output_vertices:u32,max_geometry_total_output_components:u32,
    max_fragment_input_components:u32,max_fragment_output_attachments:u32,max_fragment_dual_src_attachments:u32,
    max_fragment_combined_output_resources:u32,max_compute_shared_memory_size:u32,
    max_compute_work_group_count:[u32;3],max_compute_work_group_invocations:u32,max_compute_work_group_size:[u32;3],
    sub_pixel_precision_bits:u32,sub_texel_precision_bits:u32,mipmap_precision_bits:u32,
    max_draw_indexed_index_value:u32,max_draw_indirect_count:u32,max_sampler_lod_bias:f32,max_sampler_anisotropy:f32,
    max_viewports:u32,max_viewport_dimensions:[u32;2],viewport_bounds_range:[f32;2],viewport_sub_pixel_bits:u32,
    min_memory_map_alignment:usize,min_texel_buffer_offset_alignment:u64,min_uniform_buffer_offset_alignment:u64,min_storage_buffer_offset_alignment:u64,
    min_texel_offset:i32,max_texel_offset:u32,min_texel_gather_offset:i32,max_texel_gather_offset:u32,
    min_interpolation_offset:f32,max_interpolation_offset:f32,sub_pixel_interpolation_offset_bits:u32,
    max_framebuffer_width:u32,max_framebuffer_height:u32,max_framebuffer_layers:u32,
    framebuffer_color_sample_counts:u32,framebuffer_depth_sample_counts:u32,framebuffer_stencil_sample_counts:u32,
    framebuffer_no_attachments_sample_counts:u32,max_color_attachments:u32,
    sampled_image_color_sample_counts:u32,sampled_image_integer_sample_counts:u32,
    sampled_image_depth_sample_counts:u32,sampled_image_stencil_sample_counts:u32,storage_image_sample_counts:u32,
    max_sample_mask_words:u32,timestamp_compute_and_graphics:u32,timestamp_period:f32,
    max_clip_distances:u32,max_cull_distances:u32,max_combined_clip_and_cull_distances:u32,discrete_queue_priorities:u32,
    point_size_range:[f32;2],line_width_range:[f32;2],point_size_granularity:f32,line_width_granularity:f32,
    strict_lines:u32,standard_sample_locations:u32,optimal_buffer_copy_offset_alignment:u64,
    optimal_buffer_copy_row_pitch_alignment:u64,non_coherent_atom_size:u64,
}

#[repr(C)]
struct RawSparseProperties{
    residency_standard_2d_block_shape:u32,residency_standard_2d_multisample_block_shape:u32,
    residency_standard_3d_block_shape:u32,residency_aligned_mip_size:u32,residency_non_resident_strict:u32,
}

#[repr(C)]
struct RawProperties{
    api_version:u32,driver_version:u32,vendor_id:u32,device_id:u32,device_type:i32,
    device_name:[std::ffi::c_char;256],pipeline_cache_uuid:[u8;16],
    limits:RawLimits,sparse_properties:RawSparseProperties,
}

#[cfg(target_pointer_width="64")]
const _:()={
    assert!(std::mem::size_of::<RawLimits>()==504);
    assert!(std::mem::offset_of!(RawProperties,limits)==296);
    assert!(std::mem::size_of::<RawProperties>()==824);
};

pub(super) fn query(library:&Library,physical:Handle)->Result<VulkanDeviceLimits,GpuError>{
    type GetProperties=unsafe extern "system" fn(Handle,*mut RawProperties);
    let get=direct_command!(library,c"vkGetPhysicalDeviceProperties","vkGetPhysicalDeviceProperties",GetProperties);
    let mut properties=std::mem::MaybeUninit::<RawProperties>::zeroed();
    // SAFETY: live graphics physical device, fully sized C-layout core
    // properties struct; all fields have primitive integer/float representations.
    let limits=unsafe{get(physical,properties.as_mut_ptr());properties.assume_init().limits};
    let timestamp_period_ns=(limits.timestamp_period.is_finite()&&limits.timestamp_period>0.0).then_some(limits.timestamp_period);
    Ok(VulkanDeviceLimits{
        max_image_dimensions:[limits.max_image_1d,limits.max_image_2d,limits.max_image_3d,limits.max_image_cube],
        max_image_array_layers:limits.max_image_layers,max_uniform_buffer_range:limits.max_uniform_buffer_range,
        max_storage_buffer_range:limits.max_storage_buffer_range,max_bound_descriptor_sets:limits.max_bound_descriptor_sets,
        max_per_stage_storage_buffers:limits.max_per_stage_descriptor_storage_buffers,max_per_stage_sampled_images:limits.max_per_stage_descriptor_sampled_images,
        max_per_stage_samplers:limits.max_per_stage_descriptor_samplers,max_per_stage_uniform_buffers:limits.max_per_stage_descriptor_uniform_buffers,max_per_stage_storage_images:limits.max_per_stage_descriptor_storage_images,max_per_stage_resources:limits.max_per_stage_resources,
        max_descriptor_set_samplers:limits.max_descriptor_set_samplers,max_descriptor_set_uniform_buffers:limits.max_descriptor_set_uniform_buffers,max_descriptor_set_storage_buffers:limits.max_descriptor_set_storage_buffers,max_descriptor_set_sampled_images:limits.max_descriptor_set_sampled_images,max_descriptor_set_storage_images:limits.max_descriptor_set_storage_images,
        max_vertex_attributes:limits.max_vertex_input_attributes,max_vertex_bindings:limits.max_vertex_input_bindings,
        max_vertex_stride:limits.max_vertex_input_binding_stride,max_vertex_attribute_offset:limits.max_vertex_input_attribute_offset,max_fragment_color_outputs:limits.max_fragment_output_attachments,
        max_compute_workgroups:limits.max_compute_work_group_count,max_compute_workgroup_size:limits.max_compute_work_group_size,
        max_compute_invocations:limits.max_compute_work_group_invocations,max_compute_shared_memory:limits.max_compute_shared_memory_size,
        max_draw_indirect_count:limits.max_draw_indirect_count,max_draw_indexed_index_value:limits.max_draw_indexed_index_value,
        max_framebuffer_extent:[limits.max_framebuffer_width,limits.max_framebuffer_height,limits.max_framebuffer_layers],
        max_color_attachments:limits.max_color_attachments,
        framebuffer_color_sample_counts:limits.framebuffer_color_sample_counts,framebuffer_depth_sample_counts:limits.framebuffer_depth_sample_counts,framebuffer_stencil_sample_counts:limits.framebuffer_stencil_sample_counts,
        sampled_image_color_sample_counts:limits.sampled_image_color_sample_counts,sampled_image_depth_sample_counts:limits.sampled_image_depth_sample_counts,
        min_uniform_buffer_offset_alignment:limits.min_uniform_buffer_offset_alignment,min_storage_buffer_offset_alignment:limits.min_storage_buffer_offset_alignment,
        optimal_buffer_copy_offset_alignment:limits.optimal_buffer_copy_offset_alignment,optimal_buffer_copy_row_pitch_alignment:limits.optimal_buffer_copy_row_pitch_alignment,
        non_coherent_atom_size:limits.non_coherent_atom_size,max_sampler_anisotropy:limits.max_sampler_anisotropy,timestamp_period_ns,
    })
}
