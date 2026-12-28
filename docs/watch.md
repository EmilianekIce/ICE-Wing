# Stream or record a match with ICE-Wing Observer

> **Availability** — ICE-Wing Observer is available in [0.2.0](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.2.0) and later. Use the same version as your opponent. Replays require a compatible save format.

Either player can open **ICE-Wing Observer**, a separate, read-only window for live matches and replays. The observer runs on the same computer as the game and takes no player slot. Opening it does not start a broadcast, open a spectator port or create a viewing link. Use OBS Studio to record the window or stream it to your audience.

## Set up OBS Studio

1. During a match, press **Esc** in the game and choose **Observer · OBS**. Select **1920 × 1080** or **1280 × 720**, then click **Open observer window**. If both players are practicing on one computer, open just one observer window.
2. In OBS, add a **Window Capture** source. Select **ICE-Wing Observer**. Set **Window Match Priority** to **Window title must match** and turn off **Capture Cursor**.
3. Leave the observer window open and unminimized. Keep a 16∶9 aspect ratio. Check the OBS preview for a central play area flanked by red and blue squad panels. If the director controls are visible, press **Tab** in the observer to hide them.
4. Before going live, make a short test recording. Close the observer during the test and confirm that OBS never switches to a player's window. Reopen the observer and check the framing again. Repeat this check after changing resolution.

**Match the exact window title.** The player and observer windows use the same executable. Matching by executable alone could expose a player's screen if the observer closes.

To close just the live observer, choose **Esc → Observer · OBS → Close observer** in the game. Leaving the match also closes the observer.

## What viewers see

- **Match and squads.** The header shows the round, phase and scenario. The side panels show player names, factions and scores, and mark the first player. Each squad panel shows ship silhouettes, pilots, initiative, points, upgrades and remaining resources. Red symbols mark lost hull and shields or spent resources. The level of detail adjusts to squad size and available space.
- **Movement and actions.** Maneuvers show direction, speed and, when available, difficulty by color. Captions cover blocks, partial moves and action results. Each player's recent plays include the round number.
- **Combat.** An arrow connects the highlighted attacker and defender. The lower panel shows the weapon, range, attack step, dice and damage dealt. Captions describe confirmed events. If one event has several effects, the caption highlights the main one. Rapid plays may appear with a slight delay so viewers can follow them.

The live observer receives only public match information. Chat, hidden maneuver dials, private choices, position previews, player menus and the identities of facedown damage cards stay out of the feed.

## Camera and playback controls

The observer looks straight down at the mat. With protocol 30, the live view follows the host's mat selection. Saved replays use the default mat. Each player's deployment edge faces their squad panel. The host starts on the left and the guest on the right. Press **F** to swap both sides together. The players keep their own camera angles.

Use these shortcuts **in the observer window**. Pausing, rewinding or changing playback speed has no effect on the players' match.

| Control | Effect |
| --- | --- |
| **Tab** | Show or hide the director panel and timeline. OBS captures this panel whenever it is visible. |
| Click a ship or its squad entry | Zoom in and follow that ship. This disables the automatic camera. Click again to return to the full table. Keep the director panel hidden and overlays visible to use this control. |
| **A** | Toggle the automatic camera. It follows the active ship and shows the full table during attacks. |
| **+** / **−** | Zoom in or out. |
| **F** | Rotate the table 180° and swap the squad panels. |
| **H** | Show or hide pilot labels. |
| **O** | Toggle the table-only view. |
| **Esc** | Return to the full table, stop tracking and hide the director panel. |
| **Space** | Pause or resume playback. |
| **←** / **→** | Pause and step back or forward by one public update. |
| **R** | Replay recent plays, starting up to six captions back. |
| **1** / **2** / **3** | Set playback speed to 0.5×, 1× or 2×. |
| **Home** / **End** | Jump to the earliest available update or return to live play. In a saved replay, **End** jumps to the final frame. |

The live observer keeps up to 240 public updates, including recent plays from before you opened the window. Older updates can drop out of this history during a long pause.

## Replay a saved match

On the host's start screen, find the save under **Continue** and click **Replay**. The observer reconstructs public events from the snapshot in the save. Playback uses its own timing, so pauses between decisions and the length of animations can differ from the original match.

After the players synchronize, ICE-Wing stores their names in an `.iceplayers` file alongside the save. If no matching file is available, the replay uses **Red Squadron** and **Blue Squadron**.

To override the names, pass the host and guest names in that order, separated by a vertical bar. In PowerShell, run the following command from the folder containing `icewing.exe`. Adjust the save and pack paths as needed.

```powershell
.\icewing.exe --offline --observe-save ".\match.icesave" --name "Aurora|Zenith" --pack ".\pack" --size 1920x1080
```

For live play, add `--observer` to your normal launch command to open the observer automatically when the session starts. ICE-Wing reserves `--observer-pipe` for communication between its own processes.

**Keep game files private.** Share the OBS video feed and keep your profile and `.icesave`, `.iceplayers` and `.icesecret` files to yourself. The save contains data needed to resume the match. You do not need to host an ICE-Wing service to stream through OBS.
