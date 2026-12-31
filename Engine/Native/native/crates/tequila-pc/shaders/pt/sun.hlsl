// Run before two of the title's shadow passes.
// "sunRecords", on CS_RTDistantShadowTrace32_Tiled (a1b20bc47e3c9597): where
// this frame's material records are. "sunInputs", on
// CS_ShadowRenderTiledCascades (191ecaed66eea3b1): its view, depth, normals,
// light and the two targets the sun's shadow is written to.
//  776 record view, shift     784 fresh records
//  800 size, valid            816 view (44 bytes)       864 depth, normal, mask, colour
//  880 light direction        896 taken over by the gather
//  912 camera, absolute
#include "bind.hlsli"

[RootSignature(BOUND)]
[numthreads(1, 1, 1)]
void sunRecords()
{
    world.Store3(776, uint3(bufferOf(0u), 1u));
    // Trees far off cast their shade through a picture of them.
    world.Store4(9792, uint4(bufferOf(1u), bufferOf(2u)));
    world.Store(9808, world.Load(0));
}

[RootSignature(BOUND)]
[numthreads(1, 1, 1)]
void sunInputs()
{
    Bytes cam = bytesOf(0u), light = bytesOf(1u), place = bytesOf(2u);
    float2 size = asfloat(cam.Load2(68u));
    world.Store3(800, uint3(uint2(size + 0.5), 1u));
    world.Store4(816, cam.Load4(8u));
    world.Store4(832, cam.Load4(24u));
    world.Store3(848, cam.Load3(40u));
    world.Store4(864, uint4(slotOf(3u), slotOf(4u), slotOf(5u), slotOf(6u)));
    world.Store3(880, light.Load3(272u));
    world.Store3(912, asuint(-asfloat(place.Load3(192u))));
}
