// What Ray Reconstruction is told of the engine's depth of field (src/render/rr_blur.rs).
//
//   dxc -T cs_6_0 -E difference -Fo blur_difference.dxil blur_guide.hlsl
//   dxc -T cs_6_0 -E tell -D TELL=1 -Fo blur_tell.dxil blur_guide.hlsl
//
// NVIDIA's guide for it (4.1.13): the luminance of the picture behind it less that of the one before it, 0 where there is none.
cbuffer Constants : register(b0) {
    uint2 extent;
    uint slow; // the light is followed no quicker than the model does by itself where the picture is blurred
};
#ifndef TELL
Texture2D<float4> before : register(t0);
Texture2D<float4> behind : register(t1);
RWTexture2D<float> guide : register(u0);

[numthreads(8, 8, 1)]
void difference(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= extent)) return;
    float3 d = behind[id.xy].rgb - before[id.xy].rgb;
    float l = (d.r + 2.0 * d.g + d.b) * 0.25;
    guide[id.xy] = isfinite(l) ? clamp(l, -65504.0, 65504.0) : 0.0;
}
#else
Texture2D<float> blur : register(t0);
RWTexture2D<float> guide : register(u0);
RWTexture2D<float> quick : register(u1);

[numthreads(8, 8, 1)]
void tell(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= extent)) return;
    guide[id.xy] = blur[id.xy];
    // (A single pixel of a blurred place may come out just as bright as it was: those around it say so too.)
    bool blurred = false;
    [unroll] for (int i = 0; i < 9; i++)
        blurred = blurred || blur[uint2(clamp(int2(id.xy) + 2 * int2(i % 3 - 1, i / 3 - 1), 0, int2(extent) - 1))] != 0.0;
    if (slow != 0u && blurred) quick[id.xy] = 0.0;
}
#endif
