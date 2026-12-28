use super::{Mount, Orientation, Vec3};

/// Pomiary w mm w układzie kadłuba, dla dokładnie określonej topologii.
/// W przekroju poczwórnym wystrzały idą naprzemiennie po przekątnej.
pub(super) fn catalog(key: &str, n: usize) -> &'static [Mount] {
    match (key, n) {
        ("firstordertierbheavy", 21524) => {
            const {
                &[Mount {
                    indices: &[(17548, 21524)],
                    pivot: Vec3::new(-15.6, 0., 0.),
                    tips: &[
                        Vec3::new(-15.6, -4.6, -15.19),
                        Vec3::new(-15.6, 4.6, -15.19),
                    ],
                    orientation: Orientation::Pitch,
                }]
            }
        }
        ("modifiedyt1300lightfreighter", 2601)
        | ("scavengedyt1300" | "scavengedyt1300lightfreighter", 2729) => {
            const {
                &[
                    Mount {
                        indices: &[(152, 348)],
                        pivot: Vec3::new(0.17, 24.4, -7.25),
                        tips: &[
                            Vec3::new(-0.65, 25.18, -14.41),
                            Vec3::new(1., 23.83, -14.41),
                            Vec3::new(1., 25.18, -14.41),
                            Vec3::new(-0.65, 23.83, -14.41),
                        ],
                        orientation: Orientation::Forward,
                    },
                    Mount {
                        indices: &[(2160, 2357)],
                        pivot: Vec3::new(0.17, -3.22, -7.25),
                        tips: &[
                            Vec3::new(-0.65, -4.02, -14.41),
                            Vec3::new(1., -2.67, -14.41),
                            Vec3::new(1., -4.02, -14.41),
                            Vec3::new(-0.65, -2.67, -14.41),
                        ],
                        orientation: Orientation::Forward,
                    },
                ]
            }
        }
        ("customizedyt1300lightfreighter", 5277) => {
            const {
                &[
                    Mount {
                        indices: &[(696, 885)],
                        pivot: Vec3::new(0., 20.69, 0.),
                        tips: &[Vec3::new(0., 20.69, -16.13)],
                        orientation: Orientation::Forward,
                    },
                    Mount {
                        indices: &[(2907, 3096)],
                        pivot: Vec3::new(0., -1.32, 0.),
                        tips: &[Vec3::new(0., -1.32, -16.13)],
                        orientation: Orientation::Forward,
                    },
                ]
            }
        }
        ("yt2400lightfreighter" | "yt2400lightfreighter2023", 5417) => {
            const {
                &[
                    Mount {
                        indices: &[(2768, 3102)],
                        pivot: Vec3::new(-11.25, 24.13, -0.01),
                        tips: &[
                            Vec3::new(-12.32, 24.13, -16.54),
                            Vec3::new(-10.12, 24.13, -16.54),
                        ],
                        orientation: Orientation::Forward,
                    },
                    Mount {
                        indices: &[(2431, 2768)],
                        pivot: Vec3::new(-11.25, -1.24, -0.01),
                        tips: &[
                            Vec3::new(-12.38, -1.24, -16.54),
                            Vec3::new(-10.19, -1.24, -16.54),
                        ],
                        orientation: Orientation::Forward,
                    },
                ]
            }
        }
        ("btla4ywing", 17739) => {
            const {
                &[Mount {
                    indices: &[(8511, 8885)],
                    pivot: Vec3::new(0.02, 6.45, -16.13),
                    tips: &[Vec3::new(-0.4, 6.48, -19.19), Vec3::new(0.46, 6.48, -19.19)],
                    orientation: Orientation::Forward,
                }]
            }
        }
        ("btlbywing", 4332) => {
            const {
                &[Mount {
                    indices: &[(0, 2790)],
                    pivot: Vec3::new(0., 4.91, -18.34),
                    tips: &[
                        Vec3::new(-0.47, 4.91, -15.34),
                        Vec3::new(0.48, 4.91, -15.34),
                    ],
                    orientation: Orientation::Reverse,
                }]
            }
        }
        ("hwk290lightfreighter", 10051) => {
            const {
                &[Mount {
                    indices: &[(5316, 6470), (6566, 6638), (9411, 9995)],
                    pivot: Vec3::new(0.017, -1.42, -5.875),
                    tips: &[
                        Vec3::new(-1.245, -1.42, -15.89),
                        Vec3::new(1.35, -1.42, -15.89),
                    ],
                    orientation: Orientation::Forward,
                }]
            }
        }
        ("vcx100lightfreighter", 7336) => {
            const {
                &[Mount {
                    indices: &[
                        (98, 132),
                        (393, 401),
                        (761, 771),
                        (1090, 1126),
                        (1485, 1513),
                        (2447, 2693),
                        (3632, 3651),
                        (4350, 4395),
                        (4719, 4738),
                    ],
                    pivot: Vec3::new(0., 47.7, -0.095),
                    tips: &[
                        Vec3::new(-0.81, 50.76, 12.62),
                        Vec3::new(0.81, 50.76, 12.62),
                    ],
                    orientation: Orientation::Reverse,
                }]
            }
        }
        ("mg100starfortress", 45588) => {
            const {
                &[
                    Mount {
                        indices: &[
                            (29867, 29897),
                            (29901, 29910),
                            (29914, 29922),
                            (29926, 29941),
                            (29969, 29975),
                            (29987, 29993),
                            (30001, 30035),
                            (30051, 30063),
                            (30067, 30073),
                            (30077, 30081),
                            (30085, 30091),
                            (30095, 30109),
                            (30113, 30122),
                            (30126, 30129),
                            (30133, 30139),
                            (30143, 30155),
                            (30159, 30165),
                            (30213, 30237),
                            (30261, 30273),
                            (30337, 30349),
                            (30373, 30389),
                            (30405, 30407),
                            (30423, 30511),
                            (30575, 30579),
                            (30600, 30602),
                            (30611, 30615),
                            (30675, 30679),
                            (30685, 30689),
                            (30752, 30754),
                            (30814, 30818),
                            (30834, 30838),
                            (30850, 30854),
                            (30866, 40530),
                            (40538, 40542),
                            (40545, 40549),
                            (40555, 40559),
                            (40563, 40565),
                            (40574, 40578),
                            (40585, 40589),
                            (40593, 40595),
                            (40607, 40667),
                            (40673, 40792),
                            (45285, 45537),
                            (45540, 45544),
                            (45547, 45579),
                        ],
                        pivot: Vec3::new(0.045, 10.51, 37.08),
                        tips: &[
                            Vec3::new(-0.46, 10.43, 47.21),
                            Vec3::new(0.58, 10.43, 47.21),
                        ],
                        orientation: Orientation::Reverse,
                    },
                    Mount {
                        indices: &[
                            (3275, 3305),
                            (3309, 3318),
                            (3322, 3330),
                            (3334, 3349),
                            (3375, 3381),
                            (3391, 3397),
                            (3405, 3439),
                            (3452, 3464),
                            (3468, 3474),
                            (3482, 3486),
                            (3490, 3496),
                            (3500, 3515),
                            (3519, 3522),
                            (3526, 3537),
                            (3541, 3543),
                            (3547, 3577),
                            (3609, 3900),
                            (3976, 3980),
                            (3990, 3998),
                            (4004, 4008),
                            (4029, 4033),
                            (4138, 4142),
                            (4148, 4152),
                            (4158, 4162),
                            (4187, 13104),
                            (13108, 13112),
                            (13149, 13153),
                            (13165, 13169),
                            (13181, 13185),
                            (13192, 13196),
                            (13202, 13206),
                            (13224, 13240),
                            (13250, 13254),
                            (13262, 13278),
                            (13290, 13298),
                            (13304, 13316),
                            (44997, 45285),
                        ],
                        pivot: Vec3::new(0.045, -43.91, -14.65),
                        tips: &[
                            Vec3::new(-0.38, -43.98, -6.04),
                            Vec3::new(0.50, -43.98, -6.04),
                        ],
                        orientation: Orientation::Reverse,
                    },
                ]
            }
        }
        ("btanr2ywing" | "btanr2ywing-wartime", 18624) => {
            const {
                &[Mount {
                    indices: &[(6615, 7099), (10990, 11352)],
                    pivot: Vec3::new(-0.055, 4.30, -15.51),
                    tips: &[
                        Vec3::new(-0.30, 5.30, -12.35),
                        Vec3::new(1.57, 5.31, -12.78),
                    ],
                    orientation: Orientation::Reverse,
                }]
            }
        }
        ("jumpmaster5000", 6455) => {
            const {
                &[Mount {
                    indices: &[
                        (33, 1177),
                        (2424, 2948),
                        (4249, 4288),
                        (4762, 4792),
                        (4986, 5004),
                        (5682, 5689),
                        (6153, 6163),
                        (6260, 6268),
                        (6303, 6309),
                        (6385, 6387),
                    ],
                    pivot: Vec3::new(-35.02, 11.25, 25.545),
                    tips: &[
                        Vec3::new(-36.67, 10.02, 11.49),
                        Vec3::new(-33.38, 12.49, 11.49),
                        Vec3::new(-36.67, 12.49, 11.49),
                        Vec3::new(-33.38, 10.02, 11.49),
                    ],
                    orientation: Orientation::Forward,
                }]
            }
        }
        ("vt49decimator", 7489) => {
            const {
                &[
                    Mount {
                        indices: &[
                            (72, 96),
                            (150, 204),
                            (243, 1563),
                            (2826, 2838),
                            (2884, 2927),
                            (2944, 3798),
                            (4712, 4729),
                            (5675, 5681),
                            (6230, 6238),
                            (7479, 7482),
                            (7484, 7486),
                        ],
                        pivot: Vec3::new(-0.09, 11.43, 32.12),
                        tips: &[
                            Vec3::new(-0.93, 12.07, 27.78),
                            Vec3::new(0.80, 12.78, 27.94),
                            Vec3::new(-0.93, 12.78, 27.94),
                            Vec3::new(0.80, 12.07, 27.78),
                        ],
                        orientation: Orientation::Forward,
                    },
                    Mount {
                        indices: &[
                            (0, 72),
                            (96, 150),
                            (204, 243),
                            (1563, 2826),
                            (2838, 2884),
                            (2927, 2944),
                            (3798, 4516),
                            (4704, 4712),
                            (5669, 5675),
                            (6213, 6230),
                            (7482, 7484),
                            (7486, 7489),
                        ],
                        pivot: Vec3::new(-0.09, -14.02, 17.90),
                        tips: &[
                            Vec3::new(-0.93, -14.66, 13.56),
                            Vec3::new(0.80, -15.37, 13.73),
                            Vec3::new(-0.93, -15.37, 13.73),
                            Vec3::new(0.80, -14.66, 13.56),
                        ],
                        orientation: Orientation::Forward,
                    },
                ]
            }
        }
        ("scurrgh6bomber", 6682) => {
            const {
                &[Mount {
                    indices: &[(96, 2884)],
                    pivot: Vec3::new(0.13, 9.42, 3.73),
                    tips: &[Vec3::new(-0.41, 11.11, 0.67), Vec3::new(0.72, 11.11, 0.67)],
                    orientation: Orientation::Forward,
                }]
            }
        }
        ("tiesffighter", 2479) => {
            const {
                &[Mount {
                    indices: &[(478, 502)],
                    pivot: Vec3::new(0., -1., 0.02),
                    tips: &[Vec3::new(0., -1., -1.42)],
                    orientation: Orientation::Forward,
                }]
            }
        }
        _ => &[],
    }
}
