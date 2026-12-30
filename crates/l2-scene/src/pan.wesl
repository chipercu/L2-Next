import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::globals,
    mesh_bindings::mesh,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};

@if(BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<storage> motion_indices: array<u32>;
@if(BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<storage> motions: array<vec4f>;
@if(!BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> motion: vec4f;

@fragment
fn fragment(input:VertexOutput, @builtin(front_facing) front:bool)->FragmentOutput {
    var vertex=input;
@if(VERTEX_UVS_A) {
    @if(BINDLESS)
    let slot = mesh[input.instance_index].material_and_lightmap_bind_group_slot & 0xffffu;
    @if(BINDLESS)
    let motion = motions[motion_indices[slot]];
    vertex.uv -= motion.xy * (globals.time - motion.z);
}
    var surface=pbr_input_from_standard_material(vertex,front);
    var out:FragmentOutput;
    out.color=surface.material.base_color;
    if (surface.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT)==0u {
        out.color=apply_pbr_lighting(surface);
    }
    out.color=main_pass_post_lighting_processing(surface,out.color);
    return out;
}
