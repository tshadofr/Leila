// Path traced reflections of smooth solid surfaces, for Max Ray Tracing (src/render/raw.rs): one ray for every pixel, and no smoothing here, which is
// Ray Reconstruction's work. After Water's `pt_reflect.hlsl` (Champagne/Water b7b313b8, GPL-3.0-or-later), on larp-more-better v0.9.0's scene.
//
// Written: the light that comes in, in the unit of the engine's own reflections, and how far the ray went. An alpha of nought: the engine's ray stays.
#define PT_NO_STOCK_OUTPUT
#define PT_TITLE_MATERIALS
#include "pt_gi_shared.hlsli"
#include "pt_polish.hlsli"

RWTexture2D<float4> traced_out : register(u0);

// What the title's own mirrors show. (The rest stands in for things in shadows or in scattered light alone, right at the surfaces of the real ones.)
static const uint SPECULAR_MASK = 0xD5u;
static const uint SUN_FAR_MASK = 0xA0u;
static const float FARTHEST = 120.0;
// Rougher than this near the camera and far from it, and the engine's rays stay.
static const float ROUGH_NEAR = 0.22; // (varnish comes in steps of 1/15: the third is in)
static const float ROUGH_FAR = 0.10;
static const uint LAMPS_TRIED = 16u;
// Lamps are asked for their light so often at each hit: with one alone their shadows flicker in mirrors.
static const uint LAMP_RAYS = 4u;
static const float BRIGHTEST_LAMP = 8.0;
static const float BRIGHTEST = 64.0;

float3 AtMost(float3 c, float most) {
    float l = PtBrdfLuma(c);
    return l > most ? c * (most / l) : c;
}

// The nearest that stops light on its way to the sun, as the sun's own pass looks for it (pt_sun_shadow.hlsl, `NearBlocker` and `FarBlocker`): the ground
// has a second layer close to it, seen from behind, that is no shadow; and far things stand in the way with their backs alone.
uint SunBlocker(RaytracingAccelerationStructure scene, uint partition, float3 O, float3 D, float least, uint faces, uint mask, inout bool unknown, out float t, out bool own) {
    t = 0.0;
    own = false;
    if (!(least < NEAR_RAY)) return PT_STATUS_MISS;
    RayQuery<RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> q;
    q.TraceRayInline(scene, faces, mask, MakeRay(O, D, least, NEAR_RAY));
    while (q.Proceed()) {
        if (q.CandidateType() != CANDIDATE_NON_OPAQUE_TRIANGLE) continue;
        HitKey k;
        k.partition = partition;
        k.instanceIndex = q.CandidateInstanceIndex();
        k.instanceID = q.CandidateInstanceID();
        k.contribution = q.CandidateInstanceContributionToHitGroupIndex();
        k.geometry = q.CandidateGeometryIndex();
        k.primitive = q.CandidatePrimitiveIndex();
        uint seen = AlphaCandidate(k, q.CandidateTriangleBarycentrics(), q.CandidateTriangleRayT() * inv_size.y);
        if (seen == PT_STATUS_HIT) q.CommitNonOpaqueTriangleHit();
        else if (seen != PT_STATUS_MISS) unknown = true;
    }
    if (q.CommittedStatus() != COMMITTED_TRIANGLE_HIT) return PT_STATUS_MISS;
    t = q.CommittedRayT();
    uint record = (q.CommittedInstanceContributionToHitGroupIndex() & PT_HIT_CONTRIBUTION_MASK) + q.CommittedGeometryIndex();
    own = !q.CommittedTriangleFrontFace() && t < 0.4 && record < pt_hit_record_count
        && (pt_hit_records.Load(PT_HIT_RECORD_BYTES * record) & (1u << 13u)) != 0u;
    return PT_STATUS_HIT;
}

uint SunSeen(float3 O, out float V) {
    V = 1.0;
    bool unknown = false, own;
    float t;
    uint met = SunBlocker(near_scene, 0u, O, to_sun, RAY_START, RAY_FLAG_NONE, SUN_MASK, unknown, t, own);
    if (met == PT_STATUS_HIT && own) met = SunBlocker(near_scene, 0u, O, to_sun, t + 0.001, RAY_FLAG_NONE, SUN_MASK, unknown, t, own);
    if (met != PT_STATUS_HIT && Has(FAR_BOUND)) {
        met = SunBlocker(far_scene, 1u, O, to_sun, PtFarIntervalStart(O, to_sun, RAY_START),
                         RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_FRONT_FACING_TRIANGLES, SUN_FAR_MASK, unknown, t, own);
    }
    if (met == PT_STATUS_HIT || unknown) V = 0.0;
    return met == PT_STATUS_HIT ? PT_STATUS_HIT : unknown ? PT_STATUS_UNKNOWN : PT_STATUS_MISS;
}

// For the log (src/render/pt.rs, `Mirror`): 64 x 32 pixels spread over the picture, 512 bytes each: what it mirrors (64 bytes), what its ray to the
// sun meets (64), what the sun's own pass made of it (64, pt_sun_shadow.hlsl), what surface it is itself (64), the first six leaves its ray to
// the sun goes through (32 each), and what the bounced light made of it (64, pt_gi_contact.hlsl).
static const uint OFF_MET = 65536u;
static const uint2 MET = uint2(64u, 32u);
static uint pt_met_at = 0u;
static uint pt_why = 0u; // which way out the mirror's ray took (0: it was traced to its end)
void Met(Surface hit, float3 light, float rough) {
    if (pt_met_at == 0u) return;
    HitKey k = pt_met_key;
    uint record, raw, bin;
    if (!PtResolveRecordOffset(k, record, raw, bin)) return;
    uint head = recordWord(record, 0u), number = head >> 22, list = recordWord(record, 64u), constants = recordWord(record, 96u);
    uint thing = ((k.instanceID >> 10) & 8191u) * 68u;
    uint look = rawWord(gLists.zw, thing + 20u), which = rawWord(gLooks.xy, look * 48u) & 65535u;
    uint3 c = uint3(saturate(hit.baseColor) * 255.0 + 0.5);
    float3 l = min(max(light, 0.0), 60000.0);
    world.Store4(pt_met_at + 16u, uint4(list, constants, look, which));
    world.Store4(pt_met_at + 32u, uint4(rawWord(gLooks.zw, which << 3), rawWord(gLists.zw, thing + 48u), asuint(rough), ruleOf(number)));
    world.Store4(pt_met_at + 48u, uint4(kindOf(number), f32tof16(l.r) | f32tof16(l.g) << 16, f32tof16(l.b) | f32tof16(PtBrdfLuma(hit.Le)) << 16, asuint(pt_seen_from)));
    world.Store4(pt_met_at, uint4(k.instanceID | 0x80000000u, (record / PT_HIT_RECORD_BYTES) | k.partition << 31, head, c.r | c.g << 8 | c.b << 16));
}

// The receiver, as in pt_log.hlsl's MetEye. A nearby pane or a different surface in front
// of the depth sample must not borrow the paint of the car behind it.
bool BodyPaint(float3 P) {
    float distance = length(P);
    RayQuery<RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES | RAY_FLAG_FORCE_OPAQUE> q;
    q.TraceRayInline(near_scene, RAY_FLAG_NONE, SPECULAR_MASK, MakeRay(P * 0.98, P / distance, 0.0, distance * 0.04));
    q.Proceed();
    if (q.CommittedStatus() != COMMITTED_TRIANGLE_HIT) return false;
    if (abs(q.CommittedRayT() - 0.02 * distance) > 0.001 * distance) return false;
    uint record = (q.CommittedInstanceContributionToHitGroupIndex() & PT_HIT_CONTRIBUTION_MASK) + q.CommittedGeometryIndex();
    if (record >= pt_hit_record_count) return false;
    uint at = PT_HIT_RECORD_BYTES * record;
    uint head = recordWord(at, 0u), number = head >> 22;
    if ((head & 0x3DA07u) != 2u || (recordWord(at, 4u) & PT_HIT_SPECIAL_LAYOUT_MASK) != 0u) return false;
    if (recordWord(at, 64u) == 0u && recordWord(at, 96u) == 0u) return false;
    // standard_vehicle_2lyr. The reflector (145) shares its rule, the tyres and wheels have their own.
    if (number != 1u && number != 58u && number != 300u) return false;
    uint rule = ruleOf(number);
    return toldCar(rule) && ((rule >> 3) & 3u) == 0u;
}

float4 Reflected(uint2 px, float z, float rough, float3 Ns, bool paint, float most) {
    float3 P = Position(px, z);
    float3 Ng = GeometricNormal(px, z, P, Ns);
    // (What faces another way than the depth around it is no surface to trust.)
    if (dot(Ng, Ns) < 0.25) { pt_why = 1u; return 0.0; }

    PtIcHandle ic = ResolveBindlessIc();
    bool from_cache_known, exposure_known;
    float from_cache = ReadExposureWord(EXPOSURE_SHADED_FROM_CACHE, from_cache_known);
    float exposure = ReadExposureWord(EXPOSURE_STOCK_FROM_SHADED, exposure_known);
    // (Without the light that comes from everywhere all that is mirrored would be black in the shade.)
    if (!(ic.valid && from_cache_known && exposure_known)) { pt_why = 2u; return 0.0; }

    uint state = SeedPixel(px, frame_index ^ 0x5F356495u);
    // By chance the more often the rougher it is: no edge is seen where one kind of ray ends and the other begins.
    float choice = ToUnit(NextUint(state));
    if (!paint && choice < smoothstep(0.7 * most, most, rough)) { pt_why = 3u; return 0.0; }

    float3 V = -normalize(P);
    float3 T, B;
    Basis(Ns, T, B);
    float3 Ve = float3(dot(V, T), dot(V, B), dot(V, Ns));
    if (!(Ve.z > 0.0)) { pt_why = 4u; return 0.0; }
    float3 h = PtSampleGgxVndfLocal(Ve, max(Spread(rough), 1e-4), WhiteNoise2(state));
    float3 dir = normalize(reflect(-V, normalize(T * h.x + B * h.y + Ns * h.z)));
    if (dot(dir, Ng) <= 0.0) { pt_why = 5u; return 0.0; }

    float3 origin = BiasedOrigin(P, Ng, z);
    Surface hit;
    pt_seen_from = z;
    pt_chance = ToUnit(NextUint(state));
    // shortcut: rays into the sky, and at what cannot be read (people, hair, what no rule is known for), stay the engine's, whose
    // own programs know them; until the sky and skinned models can be read here.
    if (TraceSurface(origin, dir, RAY_START, NEAR_RAY, SPECULAR_MASK, hit) != PT_STATUS_HIT) { pt_why = 6u; return 0.0; }

    float3 back = -dir;
    float3 lift = hit.P + hit.Ng * max(0.015, 0.0018 * length(hit.P));
    float3 light = max(hit.Le, 0.0);

    bool sun_refused;
    float3 sun = ResolveBounceLiveSun(sun_refused);
    if (sun_refused) { pt_why = 7u; return 0.0; }
    bool valid;
    float through = SunThroughClouds(hit.P, pt_linear_clamp, valid);
    if (pt_met_at != 0u) world.Store(pt_met_at + 188u, asuint(valid ? through : -1.0));
    sun *= through;
    float NoL = dot(hit.Ns, to_sun);
    if (any(sun > 0.0) && NoL > 0.0 && dot(hit.Ng, to_sun) > 0.0) {
        float seen = 0.0;
        if (SunSeen(lift, seen) == PT_STATUS_UNKNOWN) { pt_why = 8u; return 0.0; }
        light += EvalBSDF(hit, back, to_sun) * sun * (NoL * seen);
    }
    // Leaves with the sun behind them: it comes through, yellower. (As VIPT has it.)
    if (pt_leaf && any(sun > 0.0) && dot(hit.Ng, to_sun) < 0.0) {
        float seen = 0.0;
        if (SunSeen(hit.P - hit.Ng * max(0.015, 0.0018 * length(hit.P)), seen) == PT_STATUS_UNKNOWN) { pt_why = 9u; return 0.0; }
        light += hit.baseColor * float3(0.9, 1.0, 0.5) * sun * (-dot(hit.Ng, to_sun) * PT_INV_PI * seen);
    }
    if ((pt_scene_flags & PT_SCENE_FLAG_LIGHTS_BOUND) != 0u && pt_pc_light_count > 0u) {
        float3 lamps = 0.0;
        uint known = 0u;
        [loop] for (uint i = 0u; i < LAMP_RAYS; ++i) {
            bool unknown;
            float3 one = EstimateLocalRISWithM(hit, back, pt_pc_lights, pt_pc_light_count, LAMPS_TRIED, DIFFUSE_MASK, state, unknown);
            // (One ray that met what cannot be read is left out: giving up the pixel for it would change by chance from frame to frame.)
            if (unknown) continue;
            lamps += AtMost(one, BRIGHTEST_LAMP / exposure);
            ++known;
        }
        if (known == 0u) { pt_why = 10u; return 0.0; }
        light += lamps / float(known);
    }
    float3 around, ahead;
    float3 lookup = hit.P + hit.Ng * max(0.05, 0.0018 * length(hit.P));
    if (!PtSampleBindlessIc(ic, lookup, hit.Ns, around)) { pt_why = 11u; return 0.0; }
    light += PtDiffuseAlbedo(hit) * PT_INV_PI * (from_cache * around);
    // (Metal has no other light than what it mirrors itself.)
    if (PtSampleBindlessIc(ic, lookup, reflect(dir, hit.Ns), ahead)) {
        light += PtSchlickF(saturate(dot(hit.Ns, back)), PtF0(hit)) * PT_INV_PI * (from_cache * ahead);
    }
    light = AtMost(max(light * exposure, 0.0), BRIGHTEST);
    if (!all(isfinite(light))) { pt_why = 12u; return 0.0; }
    Met(hit, light, rough);
    return float4(light, clamp(length(hit.P - P), 0.05, 65000.0));
}

[RootSignature(PT_SCENE_BINDLESS_ROOT PT_MATERIALS_ROOT)]
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint2 px = id.xy;
    if (any(px >= size)) return;
    // raw_energy reads the paint bit before writing the final choice in the same word.
    RWTexture2D<uint> chosen = ResourceDescriptorHeap[pt_scene_pad2];
    chosen[px] = 0u;
    traced_out[px] = 0.0;
    pt_why = 100u; // too rough
    uint2 cell = max(size / MET, 1u), at = px / cell;
    if (all(px == at * cell + cell / 2u) && all(at < MET) && pt_scene_pad1 != 0u) {
        pt_met_at = OFF_MET + 512u * (at.y * MET.x + at.x);
        world.Store(pt_met_at + 188u, asuint(-1.0)); // word 47, no mirror hit yet
        [unroll] for (uint i = 0u; i < 64u; i += 16u) world.Store4(pt_met_at + i, 0u);
        world.Store(pt_met_at + 224u, 101u); // (the sky, or too far)
    }
    float depth = DepthAt(px);
    if (IsSky(depth) || LeftOfDivider(px)) return;
    float z = LinearZ(depth);
    float4 surface = in_normal.Load(int3(px, 0));
    if (!(z > 0.0 && z < FARTHEST)) return;
    float3 Ns = DecodeTitleNormal(surface.rgb);
    float most = lerp(ROUGH_NEAR, ROUGH_FAR, smoothstep(14.0, 50.0, z));
    bool paint = false;
    if (pt_scene_pad0 != 0u && surface.a > min(0.12, 0.7 * most) && surface.a < PAINT_END)
        paint = BodyPaint(Position(px, z));
    if (surface.a < ROUGH_NEAR || paint) {
        pt_why = 0u;
        float rough = TracedRoughness(round(surface.a * 255.0) / 255.0, paint);
        float4 result = Reflected(px, z, rough, Ns, paint, most);
        traced_out[px] = result;
        if (paint && result.a > 0.0) chosen[px] = PAINT_BIT;
    }
    if (pt_met_at != 0u) world.Store(pt_met_at + 224u, pt_why);
}
