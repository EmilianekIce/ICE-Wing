# ICE-Wing

Play X-Wing 2.5 online with a friend. ICE-Wing connects two players over a peer-to-peer session, imports XWS squads, and tracks maneuvers, dice, damage and XWA 50-point missions. You make the tactical decisions and trigger optional abilities. The game checks your actions and resolves mandatory effects.

[Download for Windows x64](https://github.com/EmilianekIce/ICE-Wing/releases/latest/download/ICE-Wing-windows-x86_64.exe) · [Download for Linux x86-64](https://github.com/EmilianekIce/ICE-Wing/releases/latest/download/ICE-Wing-linux-x86_64) · [All releases](https://github.com/EmilianekIce/ICE-Wing/releases)

**New in 0.4.0** — Reveal both squads together, pick or draw a mission and pause the shared clock. After you select a weapon, **Attack targets** shows legal targets, range and obstruction. [Try a match](docs/playtest.md).

> **Both players need the same protocol and card data.** Update both computers to 0.4.0 before connecting. You can resume matches from 0.3.0 and 0.3.1. Older versions cannot open new format 26 saves.

| Build | Network protocol | Save format | Observer window |
| --- | --- | --- | --- |
| [Portable release 0.4.0](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.4.0) | `icewing/29` | 26, reads 25 | Yes |
| [Portable release 0.3.1](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.3.1) | `icewing/28` | 25 | Yes |
| [Portable release 0.3.0](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.3.0) | `icewing/28` | 25 | Yes |
| [Portable release 0.2.1](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.2.1) | `icewing/27` | 24 | Yes |
| [Portable release 0.2.0](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.2.0) | `icewing/27` | 24 | Yes |
| [Portable release 0.1.0](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.1.0) | `icewing/26` | 23 | No |
| [Build from source](#build-from-source) (development) | `icewing/29` | 26, reads 25 | Yes |

For earlier saves and replays, open the matching version with `--offline`. Multiplayer still works with that flag. The updater keeps the old executable next to the new one in a folder ending in the previous version number.

ICE-Wing is a fan-made project in testing. Some card combinations, remotes and reserve interactions still need playtesting.

## Start a match

1. **Download one file** for your system and put it in a writable folder. The portable builds include the cards, models and other game assets. Allow about 600 MB of extra space for extraction on first launch. Keep extra room for updates and previous versions.
2. **Launch the game.** On Windows, open `ICE-Wing-windows-x86_64.exe`. On Linux, use the commands below from the download directory. You need a graphical desktop with Vulkan, windowing libraries, ALSA and udev.
3. **Connect.** One player chooses **Host a game** and privately shares the invitation code. The other chooses **Join a game** and pastes it. Keep the default connection settings so the game can use a relay if direct UDP traffic is blocked.
4. **Import both squads** from XWS. Each list stays private until both players confirm. Check your list before clicking **Place squad**. Once both squads appear, the host picks a mission or clicks **Random mission**. Roll for first player and set up the table. You can play a practice match with squad warnings. A successful import does not certify a tournament list.

```sh
chmod +x ICE-Wing-linux-x86_64
./ICE-Wing-linux-x86_64
```

## Stream or record with OBS

In a match on 0.2.0 or later, open **Esc → Observer · OBS → Open observer window**. Either player can do this. In OBS, add **Window Capture**, choose **ICE-Wing Observer** and require an exact window title match. Disable cursor capture. This keeps the player's private controls out of the recording.

The observer shows both squads, the score, recent maneuvers, actions, attack targets, weapon, range, dice and damage. Since 0.2.1, the host starts on the left and the guest on the right. Press **F** to swap the table and panels together. Click a ship to follow it. Press **Tab** for controls, **R** to replay recent plays and **End** to return to live play. Use **Replay** next to a saved match to watch it offline.

[Observer and OBS guide](docs/watch.md) · [Two-player playtest guide](docs/playtest.md)

## Play a round

Both players click **Next phase** or press **Enter** to advance. The first click marks one player ready. A move, an undo or a disconnection clears both confirmations. Chat leaves them in place.

The 75-minute clock starts in the first **System** phase. Either player can click the clock to pause or resume it for both players. Disconnecting also pauses the clock. A manual pause stays in effect across reconnections and saved games. At **TIME UP**, finish the current round together.

The bottom strip shows tokens and faceup damage on every friendly ship. Hover over a token to see its count and details, including the ships involved in a lock.

The **FIRST** marker identifies the first player. At equal initiative, that player finishes all their ships before the opponent acts, in both Activation and Engagement. You choose the order of your own ships within that group. Hover over a token to identify its owner or see both ships involved in a lock.

- **Planning** — Set a hidden dial for each ship that needs one. Once both players confirm **Next phase**, the game rolls for first player automatically and enters System. The setup roll stays manual.
- **System** — Resolve effects and use any optional abilities you want to trigger. Click the relevant card to start its ability.
- **Activation** — Reveal and execute a maneuver, then take an action or click **Skip action** before activating the next ship. If you have to roll for both a friendly collision and an obstacle, choose which to resolve first.
- **Engagement** — Use **Attack** for a primary weapon. Click the upgrade card to fire a missile, torpedo or other special weapon. Choose a defender and use **Roll** on your turn. Click individual dice for a lock reroll or a single-result modification. Focus changes all eligible focus results. Proton Torpedoes and Adv. Proton Torpedoes automatically turn the first hit into a critical hit once per attack. Click **Done** in each modification window, even if you pass. The defender applies damage at the end of the sequence.
- **End** — Both players see the points earned this round, including objectives and the points awarded for each damaged or lost ship. Click the score to review earlier rounds. Resolve any pending end-of-round effects. In the 50-point missions, the game checks for elimination, the score threshold and the 12-round limit.

**Attack targets** lists legal ships and remote objects for your weapon, along with range and obstruction. Select a row or click the target on the table.

<details>
<summary>Mission objectives and scoring</summary>

The host chooses **Mission** during setup. **Random mission** draws from the five scenarios below with equal probability. Each scores objectives from round two. For multiple objectives, alternate placement starting with the first player. Marker 0 is the center.

| Scenario | Objective |
| --- | --- |
| Chance Engagement | At the start of the End phase, measure from the nearest base edge to the satellite. Within range 0–2 (up to 200 mm), score 4 if alone or 2 each if both players are in range. |
| Assault at the Satellite Array | Place four more satellites. Medium and large ships count twice for control at range 0–1. |
| Scramble the Transmissions | Use **Scramble** to take control of a satellite until another ship captures it. |
| Salvage Mission | Use **Tow** to carry a crate. When you drop it, your opponent sees the placement area on the table. **Place cache** shows the crate outline and checks the chosen spot. |
| Ancient Knowledge | Spend a charge to **Transmit**. Knowledge can be spent in combat. When you score four objective points, choose a ship to lose knowledge. |

The score panel separates ship points, half points, deficit and objective points. See the [rules notes](docs/rules-notes.md) for implementation details.

</details>

<details>
<summary>Obstacles, deployment and firing lines</summary>

Each player brings three different obstacles. ICE-Wing uses the selection from the imported squad when available. Resolve mission objectives, then take turns placing tokens from the shared pool, starting with the first player.

Select an objective or obstacle to see where its **center** can go. The teal area changes as you rotate the token with **Q** and **E**. Hold **Shift** for one-degree steps. The outline turns green at a legal position and red elsewhere. Click the mat to place the token. **Cancel** or **Esc** returns a selected obstacle to the pool. You can adjust your latest placement until the opponent places the next obstacle.

The entire [obstacle outline](docs/obstacle-geometry.md) must be more than 200 mm from the edges and more than 100 mm from other obstacles. Keep mission objectives clear. Deploy ships within range 1 of your edge in ascending initiative order, with the first player breaking ties. Choose the initial turret direction in **Attack**.

If equally short firing lines differ in obstruction, click the target for a clear line or **Shift**-click for an obstructed line. Multiple obstacles on the same line do not multiply the defense bonus. Faceup damage appears above the pilot card. Use **Repair** when the card permits it.

</details>

<details>
<summary>Devices, remotes and local practice scenarios</summary>

Click a device card in the System phase. If an ability changes the template, activate it first. Choose the card that supplies a charge when carrying more than one bomb. For two Thermal Detonators, choose templates separately and use **Place second Thermal Detonator** for the second drop. You can use Delayed Fuses after each drop.

Choose **Next phase** at the end of activation. For simultaneous detonations, each player chooses the order of their devices, starting with the first player. Use **Resolve next device** and finish the effects of one explosion before choosing the next. Mines can trigger on overlap or when a ship moves through them. See [device geometry](docs/device-geometry.md).

For a local two-window game on Windows, build the app and CLI, then run one of these scenarios in PowerShell. Use one scenario flag at a time.

```powershell
cargo build --locked -p icewing-app -p icewing-cli
./docs/scripts/local-match.ps1 -FromSetup -Pack pack
```

| Flag | What to try |
| --- | --- |
| `-FromSetup` | Start before the first roll with two imported lists. |
| `-Obstacles` | Start with six obstacles on the table. |
| `-RazorCrest` | In System, click the title and choose **Reveal and equip**. Use **Ctrl+Z** to practice undo. |
| `-Docking` | Deploy AP-5 from the Ghost using **Reserve → Rear guides** and a speed-1 straight. |
| `-Devices` | Practice with a fused Proton Bomb, a Proximity Mine and an Ion Bomb. |
| `-Detonations` | Resolve two Thermal Detonators, a Blazer Bomb and an Electro-Chaff Cloud. |
| `-Remotes` | Use **Remotes** to move a probe droid or attach a buzz droid swarm. |
| `-Commandos` | Move the commandos and attack a fighter in Engagement. |
| `-Buoys` | Deploy both sensor buoys before placing ships. |

Add `-Capture` to verify the starting state and both replays without opening interactive windows. Each run uses its own directory under `scratch/training`.

</details>

## Updates and privacy

Portable builds check for signed application updates before a match can start. Keep the game open while the progress dialog is visible. The updater verifies the signature, size and SHA-256 digest before installing. **When updating from 0.3.1, restart the game yourself.** Starting with 0.4.0, ICE-Wing automatically restarts after installing an update, using the same profile and launch options. The previous executable stays in a folder ending in `.previous-<version>`.

In **Settings → Updates and card data**, you can change application updates and YASB card updates independently. Use `--check-update` to check without installing or `--offline` to disable both update checks. Multiplayer connectivity is separate.

The default profile is `%APPDATA%\ICE-Wing` on Windows or `~/.icewing` on Linux. Use `--data-dir` to select another directory. Moving the executable leaves your settings, keys and saves in the original profile.

**Keep invitations and profiles private.** Invitation codes can include network addresses. Share only the observer window on stream. Keep raw saves, player metadata, key files and secret files private.

## Build from source

Use the Rust toolchain pinned in [rust-toolchain.toml](rust-toolchain.toml) and the system dependencies required by Bevy. From the repository root, launch a minimal build without a media pack.

```sh
cargo run --locked -p icewing-app -- --offline --no-pack
```

For normal play, supply a compatible local pack with cards and media. The source repository excludes the game media. See [data sources](docs/sources.md), [pack format](docs/pack-format.md), [model coverage](docs/tts-audit.md) and [portable builds](docs/portable.md). Some technical references are in Polish.

```sh
cargo run --locked -p icewing-pack -- check-pack pack
cargo run --locked -p icewing-app -- --pack pack
cargo test --locked --workspace
```

For a local network and replay check on Windows, build `icewing-cli` and run `./docs/scripts/test-session.ps1` in PowerShell. It compares both players' state hashes with the replay of each save.

## License and credits

ICE-Wing source code is licensed under [GPL-3.0-only](LICENSE). This unofficial fan project is unaffiliated with Lucasfilm, Disney, Fantasy Flight Games and Atomic Mass Games.

Portable releases include card art from Project Goldenrod and models, mats and tokens from the X-Wing Tabletop Simulator mod. Third-party materials remain the property of their respective owners. See [third-party materials](docs/third-party-assets.md), [NOTICE](NOTICE) and [license texts](LICENSES/).
