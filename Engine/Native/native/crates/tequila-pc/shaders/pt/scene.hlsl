// Runs before CS_ScreenProbes_TraceRays..WithFar
// (f22a76fcb967ee59): notes where this frame's material records are.
#include "bind.hlsli"
[RootSignature(BOUND)]
[numthreads(1, 1, 1)]
void records()
{
    uint2 at = bufferOf(0u);
    world.Store4(32, uint4(at, world.Load(0), wordOf(0u)));
    ByteAddressBuffer b = ResourceDescriptorHeap[at.x];
    uint size; b.GetDimensions(size);
    world.Store(544, size);
    uint s = at.y;
    for (uint i = 0; i < 28; i++) world.Store(560 + 4 * i, b.Load(s + i * 116u));
}
