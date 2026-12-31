// Runs around sr_denoising:CS_TemporalResolve1_Alpha
// (34992f2b65a789a5): before it, takes over the glass in front of the picture and
// from where it is seen; after it, puts what glass.hlsl found into the picture of
// what it mirrors. The title goes over its glass before
// its lamps and before the gather counts the frame: "world" still holds the
// camera of the last one, so this one's is kept beside it.
// With -DWATER the same for sr_denoising:CS_TemporalResolve2_Water
// (9a33a94e28209a2f), the last step of what the title's water mirrors.
#include "shared.hlsli"
#include "bind.hlsli"
#define cbMain_d(i) (bytesOf(0u).row(i))
#ifdef WATER
#define G(at) (OFF_WATER + (at))
#else
#define G(at) (OFF_GLASS + (at))
#endif

#if defined(PUT) && defined(WATER)
[RootSignature(BOUND)]
[numthreads(8, 8, 1)]
void waterPut(uint3 id : SV_DispatchThreadID)
{
    uint2 size = world.Load2(G(16));
    if (any(id.xy >= size)) return;
    uint index = id.y * size.x + id.x, side = world.Load(G(0)) & 1u;
    // The glass goes over what the rays found (they share its place) before
    // rr/convert.rs asks for the shadows: those move to the last frame's half,
    // which nothing reads any more.
    uint2 raw = world.Load2(OFF_GLASS + 256u + PIXELS * 12u + index * 8u);
    world.Store(G(256) + ((side ^ 1u) * PIXELS + index) * 8u, raw.x == 0xffffffffu ? 0u : raw.y);
    uint2 v = world.Load2(G(256) + (side * PIXELS + index) * 8u);
    if (v.y >> 26 == 0u) return;
    bool packed = cbMain_d(42).x != 0u;
    uint slot = slotOf(packed ? 2u : 1u);
    if (slot == 0u || slot >= 999999u) return;
    RWTexture2D<float4> its = ResourceDescriptorHeap[slot];
    if (packed) its[id.xy] = asfloat(v.x).xxxx;
    else
    {
        float s = exp2(float(v.x >> 27) - 24.0);
        its[id.xy] = float4(float3(v.x & 511u, (v.x >> 9) & 511u, (v.x >> 18) & 511u) * s, 0.0);
    }
}
#elif defined(PUT)
[RootSignature(BOUND)]
[numthreads(8, 8, 1)]
void glassPut(uint3 id : SV_DispatchThreadID)
{
    uint2 size = world.Load2(G(16));
    if (any(id.xy >= size)) return;
    uint2 v = world.Load2(G(256) + PIXELS * 20u + ((world.Load(G(0)) & 1u) * PIXELS + id.y * size.x + id.x) * 8u);
    if (v.y >> 26 == 0u) return;
    if (cbMain_d(42).x != 0u) { PICTURE(RWTexture2D<float4>, itsPacked, 2u); itsPacked[id.xy] = asfloat(v.x).xxxx; }
    else
    {
        float s = exp2(float(v.x >> 27) - 24.0);
        PICTURE(RWTexture2D<float4>, itsFloat, 1u);
        itsFloat[id.xy] = float4(float3(v.x & 511u, (v.x >> 9) & 511u, (v.x >> 18) & 511u) * s, 0.0);
    }
}
#elif defined(TILES)
// Behind sr_tracing:CS_Tiling_Generate_Alpha (a14c1da4be7b9837): no tile left
// for the title's own rays through this glass.
[RootSignature(BOUND)]
[numthreads(4, 1, 1)]
void noPanes(uint3 id : SV_DispatchThreadID) { uint2 at = bufferOf(0u); RWByteAddressBuffer tilesA = ResourceDescriptorHeap[at.x]; tilesA.Store(id.x * 32u + at.y, 0u); }
#else
void newFrame(uint2 size, uint2 its);
#ifdef WATER
uint2 outSize()
{
    uint2 size = uint2(asfloat(cbMain_d(5).xy) + 0.5);
    return any(size == 0u) || size.x * size.y > PIXELS ? 0u : size;
}
// First on its own: which half is this frame's.
[RootSignature(BOUND)]
[numthreads(1, 1, 1)]
void waterBegin()
{
    uint2 size = outSize();
    newFrame(size, size);
    world.Store(G(180), 0u);
    world.Store(G(184), world.Load(0)); // whose frame it is, for rr/convert.rs
}
[RootSignature(BOUND)]
[numthreads(8, 8, 1)]
void waterInputs(uint3 id : SV_DispatchThreadID)
{
    uint2 size = outSize();
    if (any(id.xy >= size)) return;
    PICTURE(Texture2D<float4>, facing, 4u); PICTURE(Texture2D<float4>, deep, 5u);
    float d = deep.Load(int3(id.xy, 0)).x;
    uint4 v = uint4(facing.Load(int3(id.xy, 0)) * 255.0 + 0.5);
    // (128: its upper side; from below the title's stays)
    bool here = d > 0.0 && (v.w & 128u);
    world.Store2(G(256) + ((world.Load(G(0)) & 1u) * PIXELS + id.y * size.x + id.x) * 8u,
        here ? uint2(v.x | v.y << 8 | v.z << 16 | (v.w & 63u) << 24, asuint(d)) : 0u);
}
#else
[RootSignature(BOUND)]
[numthreads(8, 8, 1)]
void glassInputs(uint3 id : SV_DispatchThreadID)
{
    uint2 size = uint2(asfloat(cbMain_d(4).xy) + 0.5), its = uint2(asfloat(cbMain_d(6).xy) + 0.5);
    if (any(size == 0u) || any(its == 0u) || size.x * size.y > PIXELS) size = 0u;
    if (all(id.xy == 0u)) newFrame(size, its);
    if (any(id.xy >= size)) return;
    PICTURE(Texture2D<float4>, layer, 4u);
    float2 v = layer.Load(int3((float2(id.xy) + 0.5) / float2(size) * float2(its), 0)).xy;
    world.Store2(G(256) + PIXELS * 4u + (id.y * size.x + id.x) * 8u, asuint(v));
}
#endif
void newFrame(uint2 size, uint2 its)
{
        Bytes tone = bytesOf(2u), view = bytesOf(3u);
        uint4 c8 = view.Load4(8u), c24 = view.Load4(24u); uint3 c40 = view.Load3(40u);
        // The last frame's, to find again what it showed.
        float3 x = asfloat(world.Load3(G(32))), y = asfloat(world.Load3(G(48))), z = asfloat(world.Load3(G(64)));
        [unroll] for (uint i = 0; i < 4u; i++) world.Store4(G(96) + i * 16u, world.Load4(G(32) + i * 16u));
        // The title's way from this frame's places to the last one's picture
        // says how far the camera went in between.
        float4 went = asfloat(bytesOf(1u).row(29));
        float3 step_ = x * went.x + y * went.y + z * went.w;
        bool known = all(isfinite(step_)) && dot(step_, step_) < 400.0;
        if (!known) step_ = 0.0;
        bool lampsNow = world.Load(92) == world.Load(0);
        world.Store4(G(32), uint4(c8.z, c24.y, c40.x, tone.Load(4u)));
        world.Store4(G(48), uint4(c8.w, c24.z, c40.y, 0u));
        world.Store4(G(64), uint4(c24.x, c24.w, c40.z, 0u));
        uint3 at_ = asuint(asfloat(world.Load3(80)) + (lampsNow ? 0.0 : step_));
#ifdef WATER
        // The gather may have counted this frame before the water: then its
        // camera is this one, to the bit.
        uint had = OFF_CAM + (world.Load(0) & 1u) * 96u;
        bool counted = all(world.Load3(had) == uint3(c8.z, c24.y, c40.x)) && all(world.Load3(had + 16u) == uint3(c8.w, c24.z, c40.y))
            && all(world.Load3(had + 32u) == uint3(c24.x, c24.w, c40.z));
        if (counted) at_ = world.Load3(had + 48u);
#endif
        world.Store4(G(80), uint4(at_, 0u));
        world.Store4(G(192), uint4(asuint(step_), known));
        world.Store2(G(160), c8.xy);
        world.Store(G(0), world.Load(G(0)) + 1u);
        world.Store2(G(16), size);
        // How many of its pixels are glass; the last frame's for the log.
        uint many = world.Load(G(176));
        world.Store(G(176), 0u);
#ifdef WATER
        world.Store(OFF_PATH + 460u, many + world.Load(G(180)));
        world.Store(OFF_PATH + 500u, size.x | size.y << 16 | uint(counted) << 15 | uint(lampsNow) << 31);
        MARK(14u)
#else
        world.Store4(OFF_PATH + 600u, uint4(many, size.x | size.y << 16, its.x | its.y << 16,
            uint(cbMain_d(42).x != 0u) | uint(known) << 1 | uint(world.Load(40) == world.Load(0)) << 2 | uint(lampsNow) << 3));
        world.Store(OFF_PATH + 616u, asuint(length(step_)));
        MARK(13u)
#endif
}
#endif
