# Watch a match live with ICE-Wing Observer

The host and guest can each share a live view of the public table. A match has two player seats. Viewers connect separately and can control their own camera. There is no configured viewer limit. Each viewer uses bandwidth on the sharing player's connection and the relay.

## Share a live link

1. Use the default internet connection. During a match open **☰ → Share observer link**. Wait for the relay to connect.
2. Select **Copy observer link** and send it to your audience. You can also select the URL in the text field. Keep the player invite code private.
3. Close the panel and keep playing. Anyone with the link can open it in a browser with WebGPU or WebGL 2. They see the current position immediately, without signing in or joining as a player. Reload to reconnect.
4. To revoke your link, open the panel again and select **Stop sharing**. Going offline or leaving the game also ends your feed. Creating a new link does not reactivate the old one. The other player controls their own link.

The viewer cannot save, pause, rewind or replay the match. The link carries only an address for the live feed. No server stores a replay. As with any live broadcast, people who can see it can make their own screen recordings.

Both the sender and the browser page must support observer links. A desktop sender uses the public ICE-Wing play page. A browser sender uses its current play page, so a localhost preview link works only on that computer. The desktop client can also open a link with `icewing --watch "<link>"`.

## Set up OBS Studio

1. Open the observer link in its own browser window. Keep your player window separate.
2. In OBS, add a **Window Capture** source. Select **ICE-Wing Observer**. Set **Window Match Priority** to **Window title must match** and turn off **Capture Cursor**.
3. Leave the observer window open and unminimized. Keep a 16∶9 aspect ratio. Check the OBS preview for a central play area flanked by red and blue squad panels. If the director controls are visible, press **Tab** in the observer to hide them.
4. Before going live, make a short test recording. Close the observer during the test and confirm that OBS never switches to a player's window. Reopen the observer and check the framing again. Repeat this check after changing resolution.

**Match the exact window title.** Matching by executable alone could expose a player's screen if the observer closes. Closing one viewer leaves the link available to everyone else.

## What viewers see

- **Mission and card markers.** A teal diamond marks Ancient Knowledge. A crate travels with a ship towing supplies. The squad panels show tokens held on upgrades next to their charges. Destroyed ships and ships that fled remain in the squad list as **Lost**.

- **Match and squads.** The header shows the round, phase and scenario. The side panels show player names, factions and scores, and mark the first player. Each squad panel shows ship silhouettes, pilots, initiative, points, upgrades and remaining resources. Red symbols mark lost hull and shields or spent resources. The level of detail adjusts to squad size and available space.
- **Movement and actions.** Maneuvers show direction, speed and, when available, difficulty by color. Captions cover blocks, partial moves and action results. Each player's recent plays include the round number.
- **Combat.** An arrow connects the highlighted attacker and defender. The lower panel shows the weapon, range, attack step, dice and damage dealt. The dice trays animate confirmed rolls. Public critical damage appears by ship and in damage captions. Claimed objectives carry a colored ring and the controlling player’s name. Captions describe confirmed events. If one event has several effects, the caption highlights the main one. Rapid plays may appear with a slight delay so viewers can follow them.

The live observer receives only public match information. Chat, hidden maneuver dials, private choices, position previews, player menus and the identities of facedown damage cards stay out of the feed.

## Live camera controls

The observer looks straight down at the mat. With protocol 30, the live view follows the host's mat selection. Saved replays use the default mat. Each player's deployment edge faces their squad panel. The host starts on the left and the guest on the right. Press **F** to swap both sides together. The players keep their own camera angles.

Use these shortcuts **in the observer window**.

| Control | Effect |
| --- | --- |
| **Tab** | Show or hide the camera controls. OBS captures this panel whenever it is visible. |
| Click a ship or its squad entry | Zoom in and follow that ship. This disables the automatic camera. Click again to return to the full table. Keep the director panel hidden and overlays visible to use this control. |
| **A** | Toggle the automatic camera. It follows the active ship and shows the full table during attacks. |
| **+** / **−** | Zoom in or out. |
| **F** | Rotate the table 180° and swap the squad panels. |
| **H** | Show or hide pilot labels. |
| **O** | Toggle the table-only view. |
| **Esc** | Return to the full table, stop tracking and hide the director panel. |

## Local playback for players

Only the separate local player tools have a timeline. **Space** pauses, **←** and **→** step through events, **R** repeats recent plays and **Home** or **End** jumps to the beginning or end. **1**, **2** and **3** select half, normal or double speed.

When replaying a local save, press **S** or select **Show dice luck throughout replay** under **Tab** to replace the dice trays with both players’ statistics. They cover rolls up to the current event, including when you rewind an unfinished match. The final score of a completed match always includes these statistics.

In the new menu, either player can open **History** in the header and click **Replay** on a local save. In 0.6.1, the host finds **Replay** under **Continue**. The observer reconstructs public events from the snapshot in the save. Playback uses its own timing, so pauses between decisions and the length of animations can differ from the original match.

After the players synchronize, ICE-Wing stores their names in an `.iceplayers` file alongside the save. If no matching file is available, the replay uses **Red Squadron** and **Blue Squadron**.

To override the names, pass the host and guest names in that order, separated by a vertical bar. In PowerShell, run the following command from the folder containing `icewing.exe`. Adjust the save and pack paths as needed.

```powershell
.\icewing.exe --offline --observe-save ".\match.icesave" --name "Aurora|Zenith" --pack ".\pack" --size 1920x1080
```

For live play, add `--observer` to your normal launch command to open the observer automatically when the session starts. ICE-Wing reserves `--observer-pipe` for communication between its own processes.

**Keep game files private.** Share the OBS video feed and keep your profile and `.icesave`, `.iceplayers` and `.icesecret` files to yourself. The save contains data needed to resume the match. You do not need to host an ICE-Wing service to stream through OBS.
