import bevy_pbr::prepass::utils as prepass;
import bevy_pbr::render::{
    pbr_bindings,
    view_transformations::depth_ndc_to_view_z,
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard,apply_pbr_lighting,main_pass_post_lighting_processing},
    pbr_types::{STANDARD_MATERIAL_FLAGS_UNLIT_BIT, STANDARD_MATERIAL_FLAGS_ALPHA_MODE_ADD,
                STANDARD_MATERIAL_FLAGS_ALPHA_MODE_RESERVED_BITS},
};
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var environment_map:texture_2d<f32>;
// Mode, camera and cube flags and seekable panner offsets.
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> params:vec4f;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var specular_mask:texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var<uniform> alpha_threshold:f32;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var<uniform> frames:vec4f;
fn reflected(position:vec3f, normal:vec3f)->vec4f{
    let incident=normalize(position-view.world_position);
    var d=reflect(incident,normalize(normal));
    if (u32(params.y)&1u)!=0u {d=(view.view_from_world*vec4f(d,0.)).xyz;}
    let size=textureDimensions(environment_map,0);
    let extent=vec2u(size.x,size.y/select(1u,6u,params.y>=2.));
    var face=0u;
    var uv=vec2f(0.5);
    if params.y>=2. {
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
    if any(params.zw!=vec2f(0.)) {uv=fract(uv+params.zw);}
    let pixel=min(vec2u(clamp(uv,vec2f(0.),vec2f(1.))*vec2f(extent)),extent-1u);
    return textureLoad(environment_map,vec2i(pixel+vec2u(0u,face*extent.y)),0);
}
@fragment
fn fragment(input:VertexOutput,@builtin(front_facing) front:bool)->FragmentOutput{
    var surface=pbr_input_from_standard_material(input,front);
    var color=surface.material.base_color;
    var weight=max(frames.z,0.);
    var delta=frames.xy;
    @if(VERTEX_UVS_B) {
        if frames.z<0. {
            weight=input.uv_b.y;
            // Match the mesh UV delta. At a column break move right and back to row zero.
            delta=vec2f(frames.x*input.uv_b.x,frames.y-input.uv_b.x);
        }
    }
    if weight>0. {
        let matrix=pbr_bindings::material.uv_transform;
        var uv=(matrix*vec3f(input.uv,1.)).xy;
        if frames.z<0. { delta=(matrix*vec3f(delta,0.)).xy; }
        var tint=pbr_bindings::material.base_color;
        @if(VERTEX_COLORS)
        tint*=input.color;
        let next=textureSampleLevel(pbr_bindings::base_color_texture,pbr_bindings::base_color_sampler,uv+delta,0.);
        color=mix(color,tint*next,weight);
    }
    if alpha_threshold>0. && color.a<=alpha_threshold {discard;}
    var highlight=vec3f(0.);
    if params.x>0. {
        var env:vec4f;
        if params.x==4. {
            let size=vec2f(textureDimensions(environment_map,0));
            env=textureLoad(environment_map,vec2i(fract(input.uv+params.zw)*size),0);
        } else {
            env=reflected(input.world_position.xyz,input.world_normal);
        }
        if params.x>=3. {
            let extent=textureDimensions(specular_mask,0);
            let texel=textureLoad(specular_mask,vec2i(fract(input.uv)*vec2f(extent)),0);
            let weight=select(texel.r,texel.a,texel.a<1.);
            highlight=env.rgb*weight;
        } else if params.x==2. {color=vec4f(min(color.rgb+env.rgb,vec3f(1.)),color.a);}
        else {color=vec4f(color.rgb*env.rgb,color.a);}
    }
    color=alpha_discard(surface.material.flags,surface.material.alpha_cutoff,color);
    @if(DEPTH_PREPASS) {
        if frames.w>0. {
            let depth=prepass::prepass_depth(input.position,0u);
            if depth>0. {
                let gap=depth_ndc_to_view_z(input.position.z)-depth_ndc_to_view_z(depth);
                color.a*=smoothstep(0.,frames.w,gap);
            }
        }
    }
    surface.material.base_color=color;
    var out:FragmentOutput;
    if (surface.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT)==0u {
        // Add, screen and darken use black as their neutral texel. Light the
        // carrier once and modulate its result by the authored particle RGB.
        // An independent PBR highlight would reveal the whole billboard.
        let mode=surface.material.flags & STANDARD_MATERIAL_FLAGS_ALPHA_MODE_RESERVED_BITS;
        let modulate=mode==STANDARD_MATERIAL_FLAGS_ALPHA_MODE_ADD;
        let tint=select(vec3f(1.),color.rgb,modulate);
        if modulate {surface.material.base_color=vec4f(1.,1.,1.,color.a);}
        let lit=apply_pbr_lighting(surface);
        color=vec4f(lit.rgb*tint,lit.a);
    }
    if params.x>=3. {color=vec4f(min(color.rgb+highlight,vec3f(1.)),color.a);}
    out.color=main_pass_post_lighting_processing(surface,color);
    return out;
}
