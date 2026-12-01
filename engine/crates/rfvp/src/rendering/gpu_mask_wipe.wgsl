@group(0) @binding(0) var previous: texture_2d<f32>;
@group(0) @binding(1) var mask_image: texture_2d<u32>;
@group(0) @binding(2) var<uniform> params: vec4<u32>;

@vertex
fn fullscreen(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    let x = f32(vertex & 1u) * 4.0 - 1.0;
    let y = f32(vertex >> 1u) * 4.0 - 1.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn dissolve(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<u32>(position.xy);
    let mask_pixel = pixel * textureDimensions(mask_image) / textureDimensions(previous);
    let sample_alpha = textureLoad(mask_image, vec2<i32>(mask_pixel), 0).r;
    let alpha = select(
        clamp(i32(sample_alpha + params.x) - 255, 0, 255),
        select(0, 255, sample_alpha >= params.x),
        params.y != 0u
    );
    let color = textureLoad(previous, vec2<i32>(pixel), 0);
    return vec4<f32>(color.rgb, f32(alpha) / 255.0);
}
