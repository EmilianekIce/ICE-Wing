# ICE-Wing tabletop model audit

This report covers the 27 December 2026 audit of the Tabletop Simulator (TTS) mod at revision `8a0fccb`, the ICE-Wing 27b test pack and YASB card data `d1db4e25`. The audit scripts read the source files without modifying them.

## Model coverage

| Check | Result | Scope |
| --- | ---: | --- |
| OBJ files in the mod's `assets` directory | 702 | 278 used in conversion, 424 omitted from the pack |
| GLB files in the pack | 280/280 | Positions and UV coordinates matched the source at every triangle corner, including meshes assembled from multiple files |
| Tabletop model and image paths checked by the script | 86/86 | Includes 30 obstacle models used during setup |
| Base pilot catalog | 707/707 | Models and paint schemes for 83 ship types |
| Catalog after the YASB update | 710/730 | Models, paint schemes and silhouettes on the bases for 83 of 87 ship types |
| Bases with printed inserts, color markers and pegs | 730/730 | Three sizes, four peg types and 43 distinct inserts in use |

Many cards share a hull. Some models combine several OBJ files. The 424 omitted files include 135 from the older `ships` directory, 83 range bands from `Items/arcranges`, 13 rulers, 24 items from the HotAC campaign and 11 files from `colliders`. The ICE-Wing core calculates ranges and collisions. A missing GLB for a ruler does not establish a measurement error.

The GLB check detects changes to geometry or texture coordinates during conversion. Card assignments, side selection, scale, placement, orientation and materials require separate checks. The audit did not include a visual inspection of every possible card combination on the table.

## Corrections and sources

| Item | What changed and how it was checked |
| --- | --- |
| Satellites and supply caches | Both use the two-sided `assets/models/epic/objective_new.obj` model and the `objectiveTokenAMG.jpg` texture atlas. The model was outside the regular token directory. Rotation also applies to the 20-vertex outline from `ObjectiveTokenData.lua`, including the notches and guides. The game uses this outline for distance, contact, placement and scoring. Dropping a cache preserves its orientation. |
| Turrets | `SingleArcIndicator` and `DualArcIndicator` use the colors and scales from the mod's saves. Mounting follows `Spawner.lua` and `ArcIndicatorBase.lua`. The indicator rotates independently of the ship. The player selects a facing when the rules allow it. |
| Bases | The earlier version placed a printed insert on a simple block. The renderer now uses `base.obj` models, the `Base_ID_Marker`, `Base ID MED` and `Base ID LAR` strips, and pegs assigned according to `Spawner.lua`. The B-wing has its own peg. |
| Missing silhouettes | The font lacked glyphs for eight ship types in the base catalog. Seven images from ship directories restore the markings for 76 pilots, covering both BTA-NR2 variants. |
| Hull configurations | Flipping a configuration card used to leave the mesh unchanged. The T‑65, T‑70, B-wing, U-wing, Gauntlet, HMP, Hyena and Vulture now use the corresponding state from `ShipDb.lua`. These eight chassis account for 108 pilot cards. Switching the model requires the matching configuration upgrade. |
| Configuration card scans | For Servomotor S-foils, Integrated S-foils, Stabilized S-foils and Pivot Wing, the primary scan shows the open side. The data and rules start with the closed side. The image and crop lookup accounts for this difference. |
| Devices | The renderer now selects the correct models and atlas regions for seven bomb types as well as Blazer Bomb, Blaze, Proximity Mine, Electro-Chaff and Spare Parts. Other corrections cover buoys, commando teams and the texture regions for DRK‑1 and Buzz Swarm. |

## Known differences

- Four additional Special Operatives ship types appear in the newer YASB data. They are the First Order TIE/rb Heavy (6 pilots), Sheathipede I-class Shuttle (5), Omicron-class Attack Shuttle (4) and Resistance Racer (5). The audited mod assigns no model, texture or silhouette to these identifiers. The 27b test pack used placeholders. Version 0.5.0 includes the models below.
- Han Solo, Hodo and JoJo from Special Operatives use the default paint schemes for their existing chassis. The pack contains four optional hyperspace ring variants. The audited card data has no corresponding double-sided configuration for them. The additional Firespray canopy is a customization option.
- The mod includes a buoy model but lacks the `SensorBuoys.png` image. The game distinguishes the two sides by color. The DRK‑1 probe and Buzz Swarm use the mod's textures on the outlines specified by the rules because the areas of the visual models differ by about 4–5%. ICE-Wing still generates some status tokens and measuring tools from graphics or geometry in the application.
- The 27b spectator view used simplified 2D ships and public outlines. It did not transmit the player's screen. For the current 3D observer window, see [ICE-Wing Observer for OBS](watch.md). Older packs may lack some of the additional models.

## Special Operatives

The development pack with YASB `59e296d4` (effective data `43c34731`) covers **87 of 87 chassis and 730 of 730 pilot cards**. Eight new miniatures cover the 20 cards previously missing a hull. Each has a separate paint atlas, a silhouette projected from the top and local coordinates for its engines and weapons. See [visual and audio sources](third-party-assets.md#special-operatives-in-the-development-build).

Run the generator **after** building the base media. The command replaces existing files with the same names in the eight output directories. Use a copy of the pack if you have custom models. The optional `--preview` switch needs `moderngl` and an OpenGL 3.3 context. It writes four views per model to PNGs in the output directory.

```sh
python -m pip install numpy pillow mapbox-earcut
python docs/scripts/special_ops/build.py --out pack
python docs/scripts/audit-ship-models.py --pack pack --effective-data PATH_TO_VERSION
```

In `media/ships/resistanceracer/`, the folders `black`, `blue`, `green`, `red` and `yellow` correspond to Griff Halloran, Torra Doza, Hype Fazon, Freya Fenris and Bo Keevil. Each pilot uses the matching mesh, texture and base icon. A ship preview without a pilot uses Blue Ace. A legacy single-model folder remains a fallback.

The accompanying `mounts.json` stores the vertex count, nozzle positions, radii and colors, forward and rear ports in local millimeters. The First Order TIE/rb also records its pivot and the start of its rotating vertex range. The game checks the range against the topology in `table/effects/gunnery/mounts.rs` before splitting the mesh. After changing this turret, check the exported count and the two barrel ends against the catalog and run `cargo test -p icewing-app special_operatives_rigs -- --ignored` with `ICEWING_TEST_PACK` pointing to the generated pack.

## Supply your own files

When the index has no available model for one of the four ship types below, ICE-Wing checks `media/ships/<xws>/` in the active pack. Use the full chassis identifier as the directory name.

| Chassis | Directory replacing `<xws>` |
| --- | --- |
| First Order TIE/rb Heavy | `firstordertierbheavy` |
| Sheathipede I-class Shuttle | `sheathipedeiclassshuttle` |
| Omicron-class Attack Shuttle | `omicronclassattackshuttle` |
| Resistance Racer | `resistanceracer` |

Place `model.glb` in the directory. The renderer looks for `texture.png` first, then `texture.jpg`. Without a texture it uses the player's color. A separate `icon.png` (RGBA with the silhouette in the alpha channel) works even without a GLB.

Use a single mesh primitive with positions, normals and UV coordinates. Orient the model with Y up and the nose pointing toward −Z. The scale is 17.2945 mm per unit. The model center sits on the peg at a height of 63 mm. The renderer reads the first primitive of the first mesh and ignores node transforms and embedded GLB materials.

Buoys accept `media/tokens/devices/SensorBuoyRed.png` and `media/tokens/devices/SensorBuoyBlue.png` mapped to the UV coordinates of `Buoy.obj`. The game generates a fallback independently for each color. The `Beta.json` and `TS_Save_110.json` saves assign the external `SensorBuoys.png` atlas to a different mesh, `SensorBuoyBorder.obj`. The available sources do not establish whether its UV coordinates match `Buoy.obj`.

These files are optional. The report lists them separately because there are no corresponding source OBJ files for comparing the additional ship models. The test pack did not include these supplemental files.

## Inspect movement and combat frames

In screenshot mode, `ICEWING_TABLE_FRAME` accepts a time fraction from 0 to 1. For example, `move:0.55` freezes a turn 55% of the way through. In the `effects-salvo` test, `shot:0.30` shows the beams in flight and `shot:0.54` shows contact with the shield. The scripts use confirmed game events. With the variable unset, the screenshot shows the final state.

Run the examples from the repository root in PowerShell with a debug build and the pack in `pack`. Each example creates a new output directory.

```powershell
$folder = (New-Item -ItemType Directory -Path "scratch/frames-$([guid]::NewGuid())").FullName
$previousFrame = $env:ICEWING_TABLE_FRAME
try {
    $env:ICEWING_TABLE_FRAME = 'move:0.55'
    ./target/debug/icewing.exe --offline --no-relay --bind 127.0.0.1:0 --pack pack --data-dir "$folder/flight-profile" --script docs/scripts/effects-flight.ron --screenshot "$folder/flight.png" --exit-after 1200
    $env:ICEWING_TABLE_FRAME = 'shot:0.54'
    ./target/debug/icewing.exe --offline --no-relay --bind 127.0.0.1:0 --pack pack --data-dir "$folder/salvo-profile" --script docs/scripts/effects-salvo.ron --screenshot "$folder/salvo.png" --exit-after 1200
} finally {
    $env:ICEWING_TABLE_FRAME = $previousFrame
}
```

## Reproduce the checks

Use the matching mod sources and pack. For `--effective-data`, provide the directory for a specific version in the card data store. Omitting that option checks only the base catalog. The CSV lists the source paths for each OBJ. The JSON report includes the affected pilot identifiers and configuration mappings.

```powershell
$folder = (New-Item -ItemType Directory -Path "scratch/models-$([guid]::NewGuid())").FullName
$data = Read-Host 'Path to the card data version directory'
python docs/scripts/audit-table-models.py pack --csv "$folder/models.csv"
python docs/scripts/audit-ship-models.py --pack pack --effective-data $data --json > "$folder/ships.json"
./docs/scripts/test-devices.ps1 -Bin target/debug -Pack pack -Only uip-table-models,uip-live-setup,uip-live-round,uip-live-attack,uip-live-wings
```

With the same card data, the T‑65 with closed wings in `uip-live-attack` rolls two red dice at range 2. In `uip-live-wings` the player opens the wings by clicking the card before activation and rolls three dice at range 2. The game rejects a second attempt to flip the card after revealing the maneuver.
