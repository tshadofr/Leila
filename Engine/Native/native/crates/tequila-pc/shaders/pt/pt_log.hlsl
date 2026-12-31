// The log of the mirrors, behind pt_reflect.hlsl and only while somebody wants it (src/render/pt.rs, `Mirror`): of 64 x 32 pixels, what their rays to the
// sun meet and what surface they are. (By itself: in one program with the reflections it is more than the driver can make.)
#define PT_NO_STOCK_OUTPUT
#define PT_TITLE_MATERIALS
#include "pt_gi_shared.hlsli"

RWTexture2D<float4> traced_out : register(u0);

static const uint SPECULAR_MASK = 0xD5u;
static const float FARTHEST = 120.0;
static const uint OFF_MET = 65536u; // as pt_reflect.hlsl has them
static const uint2 MET = uint2(64u, 32u);
static uint pt_met_at = 0u;
static uint pt_leaves = 0u;

// What the ray from each of these pixels to the sun meets, by the rules of the sun's own pass (pt_sun_shadow.hlsl,
// `MeshCandidate`), and why each leaf on its way counted as solid or not. 64 bytes each.
static uint leaf_solid_layers = 0u, leaf_solid_uncut = 0u, leaf_covered = 0u, leaf_open = 0u, leaf_unknown = 0u, leaf_special = 0u;
uint LeafRule(HitKey k, float2 bary, float t, bool front, out float coverage) {
    coverage = -1.0;
    uint at, raw_bin, bin;
    if (!PtResolveRecordOffset(k, at, raw_bin, bin)) { ++leaf_unknown; return PT_STATUS_INVALID; }
    if ((pt_hit_records.Load(at + 4u) & 32u) != 0u) { ++leaf_special; return PT_STATUS_UNKNOWN; }
    uint surface = pt_hit_records.Load(at);
    bool masked = (surface & 7u) == 3u;
    float threshold = asfloat(pt_hit_records.Load(at + 84u));
    if ((surface & 0x3C000u) != 0u || !(threshold > 0.0)) {
        if (!masked) return PT_STATUS_MISS;
        if ((surface & 0x3C000u) != 0u) ++leaf_solid_layers; else ++leaf_solid_uncut;
        return PT_STATUS_HIT;
    }
    if (!masked && ((surface & 0x200u) != 0u || (!front && (surface & 0x100u) == 0u))) return PT_STATUS_MISS;
    uint4 geometry = pt_hit_records.Load4(at + 4u);
    uint vertex_slot = geometry.w & PT_HIT_SLOT_MASK, image_slot = pt_hit_records.Load(at + 52u) & PT_HIT_SLOT_MASK;
    uint vertex_bias, vertex_bytes, image_bias, image_bytes;
    uint3 c;
    float2 a0, a1, a2;
    if (!PtValidateSlot(vertex_slot, PT_SLOT_KIND_RAW_BUFFER, bin, vertex_bias, vertex_bytes)
        || !PtValidateSlot(image_slot, PT_SLOT_KIND_TEX2D, bin, image_bias, image_bytes)
        || PtDecodeIndices(geometry.z & PT_HIT_SLOT_MASK, geometry.x, pt_hit_records.Load(at + 24u), k.primitive, bin, c) != PT_STATUS_HIT) {
        ++leaf_unknown;
        return PT_STATUS_UNKNOWN;
    }
    ByteAddressBuffer vertices = ResourceDescriptorHeap[NonUniformResourceIndex(vertex_slot)];
    if (!PtDecodeVertexUV0(vertices, vertex_bias, vertex_bytes, c.x, bin, a0) || !PtDecodeVertexUV0(vertices, vertex_bias, vertex_bytes, c.y, bin, a1)
        || !PtDecodeVertexUV0(vertices, vertex_bias, vertex_bytes, c.z, bin, a2)) {
        ++leaf_unknown;
        return PT_STATUS_UNKNOWN;
    }
    float4 placement = asfloat(pt_hit_records.Load4(at + 68u));
    float2 uv = (a0 * (1.0 - bary.x - bary.y) + a1 * bary.x + a2 * bary.y) * placement.xy + placement.zw;
    Texture2D<float4> image = ResourceDescriptorHeap[NonUniformResourceIndex(image_slot)];
    uint width, height;
    image.GetDimensions(width, height);
    float mip = min(max(log2(t * 0.00925) + 7.0, 0.0), max(log2(float(min(width, height))) - 6.0, 0.0));
    coverage = image.SampleLevel(pt_linear_wrap, frac(uv), mip).a;
    if (coverage >= threshold) { ++leaf_covered; return PT_STATUS_HIT; }
    ++leaf_open;
    return PT_STATUS_MISS;
}
uint LeafMet(HitKey k, float2 bary, float t, bool front, out float coverage) {
    uint met = LeafRule(k, bary, t, front, coverage);
    if (pt_leaves < 6u) {
        uint record = (k.contribution & PT_HIT_CONTRIBUTION_MASK) + k.geometry, at = pt_met_at + 256u + 32u * pt_leaves;
        bool known = record < pt_hit_record_count;
        world.Store4(at, uint4(k.instanceID, record | k.partition << 30 | uint(front) << 31, k.primitive, asuint(t)));
        world.Store4(at + 16u, uint4(known ? pt_hit_records.Load(PT_HIT_RECORD_BYTES * record) : 0u, known ? pt_hit_records.Load(PT_HIT_RECORD_BYTES * record + 84u) : 0u, asuint(coverage), met));
    }
    ++pt_leaves;
    return met;
}
// What surface the pixel is: the ray from the eye to it.
void MetEye(uint2 px, float z, float3 P, float3 Ns) {
    float far_off = length(P);
    RayQuery<RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES | RAY_FLAG_FORCE_OPAQUE> q;
    q.TraceRayInline(near_scene, RAY_FLAG_NONE, SPECULAR_MASK, MakeRay(P * 0.98, P / far_off, 0.0, far_off * 0.04));
    q.Proceed();
    uint4 a = 0u, b = 0u;
    if (q.CommittedStatus() == COMMITTED_TRIANGLE_HIT) {
        uint record = (q.CommittedInstanceContributionToHitGroupIndex() & PT_HIT_CONTRIBUTION_MASK) + q.CommittedGeometryIndex(), at = PT_HIT_RECORD_BYTES * record;
        bool known = record < pt_hit_record_count;
        a = uint4(q.CommittedInstanceID() | 0x80000000u, record, known ? pt_hit_records.Load(at) : 0u, asuint(q.CommittedRayT()));
        if (known) b = uint4(pt_hit_records.Load(at + 64u), pt_hit_records.Load(at + 96u), pt_hit_records.Load(at + 4u), rawWord(gLists.zw, ((q.CommittedInstanceID() >> 10) & 8191u) * 68u + 20u));
    }
    world.Store4(pt_met_at + 192u, a);
    world.Store4(pt_met_at + 208u, b);
    world.Store4(pt_met_at + 224u, uint4(world.Load(pt_met_at + 224u), pt_leaves, frame_index, px.x | px.y << 16));
    world.Store4(pt_met_at + 240u, uint4(asuint(P), f32tof16(Ns.x) | f32tof16(Ns.y) << 16));
}
struct SunMet {
    uint4 a, b;
    float covered;
    float3 place;
};
// (A query for each of the two scenes: with one for both, in a loop, the driver falls over when it takes the program from its cache.)
bool SunRay(RaytracingAccelerationStructure scene, uint side, float3 O, float least, uint faces, uint mask, inout SunMet m) {
    RayQuery<RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> q;
    q.TraceRayInline(scene, faces, mask, MakeRay(O, to_sun, least, 4096.0));
    while (q.Proceed()) {
        if (q.CandidateType() != CANDIDATE_NON_OPAQUE_TRIANGLE) continue;
        HitKey k;
        k.partition = side;
        k.instanceIndex = q.CandidateInstanceIndex();
        k.instanceID = q.CandidateInstanceID();
        k.contribution = q.CandidateInstanceContributionToHitGroupIndex();
        k.geometry = q.CandidateGeometryIndex();
        k.primitive = q.CandidatePrimitiveIndex();
        float coverage;
        if (LeafMet(k, q.CandidateTriangleBarycentrics(), q.CandidateTriangleRayT(), q.CandidateTriangleFrontFace(), coverage) == PT_STATUS_HIT) {
            q.CommitNonOpaqueTriangleHit();
            m.covered = coverage;
        }
        if (pt_leaves >= 256u) q.Abort();
    }
    if (q.CommittedStatus() != COMMITTED_TRIANGLE_HIT) return false;
    uint record = (q.CommittedInstanceContributionToHitGroupIndex() & PT_HIT_CONTRIBUTION_MASK) + q.CommittedGeometryIndex();
    m.a = uint4(q.CommittedInstanceID() | 0x80000000u, record | side << 31, q.CommittedPrimitiveIndex(), asuint(q.CommittedRayT()));
    if (record < pt_hit_record_count) m.b = uint4(pt_hit_records.Load2(PT_HIT_RECORD_BYTES * record), pt_hit_records.Load(PT_HIT_RECORD_BYTES * record + 84u), 0u);
    m.place = mul(q.CommittedObjectToWorld3x4(), float4(0.0, 0.0, 0.0, 1.0));
    return true;
}
void MetSun(uint2 px, float z, float rough, float3 Ns) {
    uint at = pt_met_at + 64u;
    float3 P = Position(px, z), Ng = GeometricNormal(px, z, P, Ns);
    float3 O = BiasedOrigin(P, Ng, z);
    SunMet m;
    m.a = 0u;
    m.b = 0u;
    m.covered = -1.0;
    m.place = 0.0;
    if (!SunRay(near_scene, 0u, O, RAY_START, RAY_FLAG_NONE, 0xE5u, m) && Has(FAR_BOUND))
        SunRay(far_scene, 1u, O, PtFarIntervalStart(O, to_sun, RAY_START), RAY_FLAG_CULL_FRONT_FACING_TRIANGLES, 0xA0u, m);
    m.b.w = min(leaf_solid_layers, 255u) | min(leaf_solid_uncut, 255u) << 8 | min(leaf_covered, 255u) << 16 | min(leaf_open, 255u) << 24;
    world.Store4(at, m.a);
    world.Store4(at + 16u, m.b);
    world.Store4(at + 32u, uint4(min(leaf_unknown, 255u) | min(leaf_special, 255u) << 8, asuint(m.covered), asuint(rough), asuint(z)));
    world.Store4(at + 48u, uint4(asuint(m.place), asuint(traced_out[px].a)));
    MetEye(px, z, P, Ns);
}

[RootSignature(PT_SCENE_BINDLESS_ROOT PT_MATERIALS_ROOT)]
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint2 px = id.xy, cell = max(size / MET, 1u), at = px / cell;
    if (pt_scene_pad1 == 0u || any(px >= size) || any(px != at * cell + cell / 2u) || any(at >= MET)) return;
    pt_met_at = OFF_MET + 512u * (at.y * MET.x + at.x);
    uint why = world.Load(pt_met_at + 224u);
    for (uint i = 64u; i < 448u; i += 16u) {
        if (i != 128u && i != 144u && i != 160u && i != 176u) world.Store4(pt_met_at + i, 0u); // (those are the sun's pass's)
    }
    world.Store4(pt_met_at + 224u, uint4(why, 0u, frame_index, px.x | px.y << 16));
    float depth = DepthAt(px);
    if (IsSky(depth) || LeftOfDivider(px)) return;
    float z = LinearZ(depth);
    if (!(z > 0.0 && z < FARTHEST)) return;
    float4 surface = in_normal.Load(int3(px, 0));
    MetSun(px, z, surface.a, DecodeTitleNormal(surface.rgb));
}
