//! The first two pilots start in the inner lanes, the last two on the flanks.
//! Keep each briefing label with its XWS list. Each opposing pair uses
//! the same XWA budget. Check both the budget and actual games per battle.
use super::{Fleet, Pose};
use icewing_core::rules::mission::trilogy::Battle;

type Pilots = [&'static str; 4];
type Wing = (&'static str, Pilots);

const REBELS: &str = "rebelalliance";
const EMPIRE: &str = "galacticempire";

const X_RED: &str = "redsquadronveteran";
const X_BLUE: &str = "bluesquadronescort";
const Y: &str = "graysquadronbomber";
const A: &str = "greensquadronpilot";
const B: &str = "bluesquadronpilot";
const Z_BANDIT: &str = "banditsquadronpilot";
const Z_TALA: &str = "talasquadronpilot";
const YT: &str = "outerrimsmuggler";
const U: &str = "partisanrenegade";
const TIE: &str = "obsidiansquadronpilot";
const BLACK: &str = "blacksquadronace";
const SABER: &str = "sabersquadronace";
const ALPHA: &str = "alphasquadronpilot";
const ADV: &str = "tempestsquadronpilot";
const STORM: &str = "stormsquadronace";
const BOMBER: &str = "scimitarsquadronpilot";
const GAMMA: &str = "gammasquadronace";
const SHUTTLE: &str = "omicrongrouppilot";
const VT: &str = "patrolleader";
const BARON: &str = "baronoftheempire";

fn wings(battle: Battle) -> [Wing; 2] {
    use Battle::*;
    match battle {
        Blockade => [
            ("2 Z-95s · 2 X-wings", [Z_BANDIT, Z_BANDIT, X_RED, X_RED]),
            ("2 TIE Advanced x1 · 2 TIE/ln", [STORM, STORM, BLACK, BLACK]),
        ],
        Dunes => [
            ("2 Y-wings · 2 Z-95s", [Y, Y, Z_BANDIT, Z_BANDIT]),
            ("2 TIE bombers · 2 TIE/ln", [BOMBER, BOMBER, TIE, TIE]),
        ],
        Spaceport => [
            (
                "1 YT-1300 · 2 X-wings · 1 Z-95",
                [YT, X_BLUE, X_BLUE, Z_BANDIT],
            ),
            (
                "1 Decimator · 1 TIE bomber · 2 interceptors",
                [VT, BOMBER, ALPHA, ALPHA],
            ),
        ],
        Detention => [
            ("2 X-wings · 2 Z-95s", [X_RED, X_RED, Z_BANDIT, Z_BANDIT]),
            (
                "1 Lambda · 1 interceptor · 2 TIE/ln",
                [SHUTTLE, SABER, TIE, TIE],
            ),
        ],
        Pursuit => [
            ("2 X-wings · 1 A-wing · 1 Z-95", [X_RED, X_RED, A, Z_BANDIT]),
            (
                "2 TIE Advanced x1 · 2 TIE Advanced v1",
                [ADV, ADV, BARON, BARON],
            ),
        ],
        Yavin => [
            ("2 Y-wings · 2 X-wings", [Y, Y, X_RED, X_RED]),
            (
                "2 TIE bombers · 2 TIE Advanced x1",
                [BOMBER, BOMBER, STORM, STORM],
            ),
        ],
        Trench => [
            ("3 X-wings · 1 Y-wing", [X_RED, Y, X_RED, X_RED]),
            ("4 TIE Advanced x1", [ADV, ADV, STORM, STORM]),
        ],
        Probe => [
            ("2 X-wings · 2 A-wings", [X_BLUE, X_BLUE, A, A]),
            (
                "2 TIE Advanced x1 · 2 interceptors",
                [ADV, ADV, ALPHA, ALPHA],
            ),
        ],
        Ridge => [
            ("2 Y-wings · 2 A-wings", [Y, Y, A, A]),
            (
                "2 TIE bombers · 2 TIE Advanced v1",
                [BOMBER, BOMBER, BARON, BARON],
            ),
        ],
        Evacuation => [
            ("1 YT-1300 · 1 Y-wing · 2 X-wings", [YT, Y, X_RED, X_RED]),
            (
                "1 Decimator · 2 TIE bombers · 1 TIE Advanced x1",
                [VT, GAMMA, STORM, BOMBER],
            ),
        ],
        Asteroids => [
            (
                "1 YT-1300 · 2 X-wings · 1 Z-95",
                [YT, X_RED, X_RED, Z_BANDIT],
            ),
            (
                "1 Decimator · 1 TIE Advanced x1 · 2 TIE bombers",
                [VT, STORM, BOMBER, BOMBER],
            ),
        ],
        FleetHunt => [
            ("1 YT-1300 · 2 X-wings · 1 A-wing", [YT, X_BLUE, X_BLUE, A]),
            (
                "1 Decimator · 1 TIE Advanced x1 · 2 TIE bombers",
                [VT, STORM, BOMBER, BOMBER],
            ),
        ],
        CloudCity => [
            (
                "1 U-wing · 1 X-wing · 2 Z-95s",
                [U, X_BLUE, Z_BANDIT, Z_BANDIT],
            ),
            (
                "1 Lambda · 1 interceptor · 2 TIE/ln",
                [SHUTTLE, SABER, BLACK, BLACK],
            ),
        ],
        Bespin => [
            ("1 YT-1300 · 1 X-wing · 2 A-wings", [YT, X_RED, A, A]),
            (
                "1 Decimator · 1 TIE bomber · 2 interceptors",
                [VT, GAMMA, ALPHA, ALPHA],
            ),
        ],
        Palace => [
            (
                "1 X-wing · 1 Y-wing · 1 A-wing · 1 Z-95",
                [X_RED, Y, A, Z_BANDIT],
            ),
            (
                "2 TIE Advanced x1 · 1 TIE/ln · 1 TIE Advanced v1",
                [ADV, ADV, BLACK, BARON],
            ),
        ],
        Carkoon => [
            ("1 B-wing · 1 Y-wing · 2 Z-95s", [B, Y, Z_TALA, Z_TALA]),
            (
                "1 Lambda · 1 interceptor · 2 TIE/ln",
                [SHUTTLE, SABER, TIE, TIE],
            ),
        ],
        Speeder => [
            ("4 A-wings", [A, A, A, A]),
            (
                "2 interceptors · 2 TIE Advanced v1",
                [ALPHA, ALPHA, BARON, BARON],
            ),
        ],
        Bunker => [
            ("2 B-wings · 2 Y-wings", [B, B, Y, Y]),
            (
                "2 TIE Advanced x1 · 2 TIE bombers",
                [ADV, ADV, BOMBER, GAMMA],
            ),
        ],
        Ambush => [
            ("2 X-wings · 2 A-wings", [X_RED, X_RED, A, A]),
            (
                "2 interceptors · 2 TIE Advanced x1",
                [ALPHA, ALPHA, STORM, STORM],
            ),
        ],
        Flagship => [
            ("2 B-wings · 2 A-wings", [B, B, A, A]),
            (
                "2 Lambdas · 1 interceptor · 1 TIE/ln",
                [SHUTTLE, SHUTTLE, ALPHA, BLACK],
            ),
        ],
        Reactor => [
            ("1 YT-1300 · 1 A-wing · 2 X-wings", [YT, A, X_RED, X_RED]),
            (
                "1 Decimator · 1 TIE Advanced x1 · 2 interceptors",
                [VT, STORM, SABER, SABER],
            ),
        ],
    }
}

pub(crate) fn wing_names(battle: Battle) -> [&'static str; 2] {
    wings(battle).map(|(name, _)| name)
}

pub(super) fn fleets(battle: Battle) -> [Fleet; 2] {
    let [rebels, empire] = wings(battle).map(|(_, pilots)| pilots);
    deploy(battle, [(REBELS, rebels), (EMPIRE, empire)])
}

// 0.8.18 saves contain two copies of one wing, including some Scum lists.
// Keep the original pilot order for interrupted deployments.
pub(super) fn legacy_fleets(battle: Battle) -> [Fleet; 2] {
    use Battle::*;
    const SCUM: &str = "scumandvillainy";
    const PIRATE: &str = "binayrepirate";
    const SCYK: &str = "tansariipointveteran";
    const FANG: &str = "zealousrecruit";
    const FIRESPRAY: &str = "bountyhunter";
    let wing = match battle {
        Blockade => (EMPIRE, [ADV, ADV, TIE, TIE]),
        Dunes => (SCUM, [SCYK, SCYK, PIRATE, PIRATE]),
        Spaceport => (SCUM, ["freightercaptain", PIRATE, PIRATE, PIRATE]),
        Detention => (REBELS, [X_RED, X_RED, Z_BANDIT, Z_BANDIT]),
        Pursuit => (EMPIRE, [TIE, TIE, SABER, SABER]),
        Yavin => (REBELS, [Y, Y, X_RED, X_RED]),
        Trench => (REBELS, [X_RED, Y, X_RED, X_RED]),
        Probe => (EMPIRE, [ADV, ADV, SABER, SABER]),
        Ridge => (REBELS, [Y, Y, A, A]),
        Evacuation => (REBELS, [YT, Y, X_RED, X_RED]),
        Asteroids => (EMPIRE, [BOMBER, BOMBER, TIE, TIE]),
        FleetHunt => (SCUM, [FIRESPRAY, FIRESPRAY, FANG, FANG]),
        CloudCity => (SCUM, ["spicerunner", SCYK, SCYK, SCYK]),
        Bespin => (REBELS, [YT, X_RED, A, A]),
        Palace => (SCUM, [PIRATE, PIRATE, FANG, FANG]),
        Carkoon => (SCUM, ["trandoshanslaver", FIRESPRAY, SCYK, SCYK]),
        Speeder => (EMPIRE, [SABER, SABER, SABER, SABER]),
        Bunker => (REBELS, [B, B, Y, Y]),
        Ambush => (REBELS, [X_RED, X_RED, A, A]),
        Flagship => (REBELS, [B, B, A, A]),
        Reactor => (REBELS, [YT, A, X_RED, X_RED]),
    };
    deploy(battle, [wing; 2])
}

fn deploy(battle: Battle, wings: [(&'static str, Pilots); 2]) -> [Fleet; 2] {
    use Battle::*;
    let (inner, outer) = match battle {
        Blockade | Spaceport | Yavin | Ridge | Evacuation | Asteroids | Bespin | Carkoon
        | Speeder | Ambush | Flagship => (110_000, 250_000),
        Dunes | Detention | Pursuit | Trench | Probe | FleetHunt | CloudCity | Palace | Bunker
        | Reactor => (55_000, 165_000),
    };
    let lanes = [-inner, inner, -outer, outer];
    // At 405 mm even a large base fits entirely in the starting zone.
    let [(host, left), (guest, right)] = wings;
    [
        (
            host,
            std::array::from_fn(|i| (left[i], Pose::new(lanes[i], -405_000, 0))),
        ),
        (
            guest,
            std::array::from_fn(|i| (right[i], Pose::new(-lanes[i], 405_000, 180_000))),
        ),
    ]
}
