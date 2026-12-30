import type {Engine} from "./surface";
type Preview=InstanceType<Engine["SurfacePreview"]>;

// Same compiled UV coefficients as the scene renderer.
export function maskedPreview(preview:Preview,w:number,h:number){
 const rows=preview.mix_parameters();if(!rows)return;
 const canvas=document.createElement("canvas");
 canvas.width=w;canvas.height=h;
 const gl=canvas.getContext("webgl2",{alpha:false,antialias:false,depth:false});
 if(!gl)return;
 const dispose=()=>gl.getExtension("WEBGL_lose_context")?.loseContext();
 try{
  const program=gl.createProgram()!;
  function attach(type:number,source:string){
   const shader=gl!.createShader(type)!;
   gl!.shaderSource(shader,source);
   gl!.compileShader(shader);
   gl!.attachShader(program,shader);
   gl!.deleteShader(shader);
  }
  attach(gl.VERTEX_SHADER,`#version 300 es
  void main(){
    vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);
    gl_Position=vec4(p*2.-1.,0.,1.);
  }`);
  attach(gl.FRAGMENT_SHADER,`#version 300 es
  precision highp float;
  precision highp int;
  precision highp usampler2D;
  uniform usampler2D baseMap,layerMap,maskMap;
  uniform vec4 rows[6];
  uniform float seconds;
  uniform uvec4 modes;
  uniform ivec2 size;
  out vec4 color;
  ivec2 uv(int layer,ivec2 extent){
    vec4 x=rows[layer*2],y=rows[layer*2+1];
    vec2 p=vec2(gl_FragCoord.x,float(size.y)-gl_FragCoord.y)/vec2(size);
    vec2 v=p*vec2(x.x,y.x)+vec2(x.y,y.y)+seconds*vec2(x.z,y.z);
    vec2 coord=mix(fract(v),clamp(v,0.,1.),greaterThan(vec2(x.w,y.w),vec2(0.)));
    return min(ivec2(coord*vec2(extent)),extent-1);
  }
  void main(){
    uvec3 a=texelFetch(baseMap,uv(0,textureSize(baseMap,0)),0).rgb;
    uvec3 b=texelFetch(layerMap,uv(1,textureSize(layerMap,0)),0).rgb;
    uvec4 m=(modes.w&2u)==0u?texelFetch(maskMap,uv(2,textureSize(maskMap,0)),0):uvec4(255u);
    uint weight=(modes.w&1u)!=0u?255u-m.a:m.a;
    uvec3 rgb=a;
    switch(modes.x){
     case 1u: rgb=b;break;
     case 2u: rgb=(a*b+127u)/255u;break;
     case 3u: rgb=a+b;break;
     case 4u: rgb=max(a,b)-b;break;
     case 5u: rgb=(a*(255u-weight)+b*weight+127u)/255u;break;
     case 6u: rgb=a+b*weight/255u;break;
     case 7u: rgb=m.rgb;break;
    }
    color=vec4(vec3(min(rgb*modes.z,uvec3(255u)))/255.,1.);
  }`);
  gl.linkProgram(program);
  if(!gl.getProgramParameter(program,gl.LINK_STATUS))throw Error(gl.getProgramInfoLog(program)??"");
  gl.useProgram(program);
  gl.disable(gl.DITHER);
  gl.uniform2i(gl.getUniformLocation(program,"size"),w,h);
  gl.uniform4fv(gl.getUniformLocation(program,"rows[0]"),rows.subarray(0,24));
  gl.uniform4uiv(gl.getUniformLocation(program,"modes"),new Uint32Array(rows.subarray(24)));
  const clock=gl.getUniformLocation(program,"seconds");
  for(const [i,name] of ["baseMap","layerMap","maskMap"].entries()){
   gl.activeTexture(gl.TEXTURE0+i);
   gl.bindTexture(gl.TEXTURE_2D,gl.createTexture());
   gl.uniform1i(gl.getUniformLocation(program,name),i);
   for(const key of [gl.TEXTURE_MIN_FILTER,gl.TEXTURE_MAG_FILTER])
     gl.texParameteri(gl.TEXTURE_2D,key,gl.NEAREST);
    const bytes=preview.mask_image(i)!;
    const view=new DataView(bytes.buffer,bytes.byteOffset);
    gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8UI,view.getUint32(0,true),view.getUint32(4,true),0,
     gl.RGBA_INTEGER,gl.UNSIGNED_BYTE,bytes.subarray(8));
  }
  if(gl.getError()!==gl.NO_ERROR){dispose();return}
  return {dispose,paint(ctx:CanvasRenderingContext2D,t:number){
   if(gl.isContextLost())return false;
   gl.uniform1f(clock,t);
   gl.drawArrays(gl.TRIANGLES,0,3);
   ctx.drawImage(canvas,0,0);
   return true;
  }};
 }catch(error){dispose();console.warn(error);return}
}
