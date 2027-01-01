# Play a match and check synchronization

Use the same build and base pack on both sides. Versions 0.8.6 and 0.8.7 use **protocol 35** and **save format 27**. Releases 0.8.2 through 0.8.5 use protocol 34. Public releases from 0.6.0 through 0.8.1 use protocol 33. See the [network protocol](protocol.md) for version history.

[Connect](#connect-two-players) · [Set up the table](#set-up-a-mission-with-obstacles) · [Play a round](#play-a-round) · [Check combat](#resolve-an-attack) · [Reconnect](#reconnect-and-resume) · [Run the scripts](#automated-interface-and-save-checks)

For a local game against the computer, see [Play against the computer](solo.md).

## Connect two players

1. Both players choose **Play Private** and enter recognizable names when prompted. The host chooses **Host a game**, then **Copy invite code**. Send the code privately to the other player.
2. The guest pastes the code under **Join a game** and clicks **Join a game**. Keep the default connection settings for an internet test. Check that the names shown on both sides match the players.
3. Use [Rebels](scripts/training-rebels.json) and [Empire](scripts/training-empire.json). Click **Place squad** on just one computer. Confirm that only the owner sees the list and the other player cannot see ships, cards or obstacles. Reconnect and verify that the list is still private. Confirm the second squad and check that both appear together. Try the reverse order in another game. An unrevealed squad stays in memory, so import it again if you close the game before the reveal.
4. To compare the two clients, turn on **Diagnostics and network** in **Settings**. Open the game menu and expand **Diagnostics**. Once both clients have processed the same actions, compare the sequence number (`seq`), state hash and card data hash. Hover over the short hashes to see their full values. This setting leaves the rules unchanged.

Repeat the import with the links in [yasb-rebels.txt](scripts/yasb-rebels.txt) and [yasb-empire.txt](scripts/yasb-empire.txt). Paste each URL directly into **Import squad**. Compare the preview with the XWS version. Expect 50 points per squad, four Rebel ships, six Imperial ships and three obstacles per player. Try an unknown pilot ID and verify that the game blocks confirmation until you correct the link.

To check mat synchronization, choose different mats in **Settings** before connecting. Both players should see the host's mat after joining. Change it on the host while connected, then again while the guest is offline. Verify the guest sees the latest selection on reconnect and gets their own preference back after leaving the game.

To check **☰ → Report a bug**, enter a short title and description. Close the window with Esc, then reopen it and check that your draft is still there. Use **Copy report** to inspect the text. The game adds the version, OS and protocol. Check the character count and that **Publish report** is disabled if the description is too long. Use **View public reports** to open the list without signing in. Keep test reports off the public list.

### One computer with two windows

From the repository root in PowerShell, point the script at the executable and pack you want to test. Its defaults use `target/debug/icewing.exe` and `pack`.

```powershell
cargo build --locked -p icewing-app -p icewing-cli
./docs/scripts/local-match.ps1 -FromSetup
```

This creates two separate profiles under `scratch/training`, connects the windows over loopback, imports both squads and selects **Scramble the Transmissions**. Take over at the setup roll. Use `-Exe` and `-Pack` to choose other paths. With `-Capture` the windows stay hidden and the script exits at the handoff point.

<a name="misja-z-przeszkodami"></a>

## Set up a mission with obstacles

Once both squads are revealed, confirm three obstacles per player. Check that the host can only choose or draw a mission once both sets are ready. Have the host click **Random mission**. Both players should see **Mission · Random** in the top bar and the same result under **Random mission #1**. On the host, click **Reroll mission**. Check that the scenario changes, both panels show **Random mission #2**, and each draw appears once in the journal. Only the host can reroll. After the first-player roll starts, the button should disappear.

To check the result before rolling for first player, run [the host script](scripts/mission-reroll-host.ron) and [the guest script](scripts/mission-reroll-guest.ron) together or use [the single-client script](scripts/mission-reroll.ron) with its built-in opponent.

For the placement checks, have the host choose a different mission manually. The random label should disappear. Undo should restore the draw and leave both revealed lists intact. Choose **Scramble the Transmissions** before continuing.

1. **Check the obstacle lists.** ICE-Wing takes a valid set of three obstacles from each squad list. If a list is missing its set, choose three different tokens in the gallery and click **Confirm selection**. Reopen **Obstacles** on the top bar to revise your set before the roll.
2. **Roll first player.** Check that both players see the same result. Try placing an obstacle before completing the objectives. The game should reject it and leave the table unchanged.
3. **Place the objectives.** In Scramble, the central satellite is already on the mat. Take turns placing the other two. Use `Q` and `E` to rotate by 15° or hold `Shift` for 1° steps. Only the player placing the token should see the teal area for its center. Click to place. Check the orientation from both windows.
4. **Place all six obstacles.** Pick an obstacle, click **Cancel** and check that all six tiles reappear and the tint disappears. Repeat with `Esc`. Pick any remaining token, including one from the other player's set. Try a position too close to an edge and another overlapping an objective. Check the reason for each refusal, then pick a legal position. You can adjust your most recent obstacle until the next placement. Once your opponent places a token, try dragging or undoing your earlier placement. It should stay put.
5. **Deploy ships.** Follow the initiative order shown by the game. Drag a ship with the left mouse button and use `Q` or `E` to turn it. Move it alongside one of your deployed ships. Within 3 mm, check that their fronts or centers line up and the gap between bases snaps to 20 mm. Hold `Shift` to move freely, then release it to restore snapping. Check that both players see the same position after you let go. If the ship has a turret, set its initial facing under **Attack**. Check that deploying the next ship locks the previous ship's position and turret. Resolve any required card or device placements at their own steps.
6. **Start round 1.** Choose **Next phase**. An incomplete setup should tell you what is missing. Both clients should enter Planning together.

### Flip an obstacle

Pick an asymmetric debris token. Click **Flip** in the top bar to see **Side B** and check the mirrored outline and teal placement area. Press **F** to switch back. Rotate with **Q/E** and repeat. Your opponent should see the result only when you place it. Hold the left mouse button on the last token, press **F** and release at the same spot. **Undo** should restore just the previous side. Try the same correction with a move and a rotation. One **Undo** should restore all three changes together. Check the sides again after reopening the save.

## Check flight, collisions and sound

In **Settings → Interface**, turn **Animations** on for free flight, moving parts, weapon effects and 3D terrain. Turn it off to restore the pegs and flat tokens. The bases and token outlines always determine measurements.

Under **Settings → Sound**, use **Master volume** to adjust the whole game. Set it to **0%** to mute everything while keeping the mix. Each player can adjust **Ships and combat**, **Bombs and mines**, **Dice rolls**, **Tokens and locks** and **Interface** independently. Click **Test** beside a group to hear a sample at the current volume. Changes take effect immediately and are saved in your profile.

Try [dice and tokens](scripts/effects-dice-tokens.ron) with `--live`. Listen for a focus token landing and lifting, a target lock, and the difference between rolling one, two and four dice. **Dice rolls** also controls rerolls, dice bouncing on the tray and first player rolls. **Tokens and locks** includes spending and recovering Force and charges. Both groups start at the previous **Ships and combat** level.

Try the [lock reroll](scripts/e12b-lock.ron) with **Tokens and locks** muted. You should still hear the dice. Swap the two volume levels and check that you hear the lock while the dice stay silent.

**Bombs and mines** covers drops, launches and detonations. Try the [ion bomb](scripts/effects-blast.ron), [seismic charge](scripts/uip-device-seismic.ron) and [proximity mine](scripts/uip-device-mine.ron). Set the group to **0%** and verify that [torpedoes](scripts/effects-torpedo.ron) still play. In an existing profile, bombs start at the previous **Ships and combat** level.

1. Fly a bank, then try a barrel roll or a boost. The hull should tilt, roll or accelerate while the base stays flat. Confirm that undo restores the same position and heading on both clients.
2. Check a short maneuver that bumps another ship. Both hulls should recoil briefly. A template crossing a ship with a clear final position should produce no collision. Crossing an asteroid should throw off fragments near the rock.
3. With a Hyena or Vulture equipped with the appropriate struts, finish a maneuver overlapping an asteroid or debris cloud. Click the configuration card during obstacle review. After a successful flip the droid settles onto the terrain. Test a turn in place and a straight 2 departure. The [Hyena test](scripts/effects-landing.ron) plays through opening the card and performing a calculate action.
4. Resolve an attack, including each manual modification window. Compare a miss with a hit on shields and a hit on hull. The shot and impact should play after resolution. The impact should follow the projectile and the ship base should stay put.
5. Check the original token under a bomb, a mine and a satellite. Rotate the camera and confirm that the token still determines placement and range. Compare this with the same scene on a client with animations turned off.
6. Watch the [X-wing and TIE/fo](scripts/effects-engines.ron) and the [four ships in formation](scripts/effects-hover.ron) for a few seconds. Check that the ships drift independently and the exhaust follows each hull. A landed droid should stay still with its engines off. Idle motion is silent. During a maneuver, listen for a change in engine tone between ship types and a second sound during a boost or roll.
7. Compare the [Blaze and the gas cloud](scripts/effects-blaze.ron) after detonation from above and from the side. Check that the flames and sparks clear the base as a ship moves onto the token.
8. Watch the [YT-1300 turret rotate](scripts/effects-turret-rotate.ron). The guns and the arc indicator should turn together. Compare [the upper gun](scripts/effects-turret-yt1300.ron) with [the lower gun](scripts/effects-turret-bottom.ron). Both shoot to starboard, using opposite ends of a double arc. The guns should settle back into position after firing. Disable animations and verify that the indicator still follows the chosen arc.
9. Compare the [Y-wing turret](scripts/effects-turret-ywing.ron) firing two pairs to starboard with the [four wingtip cannons](scripts/effects-wing-guns.ron) and the [TIE Advanced v1](scripts/effects-salvo.ron). Listen for a sound with each flash. The number of bolts is a visual effect. One attack still has one result.
10. Compare [Hit](scripts/effects-hit.ron) and [Crit](scripts/effects-crit.ron) on an unshielded T-65. The last bolt of a critical volley causes a second burst, spinning debris and stronger recoil. Compare [Hit on shields](scripts/effects-shield-hit.ron) with [Crit on shields](scripts/effects-shield-crit.ron). Look for violet arcs that follow the shield dome and listen for the second electrical crack. [Mixed damage](scripts/effects-mixed.ron) should show the last shield absorbing an ordinary hit before the critical hull impact. For a still, use `ICEWING_TABLE_FRAME=shot:0.54`.
11. Compare [a lethal burst](scripts/effects-destroy.ron), [simultaneous fire](scripts/effects-destroy-simfire.ron) and [damage outside combat](scripts/effects-destroy-damage.ron). The last shot should reach the T-65 before it breaks apart. A ship awaiting simultaneous fire stays on the table until the end of its initiative step. The plate stays level until the hull breaks up. Compare the sound and debris of a [large freighter](scripts/effects-destroy-yt.ron) with the T-65. Check that the explosion plays once and that Undo restores the ship. With animations off, removal is immediate.

For a local demonstration, run a script in a fresh test profile. Replace the pack path if needed. The ordinary screenshot mode freezes motion and mutes playback.

~~~powershell
target/debug/icewing.exe --offline --live --data-dir scratch/flight-demo --pack pack --script docs/scripts/effects-bump.ron
~~~

Other examples include [asteroid impact](scripts/effects-crash.ron), [boost and roll](scripts/effects-boost-roll.ron), [wing mechanisms](scripts/effects-config.ron), [torpedo](scripts/effects-torpedo.ron), [drop](scripts/effects-drop.ron) and [detonation](scripts/effects-blast.ron).

For repeatable screenshots of idle motion, use `--screenshot` without `--live` and set `ICEWING_TABLE_FRAME=idle:0.5` for the third second. With `ICEWING_TABLE_FRAME=idle:0` and `ICEWING_TABLE_STEPS=150`, frames 000 through 150 cover six seconds at 25 frames per second, including both endpoints.

Use `ICEWING_TABLE_FRAME=turret:0.5` with the rotation script to freeze the guns halfway through the turn. Use `shot:0.32` with a combat script for a burst in flight. Set `ICEWING_TABLE_FRAME=destroy:0.51` in the lethal burst example or `destroy:0.29` for the freighter to see the pieces after breakup. To capture a sequence, set the fraction to zero and choose the number of steps with `ICEWING_TABLE_STEPS`.

### Use your own sound effects

Put short Ogg Vorbis files you are allowed to use in `%APPDATA%\ICE-Wing\sounds` on Windows or `~/.icewing/sounds` on Linux. With `--data-dir`, use the `sounds` subdirectory of that profile. Restart the game to hear changes. The other player keeps their own audio. Missing or invalid clips fall back to the built-in sounds. To restore a default, move the override out of the folder.

Use a single mono or stereo stream, 8–96 kHz, up to 4 seconds and 512 KiB per file. For rapid fire use one bolt per recording with no leading silence. Aim for 0.2–0.35 seconds per bolt. The game controls the rhythm and varies the pitch.

| Effect | File names |
| --- | --- |
| Lasers and rotating guns | `red-laser.ogg`, `green-laser.ogg`, `turret.ogg` |
| Cannons, ion cannons and launches | `cannon-pulse.ogg`, `ion-pulse.ogg`, `launch.ogg` |
| Shield contact | `shield-hit.ogg`, `shield-crit.ogg` |
| Hull contact | `hull-hit.ogg`, `hull-crit.ogg` |
| Ship destruction | `destroy.ogg` (main blast about 220 ms after the first spark) |
| Engines | `plasma.ogg` (X-wing), `whine.ogg` (TIE), `racer.ogg`, `droid.ogg`, `rotor.ogg`, `pulse.ogg`, `hauler.ogg`, `fly.ogg` |
| Actions, collisions and devices | `roll.ogg`, `boost.ogg`, `kick.ogg`, `servo.ogg`, `barrier.ogg`, `armor.ogg`, `blast.ogg`, `release.ogg` |
| Dice, by pool size | `dice-one.ogg`, `dice-two.ogg`, `dice.ogg` (three or more), `die-tap.ogg` (single impact) |
| Tokens and locks | `token-place.ogg`, `token-lift.ogg`, `lock.ogg` |
| Interface | `select.ogg`, `confirm.ogg`, `deny.ogg`, `click.ogg` |
| Alternate flybys | `tie-b.ogg`, `tie-c.ogg`, `xwing-b.ogg`, `xwing-c.ogg`, `ywing-b.ogg` |
| YT-1300 and Firespray | `falcon-a.ogg`, `falcon-b.ogg`, `falcon-c.ogg`, `firespray-a.ogg`, `firespray-b.ogg` |
| Special engines | `interceptor.ogg`, `shadow.ogg`, `bomber.ogg` |
| Special Operatives | `ops-heavy.ogg`, `ops-omicron.ogg`, `ops-shuttle.ogg`, `ops-racer.ogg` |
| Special weapons | `falcon-gun.ogg`, `slave-gun.ogg`, `heavy-gun.ogg`, `droid-gun.ogg`, `ion-gun.ogg`, `proton.ogg` |
| Secondary explosions | `ion.ogg`, `seismic.ogg`, `bomb.ogg`, `mine.ogg` |
| Ship destruction by size | `destroy-b.ogg` (small), `destroy-a.ogg` (medium), `destroy-c.ogg` (large) |

Version 0.5.0 includes 68 sound effects. These include edited recordings contributed for the project and effects created with OpenAI Sound. Ships with multiple engine recordings cycle through them on successive maneuvers. To check three flybys per ship, run [this test](scripts/effects-flybys.ron) with `--live` in a fresh profile. Verify that each ship keeps its characteristic engine tone.

With the [Special Operatives models](tts-audit.md#special-operatives), run [the lineup](scripts/special-ops.ron) to inspect all eight hulls. [Blue Ace in flight](scripts/ops-flight.ron) shows the two orange jets on Torra's racer. [Tormentor](scripts/ops-heavy.ron) rotates both cannons between the cockpit and the port wing. The [rear attack](scripts/ops-shot.ron) checks the firing direction. Use `--live` to hear the engines. For screenshots, set `ICEWING_TABLE_FRAME` to `move:0.55`, `turret:0.5` or `shot:0.40` for the respective script.

Developers can build a private executable with a custom mix by setting `ICEWING_SFX_DIR` to an absolute directory of prepared Ogg files for that build. Use only the effect names listed above. Files in the player's profile take priority. For a standard build leave the variable unset. Source recordings and private mixes stay outside version control.

## Player controls

### Solo pace and ship actions

1. Choose **Play with a bot**. Check that the **Bot pace** controls are visible below the difficulty. Select **Next button**. When **Next** appears, press **N** once. Check that the opponent makes one decision. Pause the clock and press **N** again. Resuming the clock should leave the decision pending. On Windows, [test-solo-next.ps1](scripts/test-solo-next.ps1) checks the sequence numbers and hashes.
2. Coordinate another friendly ship with the ship console collapsed. Check that the recipient opens on **Fly** with its legal actions. Finish or skip the granted action. If a linked action is available, check that the recipient remains selected. Try [Squad Leader](scripts/uip-squad-leader.ron) for a restricted action bar, a skipped action and an undo.
3. Reveal a Tallon Roll. **Execute** should offer **Forward**, **Center** and **Back** without moving the ship. Cancel, open it again, select an alignment and confirm. If the chosen position overlaps another ship but an alternative is clear, the move should be refused. [The Tallon Roll script](scripts/uip-tallon.ron) compares the state before and after the alignment window opens.

### First launch and tutorial

1. Use a fresh profile. Click **Play now**, restart with the same profile and check that the question stays closed. Connecting to an opponent should leave the controls reference closed too. Use **F1** to open it yourself.
2. On another fresh profile, click **Start tutorial**. Select Luke and hover over his pilot card. The full card should stay hidden until you right-click it. Move the pointer off the card, set a speed 1 straight and confirm the phase. Pause and resume the timer, advance again and wait for the bot to finish activating.
   - Click **Servomotor S-foils** before revealing the dial. Check the Open side. Click **Reveal**, **Execute**, the focus icon and **Tokens**.
   - At the start of Engagement, click **Heightened Perception**. Check that Luke spends one Force and moves to initiative 7 in the queue. Choose **Attack**, select the target and resolve the attack.
   - When the bot declares its attack, wait a few seconds. It should hold the roll until you click **Luke Skywalker** to recover a Force. Resolve each **Roll**, **Done** and **Apply damage** that appears. Confirm **Next phase**. **Finish tutorial** should return to the menu with no new save or entry in History.
3. Reopen **Tutorial** from the main menu. Try another tab, collapse the controls, change the dial, use **Ctrl+Z** and try **☰ → Restart tutorial**. Check **Exit tutorial** before the round ends. Restart the program and verify the question stays closed.
4. From a regular match, open **☰ → Tutorial**. Practice in the separate window. Make a move and exit. Check that the original ship, phase and log stay unchanged. The shared clock keeps running unless paused separately. If the browser blocks pop-ups, check the message in the original window.
5. On the browser launch page, choose **Play with a bot** first. After completing the tutorial and entering a name, check that the bot panel opens. On another fresh profile, choosing **Tutorial** directly should open the practice table without an extra question.

The [welcome script](scripts/ui-welcome.ron) shows the prompt and the [tutorial script](scripts/ui-tutorial.ron) opens the practice table. The [card exercise](scripts/ui-tutorial-cards.ron) clicks, undoes and repeats all three abilities. It passes Luke’s attack to reach his defensive ability sooner. Use the XWA 50P-2.2 pack. These scripts use temporary settings. Use a normal launch with a separate `--data-dir` to test persistence.

### Keyboard and mouse

These shortcuts apply to the player window. Click outside chat and other text fields before testing them. Press `F1` for the in-game reference. The default **TTS** layout follows the [Tabletop Simulator camera controls](https://kb.tabletopsimulator.com/player-guides/basic-controls/). Switch layouts in **Settings → Camera controls**.

| Task | Control |
| --- | --- |
| Select a ship | Left click, or `1`–`8` for your own ships in initiative order |
| Cycle through ships | `V` or `Shift+Tab` |
| Ping the mat at the pointer | `Tab` |
| Scroll the pilot tabs in a narrow window | Drag the bottom strip or use the mouse wheel over it |
| Collapse or expand ship controls | Click the arrow at the right of the bottom pilot strip |
| Reveal and execute a dial | `Shift+Space` once per step in TTS, `Space` in Orbit |
| Start an attack | `Shift+A` in TTS, `A` in Orbit, then click a target |
| Cancel a selection, deselect or open the game menu | `Esc` |
| Advance the phase | `Enter` |
| Allow one bot action when **Next** appears | `N` |
| Request an undo | `Ctrl+Z` |
| Read a full card in the card panel | Right-click the card. Right-click it again or move the pointer off it to close the preview. |
| Toggle cards, ship previews on hover, or the Journal tab | `C`, `H` or `J` respectively |
| Hide or restore ship labels on the board | `L`. Choose initiative, hull, shields, turret and dial in **Settings → Interface → Ship labels**. Each player keeps their own choices. |
| Orbit, pan or zoom | Right drag, middle drag or mouse wheel |
| Pan with the keyboard in TTS | `WASD` |
| Zoom to the pointer and back in TTS | `Z` or middle click |
| Reset the view to your side in TTS | `Space` |
| Top view or focus on the selected ship | `T` or `F` |
| Point something out | Hold `Alt` and click the table, a ship or a card. Drag from ship to ship for an arrow. |

As the guest, rotate the view and pan left with `A`. Check that this leaves Attack closed. With a dial ready to reveal, `Space` should reset the view to your side and keep the dial secret. Try scrolling over the table and over a panel. Only the table should zoom toward the pointer. Switch to Orbit and restart. Check that the wheel now zooms toward the center and the button hints match `F1`.

Collapse the ship controls and check that the selection, cards and tokens stay visible. The combat panel still opens during an attack. After combat, click the up arrow to restore the controls. For scripted checks use `UiOpen("console.collapse")` and `UiOpen("console.expand")` after selecting a ship.

A shared pointer should disappear after a few seconds without changing `seq` or the state hash. Check this while both players are idle.

**Chat** is available below the queue throughout the game. If the queue is collapsed, click **Chat** to expand it. Write a message and press `Enter` or click **Send**. Press `J` outside the text field to add or remove **Journal**. While reading the journal, have your opponent send a message. The **Chat** tab should show the unread count and play a short chime. Click it to read the message. Check that regular journal entries and your own messages produce no chat alert. Set the interface volume to zero to mute the chime.

## Check the action bar, tractor tokens and bombs

- From round 2, try **Fly → Scenario action** in Scramble, Ancient Knowledge and Salvage. The button commits the action before checking range. [In range](scripts/ui-scenario-action.ron), only **Scramble #0** should appear. Choose it to finish. [Out of range](scripts/ui-scenario-miss.ron), the attempt uses the action. Trying **Skip action** afterwards should fail. Undo restores the step.
- [Tow a supply cache](scripts/uip-salvage.ron) and check the crate beside the base and the gold symbol in the squad strip. **Jettison** is a separate choice at the end of activation. The opponent places the cache. Undo both steps to recover the crate. The teal diamond in [Ancient Knowledge](scripts/uip-knowledge.ron) follows the ship until it spends or discards Knowledge.
- In the [card marker fixture](scripts/ui-card-tokens.ron), check two calculates on Automated Target Priority and stress beside Babu Frik's charges. Compare the card names, originals, descriptions and zoomed views. Clicking a marker should leave the card ability alone. Check [Torra Doza](scripts/ops-racer-card.ron) and [Power Diverted](scripts/ops-config-card.ron) with the Special Operatives artwork installed.
- [Destroy a ship](scripts/effects-destroy-damage.ron). Its miniature should leave the board. Hover over the grey **Lost** entry on each player's strip. Check that its pilot and upgrades match the ship at removal. Toggle hover previews off with **H**, click the entry and check that **Esc** dismisses the preview. The cards must be read-only. Undo the damage and check that the active entry returns only once.

- Run [Stygium Array](scripts/uip-phantom.ron). In System, open **More → Decloak**. Try **Evade after decloaking** before moving, then after a successful decloak. Compare **Perform Evade** with **Skip Evade**. Try the same ability from the pilot card. Echo uses bank templates.

- Run [Ancient Knowledge scoring](scripts/uip-knowledge.ron). After scoring four objective points, close the score window and click **Choose ship**. Click **Discard** on a ship with Knowledge. The opponent should only see who is choosing. Undo should restore the choice. At two points neither side discards.
- Run [the TIE Advanced v1 roll](scripts/uip-linked-roll.ron). The ship starts with one barrel roll icon. After the roll the only action left should be a red Focus. Undo restores the previous choices.
- Run [Tactical Officer](scripts/uip-ability-action-colors.ron) and check for both red and white **Coordinate** icons. Try each separately with the same recipient. Only the red one should give the acting ship a stress token.
- Run [Squad Leader at range 2](scripts/uip-squad-leader.ron) and [just beyond range 2](scripts/uip-squad-leader-fail.ron). Click the red **Coordinate** icon under **Fly → Actions**. When Soontir Fel is in range, choose him. His console should open automatically, even if collapsed. Check that he can Focus but cannot Boost. Skipping his action should return to the Black Squadron Ace. Undo should reopen Soontir’s options. When no eligible ship is in range, the attempt should fail immediately and keep the Ace selected. The Ace gains one stress either way. Undoing the coordination should restore the action and remove that stress.
- Run [Thweek in the System Phase](scripts/uip-tractor-thweek.ron). Click the pilot and choose **Gain tractor** in a fresh game. The player assigning the token chooses whether to move the ship the first time it reaches its size threshold each round. Try staying put, boosting and rolling. When an opponent moves the ship, its owner can then rotate it 90° for a stress token.
- Equip Captain Nym with Havoc, Proton Bombs, Skilled Bombardier, Trajectory Simulator and Genius. In System choose **Device: speed -1** on Skilled Bombardier, then click Trajectory Simulator. A single bomb should launch forward with the 4 straight template. On a separate round without a device use, complete a full maneuver and choose **Device: speed +1** before Genius. The bomb should drop behind the ship using the 2 straight template. The sensor works only in System. Nym still decides whether to prevent detonation separately.
- Run [Nym with Thermal Detonators](scripts/uip-device-nym-bombardier.ron). The first detonator should launch forward with the 4 straight template and the second should drop behind the ship with the 2 straight template. Repeat manually, selecting the second device for both the shorter template and the launch. Try selecting those modifiers in either order before placing the pair. Only the selected device should launch forward. **Clear** cancels the selected modifier.

## Play a round

- Both players must choose **Next phase**. Have one player click twice, then send a chat message. Check that the phase waits for the other player. Move a ship during setup to check that both confirmations clear.
- Enter the End phase together. Check the breakdown on both screens. A ship worth 11 points that first awards 5 points should award the remaining 6 when lost in a later round. Check the total again after undoing and re-entering the phase. Click the score during planning to inspect earlier rounds. Use `uip-round-points.ron` to check the panel on a contested satellite.
- Click **Stats** next to the clock before combat, during an attack and after the clock reaches zero. Missing rolls show a dash. **Esc** closes the panel. Run [Live stats](scripts/ui-stats.ron) to check that an open panel updates during the attack. Expect three red dice for the host and two green dice for the guest.
- Run [Dice luck](scripts/ui-dice-luck.ron) and open the completed game in **History**. The final score and the last replay frame should agree. Expect five red dice for the host including two lock rerolls, three for the guest and two green dice each. The scripted changes to blanks should leave the original luck scores intact. For a manual check, one critical hit, one hit, one focus and one blank give (100 + 80 + 10 + 0) / 4 = 47.5%, or 2.5 percentage points above the red average. Green averages 40%. After undoing the last confirmation, check that **Stats** still works. In the replay, press **S** and rewind to the first attack. The panel should exclude all later dice.
- Check that the clock stays at **75:00** throughout setup and the first Planning phase. In the first System phase click the clock to pause. Both players and the observer should see **PAUSED**. Reconnect while paused, then resume from the other window. Repeat with a saved game. A disconnect during normal play pauses the clock automatically until reconnection. During Planning in round two the clock should keep running. At zero, finish the current round manually.
- Give a ship a focus token and a lock, then select another ship. Check for focus on the first ship and a red lock only on the target, both on the table and on the strips. Hover over the lock to verify its source. Spend it to reroll dice and check that it disappears on both screens.
- Check **FIRST** against the dice result. At equal initiative, activate all of that player's ships before the opponent activates theirs. Check the same order during Engagement, including passes. Ships destroyed at that initiative retain simultaneous fire.
- Hover over overlapping groups of tokens. Check their owners, the ship holding each lock and the locked object. Watch the observer window as the ships move.

Players decide when to use optional effects. Click a pilot or upgrade card to try its ability. The game checks the attempt, resolves mandatory effects and pauses for required decisions or rolls. An icon on an action bar does not guarantee that the action is legal.

| Phase | What to do | What to verify |
| --- | --- | --- |
| Planning | Select a maneuver for each ship that needs a dial. Change one choice, then have both players confirm **Next phase**. | The opponent sees the dial is set and cannot see the maneuver. Only the second confirmation starts the first-player roll. Both clients enter System with the same winner. |
| System | Use any chosen card effects and resolve required device or remote steps. Click **Next phase** when finished. | Required choices go to the right player. Optional abilities do not appear as recommendations. |
| Activation | Work from low to high initiative. Select **Reveal**, then **Execute**. Use the ship's action bar or a card, or select **Skip action**. | Try revealing the next ship before closing the current action step. Check that skipping closes the step and leaves mandatory effects intact. Try both orders when a friendly bump and an obstacle require rolls. |
| Engagement | Work from high to low initiative. Use **Attack** for a primary attack, click an upgrade card to fire a special weapon, or **Pass**. | Check the target, range, obstruction and dice on both clients. Follow the [attack sequence](#resolve-an-attack). |
| End | Resolve outstanding effects and compare mission scores. Advance to the next round if the game continues. | Check token cleanup, recurring charges and Force recovery. The next Planning phase calls for new dials and a new first-player roll. |

The free **Measure** tab is available during setup. In a round, check that the relevant range or arc overlay closes when the targeting step ends. A barrel roll offers alignment choices without a preview of the ship's final position.

### Resolve an attack

Run `./docs/scripts/local-match.ps1 -Capture -ArcPreview -Pack <pack>` to check two clients. The guest verifies three primary bands, cancellation and two turret bands. Both copies and both replays must end at the same hash on entry 6. Only the attacker sees the target list. Repeat with the guest attacking.

Run [Captain Nym with Veteran Turret Gunner](scripts/uip-nym-gunner.ron). After the three-die primary attack, click the gunner and **Attack · Dorsal Turret**. At range 2 check for two attack dice. Repeat with the turret rotated to face a second target. **Skip bonus attack** ends the opportunity.

1. Compare **Attack targets** with the table. Check ships and remotes for the selected weapon, range, **In bullseye** or **Outside bullseye**, and **Clear** or **Obstructed**. If both lines appear, their bullseye status should match. Try clicking an out-of-arc or out-of-range target on the table. The game should explain the refusal. Choose a legal row and compare the weapon, range and dice counts. When equally short lines differ in obstruction, choose the obstructed row or use `Shift` while clicking on the table.
   After a partial maneuver, check that ships touching at the guides have range 0. A two-die primary attack should still roll two dice.
2. The attacker clicks **Roll** for the red dice. The defender modifies attack dice first, then the attacker. Check the pilots and IDs in the top bar against the red attacker and green defender on the table. The arrow appears when there is space between them.
   With **Proton Torpedoes** or **Adv. Proton Torpedoes**, the first hit automatically becomes a critical hit in the attacker's window. With multiple hits, check that only one changes and the game skips die selection. Repeat with no initial hits and use a lock or focus to get one. Check that the conversion happens once, including on the last charge. The attacker still clicks **Done**.
   With **Proton Cannons**, reroll blanks into a focus and a hit. Check that you can choose which result to turn into a critical hit.
   With **XX-23 S-Thread Tracers**, check that each question identifies the ship taking the lock and the target. The script `uip-thread-tracers.ron` stops on the second of three identical pilots.
3. The defender rolls the green dice. The attacker modifies defense dice first, then the defender.
4. In each modification window, the player shown chooses any effects and clicks **Done**, even when making no changes. Select a die for Force, calculate or evade. Focus changes all eligible focus results unless a card limits the effect. To spend a lock, select the exact dice and click the lock. For a card that grants a reroll, select the dice and use **Reroll selected dice**.
5. Follow the windows before and after neutralization, with the attacker first in each pair. The defender handles neutralization. Follow **Done** or **Apply damage** as displayed. Compare hits, critical hits, shields lost and damage dealt. The dice trays and journal should agree on both clients.
6. Open **Journal** with `J`. Each [faceup damage card](scripts/e12b-crit.ron) should have a separate red **Crit** entry with its title and the receiving ship's number and name. Even **Direct Hit!** should be listed after it repairs itself. A critical hit absorbed by a shield adds no card entry. A facedown card stays unnamed until exposed, when **Crit revealed** identifies it. Compare both journals again after reconnecting.

Check that a player cannot skip the other player's window, edit a die face, hand out arbitrary tokens or freely adjust hull and shields. During the round, turning a turret requires a rotate action or a card effect. An invalid attempt should leave the confirmed state unchanged.

### Check card decisions and undo

- For multiple targets, select ships in the intended order. Remove one with the cross or by clicking it again, then choose **Confirm**. A single target needs only one click. Test **Cancel** or `Esc` while your own ability is waiting for its first choice and its activation is still undoable.
- For a choice made by the opposing player, check both screens. When using Darth Vader as crew, choose a target that already has a focus token. Check which player chooses between losing a green token and taking damage.
- Use [0-0-0](scripts/uip-ability-000.ron) against one of three identical pilots. On the other screen, check the ship number and name in the decision panel and the matching highlight on the table. Allow the calculate token, then use [Asajj Ventress](scripts/uip-ability-asajj.ron) on a different ship with focus. Check that the highlight moves and only the selected ship can spend its token. Repeat with no green token. The journal and notification should identify the ship that automatically gained stress.
- Compare available and spent charges before and after use. The game pays the ability cost. Confirm that the last spent charge remains visible and the row fits below a wrapped title.
- Try `Ctrl+Z` on a reversible move. Check that its automatic effects also revert. Compare the resulting state on both clients. A resolved roll cannot be undone. An earlier move cannot be undone to bypass an attack already in progress.

## Reconnect and resume

Use separate computers and networks for this check. Keep each player's original profile throughout the test. The guest's saved identity lets the host recognize a returning player.

1. Disconnect the guest during a required choice, such as a device roll or dice modification. Record how long it takes the host to notice. Check that the host cannot answer a question assigned to the guest.
2. Restore the guest's connection and wait for synchronization. Compare `seq` and both hashes. Confirm that the same player still owns the choice and that resolving it applies the effect exactly once.
3. Repeat with a guest restart. Use **Play Private → Join a game** from the same profile with the current invitation. If the host also restarted, the host uses **Continue** at the bottom of the main menu or **History → Continue** for an older game and sends the new invite code privately.
4. Repeat while a private choice is pending, such as a hidden Zam card. Keep the matching `.icesecret` file alongside the save. Confirm that the owner can reveal the original choice after reconnecting.
5. With a matching CLI build, run `icewing-cli hash <save.icesave>` on each machine for saves taken at the same sequence number. Compare the results with each other and the in-game state hash.

In the new menu, check that the single **Continue** shortcut shows only the latest unfinished game you hosted or played against a bot. The save must have both squads or diagnostic test ships. Empty tables, finished games and guest saves should never appear there.

If card versions differ, the guest should switch to the host's data using the local store or an available YASB download. A different base pack, or a missing version while offline, can prevent joining. After leaving the game, check that the guest's own card data selection returns.

## Check the observer and replay

With the default internet connection, use **☰ → Share observer link → Copy observer link** on the host. Open it in two fresh browser profiles. Repeat from the guest. The table should show the mat, deployed ships, objectives, obstacles and devices. Confirm that a later viewer starts at the current position. Player chat, unrevealed dials, private choices and placement previews must stay off the broadcast. The observer link must fail as a player invite. A third player cannot join the match.

In the observer, click a ship to follow it, use `F` to reverse the table and `Esc` to restore the full view. Check that `Tab` only shows camera controls. Press `Space`, `R`, `Home` and the arrow keys while the players continue. The viewer must stay live and have no game save. **Stop sharing** on the host should end both host viewers and invalidate that URL. The guest's link should still work. Leave the game on the guest and verify that the remaining feed ends too.

After the game, open **History** on both profiles and click **Replay** for each local save. Check that the finished match has no **Continue** button. Compare the final score and public events with the live view. See [ICE-Wing Observer for OBS](watch.md) for capture settings and replay controls.

Crop screenshots to remove invitation codes, chat and hidden information. Keep saves, private choice files, player name files and profile keys on the players' machines.

<a name="automatyczna-próba-interfejsu-i-zapisów"></a>

## Automated interface and save checks

Run these commands from the repository root in PowerShell 7 on Windows. The examples assume the debug binaries built above and a local `pack` directory. Each test uses fresh profiles. Keep the output directory printed by each script for troubleshooting.

```powershell
./docs/scripts/local-match.ps1 -FromSetup -Capture
./docs/scripts/local-match.ps1 -Obstacles -Capture
./docs/scripts/test-devices.ps1 -Only uip-live-setup,uip-live-round,uip-live-attack,uip-live-wings
```

The first two runs compare the host and guest at `seq=5` and `seq=24` respectively. If `icewing-cli.exe` is next to the game, they also replay both saves and check the hashes. The four single-window tests use a second player in the same process.

| Scenario | Check |
| --- | --- |
| [uip-obstacle-flip](scripts/uip-obstacle-flip.ron) | YASB lists, flipped debris and the F shortcut during placement |
| [obstacle-sides](scripts/obstacle-sides.ron) | Two identical debris tokens on opposite sides, both at the same angle |
| [uip-live-setup](scripts/uip-live-setup.ron) | XWS obstacles, two rotated satellites, rejected early placements, six obstacles and ten deployed ships |
| [uip-live-round](scripts/uip-live-round.ron) | Two rounds, rejected actions, a full attack and entry into round 3 |
| [uip-live-attack](scripts/uip-live-attack.ron) | A prepared engagement with normal rules enabled for combat. Test illegal edits, timing and the attack overlay. |
| [uip-live-wings](scripts/uip-live-wings.ron) | A configuration card used at the correct time, its effect on the attack and rejected attempts at other times |

To check the observer, use the path to one of the resulting saves with several public events. For example, replace the sample path below with the save from `uip-live-round`.

```powershell
./docs/scripts/test-observer.ps1 -Save 'scratch/match/host.icesave' -Pack pack
```

The script checks multiple replay frames for a visible mat. Inspect the screenshots for correct ship positions and legible labels. A texture check alone cannot verify either.

For broader coverage, run `./docs/scripts/test-devices.ps1 -AllBot`. This selects `uip-*.ron` scripts with a bot and a `PrintHash` step. Each run checks the exit code, screenshot and CLI replay hash. It stops on the first failure. Use `-Only uip-click-flow,uip-click-r2 -Frames 200` for the two R2-D2 cases or `-RemotesOnly` for buoys, probes, swarms and commandos.

### Prepared scenarios for two windows

Run `./docs/scripts/local-match.ps1` with one option from the table. These fixtures can prearrange positions and bypass steps to reach a specific test. For a normal match starting at setup, use `-FromSetup`. Adding `-Capture` checks the state at handoff, before the manual steps below.

| Option | What to check after handoff |
| --- | --- |
| `-Chat` | Both tables should show Hoth. The guest starts with a different preference and waits for Bespin, then Hoth, before replying. The host should see **Chat (2)** next to **Journal**. Open Chat to see all three messages and clear the count. The guest can already read them with Journal off. |
| `-RazorCrest` | Choose **Reveal and equip** and check Contraband Cybernetics and its charge. Undo the reveal, restart both clients and reveal the same choice again. |
| `-Docking` | Check the Ghost's rear weapon with AP-5 docked. Try the front guides, then **Rear guides** and a speed-1 straight. Verify the extra weapon disappears and AP-5 has one action. Repeat with an emergency deployment and disconnect before the damage roll. |
| `-Commandos` | Move Clan Wren with **Remotes** and **Straight 2**. Undo and repeat. At initiative 2, test the range-1 attack with three red dice and one remaining charge. Check that the team cannot use its dice effect twice in one attack. |
| `-Remotes` | Move the DRK-1 with a speed-2 template. Try to move it twice in System. On a swarm overlap, check the guide choice, undo and the effect at initiative 0. In another run, attack a remote and check the modification windows. |
| `-Buoys` | Select the carrier under **Remotes**. Rotate a buoy, try the edge, then retry closer to the center. Check that the angle survives rejection and both buoys are placed before deployment. Test the card against a target at range 0–1 of a buoy. |
| `-Devices` | Check the proximity mine and two bombs. After activation, choose the order in **Resolve next device** and verify fuse and ion effects. Reconnect while choosing between two ships overlapping a mine. |
| `-Detonations` | Resolve the Blazer Bomb first. Check the guest's roll, the new Blaze with its fuse, both pending Thermal Detonators and the Electro-Chaff Cloud. Finish each detonation before engagement. |

For a headless pair of CLI clients, use `./docs/scripts/test-session.ps1 -Scenario devices`. Check the drop, undo, second drop and damage resolution for each ship. Run `cargo test -p icewing-cli --test device_resume` for restart cases involving templates, mine victims, detonation order and guest rolls.

Other useful fixtures include [multiple targets](scripts/uip-ability-multi.ron), [a granted action with a target choice](scripts/uip-ability-ahsoka-hondo.ron), [a repeated action](scripts/uip-ability-granted-card.ron) and [emergency deployment](scripts/uip-emergency.ron). The two-client `uip-ability-host` and `uip-ability-guest` scripts need separate profiles.

### Integrated graphics performance

Close other test clients and wait for compilation to finish. Use the adapter name from Bevy's log.

```powershell
./docs/scripts/test-performance.ps1 -Bin target/debug -Pack pack -Adapter 'AMD Radeon(TM) Graphics'
```

The script verifies the adapter and graphics preset in the log. It measures two views of a nine-ship scene at 1920×1080 with Low and Medium graphics. Each view warms up for 300 frames before three samples of 300 frames each. Check both the average and the longest frame in `samples.csv` under `scratch/performance`. The measurements cover a stationary camera after movement ends. For a shorter test, add `-View close -Preset medium -Size 1280x720 -Samples 1`.

## Historical test cases

The following cases preserve the earlier test plans for comparison. Their old menu labels, manual editing controls and unrestricted undo behavior belong to previous builds. Use the current steps above when testing 0.7.1.

### Stage 7 — connection and data versions

- **Steps 1–11.** On a test table without a pack, the host and guest placed Kestrel and Wasp, committed hidden dials, revealed them, executed moves and tried a collision. They compared the journal, dice, counters and final state hash.
- **Steps 12–17.** The guest disconnected and later rejoined with the original profile. The host continued for several entries. The test compared the log tail and hashes after reconnection, a guest restart and a host restart.
- **D1–D6.** The guest pinned a different card data version, joined the host, compared the active data hash, left, checked that the pinned version returned and unpinned it. The failure cases covered an incompatible base pack and an unavailable host version.
- [Single-process test](scripts/e7.ron), [host](scripts/e7-host.ron) and [guest](scripts/e7-guest.ron) covered the original connection flow. The [restart host](scripts/e7-restart-host.ron) and guest [before](scripts/e7-restart-guest1.ron) and [after](scripts/e7-restart-guest2.ron) restart exercised recovery of three missed entries. The historical two-client and restart runs ended at `seq=28` and `seq=13` respectively.

### Stages 10b and 10c — controls and a complete round

| Case | Original check |
| --- | --- |
| P1–P2 | Change a hidden dial, verify secrecy on the other client and compare both views after revealing and executing it. |
| P3–P4 | Undo a move and its stress cost. The original cases also used unrestricted dial undo. |
| P5 | Compare shared pointers and confirm that they leave the log unchanged. |
| P6–P7 | Advance through a full round and compare card costs, replacement maneuvers and journal entries. |
| P8–P9 | Inspect hover previews, both sides of cards, text wrapping and selection in a cluster of six to eight ships. |
| P10 | Compare the final sequence number and state hash. |

The [single-window fixture](scripts/e10b-final.ron) used a bot. Its [host](scripts/e10b6-host.ron) and [guest](scripts/e10b6-guest.ron) counterparts ran in separate processes, each with a fresh profile and one undo per side.
