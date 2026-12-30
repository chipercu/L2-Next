import bevy_pbr::render::{
 forward_io::{VertexOutput, FragmentOutput},
 mesh_view_bindings::globals,
 pbr_fragment::pbr_input_from_standard_material,
 pbr_functions::{apply_pbr_lighting,main_pass_post_lighting_processing,alpha_discard},
 pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var layers:texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var frame_sampler:sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var frame_order:texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var<uniform> timing:vec4f;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var<uniform> rows:array<vec4f,2>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var<uniform> channel:u32;
@fragment
fn fragment(input:VertexOutput,@builtin(front_facing) front:bool)->FragmentOutput{
 var surface=pbr_input_from_standard_material(input,front);
 @if(VERTEX_UVS_A) {
 let t=max(0.0,globals.time-timing.w);
 let tick=u32(floor(t*timing.x));
 let count=u32(timing.y);
 var index=min(tick,count-1u);
 if timing.z>=0.0 && tick>=count {
 let start=u32(timing.z);
 index=start+(tick-start)%(count-start);
 }
 let layer=textureLoad(frame_order,vec2i(i32(index%64u),i32(index/64u)),0).r;
 var source=input.uv;
 @if(VERTEX_UVS_B) {if channel!=0u {source=input.uv_b;}}
 let uv=source*vec2f(rows[0].x,rows[1].x)+vec2f(rows[0].y,rows[1].y)+vec2f(rows[0].z,rows[1].z)*t;
 let edge=vec2f(0.5)/vec2f(textureDimensions(layers,0));
 let coords=select(uv,clamp(uv,edge,vec2f(1.0)-edge),vec2f(rows[0].w,rows[1].w)>vec2f(0.0));
 surface.material.base_color*=textureSample(layers,frame_sampler,coords,i32(layer));
 }
 surface.material.base_color=alpha_discard(surface.material.flags,surface.material.alpha_cutoff,surface.material.base_color);
 var out:FragmentOutput;
 out.color=surface.material.base_color;
 if (surface.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT)==0u{
 out.color=apply_pbr_lighting(surface);
 }
 out.color=main_pass_post_lighting_processing(surface,out.color);
 return out;
}
