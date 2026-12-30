import bevy_pbr::render::{
    mesh_view_bindings::globals,
    mesh_functions::get_tag,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard,apply_pbr_lighting,main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};
struct MixParams {
    rows: array<vec4f,6>,
    timing: array<vec4f,3>,
    modes: vec4u,
    size: vec2i,
    start: f32,
    channel: u32,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var a:texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var b:texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var mask:texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var step_table:texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var<uniform> params:MixParams;
struct Motion { ab:vec4f, mask_speed:vec2f, start:f32, selection:u32, }
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var<uniform> page:array<Motion,64>;
var<private> motion:Motion;

fn frame(i:u32,t:f32)->i32 {
    let clock=params.timing[i];
    if clock.y==0.0 {return i32((motion.selection>>(8u*(i+1u))) & 255u);}
    let n=u32(clock.y);
    let tick=u32(floor(t*clock.x));
    var step=min(tick,n-1u);
    if clock.z>=0.0 && tick>=n {
        let first=u32(clock.z);
        step=first+(tick-first)%(n-first);
    }
    return i32(textureLoad(step_table,vec2i(i32(step%64u),i32(step/64u)),0)[i]);
}
fn coords(p:vec2i,i:u32,extent:vec2u,t:f32)->vec2i{
    let x=params.rows[i*2u];
    let y=params.rows[i*2u+1u];
    let uv=(vec2f(p)+0.5)/vec2f(params.size);
    let speed=select(select(motion.ab.xy,motion.ab.zw,i==1u),motion.mask_speed,i==2u);
    let v=vec2f(x.x,y.x)*uv+vec2f(x.y,y.y)+speed*t;
    let sampled=select(fract(v),clamp(v,vec2f(0.),vec2f(1.)),vec2f(x.w,y.w)>vec2f(0.));
    let texel=min(vec2u(sampled*vec2f(extent)),extent-1u);
    if params.timing[i].y>0.0 {return vec2i(texel);}
    let power=(extent & (extent-1u))==vec2u(0u);
    let step=select(vec2u(1u),max(extent/256u,vec2u(1u)),power);
    return vec2i((texel>>firstTrailingBit(step))+((texel & (step-1u))*256u));
}
// Animated arrays have sRGB views. The original combiner uses byte arithmetic.
fn bytes(color:vec4f,i:u32)->vec4u{
    var rgb=color.rgb;
    if params.timing[i].y>0.0 {
        rgb=select(1.055*pow(rgb,vec3f(1.0/2.4))-0.055,12.92*rgb,rgb<=vec3f(0.0031308));
    }
    return vec4u(round(vec4f(rgb,color.a)*255.0));
}
// Derivatives must be taken before wrapping the UVs. Each map has its own scale.
fn lod(i:u32,extent:vec2u,dx:vec2f,dy:vec2f,count:u32)->i32{
    let size=vec2f(extent)*vec2f(params.rows[i*2u].x,params.rows[i*2u+1u].x);
    let x=dx*size;
    let y=dy*size;
    let footprint=max(dot(x,x),dot(y,y));
    return i32(clamp(floor(0.5*log2(max(1.,footprint))+0.5),0.,f32(count-1u)));
}
var<private> levels:vec3i;
fn mixed_pixel(pos:vec2i,frames:vec3i,seconds:f32)->vec4f{
    let size=params.size;
    let modes=params.modes;
    let p=select(select(pos,size-1,pos<vec2i(0)),vec2i(0),pos>=size);
    let x=bytes(textureLoad(a,coords(p,0u,textureDimensions(a,levels.x),seconds),frames.x,levels.x),0u);
    let y=bytes(textureLoad(b,coords(p,1u,textureDimensions(b,levels.y),seconds),frames.y,levels.y),1u);
    var m=vec4u(255u);
    if (modes.w & 2u)==0u {
        m=bytes(textureLoad(mask,coords(p,2u,textureDimensions(mask,levels.z),seconds),frames.z,levels.z),2u);
    }
    let weight=select(m.a,255u-m.a,(motion.selection & 1u)!=0u);
    var color=x.rgb;
    switch modes.x {
        case 1u: { color=y.rgb; }
        case 2u: { color=(x.rgb*y.rgb+127u)/255u; }
        case 3u: { color=x.rgb+y.rgb; }
        case 4u: { color=max(x.rgb,y.rgb)-y.rgb; }
        case 5u: { color=(x.rgb*(255u-weight)+y.rgb*weight+127u)/255u; }
        case 6u: { color=x.rgb+y.rgb*weight/255u; }
        case 7u: { color=m.rgb; }
        default: {}
    }
    var alpha=x.a;
    switch modes.y {
        case 0u: { alpha=weight; }
        case 1u: { alpha=x.a*y.a/255u; }
        case 2u: { alpha=min(x.a+y.a,255u); }
        case 4u: { alpha=y.a; }
        case 5u: { alpha=255u; }
        default: {}
    }
    let rgb=vec3f(min(color*modes.z,vec3u(255u)))/255.0;
    let linear=select(pow((rgb+0.055)/1.055,vec3f(2.4)),rgb/12.92,rgb<=vec3f(0.04045));
    return vec4f(linear,f32(alpha)/255.0);
}
@fragment
fn fragment(input:VertexOutput,@builtin(front_facing) front:bool)->FragmentOutput{
    motion=page[get_tag(input.instance_index)];
    var surface=pbr_input_from_standard_material(input,front);
@if(VERTEX_UVS_A) {
    let size=params.size;
    let seconds=max(0.0,globals.time-motion.start);
    let frames=vec3i(frame(0u,seconds),frame(1u,seconds),frame(2u,seconds));
    var source=input.uv;
    @if(VERTEX_UVS_B) { if params.channel!=0u {source=input.uv_b;} }
    let dx=dpdx(source);
    let dy=dpdy(source);
    levels=vec3i(lod(0u,textureDimensions(a,0),dx,dy,textureNumLevels(a)),
                 lod(1u,textureDimensions(b,0),dx,dy,textureNumLevels(b)),
                 lod(2u,textureDimensions(mask,0),dx,dy,textureNumLevels(mask)));
    let scaled=source*vec2f(size);
    let uv=scaled-floor(source)*vec2f(size)-0.5;
    let start=vec2i(floor(uv));
    let t=round(fract(uv)*256.0)/256.0;
    let top=mix(mixed_pixel(start,frames,seconds),mixed_pixel(start+vec2i(1,0),frames,seconds),t.x);
    let bottom=mix(mixed_pixel(start+vec2i(0,1),frames,seconds),mixed_pixel(start+vec2i(1,1),frames,seconds),t.x);
    surface.material.base_color*=mix(top,bottom,t.y);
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