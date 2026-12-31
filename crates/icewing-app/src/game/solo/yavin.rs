//! Original Battle of Yavin deployment, including interrupted 0.8.14 setups.
use icewing_core::geometry::Pose;

// Keep the XWS identity and starting position together. Initiative order may
// change with the setup roll, but it never swaps the pilots in a formation.
pub(super) const REBELS: [(&str, Pose); 4] = [
    (
        "lukeskywalker-battleofyavin",
        Pose::new(-40_000, -380_000, 0),
    ),
    ("dutchvander-battleofyavin", Pose::new(40_000, -380_000, 0)),
    (
        "wedgeantilles-battleofyavin",
        Pose::new(-150_000, -385_000, 0),
    ),
    ("dextiree-battleofyavin", Pose::new(150_000, -385_000, 0)),
];
pub(super) const EMPIRE: [(&str, Pose); 4] = [
    (
        "darthvader-battleofyavin",
        Pose::new(70_000, 410_000, 180_000),
    ),
    (
        "maulermithel-battleofyavin",
        Pose::new(-70_000, 390_000, 180_000),
    ),
    (
        "backstabber-battleofyavin",
        Pose::new(-180_000, 410_000, 180_000),
    ),
    (
        "idenversio-battleofyavin",
        Pose::new(210_000, 390_000, 180_000),
    ),
];
