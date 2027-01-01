"""Run the AI Made rule checks in Chromium, compiling only for WASM.

Run python web/test_trilogy_rules.py with the same Rust and Playwright
installation used for the web build. No static server or game data is needed.
"""
import argparse
import base64
import json
from pathlib import Path
from shutil import copyfile
import subprocess

from playwright.sync_api import sync_playwright

from smoke import launch_browser


ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / "scratch" / "trilogy-rules"
TARGET = "wasm32-unknown-unknown"

MANIFEST = """[workspace]

[package]
name = "trilogy-rules"
edition = "2024"
version = "0.1.0"

[lib]
path = "suite.rs"
crate-type = ["cdylib"]

[dependencies]
icewing-core = {path = "../../crates/icewing-core"}
blake3 = "1.8"
ron = "0.12"

[profile.web]
inherits = "release"
opt-level = "s"
panic = "abort"
strip = "debuginfo"
"""

WRAPPER = """
#![allow(dead_code, unused_imports)]
pub use icewing_core::*;
mod fixtures {
%s
    pub mod trilogy {
        include!("../../web/trilogy_rules.rs");
    }
}
"""


def build(suite="trilogy_rules.rs"):
    # Share the core tests' synthetic card, commitment and replay helpers.
    # The rest of rules_tests.rs contains native #[test] registrations.
    tests = ROOT / "crates/icewing-core/src/rules_tests.rs"
    source = tests.read_text(encoding="utf-8")
    end = source.index("\n}", source.index("impl G {")) + 2
    WORK.mkdir(parents=True, exist_ok=True)
    (WORK / "suite.rs").write_text(WRAPPER.replace("trilogy_rules.rs", suite) % source[:end], encoding="utf-8")
    (WORK / "Cargo.toml").write_text(MANIFEST, encoding="utf-8")
    # Resolve the independent harness against the web build's dependency versions.
    copyfile(ROOT / "Cargo.lock", WORK / "Cargo.lock")
    subprocess.run([
        "cargo", "build", "--target", TARGET, "--profile", "web",
        "--target-dir", "target",
    ], check=True, cwd=WORK)
    wasm = WORK / "target" / TARGET / "web/trilogy_rules.wasm"
    return base64.b64encode(wasm.read_bytes()).decode()


RUN = """async data => {
    const bytes = Uint8Array.from(atob(data), c => c.charCodeAt(0));
    const module = await WebAssembly.compile(bytes);
    const results = [];
    for (let i = 0;; i++) {
        let name, error, games;
        const wings = [];
        const {exports} = await WebAssembly.instantiate(module, {env: {
            roster(ptr, len) {
                const text = new TextDecoder().decode(
                    new Uint8Array(exports.memory.buffer, ptr, len));
                wings.push(text.split(" "));
            },
            report(ptr, len, panic) {
                const text = new TextDecoder().decode(
                    new Uint8Array(exports.memory.buffer, ptr, len));
                if (panic) error = text;
                else name = text;
            }
        }});
        if (i === exports.battle_count()) break;
        try {
            games = exports.verify_battle(i);
        } catch (e) {
            error = error || String(e);
        }
        results.push({name, wings, games: error ? 0 : games, error});
    }
    return results;
}"""


def check_points(pack, results):
    data = pack / "data"
    factions = {p["xws"]: p["faction"]
                for p in json.loads((data / "pilots.json").read_text("utf-8"))}
    points = json.loads((data / "points/XWA.json").read_text("utf-8"))["pilots"]
    for row in results:
        if row["error"]:
            continue
        rebels, empire = row["wings"]
        totals = []
        for side, ids in [("rebelalliance", rebels), ("galacticempire", empire)]:
            assert len(ids) == 4 and all(factions[p] == side for p in ids), row
            totals.append(sum(points[p]["cost"] for p in ids))
        assert 0 < totals[0] == totals[1] <= 50, (row, totals)
        row["points_per_side"] = totals[0]


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--pack", type=Path, help="Also verify pilot factions and base XWA points")
    args = cli.parse_args()
    data = build()
    with sync_playwright() as pw:
        browser = launch_browser(pw)
        results = browser.new_page().evaluate(RUN, data)
        version = browser.version
        browser.close()
    if args.pack:
        check_points(args.pack, results)
    report = json.dumps(dict(browser=version, battles=results), indent=2)
    (WORK / "results.json").write_text(report, encoding="utf-8")
    print(report)
    assert results and all(r["games"] > 0 and not r["error"] for r in results)
    assert len({r["name"] for r in results}) == len(results)


if __name__ == "__main__":
    main()
