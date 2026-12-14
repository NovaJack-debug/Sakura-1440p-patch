struct Pc {
  m: mat4x4<f32>,
};
@group(0) @binding(0) var t0: texture_2d<f32>;
@group(0) @binding(1) var s0: sampler;

struct VsIn {
  @location(0) pos: vec3<f32>,
  @location(1) col: vec4<f32>,
  @location(2) uv: vec2<f32>,
};

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(2) screen: vec3<f32>,
  @location(0) col: vec4<f32>,
  @location(1) uv: vec2<f32>,
};

var<push_constant> pc: Pc;

@vertex
fn vs_main(v: VsIn) -> VsOut {
  var o: VsOut;
  o.pos = pc.m * vec4<f32>(v.pos, 1.0);
  o.screen = vec3<f32>(o.pos.xy * vec2<f32>(0.5,-0.5)+0.5,pc.m[2][2]);
  o.col = v.col;
  o.uv = v.uv;
  return o;
}

// @fragment
// fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
//   let tex = textureSample(t0, s0, i.uv);
//   return tex * i.col;
// }

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
  let tex = textureSample(t0, s0, i.uv);
  return tex * i.col;
}

@group(1) @binding(0) var scene: texture_2d<f32>;
@group(1) @binding(1) var scene_sampler: sampler;

// Four bilinear taps of the composed frame. Filter small changes over time,
// but immediately follow cuts between light and dark scenes.
@fragment
fn fs_history(i: VsOut) -> @location(0) vec4<f32> {
  let d = 1.0 / vec2<f32>(textureDimensions(t0));
  let r = vec2<f32>(d.x,-d.y);
  let avg = (textureSample(t0,s0,i.uv+d).rgb + textureSample(t0,s0,i.uv-d).rgb +
             textureSample(t0,s0,i.uv+r).rgb + textureSample(t0,s0,i.uv-r).rgb)*0.25;
  let y = dot(avg,vec3<f32>(0.2126,0.7152,0.0722));
  let old = textureSampleLevel(scene,scene_sampler,i.uv,0.0).r;
  let k = max(i.screen.z,smoothstep(0.14,0.42,abs(y-old)));
  return vec4<f32>(vec3<f32>(mix(old,y,k)),1.0);
}

fn coverage(uv:vec2<f32>) -> f32 { return textureSampleLevel(t0,scene_sampler,uv,0.0).a; }
fn light(uv:vec2<f32>) -> f32 { return textureSampleLevel(scene,scene_sampler,uv,0.0).r; }

@fragment
fn fs_reading(i: VsOut) -> @location(0) vec4<f32> {
  // Text graphs normally use nearest sampling. Use the linear history sampler
  // for this pass so non-integral scales retain partial pixel coverage.
  let ink = textureSampleLevel(t0,scene_sampler,i.uv,0.0);
  if ink.a > 0.999 { return vec4<f32>(ink.rgb,ink.a*i.col.a); }
  let px = 1.0 / vec2<f32>(textureDimensions(t0));
  let x = vec2<f32>(1.5*px.x,0.0);
  let y = vec2<f32>(0.0,1.5*px.y);
  let p = i.uv - 0.18*px;
  // A tent kernel with bilinear taps, followed by a smooth coverage curve.
  let axis = coverage(p+x)+coverage(p-x)+coverage(p+y)+coverage(p-y);
  let diag = coverage(p+x+y)+coverage(p-x+y)+coverage(p+x-y)+coverage(p-x-y);
  let blurred = (4.0*coverage(p)+2.0*axis+diag)/16.0;
  let shadow = 1.0-pow(1.0-clamp(blurred,0.0,1.0),8.0);
  if shadow < 0.001 { return vec4<f32>(ink.rgb,ink.a*i.col.a); }
  // All fragments belonging to a glyph use the same five backdrop samples.
  let c=i.col.yz;
  let d=vec2<f32>(2.0)/vec2<f32>(textureDimensions(scene));
  let r=vec2<f32>(d.x,-d.y);
  let bg=(4.0*light(c)+light(c+d)+light(c-d)+light(c+r)+light(c-r))*0.125;
  let fg = i.col.x;
  let contrast = (max(fg,bg)+0.05)/(min(fg,bg)+0.05);
  let weight = mix(0.92,0.15,smoothstep(1.1,7.0,contrast));
  let extra = shadow*(1.0-ink.a)*weight;
  let alpha = ink.a+extra;
  let halo = select(1.0,0.0,fg>0.18);
  return vec4<f32>((ink.rgb*ink.a+vec3<f32>(halo*extra))/max(alpha,0.00001),alpha*i.col.a);
}
