import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard,apply_pbr_lighting,main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var environment_map:texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> flags:vec4u;

fn reflected_color(d:vec3f)->vec4f{
    let size=textureDimensions(environment_map,0);
    let extent=vec2u(size.x,size.y/flags.z);
    var face=0u;
    var uv=vec2f(0.5);
    if flags.z==6u {
        let a=abs(d);
        if a.x>=a.y && a.x>=a.z {
            face=select(1u,0u,d.x>0.);
            uv+=0.5*vec2f(select(d.z,-d.z,d.x>0.),-d.y)/a.x;
        }else if a.y>=a.z{
            face=select(3u,2u,d.y>0.);
            uv+=0.5*vec2f(d.x,select(-d.z,d.z,d.y>0.))/a.y;
        }else{
            face=select(5u,4u,d.z>0.);
            uv+=0.5*vec2f(select(-d.x,d.x,d.z>0.),-d.y)/a.z;
        }
    }else if extent.x==2u*extent.y {
        uv=vec2f(fract(0.5+atan2(d.x,d.z)/6.283185307),0.5-asin(clamp(d.y,-1.,1.))/3.141592654);
    }else{
        uv+=vec2f(d.x,-d.y)*inverseSqrt(max(8.*(1.+d.z),0.000001));
    }
    let pixel=min(vec2u(clamp(uv,vec2f(0.),vec2f(1.))*vec2f(extent)),extent-1u);
    return textureLoad(environment_map,vec2i(pixel+vec2u(0u,face*extent.y)),0);
}

@fragment
fn fragment(input:VertexOutput,@builtin(front_facing) front:bool)->FragmentOutput{
    var surface=pbr_input_from_standard_material(input,front);
    let incident=normalize(input.world_position.xyz-view.world_position);
    var ray=reflect(incident,normalize(input.world_normal));
    if flags.y!=0u {ray=(view.view_from_world*vec4f(ray,0.)).xyz;}
    let tint=reflected_color(ray);
    if flags.x==2u {surface.material.reflectance*=tint.rgb;}
    else if flags.x==0u {surface.material.base_color*=tint;}
    else {surface.material.emissive*=vec4f(tint.rgb,1.);}
    surface.material.base_color=alpha_discard(surface.material.flags,surface.material.alpha_cutoff,surface.material.base_color);
    var out:FragmentOutput;
    out.color=surface.material.base_color;
    if (surface.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT)==0u{
        out.color=apply_pbr_lighting(surface);
    }
    out.color=main_pass_post_lighting_processing(surface,out.color);
    return out;
}
