// The entries of `by_hash::WIRE_SHADOWS`: data only, read by the code there. From Xiaohu 3.10.1
// (larpxiaohu/xiaohu-launcher, `by_hash/wire_shadows.rs`, GPL-3.0).
//
// The program that draws a wire (power lines, and what hangs between houses) into the sun's shadow
// maps makes a flat ribbon of it. It turns the ribbon to the camera, not to the sun, and gives it
// the wire's own width of a few centimetres. Seen from the sun the ribbon is thinner still, down to
// nothing, and a point of the maps is about 2, 4, 13 and 47 cm wide (640 points a map): a point
// counts only if its middle is covered, so a wire's shadow is there or not by a few centimetres of
// wind, and it changes with where the camera stands.
//
// Here (0x418..0x4e8, between the place in the wind and the way into the map) the ribbon is turned
// to the sun, whose direction is the matrix's row for depth (s6, s10, s14: greater is farther from
// the sun, as the place itself points away from the camera in the title's form, so the ribbon lies
// the same way round to the sun as it did to the camera), and its half width is the greater of 1.2
// times the radius (the title's: 0.9 to 1.35 times) and of half a point and a hundredth, so that a
// point is always covered. Where half a point is 10 cm or more (the fourth map, from about 50 m
// on) it stays at the wire's width: a band half a metre wide would be worse than what is there.
//
// In: v3, v2, v1 the place; v16, v10, v13 the way along the wire; v5 the radius; s42 the title's
// scale for the width; s[0:1] the lanes of the one side; s[4:7] the view's constants. Out: v3, v2,
// v1 and s[4:19] as before. What else the title's form leaves is written again before it is read.
&[
    // MSNC_VS_Cable_Cascade, 7eefb872d56bb1d8
    Code {
        len: 1856,
        fnv: 0xb123_78ff_e9f0_4728,
        from: 0x418,
        to: 0x4e8,
        words: &[
            0xF430_0102, 0xFA00_0160, // +0x418 s_buffer_load_dwordx16 s[4:19], s[4:7], 0x160 (the map's matrix, the way in)
            0xD501_0009, 0x0001_E4F3, // +0x420 v_cndmask_b32 v9, -1.0, 1.0, s[0:1] (which side)
            0x1E0A_0AFF, 0x3CA3_D70A, // +0x428 v_min_f32 v5, 0x3ca3d70a, v5 (the radius, 2 cm at most)
            0x0E0A_0A2A, // +0x430 v_mul_legacy_f32 v5, s42, v5
            0xBF8C_C07F, // +0x434 s_waitcnt lgkmcnt(0)
            0x0E0E_1A06, // +0x438 v_mul_legacy_f32 v7, s6, v13 (across: the way of the light x the wire)
            0x0E1E_140E, // +0x43c v_mul_legacy_f32 v15, s14, v10
            0x0E10_200A, // +0x440 v_mul_legacy_f32 v8, s10, v16
            0xD54B_0007, 0x841E_200E, // +0x444 v_fma_f32 v7, s14, v16, -v7
            0xD54B_0006, 0x843E_1A0A, // +0x44c v_fma_f32 v6, s10, v13, -v15
            0xD54B_0008, 0x8422_1406, // +0x454 v_fma_f32 v8, s6, v10, -v8
            0x0E16_0F07, // +0x45c v_mul_legacy_f32 v11, v7, v7 (its length)
            0x5616_0D06, // +0x460 v_fmac_f32 v11, v6, v6
            0x5616_1108, // +0x464 v_fmac_f32 v11, v8, v8
            0x2016_16FF, 0x1E3C_E508, // +0x468 v_max_f32 v11, 0x1e3ce508, v11
            0x7E16_5D0B, // +0x470 v_rsq_f32 v11, v11
            0xD507_0004, 0x0000_0804, // +0x474 v_mul_legacy_f32 v4, s4, s4 (half maps in a metre)
            0xD54B_0004, 0x0410_1008, // +0x47c v_fma_f32 v4, s8, s8, v4
            0xD54B_0004, 0x0410_180C, // +0x484 v_fma_f32 v4, s12, s12, v4
            0x7E08_5D04, // +0x48c v_rsq_f32 v4, v4 (metres in half a map)
            0x0E08_08FF, 0x3ACE_D917, // +0x490 v_mul_legacy_f32 v4, 0x3aced917, v4 (half a point: 1.01 / 640)
            0x7C08_08FF, 0x3DCC_CCCD, // +0x498 v_cmp_gt_f32 vcc, 0x3dcccccd, v4 (0.1: not where points are wide)
            0x0208_0880, // +0x4a0 v_cndmask_b32 v4, 0, v4, vcc
            0x0E0A_0AFF, 0x3F99_999A, // +0x4a4 v_mul_legacy_f32 v5, 0x3f99999a, v5 (1.2)
            0x2008_0B04, // +0x4ac v_max_f32 v4, v4, v5
            0x0E08_0909, // +0x4b0 v_mul_legacy_f32 v4, v9, v4
            0x0E08_1704, // +0x4b4 v_mul_legacy_f32 v4, v4, v11
            0x5606_0906, // +0x4b8 v_fmac_f32 v3, v6, v4 (the place, moved to its side)
            0x5604_0907, // +0x4bc v_fmac_f32 v2, v7, v4
            0x5602_0908, // +0x4c0 v_fmac_f32 v1, v8, v4
        ],
        every_host: true,
    },
]
