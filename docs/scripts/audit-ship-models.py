#!/usr/bin/env python3
"""Sprawdza dobór modeli i nadruków dla każdej karty pilota bez ulepszeń.

python docs/scripts/audit-ship-models.py --pack pack
python docs/scripts/audit-ship-models.py --pack pack --effective-data KATALOG_WERSJI --json

Katalog wersji pochodzi z lokalnego magazynu ICE-Wing. Może wskazywać też
bezpośrednio jego podkatalog data. Skrypt nie uruchamia skryptów modu ani
nie pobiera plików. Sprawdza ścieżki i prymityw GLB używany przez grę.
Nie weryfikuje renderingu ani legalności konkretnej eskadry.
"""

import argparse
import json
import re
import struct
import sys
from collections import Counter
from functools import lru_cache
from pathlib import Path


FACTIONS = {
    "rebelalliance": "rebel",
    "galacticempire": "empire",
    "scumandvillainy": "scum",
    "resistance": "resistance",
    "firstorder": "first-order",
    "galacticrepublic": "republic",
    "separatistalliance": "separatists",
}

# ShipDb.lua / CompositeBase.lua SetConfiguration i nazwy stron w danych kart.
# Indeks w Config.States zaczyna się od 1. GLB model zawiera stan 1,
# state1.glb zawiera stan 2. Kolejność stron karty może być odwrotna.
CONFIG = {
    "asf01bwing": "stabilizedsfoils",
    "t65xwing": "servomotorsfoils",
    "t70xwing": "integratedsfoils",
    "ut60duwing": "pivotwing",
    "gauntletfighter": "swivelwing",
    "hmpdroidgunship": "repulsorliftstabilizers",
    "hyenaclassdroidbomber": "landingstruts",
    "vultureclassdroidfighter": "grapplingstruts",
}

RACERS = {
    "griffhalloran-specialoperatives": "black",
    "torradoza-specialoperatives": "blue",
    "hypefazon-specialoperatives": "green",
    "freyafenris-specialoperatives": "red",
    "bokeevil-specialoperatives": "yellow",
}


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def keyed(path):
    return {entry["xws"]: entry for entry in read(path)}


@lru_cache(maxsize=None)
def model_ok(path):
    """GltfAssetLabel::Primitive { mesh: 0, primitive: 0 }."""
    try:
        with path.open("rb") as f:
            magic, version, size, length, kind = struct.unpack("<4sIII4s", f.read(20))
            if (magic, version, size, kind) != (b"glTF", 2, path.stat().st_size, b"JSON"):
                return False
            if length > size - 20:
                return False
            doc = json.loads(f.read(length))
            primitive = doc["meshes"][0]["primitives"][0]
            pos = primitive["attributes"]["POSITION"]
            return doc["accessors"][pos]["count"] > 0
    except (OSError, ValueError, TypeError, KeyError, IndexError, struct.error):
        return False


def plate_kind(stats):
    # icewing-data/src/squad.rs ship_card oraz icewing-app/src/bases.rs print_kind.
    attacks = [s for s in stats if s["type"] == "attack"][:4]
    arcs = {(s.get("arc") or "Front Arc").strip() for s in attacks}
    if "Full Front Arc" in arcs:
        return "fullfront"
    if "Front Arc" in arcs:
        return "frontback" if "Rear Arc" in arcs else "front"
    return "bullseye" if "Bullseye Arc" in arcs else "none"


def icon_keys():
    # Używamy tych samych mapowań co bases.rs. Oddzielnie liczymy brak
    # znaku w czcionce oraz brak sylwetki po próbie wczytania PNG.
    source = Path(__file__).resolve().parents[2] / "crates/icewing-app/src/bases.rs"
    text = source.read_text(encoding="utf-8")
    keys = text[text.index("const SHIP_GLYPHS:"):text.index("pub fn ship_glyph(")]
    mapping = text[text.index("const SHIP_ICON_ALIASES:"):text.index("fn icon_key(")]
    glyphs = set(re.findall(r'\("([a-z0-9-]+)",', keys))
    aliases = dict(re.findall(r'\("([a-z0-9-]+)", "([a-z0-9-]+)"\)', mapping))
    return glyphs, aliases


def supplemental_ships():
    path = Path(__file__).resolve().parents[2] / "crates/icewing-app/src/table.rs"
    text = path.read_text(encoding="utf-8")
    keys = text.split("const SUPPLEMENTAL_SHIPS:", 1)[1].split(";", 1)[0]
    return set(re.findall(r'"([a-z0-9-]+)"', keys))


def icon_ok(path):
    try:
        with path.open("rb") as f:
            header = f.read(26)
            return (header[:8] == b"\x89PNG\r\n\x1a\n" and header[12:16] == b"IHDR"
                    and header[24:26] == b"\x08\x06")
    except OSError:
        return False


def configuration(ship, media, upgrades, count, pack):
    states = ship["model"]["states"]
    key = CONFIG.get(ship["xws"])
    paths = [media.get("model"), *media.get("states", [])]
    result = {
        "pilots": count,
        "states": [s["name"] for s in states],
        "models": paths,
        "complete": len(states) == len(paths) and all(p and model_ok(pack / p) for p in paths),
        "configuration": key,
    }
    if key:
        def suffix(label):
            return label.rpartition("(")[-1].rstrip(")").casefold()

        by_title = {suffix(s["name"]): index for index, s in enumerate(states, 1)}
        sides = upgrades.get(key, {}).get("sides", [])
        result["card_sides"] = [s["title"] for s in sides]
        result["states_for_card_sides"] = [by_title.get(suffix(s["title"])) for s in sides]
    return result


def audit(pack, effective):
    data = effective or pack
    if (data / "data").is_dir():
        data = data / "data"
    manifest = read(pack / "manifest.json")
    active = data.parent / "manifest.json"
    digest = read(active)["data_hash"] if active.is_file() else None
    index = read(pack / manifest.get("media", {}).get("index", "media/index.json"))
    ships = keyed(data / "ships.json")
    pilots = keyed(data / "pilots.json")
    upgrades = keyed(data / "upgrades.json")
    models = index["ships"]
    aliases = {a: k for k, s in ships.items() for a in s.get("aliases", [])}
    font = index["files"].get("assets/Fonts/XWing Dingbats/xwing-miniatures-ships.ttf")
    glyphs, icon_aliases = icon_keys()
    if not font or not (pack / font).is_file():
        glyphs.clear()
    totals = Counter()
    paths = {name: set() for name in ("model", "texture", "plate", "base", "peg", "marker")}
    missing = {name: [] for name in (*paths, "stand", "glyph", "silhouette")}
    variants, default_skins = {}, {}
    icons = {}
    peg_mismatches = {}
    allowed = supplemental_ships()
    extra_models = {}
    for pid, pilot in pilots.items():
        # Klucz pilota i podwozia z karty. Ulepszenia zmieniające łuki są
        # zależne od konkretnej listy. Nie zakładamy ich obecności.
        key = aliases.get(pilot["ship"], pilot["ship"])
        ship = ships[key]
        totals[key] += 1
        media = models.get(key, {})
        own = index.get("pilot_models", {}).get(pid)
        if own:
            variants[pid] = own
        model = own or media.get("model")
        requested = (pilot.get("model") or {}).get("texture")
        textures = media.get("textures", {})
        texture = textures.get(requested)
        if not texture:
            texture = textures.get(media.get("default_texture"))
            if texture:
                default_skins[pid] = texture
        color = RACERS.get(pid) if key == "resistanceracer" else None
        variant = f"media/ships/{key}/{color}" if color else None
        if key in allowed and not (model and (pack / model).is_file()):
            directory = f"media/ships/{key}"
            if variant and (pack / variant / "model.glb").is_file():
                directory = variant
                variants[pid] = f"{directory}/model.glb"
            model = f"{directory}/model.glb"
            texture = None
            if (pack / model).is_file():
                texture = next((p for ext in ("png", "jpg")
                                if (pack / (p := f"{directory}/texture.{ext}")).is_file()), None)
                extra_models[directory.removeprefix("media/ships/")] = {
                    "model": model, "texture": texture, "valid_glb": model_ok(pack / model)
                }
        stats = pilot["stats"] if pilot.get("stats") is not None else ship["stats"]
        faction = FACTIONS.get(pilot["faction"])
        size = ship["size"]
        plate = f"assets/ships-v2/bases/{size}/{plate_kind(stats)}/{faction}.png"
        # bases.rs stand_files i niezależne porównanie z ShipDb (model.peg).
        peg = "bwing" if (size, key) == ("small", "asf01bwing") else size
        expected = (ship.get("model") or {}).get("peg") or size
        if expected != peg:
            peg_mismatches[key] = {"expected": expected, "renderer": peg}
        selected = {
            "model": model, "texture": texture, "plate": index["files"].get(plate),
            "base": f"media/bases/{size}/base.glb",
            "marker": f"media/bases/{size}/id.glb",
            "peg": f"media/bases/pegs/{peg}.glb",
        }
        for kind, path in selected.items():
            glb = kind in ("model", "base", "peg", "marker")
            good = path and (model_ok(pack / path) if glb else (pack / path).is_file())
            if good:
                paths[kind].add(path)
            else:
                missing[kind].append(pid)
        # Podstawkę podmieniamy wyłącznie po wczytaniu trzech siatek.
        if not all(model_ok(pack / selected[k]) for k in ("base", "marker", "peg")):
            missing["stand"].append(pid)
        if key not in glyphs:
            missing["glyph"].append(pid)
            icon = f"media/ships/{icon_aliases.get(key, key)}/icon.png"
            if variant and icon_ok(pack / variant / "icon.png"):
                icons[pid] = f"{variant}/icon.png"
            elif icon_ok(pack / icon):
                icons[key] = icon
            else:
                missing["silhouette"].append(pid)

    states = {
        k: configuration(s, models.get(k, {}), upgrades, totals[k], pack)
        for k, s in ships.items() if (s.get("model") or {}).get("states")
    }
    extra_parts = {
        k: {i: s["model"][i] for i in ("peg", "parts") if s["model"].get(i)}
        for k, s in ships.items() if any((s.get("model") or {}).get(i) for i in ("peg", "parts"))
    }
    return {
        "data_hash": digest,
        "pack_effective_hash": manifest.get("yasb", {}).get("effective_hash"),
        "ships": len(ships),
        "pilots": len(pilots),
        "indexed_ships": len(models),
        "indexed_textures": sum(len(s.get("textures", {})) for s in models.values()),
        "selected_paths": {k: len(v) for k, v in paths.items()},
        "missing": missing,
        "missing_by_ship": {
            k: dict(Counter(pilots[pid]["ship"] for pid in ids)) for k, ids in missing.items()
        },
        "pilot_models": variants,
        "icon_aliases": icon_aliases,
        "icon_paths": icons,
        "pilots_with_png": len(missing["glyph"]) - len(missing["silhouette"]),
        "default_textures": default_skins,
        "configurations": states,
        "configuration_pilots": sum(v["pilots"] for v in states.values() if v["configuration"]),
        "other_variant_pilots": sum(v["pilots"] for v in states.values() if not v["configuration"]),
        "extra_parts": extra_parts,
        "peg_mismatches": peg_mismatches,
        "supplemental_models": extra_models,
    }


def main():
    if not sys.stdout.isatty():
        sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pack", type=Path, required=True)
    parser.add_argument("--effective-data", type=Path, help="katalog wersji z nałożonym YASB")
    parser.add_argument("--json", action="store_true", help="pełne zestawienie, w tym klucze pilotów")
    args = parser.parse_args()
    report = audit(args.pack, args.effective_data)
    if args.json:
        print(json.dumps(report, indent=2, sort_keys=True))
        return
    print("Dane", report["data_hash"] or "bez manifestu")
    if args.effective_data and report["data_hash"] != report["pack_effective_hash"]:
        print("Uwaga, nie potwierdzono zgodności wersji z migawką paczki.")
    print(f"Podwozia {report['ships']}, karty pilotów bez ulepszeń {report['pilots']}")
    paths = report["selected_paths"]
    print(f"Modele statków {paths['model']}, tekstury kadłubów {paths['texture']}, nadruki podstawek {paths['plate']}.")
    print(f"Podstawki GLB {paths['base']}, listwy ColorId {paths['marker']}, trzpienie {paths['peg']}.")
    if report["peg_mismatches"]:
        print("Rozbieżności wyboru trzpienia z danymi", report["peg_mismatches"])
    if report["supplemental_models"]:
        print("Dodatkowe modele użytkownika", report["supplemental_models"])
    labels = {"model": "modelu", "texture": "tekstury", "plate": "nadruku",
              "base": "modelu podstawki", "marker": "listew ColorId", "peg": "trzpienia",
              "stand": "kompletnego zestawu modeli podstawki",
              "glyph": "glifu w czcionce", "silhouette": "sylwetki po uwzględnieniu ikon PNG"}
    for kind, missing in report["missing"].items():
        print(f"Liczba pilotów bez {labels[kind]} wynosi {len(missing)}.")
        if missing:
            print("  ", report["missing_by_ship"][kind])
    print("Liczba pilotów z ikoną PNG", report["pilots_with_png"])
    print("Własne modele mają", list(report["pilot_models"]))
    print("Domyślną teksturę mają", list(report["default_textures"]))
    print("Dodatkowe elementy modeli", report["extra_parts"])
    print("Liczba pilotów na podwoziach z wariantem konfiguracji", report["configuration_pilots"])
    print("Liczba pilotów na podwoziach z innym wariantem", report["other_variant_pilots"])
    for key, info in report["configurations"].items():
        order = info.get("states_for_card_sides", "bez przypisanej karty")
        print(key, info["pilots"], info["states"], order, "GLB OK" if info["complete"] else "brak GLB")


if __name__ == "__main__":
    main()
