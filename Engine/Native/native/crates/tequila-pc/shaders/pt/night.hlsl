// Runs before shadowmask:CS_TraceShadowRays_Checkerboard
// (559d9f0184e15fe3): the view, the depth and the normals when no sun pass of
// this frame has named them. Same words as "sunInputs".
#include "bind.hlsli"

[RootSignature(BOUND)]
[numthreads(1, 1, 1)]
void nightInputs()
{
    if (world.Load(808) == 1u) return;
    Bytes cam = bytesOf(0u);
    float2 size = asfloat(cam.Load2(68u));
    if (!all(size >= 64.0) || !all(size <= 8192.0)) return;
    world.Store3(800, uint3(uint2(size + 0.5), 2u));
    world.Store4(816, cam.Load4(8u));
    world.Store4(832, cam.Load4(24u));
    world.Store3(848, cam.Load3(40u));
    world.Store2(864, uint2(slotOf(1u), slotOf(2u)));
}
