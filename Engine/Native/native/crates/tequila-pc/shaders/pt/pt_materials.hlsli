// What a ray's hit is made of, by the title's own rules: its colour, its metal and how smooth it is, and what it gives off.
//
// The rules are those of `colour.hlsli` and `rules.hlsli` (VIPT 0.3.4 by noasden, GPL-3.0, github.com/noasden/VIPT, and what was added to them here for
// each of the title's materials); this file lets the programs of this path tracer ask them. The tables they read are written down by "materials" and
// "series" of `materials.hlsl` before the title's own resolve programs run (src/render/pt.rs, `tables`).
#ifndef PT_MATERIALS_HLSLI
#define PT_MATERIALS_HLSLI

RWByteAddressBuffer world : register(u0, space3);
ByteAddressBuffer shifts : register(t0, space3);
#define PT_MATERIALS_ROOT ", UAV(u0, space=3, flags=DATA_VOLATILE), SRV(t0, space=3, flags=DATA_VOLATILE)"

// The places of `shared.hlsli` that the rules read.
#define OFF_PATH 9216u
#define OFF_UNKNOWN 10304u
#define OFF_WORN 10368u
#define OFF_CARS 12480u
#define OFF_STRANGE 13632u
#define OFF_MOVES 13904u
#define OFF_KINDS 14080u
#define wrapLinear pt_linear_wrap

// Set by who asks: how far the hit is from the eye by way of the mirror, where the ray goes, and a number by chance (which paint of a wall).
static float pt_seen_from = 0.0;
static float3 pt_ray_way = float3(0.0, 0.0, 1.0);
static float pt_chance = 0.5;
// Told by the rules of the last hit: light comes through it from behind.
static bool pt_leaf = false;

float lum(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }
uint viewOf(uint handle) {
    uint place = handle & 0x7ffffffu;
    if (place == 0u || place >= 606782u) return min(place, 606782u);
    ByteAddressBuffer words = ResourceDescriptorHeap[606784u];
    uint w = words.Load(place << 2);
    return (w >> 31) ? place : min(w & 0xfffffffu, 606782u);
}
uint shiftOf(uint slot) { return shifts.Load(slot << 2); }
uint recordWord(uint record, uint at) { return pt_hit_records.Load(record + at); }
void texcoords(uint slot, uint3 v, out float2 a, out float2 b, out float2 c, uint which = 12u) {
    ByteAddressBuffer buf = ResourceDescriptorHeap[NonUniformResourceIndex(slot)];
    uint s = shiftOf(slot), w = buf.Load(which + s);
    uint3 at = ((w >> 3) & 60u) * v + ((w >> 7) & 0x1fffffcu) + s;
    if ((w & 15u) == 2u) {
        a = asfloat(buf.Load2(at.x)); b = asfloat(buf.Load2(at.y)); c = asfloat(buf.Load2(at.z));
    } else {
        float scale = asfloat(buf.Load(124u + s));
        int3 q = int3(buf.Load(at.x), buf.Load(at.y), buf.Load(at.z));
        a = max(float2((q.x << 16) >> 16, q.x >> 16) / 32767.0, -1.0) * scale;
        b = max(float2((q.y << 16) >> 16, q.y >> 16) / 32767.0, -1.0) * scale;
        c = max(float2((q.z << 16) >> 16, q.z >> 16) / 32767.0, -1.0) * scale;
    }
}
#include "colour.hlsli"

// Twice the triangle's area in the world, by its corners as the thing has them.
float PtWorldArea(HitKey k, float3x4 worldToObject) {
    bool near = k.partition == 0u;
    if ((pt_scene_flags & (near ? PT_SCENE_FLAG_POSITIONS_NEAR : PT_SCENE_FLAG_POSITIONS_FAR)) == 0u) return 0.0;
    uint at = near ? pt_rt_near.Load(4u * k.instanceIndex) : pt_rt_far.Load(4u * k.instanceIndex);
    if (at >= PT_POSITIONS_MISSING) return 0.0;
    uint geometries = pt_rt_pool.Load(at);
    if (k.geometry >= geometries) return 0.0;
    uint tri = pt_rt_pool.Load(at + 4u * (k.geometry + 1u)) + k.primitive;
    if (tri >= pt_rt_pool.Load(at + 4u * (geometries + 1u))) return 0.0;
    uint corner = at + 4u * (geometries + 2u) + 36u * tri;
    float3 a = asfloat(pt_rt_pool.Load3(corner)), b = asfloat(pt_rt_pool.Load3(corner + 12u)), c = asfloat(pt_rt_pool.Load3(corner + 24u));
    float3x3 back = (float3x3)worldToObject;
    float area = length(mul(cross(b - a, c - a), back)) / max(abs(determinant(back)), 1e-20);
    return isfinite(area) ? area : 0.0;
}

static const uint PT_TITLE_SILENT = 0u;  // the tables are not there: nothing is known of any material
static const uint PT_TITLE_KNOWN = 1u;
static const uint PT_TITLE_NO_RULE = 2u; // nobody wrote down what this one looks like
uint PtTitleMaterial(HitKey k, uint record, uint4 head, uint vertices, uint3 verts, float2 bary, float3x4 worldToObject, inout Surface s) {
    pt_leaf = false;
    if (pt_scene_pad0 == 0u) return PT_TITLE_SILENT;
    materialHeader();
    if (!gKnown) return PT_TITLE_SILENT;
    gVb = viewOf(vertices);
    gVs = shiftOf(gVb);
    gV = verts;
    gW3 = float3(1.0 - bary.x - bary.y, bary);
    gArea = PtWorldArea(k, worldToObject);
    gShaped = gArea > 0.0;
    gFoot = max(pt_seen_from, 0.0) * inv_size.y;
    gAsk = true;
    gVarnish = false;
    float3 colour;
    // (Number 107 has neither pictures nor constants: read from place 0, it took on whatever the title had last put there, another colour each time.)
    if (recordWord(record, 64u) == 0u && recordWord(record, 96u) == 0u) return PT_TITLE_NO_RULE;
    if (!titleColour(head, record, k.instanceID, pt_chance, colour) || !all(isfinite(colour))) return PT_TITLE_NO_RULE;
    s.baseColor = clamp(colour, 0.01, 0.9);
    if (gVarnish && all(isfinite(gFinish))) {
        s.metal = saturate(gFinish.x);
        // (Smoother, the sun in it is a point that no two frames agree on.)
        s.roughness = clamp(gFinish.y, 0.15, 1.0);
    }
    int row = glowRow(head.x >> 22);
    if (row >= 0) {
        float3 Ng;
        PtGeometricNormal(k, worldToObject, pt_ray_way, Ng);
        s.Le = titleGlow(uint(row), record, k.instanceID, saturate(-dot(pt_ray_way, Ng)));
    }
    bool sheet = (head.x & 7u) == 3u || ((head.x & 256u) != 0u && ((head.x & 7u) == 0u || (head.x & 7u) == 2u));
    pt_leaf = sheet && s.baseColor.g > 1.2 * s.baseColor.b && s.baseColor.g > 0.75 * s.baseColor.r;
    return PT_TITLE_KNOWN;
}

#endif // PT_MATERIALS_HLSLI
