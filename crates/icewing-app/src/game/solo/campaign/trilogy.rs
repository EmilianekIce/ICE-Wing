//! Both players fly the same four generic pilots. Keep the briefing and
//! the XWS list together, in formation order (inner pair, then flanks).
use super::{Fleet, Formation, Pose};
use icewing_core::rules::mission::trilogy::Battle;

struct Wing {
    name: &'static str,
    faction: &'static str,
    pilots: [&'static str; 4],
}

fn wing(battle: Battle) -> Wing {
    use Battle::*;
    const X: &str = "redsquadronveteran";
    const Y: &str = "graysquadronbomber";
    const A: &str = "greensquadronpilot";
    const B: &str = "bluesquadronpilot";
    const Z: &str = "banditsquadronpilot";
    const YT: &str = "outerrimsmuggler";
    const TIE: &str = "obsidiansquadronpilot";
    const INTERCEPTOR: &str = "sabersquadronace";
    const ADVANCED: &str = "tempestsquadronpilot";
    const BOMBER: &str = "scimitarsquadronpilot";
    const PIRATE: &str = "binayrepirate";
    const SCYK: &str = "tansariipointveteran";
    const FANG: &str = "zealousrecruit";
    const FIRESPRAY: &str = "bountyhunter";

    let rebels = |name, pilots| Wing {
        name,
        faction: "rebelalliance",
        pilots,
    };
    let empire = |name, pilots| Wing {
        name,
        faction: "galacticempire",
        pilots,
    };
    let scum = |name, pilots| Wing {
        name,
        faction: "scumandvillainy",
        pilots,
    };
    match battle {
        Blockade => empire(
            "2 TIE Advanced x1 · 2 TIE/ln",
            [ADVANCED, ADVANCED, TIE, TIE],
        ),
        Dunes => scum("2 M3-A · 2 Z-95", [SCYK, SCYK, PIRATE, PIRATE]),
        Spaceport => scum(
            "1 YT-1300 · 3 Z-95",
            ["freightercaptain", PIRATE, PIRATE, PIRATE],
        ),
        Detention => rebels("2 X-wings · 2 Z-95", [X, X, Z, Z]),
        Pursuit => empire(
            "2 TIE/ln · 2 interceptors",
            [TIE, TIE, INTERCEPTOR, INTERCEPTOR],
        ),
        Yavin => rebels("2 X-wings · 2 Y-wings", [Y, Y, X, X]),
        Trench => rebels("3 X-wings · 1 Y-wing", [X, Y, X, X]),

        Probe => empire(
            "2 TIE Advanced x1 · 2 interceptors",
            [ADVANCED, ADVANCED, INTERCEPTOR, INTERCEPTOR],
        ),
        Ridge => rebels("2 Y-wings · 2 A-wings", [Y, Y, A, A]),
        Evacuation => rebels("1 YT-1300 · 1 Y-wing · 2 X-wings", [YT, Y, X, X]),
        Asteroids => empire("2 TIE bombers · 2 TIE/ln", [BOMBER, BOMBER, TIE, TIE]),
        FleetHunt => scum("2 Firesprays · 2 Fangs", [FIRESPRAY, FIRESPRAY, FANG, FANG]),
        CloudCity => scum("1 HWK-290 · 3 M3-A", ["spicerunner", SCYK, SCYK, SCYK]),
        Bespin => rebels("1 YT-1300 · 1 X-wing · 2 A-wings", [YT, X, A, A]),

        Palace => scum("2 Z-95 · 2 Fangs", [PIRATE, PIRATE, FANG, FANG]),
        Carkoon => scum(
            "1 YV-666 · 1 Firespray · 2 M3-A",
            ["trandoshanslaver", FIRESPRAY, SCYK, SCYK],
        ),
        Speeder => empire("4 TIE interceptors", [INTERCEPTOR; 4]),
        Bunker => rebels("2 B-wings · 2 Y-wings", [B, B, Y, Y]),
        Ambush => rebels("2 X-wings · 2 A-wings", [X, X, A, A]),
        Flagship => rebels("2 B-wings · 2 A-wings", [B, B, A, A]),
        Reactor => rebels("1 YT-1300 · 1 A-wing · 2 X-wings", [YT, A, X, X]),
    }
}

pub(crate) fn wing_name(battle: Battle) -> &'static str {
    wing(battle).name
}

pub(super) fn fleets(battle: Battle) -> [Fleet; 2] {
    use Battle::*;
    let wing = wing(battle);
    let (inner, outer) = match battle {
        Blockade | Spaceport | Yavin | Ridge | Evacuation | Asteroids | Bespin | Carkoon
        | Speeder | Ambush | Flagship => (110_000, 250_000),
        Dunes | Detention | Pursuit | Trench | Probe | FleetHunt | CloudCity | Palace | Bunker
        | Reactor => (55_000, 165_000),
    };
    let lanes = [-inner, inner, -outer, outer];
    // At 405 mm even a large base fits entirely in the starting zone.
    let host: Formation =
        std::array::from_fn(|i| (wing.pilots[i], Pose::new(lanes[i], -405_000, 0)));
    let guest = host.map(|(id, p)| (id, Pose::new(-p.x, -p.y, 180_000)));
    [(wing.faction, host), (wing.faction, guest)]
}
