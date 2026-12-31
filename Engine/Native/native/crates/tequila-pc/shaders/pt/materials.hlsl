// Runs before standard:CS_RaytracingResolve
// (32738648a576fea0): where the title keeps what its materials are made of.
//  944 material lists and constants   952 instance table
//  960 instance looks                 968 instance tint rows      976 set
#include "shared.hlsli"
#include "bind.hlsli"
[RootSignature(BOUND)]
[numthreads(1, 1, 1)]
void materials()
{
    world.Store4(944, uint4(bufferOf(0u), bufferOf(1u)));
    world.Store4(960, uint4(bufferOf(2u), bufferOf(3u)));
    // What makes surfaces glow: the state of each light, and the hour's part.
    uint2 hour = bufferOf(4u);
    ByteAddressBuffer scene = ResourceDescriptorHeap[hour.x];
    world.Store2(OFF_PATH + 484u, bufferOf(5u));
    world.Store2(OFF_PATH + 492u, uint2(scene.Load(1576u + hour.y), scene.Load(1804u + hour.y)));
    world.Store2(OFF_PATH + 568u, bufferOf(6u)); // and what is said of each
    world.Store4(OFF_WORN, uint4(bufferOf(7u), bufferOf(8u))); // what people wear, and of which cloths
    world.Store2(OFF_WORN + 16u, bufferOf(9u)); // the same of weapons
    uint2 plain = bufferOf(10u);
    ByteAddressBuffer paints = ResourceDescriptorHeap[plain.x];
    world.Store2(OFF_WORN + 24u, paints.Load2(56u + plain.y)); // the paints and marks of vehicles that have none of their own
    world.Store4(OFF_WORN + 32u, uint4(bufferOf(11u), bufferOf(12u))); // the coats of paint of vehicles, and what is painted on them
    // The map of where waves throw light, and what stretch of the world it is of ("putWaves").
    world.Store3(OFF_WORN + 48u, uint3(bufferOf(13u), wordOf(14u)));
    // How the pictures of moving signs, and the cells of sheets of pictures, lie.
    world.Store2(OFF_MOVES, bufferOf(15u));
    world.Store(OFF_MOVES + 16u, scene.Load(1544u + hour.y));
    // What the programs say of four more materials: the number (its highest bit set), then that.
    [unroll] for (uint i = 0; i < 4u; i++)
    {
        uint2 told = i & 1u ? words[4u + i / 2u].zw : words[4u + i / 2u].xy;
        if (told.x >> 31) world.Store(OFF_KINDS + (told.x & 511u) * 4u, told.y);
    }
    world.Store(976, 1u);
}
// The same before standard_inst:CS_RaytracingResolve (008f3e09ac72b1e0), which alone of
// the plain ones holds what is said of each thing of a series: 128 bytes each.
[RootSignature(BOUND)]
[numthreads(1, 1, 1)]
void series()
{
    world.Store2(OFF_MOVES + 8u, bufferOf(0u));
}
// The same before hair_bvh_resolve:CS_RaytracingResolve (bff3758517ad9142, 9f1e01df5796c330).
[RootSignature(BOUND)]
[numthreads(1, 1, 1)]
void hair()
{
    world.Store4(OFF_HAIR, uint4(bufferOf(0u), bufferOf(1u)));
    world.Store3(OFF_HAIR + 16u, uint3(bufferOf(2u), slotOf(3u)));
}
