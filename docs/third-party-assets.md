# Third-party assets in ICE-Wing

ICE-Wing is an unofficial fan project. ICE-Wing 0.7.1 uses the same pack as 0.7.0 (protocol 33). It includes card images, ship models, playmats, tokens and other materials from the projects listed below. The portable edition embeds the pack in the game executable. The web edition downloads assets from the same pack as needed. The source manifest and media index in the extracted desktop bundle are `pack/manifest.json` and `pack/media/index.json`.

**License scope.** [GPL-3.0-only](../LICENSE) covers the ICE-Wing code. The rights to the Star Wars brand, the X-Wing game, illustrations, card text, symbols, ship designs and models remain with their respective owners, including Lucasfilm Ltd., Disney, Fantasy Flight Games, Atomic Mass Games and the individual creators. This project operates independently of those parties.

**We found no explicit permission in the available materials to redistribute all of the artwork, card text and models.** We also found no license for the version of the points tables used here. This list of sources documents where the files came from. Crediting the creators alone does not grant permission to redistribute their work.

## Start menu

The desktop and browser menus share [three 1200 × 1520 renders](../crates/icewing-app/assets/menu). The scenes were rendered in Blender with the same models, textures and mats as the game. The public match uses two T-65s above Blue Planet Moons, the invitation panel shows two TIE/ln fighters at Bespin Sunrise, and the bot panel uses a Vulture-class fighter against Purple Star Nebula. These source materials come from the Tabletop Simulator mod listed below. The same licensing limitations apply to the menu artwork.

The browser's fourth menu render, [Campaign](../crates/icewing-app/assets/menu/campaign.jpg), uses two T-65s, two TIE/ln fighters and the Death Star Red Moon mat from the same local game pack. The mission table uses the Death Star Surface mat with markings drawn by ICE-Wing.

The [Coruscant](../crates/icewing-app/assets/menu/coruscant.jpg) cover renders two Eta-2 Actis fighters and two droid tri-fighters over the Coruscant Night Side mat. The [Endor](../crates/icewing-app/assets/menu/endor.jpg) cover renders an RZ-1 A-wing, a B-wing, a TIE/in interceptor and a TIE Defender over the Death Star Over Endor mat. Both covers use Blender and the same game pack as the other menu renders. Their mission tables use those two mats with objectives drawn by ICE-Wing.

## AI Made campaign art

The three episode covers use Blender renders of ships, textures and mats from the same game pack as the classic mission covers. The licensing limitations described above also apply to these renders. The **AI Made** badge identifies the mission set. The web client loads the covers from `media/menu` when Campaign opens and draws the titles and badges over them.

| Episode | Mission shown | Formation | Background |
| --- | --- | --- | --- |
| IV | Yavin trench run | One BTL-A4 Y-wing and three T-65 X-wings | Death Star Red Moon Sunrise |
| V | Echo Base evacuation | One YT-1300, two T-65 X-wings and one BTL-A4 Y-wing | Hoth Limb |
| VI | Flagship assault | Two A/SF-01 B-wings and two RZ-1 A-wings | Death Star Over Endor |

The original desert, glacier, forest and asteroid backgrounds were generated with OpenAI image generation for ICE-Wing. These four PNG files live in the separate media pack. The game draws scoring rings over them at runtime. Packs without these textures use the existing planetary or starfield backgrounds.

## Project website

The [home page artwork](../web/landing/assets) includes five Blender renders. The three T-65 X-wings, the Vulture-class droid fighter and the TIE/in interceptor formation use models and textures from the X-Wing mod in the game pack. The interactive views of the Vulture and the interceptors load these models and textures directly from the pack. The same redistribution limitations apply to the interactive views, the renders and the link preview which uses the X-wings. The three skies were generated procedurally for this page. The mode screens, observer camera examples and final dice statistics come from local test sessions. The page uses [Inter](../web/landing/assets/OFL.txt).

## Special Operatives card images

The 0.7.0 pack adds 42 JPEG files from the color edition of [Special Ops Cards](https://www.xwing.life/content), released by the X-Wing Alliance on December 20, 2026. They show 23 pilots, including all five Resistance Racers, and 18 upgrades, including both faces of Power Diverted. The [offline import script](scripts/special_ops/import_cards.py) renders each card at 200 dpi from the supplied PDF. The source PDF and images remain outside the code repository. The same redistribution caveat applies to these images.

## Artwork and models

The pack's `media` directory contains 2,782 asset files and one index. The counts below refer to files, including alternate artwork, card backs and textures. A single card or ship may have several files.

| Source | Materials used | Files |
|---|---|---:|
| [Project Goldenrod, eirikmun, branch 2.5](https://github.com/eirikmun/x-wing2.0-project-goldenrod/tree/2.5/src/images/En) | 735 pilot images and 523 upgrade images | 1258 |
| [Project Goldenrod, SogeMoge, branch 2.0-legacy](https://github.com/SogeMoge/x-wing2.0-project-goldenrod/tree/2.0-legacy/src/images/En) | 89 pilot images and 11 upgrade images | 100 |
| [X-Wing mod for Tabletop Simulator, JohnnyCheese and contributors](https://github.com/JohnnyCheese/TTS_X-Wing2.0/tree/8a0fccbc6a804ae700951b9fcce958cf5926e290/assets) | Ships, textures and silhouette icons (562), dials and maneuvers (311), obstacles (167), tokens (141), bases and pegs (94), dice (31), playmats and tiles (29), bombs (12) | 1347 |
| [X-Wing Miniatures Font](https://github.com/geordanr/xwing-miniatures-font) via the mod | Fonts for symbols and ship silhouettes | 2 |
| [X-Wing Alliance Special Ops Cards](https://www.xwing.life/content) | 23 pilot and 19 upgrade images | 42 |
| [ICE-Wing Special Operatives scripts](scripts/special_ops/build.py) | 8 ship models, 8 textures, 8 files locating engines and weapons, 9 silhouettes | 33 |

We attributed the Goldenrod images by comparing the filenames in both sources with this pack's index. The manifest lists the Goldenrod branches without revision numbers. We saved 760 card images as PNG and 598 as JPEG. We reduced the size of some images. Conversion to JPEG gave transparent corners a dark background. Legacy images supplement the artwork. XWA remains the active points set.

We also obtained ship and equipment data and movement geometry from the mod. The `icewing-pack` tool converts OBJ models to GLB, resizes some textures and saves images as PNG or JPEG. The movement tables come from `MoveLUT.lua` and were originally generated using [xwing_traj](https://github.com/tjakubo2/xwing_traj). The [license in the TTS_xwing code directory](https://github.com/JohnnyCheese/TTS_X-Wing2.0/blob/8a0fccbc6a804ae700951b9fcce958cf5926e290/TTS_xwing/LICENSE) contains the same GPL v3 text as [LICENSE](../LICENSE). We found no confirmation that it covers all files in the separate `assets` directory.

### Changes since 0.1.0

Version 0.3.0 updates the card programs and retains the media files from 0.2.1.

The protocol 26 pack contained 2626 media assets. Version 0.2.0 retains them and adds 81 files from the same revision of the X-Wing mod for Tabletop Simulator by JohnnyCheese and contributors. The additions are included in the counts above.

| Files added | Source in the mod | Use in ICE-Wing |
|---:|---|---|
| 70 PNG images | Ship icons in [`assets/ships-v2`](https://github.com/JohnnyCheese/TTS_X-Wing2.0/tree/8a0fccbc6a804ae700951b9fcce958cf5926e290/assets/ships-v2) | Ship silhouettes on bases and in the observer's squad panels when the font lacks a matching glyph |
| 7 GLB models | [`assets/ships-v2/bases`](https://github.com/JohnnyCheese/TTS_X-Wing2.0/tree/8a0fccbc6a804ae700951b9fcce958cf5926e290/assets/ships-v2/bases) | Small, medium and large bases, plus four pegs including one for the B-wing |
| 3 GLB models | `Base_ID_Marker.obj`, `Base ID MED.obj` and `Base ID LAR.obj` in [`assets/models`](https://github.com/JohnnyCheese/TTS_X-Wing2.0/tree/8a0fccbc6a804ae700951b9fcce958cf5926e290/assets/models) | Colored identification strips for the three base sizes |
| 1 GLB model | `objective_new.obj` in [`assets/models/epic`](https://github.com/JohnnyCheese/TTS_X-Wing2.0/tree/8a0fccbc6a804ae700951b9fcce958cf5926e290/assets/models/epic) | The two-sided model for satellites and supply caches, using the existing `objectiveTokenAMG.jpg` texture |

The [tabletop model audit](tts-audit.md) describes the source models, conversion checks and remaining gaps. The additional icons and models come from the same `assets` directory for which we could not confirm license coverage. The card images, fonts, base data and bundled YASB snapshot are unchanged.

<a id="special-operatives-in-the-development-build"></a>

## Special Operatives in 0.5.0

The 0.5.0 pack retains all 2,707 media assets from 0.4.0 and adds 33 files for Special Operatives. The Resistance Racer has five pilot-specific silhouettes and one common icon. The card images, points tables and YASB snapshot are unchanged. The card programs now let Skilled Bombardier adjust a drop granted by another card outside the System Phase.

The eight additional meshes, paint atlases and base silhouettes are generated from the [ICE-Wing model scripts](scripts/special_ops/build.py). Visual references include the [XWA Special Operatives cards](https://www.xwing.life/content/pnp-special-ops.pdf), the [First Order and Resistance preview](https://oab7cmlczg0okrdz.public.blob.vercel-storage.com/news/SPECIAL%20OPS%20Nov%206%20Preview%20Article.pdf), [the Marauder](https://www.starwars.com/news/ships-of-the-galaxy-the-marauder), the [Sheathipede](https://www.starwars.com/databank/sheathipede-class-shuttle), [TIE Brute](https://www.starwars.com/databank/tie-brute) and the [Black](https://www.starwars.com/databank/black-ace), [Blue](https://www.starwars.com/databank/blue-ace), [Green](https://www.starwars.com/databank/green-ace), [Red](https://www.starwars.com/databank/red-ace) and [Yellow](https://www.starwars.com/databank/yellow-ace) Ace entries. The reference images are not distributed with the models. Details out of view and some dimensions are estimates.

The four new engine cues combine original OpenAI Sound flybys with the project's existing bomber, hauler, droid and racer effects. The in-game files are mono Ogg Vorbis at 48 kHz. All five racers share the racer cue at different playback speeds.

## Card data and rules

| Source | Use in ICE-Wing 0.7.1 | Licensing information |
|---|---|---|
| [xwing-data2 3.9.1](https://github.com/xwingtmg/xwing-data2/tree/0dc446f936e8a3f586195e372e5c31d6a62b78d4) | Base data for ships, pilots, upgrades, conditions, factions and the damage deck | © 2018 Guido Kessels, [MIT](../LICENSES/xwing-data2-MIT.txt). The project's README separately identifies the rights holders for the game's text and images. |
| [YASB 2.5](https://github.com/raithos/xwing/tree/59e296d4ebb67c1b3cd5425c896dbac9e23f0f7b) | A snapshot of `cards-common.coffee` and `cards-en.coffee` that updates the base data | © 2012 Geordan Rosario, [MIT](../LICENSES/YASB-MIT.txt). The original `LICENSE` file is also included alongside the snapshot. |
| [The X-Wing Alliance, xwing-points](https://github.com/eirikmun/xwing-points/tree/ba827ad02242a4c74f2b4d9405e2467b76ab9373/XWA/50P22) | 50P 2.2 points and restrictions dated 20 December 2026 | We found no redistribution license in this revision. |
| [FlyCasual](https://github.com/Sandrem/FlyCasual/tree/c5ed93ae) | Logic for some rules rewritten in Rust. [Scope and differences](flycasual-port.md) | © 2018 Sandrem, [MIT](../LICENSES/FlyCasual-MIT.txt). |

This description covers the data supplied in the pack. After a card data update, players may be using a newer YASB snapshot. See [data sources](sources.md) and [pack format](pack-format.md) for details.

## Rust dependencies

The release includes `LICENSES/Rust-dependencies.txt` for desktop and web builds. The [inventory script](scripts/rust-licenses.py) found 624 distinct external package versions across the three builds, including 546 for Windows, 573 for Linux and 487 for WebAssembly. A package can appear on multiple platforms. The desktop dependency lists match 0.4.0. The web build adds 22 package versions. The inventory includes 538 distinct texts and notices. For 35 packages without a root license file it uses standard license texts based on the Cargo metadata.

## Fonts

- **[Inter 4.1](https://github.com/rsms/inter)**, © 2016 The Inter Project Authors. The application includes the unmodified Regular and SemiBold files under the [SIL Open Font License 1.1](../LICENSES/Inter-OFL.txt).
- **[X-Wing Miniatures Font](https://github.com/geordanr/xwing-miniatures-font)**, © 2014–2017 Geordan Rosario, Josh Derksen and Hinny. Glyph contributors include Hinny, armoredgear7, ScottKarch, FedoraMark and lyerelian. We copied `xwing-miniatures.ttf` and `xwing-miniatures-ships.ttf` unchanged from the mod. The documentation lists MIT as the repository license, while the metadata in both files specifies the SIL Open Font License. We include the [standard texts of both licenses](../LICENSES/X-Wing-Miniatures-Font.txt). The rights to the symbols and silhouettes depicted remain a separate issue.
