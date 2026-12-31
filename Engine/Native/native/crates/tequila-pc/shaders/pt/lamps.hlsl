// Runs before indirect_light_probes:CS_IrradianceCache_Shade
// (a53a7977fe762268): copies the title's live lights, sun and sky, with the
// title's own views and constants, into the private buffer.
#include "shared.hlsli"
#include "bind.hlsli"

#define cbView(i) (bytesOf(0u).row(i))
#define cbSky(i) (bytesOf(1u).row(i))
#define cbCloud(i) (bytesOf(2u).row(i))
#define FRAME(o) (bytesOf(7u).Load(o))
#define FRAMEF(o) (asfloat(FRAME(o)))
// The grid is a view of its own kind, or lies with the heap's bytes.
uint gridWord(uint i)
{
    if (wordOf(9u) >> 31u) return bytesOf(9u).Load(i << 2u);
    Buffer<float4> grid = ResourceDescriptorHeap[slotOf(9u)];
    return asuint(grid[i].x);
}

[RootSignature(BOUND)]
[numthreads(1, 1, 1)]
void lampsBegin()
{
    world.Store4(OFF_MASK, 0);
    world.Store4(OFF_MASK + 16, 0);
    world.Store(76, 0);
    [unroll] for (uint i = 0; i < 28; i++) world.Store4(OFF_LOOK + i * 16u, 0);
}

// Union of the light masks of every cell of the title's world light grid.
[RootSignature(BOUND)]
[numthreads(64, 1, 1)]
void lampsMask(uint3 id : SV_DispatchThreadID)
{
    uint n = min(FRAME(1772), 64u);
    uint cells = 6u * n * n * n;
    uint used[8] = { 0, 0, 0, 0, 0, 0, 0, 0 };
    for (uint c = id.x; c < cells; c += 4096u)
    {
        uint first = gridWord(c * 8u);
        used[0] |= first & 0xffffff00u;
        uint more = first & 127u;
        while (more)
        {
            uint j = firstbitlow(more);
            more &= more - 1u;
            used[j + 1u] |= gridWord(c * 8u + j + 1u);
        }
    }
    [unroll] for (uint k = 0; k < 8; k++)
        if (used[k]) world.InterlockedOr(OFF_MASK + 4u * k, used[k]);
}

uint lightWord(uint at) { return bytesOf(6u).Load(at); }

[RootSignature(BOUND)]
[numthreads(64, 1, 1)]
void lampsCopy(uint3 id : SV_DispatchThreadID)
{
    uint bit = id.x;
    if (bit == 0)
    {
        float3 cam = -asfloat(cbView(12).xyz);
        world.Store4(80, uint4(asuint(cam), world.Load(0)));
        Bytes sunBuf = bytesOf(4u);
        PICTURE(Texture1D<float4>, airLut, 12u);
        float3 dir = -asfloat(sunBuf.Load3(288));
        float3 col = asfloat(sunBuf.Load3(316));
        float factor = asfloat(bytesOf(5u).Load(180));
        float3 air = airLut.SampleLevel(linearClamp, exp2(0.25 * log2(0.000125 * max(cam.z, 1.0))), 0.0).xyz;
        float3 e = col * factor * air * FRAMEF(1808);
        bool ok = all(isfinite(dir)) && abs(dot(dir, dir) - 1.0) < 0.05 && all(isfinite(e)) && any(e > 0.0);
        world.Store4(48, uint4(asuint(ok ? normalize(dir) : float3(0, 0, 1)), ok ? 1u : 0u));
        world.Store3(64, asuint(ok ? max(e, 0.0) : float3(0, 0, 0)));
        world.Store4(320, cbCloud(33)); world.Store4(336, cbCloud(34)); world.Store4(352, cbCloud(35));
        float2 thick = asfloat(bytesOf(7u).Load2(580u));
        bool known = all(isfinite(asfloat(cbCloud(33)))) && all(isfinite(asfloat(cbCloud(34)))) && all(isfinite(asfloat(cbCloud(35))))
                  && any(asfloat(cbCloud(33).xyz) != 0.0) && all(isfinite(thick));
        world.Store3(368, uint3(asuint(thick), known ? 1u : 0u));
        world.Store4(OFF_STORED, uint4(bufferOf(7u), bufferOf(15u)));
        world.Store4(OFF_STORED + 16u, uint4(wordOf(14u) >> 31u ? bufferOf(14u) : uint2(slotOf(14u), 0xffffffffu), slotOf(16u), bytesOf(3u).Load(8)));
        world.Store(OFF_STORED + 32u, world.Load(0));
    }
    if (bit < 8u || !(world.Load(OFF_MASK + 4u * (bit >> 5)) & (1u << (bit & 31u)))) return;
    uint at = (bit - 8u) << 9;
    uint w16 = lightWord(at + 16), w24 = lightWord(at + 24);
    float3 pos = float3(asfloat(lightWord(at)), asfloat(lightWord(at + 4)), asfloat(lightWord(at + 8)));
    uint w12 = lightWord(at + 12), w20 = lightWord(at + 20), w28 = lightWord(at + 28);
    uint w32 = lightWord(at + 32), w36 = lightWord(at + 36), w44 = lightWord(at + 44);
    float3 dir = float3(f16tof32(w20), f16tof32(w20 >> 16), f16tof32(w24 & 65535u));
    float3 side = float3(f16tof32(w32), f16tof32(w32 >> 16), f16tof32(w36 & 65535u));
    dir *= rsqrt(max(dot(dir, dir), 1e-20));
    side *= rsqrt(max(dot(side, side), 1e-20));
    uint type = w24 >> 30;
    float4 colour = asfloat(bytesOf(8u).Load4((w16 & 511u) << 4));
    // The light it gives, and the share of it the title lets bounce.
    float power = asfloat(lightWord(at + 88)), bounce = f16tof32(32736u & (w16 >> 17)) * FRAMEF(1788);
    if ((w24 & 0x20000u) || (lightWord(at + 108) & 0x1000000u) || !(bounce > 0.0) || !isfinite(bounce)) bounce = 0.0;
    float3 rgb = colour.rgb * colour.a * power;
    float a = f16tof32(w44 & 65535u), b = f16tof32(w44 >> 16);
    float r2 = type == 3u ? 4.0 * a * b : a * a;
    if (!all(isfinite(rgb)) || !all(isfinite(pos)) || !(lum(rgb) * r2 > 0.0)) return;
    // The same lamp in the last frame: was it as bright?
    float3 whole = pos + asfloat(cbView(12).xyz) * -1.0;
    uint kept = OFF_OLD + (bit - 8u) * 32u;
    uint4 was = world.Load4(kept), glow = world.Load4(kept + 16u);
    world.Store4(kept, uint4(asuint(whole), world.Load(0)));
    world.Store4(kept + 16u, uint4(asuint(max(rgb, 0.0)), 0u));
    // (not those of vehicles: a car that passes changes nothing on most of what is
    // in sight, and all the light known there was forgotten each time one did)
    if (!(w24 & 0xC20000u) && was.w + 1u >= world.Load(0) && distance(asfloat(was.xyz), whole) < 0.5)
    {
        float3 old = asfloat(glow.xyz);
        float part = lum(max(old, rgb)) * r2 / (dot(pos, pos) + 9.0), gone = lum(abs(old - rgb)) * r2 / (dot(pos, pos) + 9.0);
        // Each counts by its share, in steps that cannot overflow.
        float shown = part * asfloat(world.Load(28)) / max(asfloat(world.Load(124)), 1e-6);
        uint size = isfinite(shown) ? uint(clamp(shown * 4096.0, 0.0, 1e6)) : 0u;
        world.InterlockedAdd(984, uint(saturate(gone / max(part, 1e-20)) * float(size)));
        world.InterlockedAdd(988, size);
    }
    // The picture of its beam is ours to read, but for the flat ones. Those of
    // vehicles, by the title's own mark, stay with it: their beams are made to
    // reach far, and their own bodies must not shade them.
    uint beam = lightWord(at + 48) & 0xffffffu;
    bool keep = (beam != 0u && type == 3u) || (w24 & 0xC20000u);
    uint slot;
    world.InterlockedAdd(76, 1u, slot);
    uint to = OFF_LAMP + slot * LAMP_SIZE;
    world.Store4(to, uint4(asuint(pos), asuint(f16tof32(w12 & 65535u))));
    world.Store4(to + 16, uint4(asuint(max(rgb, 0.0)), type));
    world.Store4(to + 32, uint4(asuint(dir), asuint(r2)));
    world.Store4(to + 48, uint4(lightWord(at + 56), asuint(f16tof32(lightWord(at + 60) & 65535u)), w28, lightWord(at + 92)));
    // Its number, its gleam's strength; a mark to know it by, the lowest bit
    // for those that throw a picture: the title keeps those. The next bit is
    // for the others it kept this frame ("lampsSame").
    world.Store4(to + 64, uint4(w44, lightWord(at + 68), bit - 8u,
                                lampMark(w12, w16, w24, w28, w44) | (keep ? 1u : 0u)));
    world.Store4(OFF_BEAM + slot * 32u, uint4(beam, lightWord(at + 52), lightWord(at + 100), lightWord(at + 64)));
    world.Store2(OFF_BEAM + slot * 32u + 16u, uint2(lightWord(at + 40), lightWord(at + 112)));
    world.Store4(to + 80, uint4(asuint(side), asuint(lum(rgb) * r2)));
    // Rooms keep their lamps in by planes, not by walls: the title's own rule.
    uint planes = (w24 & 0x1000000u) ? min(lightWord(at + 60) >> 24, 11u) : 0u, clip = OFF_CLIP + slot * 256u;
    uint w64 = lightWord(at + 64), w72 = lightWord(at + 72), w76 = lightWord(at + 76);
    world.Store3(clip, uint3(planes | ((w24 & 0x9000000u) == 0x9000000u ? 256u : 0u) | ((w24 & 0x4000000u) ? 512u : 0u)
                             | ((w24 & 0x20000u) ? 1024u : 0u) | ((w24 & 0x40000u) ? 2048u : 0u) | (f32tof16(min(bounce, 1000.0)) << 16),
                             asuint(1.0 / max(power * r2, 1e-12)), (w72 >> 16) | ((w76 >> 24) << 16) | (w64 & 0xff000000u)));
    // The picture of what shines in it, seen in its highlight: which, how much
    // the light itself takes of it, how many sizes of it; where it lies on it.
    uint seen = w76 & 0xffffffu;
    world.Store4(clip + 192u, uint4(seen, ((lightWord(at + 84) >> 9) & 255u) | (((w16 >> 18) & 15u) << 8), lightWord(at + 116), lightWord(at + 120)));
    [loop] for (uint k = 0; k < planes; k++)
        world.Store4(clip + 16u + k * 16u, uint4(lightWord(at + 160u + k * 32u), lightWord(at + 164u + k * 32u), lightWord(at + 168u + k * 32u), lightWord(at + 172u + k * 32u)));
    [unroll] for (uint f = 0; f < 11u; f++)
        if (w24 & (0x20000u << f)) world.InterlockedAdd(OFF_LOOK + f * 4u, 1u);
    if (w72 & 1023u) world.InterlockedAdd(OFF_LOOK + 44u, 1u);
    if (keep) world.InterlockedAdd(OFF_LOOK + 48u, 1u);
    if (bounce <= 0.0) world.InterlockedAdd(OFF_LOOK + 52u, 1u);
    if (!(lightWord(at + 96) >> 24)) world.InterlockedAdd(OFF_LOOK + 56u, 1u);
    if (type == 3u) world.InterlockedAdd(OFF_LOOK + 60u, 1u);
    if (slot < 12u)
    {
        world.Store4(OFF_LOOK + 64u + slot * 32u, uint4(type | (w24 & 0xffff0000u & 0x3fffffffu), asuint(a), asuint(b), asuint(power)));
        world.Store4(OFF_LOOK + 80u + slot * 32u, uint4(asuint(f16tof32(w72 >> 16)), asuint(bounce), w72 & 1023u, asuint(length(pos))));
    }
}

// The sky a ray that leaves the scene finds. The title has two pictures of it:
// one in all directions, and one for each stretch of the world, which it takes
// only for what lies more than 100 m away. Ours start near the camera: the first
// alone, or the light would jump as the camera goes from one stretch to the next.
float3 skyFrom(float3 d)
{
    PICTURE(TextureCube<float4>, skyCube, 13u);
    float3 v = skyCube.SampleLevel(linearClamp, d, 0.0).rgb * (asfloat(bytesOf(3u).Load(8)) * FRAMEF(1832));
    return all(isfinite(v)) ? max(v, 0.0) : 0.0;
}
// For the log: what the other picture has overhead where the camera is.
float skyHere()
{
    uint tiles = cbSky(173).w, res = cbSky(177).x;
    float reach = asfloat(cbSky(174).x);
    if (tiles == 0u || res == 0u || !(reach > 0.0)) return 0.0;
    int2 cell = int2(floor(float(tiles) * (-asfloat(cbView(12).xy) / reach + 1.0)));
    cell -= int2(floor(float2(cell) / float(tiles))) * int(tiles);
    PICTURE(Texture2D<float4>, skyAtlas, 10u);
    return lum(skyAtlas.SampleLevel(linearClamp, (float2(cell) + 0.5) / float(tiles), 0.0).rgb) * asfloat(bytesOf(3u).Load(8)) * FRAMEF(1832);
}

// Fine enough for a mirror.
[RootSignature(BOUND)]
[numthreads(8, 8, 1)]
void skyFine(uint3 id : SV_DispatchThreadID)
{
    float3 d = octDecode((float2(id.xy) + 0.5) / float(FINE_N));
    if (d.z < -0.05) return;
    world.Store2(OFF_FINE + (id.y * FINE_N + id.x) * 8u, packHalf4(skyFrom(normalize(float3(d.xy, max(d.z, 0.004)))), 0.0));
}

[RootSignature(BOUND)]
[numthreads(8, 8, 1)]
void sky(uint3 id : SV_DispatchThreadID)
{
    float3 d = octDecode((float2(id.xy) + 0.5) / float(SKY_N));
    float3 v = skyFrom(normalize(float3(d.xy, max(d.z, 0.01))));
    world.Store2(OFF_SKY + (id.y * SKY_N + id.x) * 8u, packHalf4(v, 0.0));
    if (any(id.xy != 0u)) return;
    world.Store(96, world.Load(0));
    world.Store4(OFF_PATH + 620u, uint4(min(cbSky(173).w, 65535u) | min(cbSky(177).x, 65535u) << 16, cbSky(174).x,
        f32tof16(lum(skyFrom(float3(0.0, 0.0, 1.0)))) | f32tof16(skyHere()) << 16, f32tof16(FRAMEF(1820)) | f32tof16(FRAMEF(1824) * 0.01) << 16));
}

// The shadow the clouds throw, as the title's own light passes sample it.
[RootSignature(BOUND)]
[numthreads(8, 8, 1)]
void clouds(uint3 id : SV_DispatchThreadID)
{
    PICTURE(Texture2D<float4>, cloudMap, 11u);
    float3 v = cloudMap.SampleLevel(linearClamp, (float2(id.xy) + 0.5) / float(CLOUD_N), 1.0).xyz;
    v = clamp(all(isfinite(v)) ? v : 0.0, -65000.0, 65000.0);
    world.Store2(OFF_CLOUD + (id.y * CLOUD_N + id.x) * 8u, uint2(f32tof16(v.x) | (f32tof16(v.y) << 16), f32tof16(v.z)));
}
