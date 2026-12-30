import bevy_pbr::render::{
 forward_io::{VertexOutput, FragmentOutput},
 pbr_fragment::pbr_input_from_standard_material,
 pbr_bindings::base_color_sampler,
 pbr_functions::{alpha_discard,apply_pbr_lighting,main_pass_post_lighting_processing},
 pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};

struct Settings {
 rows: array<vec4f,6>,
 ops: vec4f,
 options: vec4f,
};
@group(3) @binding(100) var<uniform> settings: Settings;
@group(3) @binding(101) var second_map: texture_2d<f32>;
@group(3) @binding(102) var mask_map: texture_2d<f32>;
@group(3) @binding(103) var opacity_map: texture_2d<f32>;

fn coords(i:u32, p:vec3f)->vec2f {
 return vec2f(dot(settings.rows[i].xyz,p),dot(settings.rows[i+1u].xyz,p));
}

@fragment
fn fragment(vertex:VertexOutput, @builtin(front_facing) front:bool)->FragmentOutput {
 var p=pbr_input_from_standard_material(vertex,front);
 @if(VERTEX_UVS_A) {
 let uv=vec3f(vertex.uv,1.);
 let a=p.material.base_color;
 let b=textureSample(second_map,base_color_sampler,coords(0u,uv));
 let m=textureSample(mask_map,base_color_sampler,coords(2u,uv));
 let opacity=textureSample(opacity_map,base_color_sampler,coords(4u,uv));
 let weight=select(m.a,1.-m.a,settings.ops.w>0.);
 var rgb=a.rgb;
 var alpha=a.a;
 switch u32(settings.ops.x) {
 case 1u:{rgb=b.rgb;}
 case 2u:{rgb=a.rgb*b.rgb;}
 case 3u:{rgb=a.rgb+b.rgb;}
 case 4u:{rgb=a.rgb-b.rgb;}
 case 5u:{rgb=mix(a.rgb,b.rgb,weight);}
 case 6u:{rgb=a.rgb+b.rgb*weight;}
 case 7u:{rgb=m.rgb;}
 default:{}
 }
 switch u32(settings.ops.y) {
 case 0u:{alpha=weight;}
 case 1u:{alpha=a.a*b.a;}
 case 2u:{alpha=min(1.,a.a+b.a);}
 case 4u:{alpha=b.a;}
 default:{}
 }
 var color=vec4f(saturate(rgb*settings.ops.z),alpha);
 if settings.options.y>0. {color=mix(a,b,settings.options.z);}
 if settings.options.x>0. {color.a=opacity.a;}
 p.material.base_color=color;
 }
 p.material.base_color=alpha_discard(p.material.flags,p.material.alpha_cutoff,p.material.base_color);
 var out:FragmentOutput;
 if (p.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT)==0u {
 out.color=apply_pbr_lighting(p);
 }else{out.color=p.material.base_color;}
 out.color=main_pass_post_lighting_processing(p,out.color);
 return out;
}
