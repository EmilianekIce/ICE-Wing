# ICE-Wing

**Play X-Wing 2.5 online with a friend.** Set your dials in secret and watch your squad fly across a shared 3D table.

### [Play in browser](https://icewing.net/play/) · [Browser guide](docs/web.md) · [Donate](https://ko-fi.com/emilianice)

We've moved to the browser. It's our best-optimized version, and releasing every fix separately for Windows, Linux and Android takes too much time right now. We may resume separate releases later. We also plan an offline app built on the web version. The final app update keeps bot games and local saves. Public and private games now require the browser. Existing online matches can no longer be resumed in the apps.

[Take the interactive tour](https://icewing.net/) · [Watch gameplay](https://icewing.net/about/assets/gameplay.mp4?v=4) · [What's new](https://icewing.net/#updates) · [Touch controls](docs/web.md#touch-controls)

![Wedge Antilles fires past the Millennium Falcon as violet lightning spreads across a TIE Defender’s shields.](docs/screenshots/dogfight.jpg)

*Wedge lands a hit and a critical hit on Countess Ryad. Her shields absorb both. Two shields left.*

## From a hidden dial to a close call

Will that hard turn clear the asteroid? Commit to a maneuver without a preview of where you’ll land. When you reveal and execute it, ICE-Wing moves the ship and checks for overlaps. Now do you barrel roll out of arc or take a lock for the next round?

| Animations on | Animations off |
| :---: | :---: |
| [![An X-wing banks through a speed-two right turn toward Major Vonreg’s interceptor.](docs/screenshots/flight.jpg)](docs/screenshots/flight.jpg) | [![After the same turn, both miniatures stand on pegs above their bases.](docs/screenshots/tabletop.jpg)](docs/screenshots/tabletop.jpg) |

Ships bank into turns, turrets track their firing arcs and wingtip cannons fire in bursts. Shields flare on impact, hull hits throw sparks and destroyed ships break apart.

**Arrange your table.** Open **Settings → Layout** on desktop. Layout 1 starts with cards on the right, Layout 2 puts them on the left and Layout 3 leaves more room for the table. Drag a panel in the preview to move it. Drag its lower right corner to resize it. Right-click two panels to swap them. Switch during play with **Shift+1**, **Shift+2** or **Shift+3**. The game remembers changes and the last layout you used in your local profile. **Reset layout** restores only the selected layout. Turn on **Last rolls** to see dice above the queue. Combat rolls remain visible during attacks.

**Choose card support.** Once both squads are revealed, agree on one mode for the table. Both players can edit the proposal. Compare the highlighted differences or use **Copy opponent**, then each press **Confirm**. Changing the proposal clears approval of the previous version. Solo and the tutorial need only your confirmation.

1. **None** leaves optional card abilities manual.
2. **May** automatically uses the checked abilities whenever their timing and conditions allow. Agree on the same list for both squads, including the side of a double-sided upgrade. In Solo, select abilities for your own squad.
3. **Queue** sets the same limit for both players (1–99, initially 3). Click a card or tap **Use**. Pick an ability if the card has several. A legal ability starts immediately. Otherwise it waits in your private queue until its first legal opportunity. Each entry fires once, independently of the others. Click **×** in Cards to remove it.

You still pick targets, make choices, roll dice and finish each modification window. Damage card repairs remain manual. Support choices and waiting entries belong to the session. Reopening a save starts a new agreement.

**Card previews.** Right-click a card to read it. Move the pointer off the card or right-click again to close the preview. On touchscreens, tap the card name. In **Settings → Play**, turn off **Card previews** to disable both card enlargement and ship previews on desktop. **Show cards on ship hover** controls ship previews separately. The Settings header shows your running game version.

**Prefer the tabletop look?** Open **Settings → Play → Interface** and turn off **Animations** for instant moves, miniatures on pegs and flat tokens. ICE-Wing always measures range from bases and token outlines. You and your opponent can use different settings.

**Sound is independent.** Keep the clatter of dice and the click of a target lock even with animations off. In **Settings → Audio**, five sliders let you balance ships and combat, bombs and mines, dice rolls, tokens and locks, and interface sounds. Use **Test** to hear each group or set **Master volume** to zero to mute the game.

Both players use the host's playmat. Joining a game keeps your own mat preference for the next time you host. Lighting, dice styles, interface scale and camera controls are personal.

**TTS** is the default camera layout. Pan with **WASD** or a middle drag, rotate with a right drag and zoom toward the pointer with the wheel. Press **Z** or click the middle button to zoom in and again to return. **Space** resets the view to your side. Use **Shift+Space** to reveal or execute a dial and **Shift+A** to attack.

Choose **Settings → Play → Camera controls → Orbit** to restore the previous mouse controls, **Space** for the dial and **A** for attacks. In either mode, press **F** to focus on a selected ship or **T** for a top-down view.

## Choose your shot

Select a weapon to see **legal targets, range, bullseye and obstruction**. Each row says **In bullseye** or **Outside bullseye**, independently of **Clear** or **Obstructed**. Here Luke has three ships in arc. Two equally short lines reach Captain Oicunn at range 2. One clips the asteroid. The other gives Luke a clear shot. Click the row you want.

![Luke’s firing arc covers three Imperial ships. The attack panel lists both a clear and an obstructed shot at Captain Oicunn.](docs/screenshots/attack-targets.jpg)

**Spend your focus now or save it for defense?** Roll the 3D dice, choose individual dice to reroll with a lock and click pilot or upgrade cards to trigger optional abilities. Each player gets a turn to modify the dice. Click **Done** to pass or finish your changes. Use **Back to modifiers** before the next player advances the attack. Revealed rolls and rerolls are final.

**Forgot an extra die?** During either player's modification window for your attack or defense roll, click the card that would have added dice to that roll. Pay its normal cost. Use **Roll +1** or the number shown to roll the missing dice. The original results and reroll limits stay in place. If you started with zero dice, this rolls your first die. Both players get their modification windows again, starting with the other player. Once the game leaves that pool, the shortcut closes. The bot decides whether to add dice before it sees the results.

![Luke Skywalker attacks Seventh Sister at range 1 over Hoth. Four red dice, three green dice and both players’ resources are visible.](docs/screenshots/combat-dice.jpg)

ICE-Wing checks your actions, explains why a move is illegal and resolves mandatory effects. When an effect requires a decision or a roll, the game waits for the right player. Keeping track of optional abilities is up to you.

## Start a match

On your first launch, choose **Start tutorial** to play a guided practice round against a bot or **Play now** to go straight to the game menu. Follow the blue outline on the table to select your ship, set a dial, move and use the combat panel. Practice games aren’t saved. Choose Luke’s first round or practice Refined Gyrostabilizers, Full Throttle, Fire Convergence or Trajectory Simulator.

Reopen **Tutorial** from the main menu or **☰ → Tutorial** at the table. During a match, practice opens in a separate window. Pause the shared clock first if needed. Press **F1** for the shortcut list.

1. **Open [ICE-Wing](https://icewing.net/play/) in your browser.** Choose a mode or press **Enter** to open the game menu.
2. **Invite a friend.** Choose **Play Private** in the new menu. Enter your names when prompted. One player selects **Host a game → Copy invite code** and sends the code privately. The other pastes it under **Join a game** and clicks **Join a game**. Keep the default settings so the peer-to-peer connection can fall back to a relay if needed.
3. **Bring your squad.** Copy the full squad URL from [YASB](https://yasb.app/) and paste it into **Import squad**. The game also accepts **Export → XWS** from YASB or Launch Bay Next in the same field. Check the preview and click **Place squad**. Both lists stay hidden until both players confirm. For a first game, try the [Rebel patrol](docs/scripts/training-rebels.json) and [Imperial patrol](docs/scripts/training-empire.json).
4. **Choose obstacles and a mission.** Each player selects three obstacles or uses the set from their squad. In a live match the confirmed selections are final. Once both sets are ready, the host chooses one of five XWA 50-point missions or clicks **Random mission**. Roll for first player, place the objectives and obstacles, then deploy your ships. [See the setup walkthrough](docs/playtest.md#set-up-a-mission-with-obstacles).

**Looking for an opponent?** Open **Play Public**. Select **Quick match**, pick a table in **Public games** or list your own with **Host public game**. Both players have 30 seconds to accept. Both players should refresh the browser game before joining.

Public search uses community relays. [Read what gets shared](docs/web.md#public-matchmaking) before joining. If search is unavailable, you can still exchange a private code.

**Practicing solo?** Choose [**Play with a bot**](docs/solo.md). In **Random**, pick a faction or leave **Random faction** selected. Click **Draw again** for a new 50-point opponent. Choose the difficulty and click **Start game**. At the table, open **Import squad** to draw your own **Random squad** or paste a list.

[**Campaign**](docs/campaign.md) offers **Solo**, **Private** and **Matchmaking**. The browser game shows three film covers marked [**AI Made**](docs/campaign.md#ai-made) below Battle of Yavin, Siege of Coruscant and Battle Over Endor. Choose Episode IV, V or VI to see its seven missions. In new games from 0.8.19 onward, four Rebel ships face four Imperial ships of equal squad value. Both sides compete for control of changing zones over eight rounds.

ICE-Wing reads YASB links offline using the card data selected for the match. If an ID is missing or the matching card sources are unavailable, paste the XWS export instead.

**Flip an obstacle during setup.** Pick a token and press **F** or click **Flip** in the top bar. **Side A** and **Side B** have mirror-image outlines. Rotate with **Q/E** and click to place. To correct your last obstacle before the next placement, hold the left mouse button on it, press **F** and release. **Esc** cancels the change.

### Report a bug

[Read and post public bug reports](https://icewing.net/bugs) without an account. Reports appear immediately. Leave out personal details, invite codes and observer links.

In 0.8.2 or later, open **☰ → Report a bug** during a match. Enter a title and describe what happened. **Publish report** posts the text with the displayed game version, platform and protocol. The game sends no logs, chat or saves. Version 0.8.1 still opens GitHub, so use the website to report without signing in.

### Launch on Linux

On a 64-bit x86 Linux desktop with Vulkan, windowing libraries, ALSA and udev, open a terminal in the download folder and run these two commands.

```sh
chmod +x ICE-Wing-linux-x86_64
./ICE-Wing-linux-x86_64
```

### Five XWA missions

Hold the center in **Chance Engagement**, contest several satellites in **Assault at the Satellite Array** or use actions to capture them in **Scramble the Transmissions**. In **Salvage Mission**, a ship towing a crate becomes a tempting target. In **Ancient Knowledge**, you decide when to spend knowledge in combat. Click the score to see which ships and objectives earned points each round.

You can also drop bombs, lay mines, launch probe droids, attach buzz droid swarms and deploy docked ships when your cards allow it. The [round guide](#play-a-round) covers mission scoring, obstacle placement and devices.

### Chat, pause and resume

- **Talk through a play.** **Chat** stays below the queue. Press **J** to include game events in the same window. Chat messages appear in a different color. A chime and an unread count on **Chat** let you know when your opponent writes while you're reading the log.
- **Point something out.** Hold **Alt** and click a ship, card or spot on the mat. Drag from ship to ship with **Alt** held to draw an arrow.
- **Pause or take back a move.** Click the shared 75-minute clock to pause or resume for both players. Use **Ctrl+Z** to request an undo. Press **F1** for the full controls.
- **Finish another night.** The game saves automatically. A disconnect pauses the clock. In the new menu, **Continue** at the bottom resumes your latest unfinished game as host or against a bot. For an older game, choose **History → Continue**. The host sends a fresh invitation and the guest rejoins from the same profile. [How to reconnect](docs/playtest.md#reconnect-and-resume).
- **Watch a replay.** Both players can open **History** in the menu header and click **Replay** on a local save.

ICE-Wing is a fan-made, open-source project in testing. You can practice with squad warnings. A successful import does not certify tournament legality. Some card combinations, remotes and reserve interactions still need playtesting.

## Stream or record with OBS

Give viewers their own table. **ICE-Wing Observer** shows both squads, the score, maneuvers, actions, attack targets, weapon, range, dice and damage. Hidden dials, private choices, menus and chat stay out of the broadcast.

![The live observer window shows four Rebel ships facing six Imperial ships in Scramble the Transmissions, with both squad panels and the shared clock.](docs/screenshots/observer.jpg)

In a build with observer links, either player can choose **☰ → Share observer link → Copy observer link**. Send this link to anyone who wants to watch in a browser. Keep the player invite code private. A match still has two player seats. The game sets no spectator limit, but each viewer uses bandwidth on the sharing player's connection and the relay.

Click a ship to follow it. Press **F** to swap sides or **Tab** for camera controls. A link shows only the current match, live, with no replay or save. **Stop sharing** disconnects viewers of your link. The other player can share an independent link.

[Observer and OBS guide](docs/watch.md) · [Two-player playtest guide](docs/playtest.md)

## Play a round

Both players click **Next phase** or press **Enter** to advance. The first click marks one player ready. A move, an undo or a disconnection clears both confirmations. Chat leaves them in place.

The 75-minute clock starts in the first **System** phase. Either player can click the clock to pause or resume it for both players. Disconnecting also pauses the clock. A manual pause stays in effect across reconnections and saved games. At **TIME UP**, a three-part alert sounds once using your interface volume. Finish the current round together.

The bottom strip shows tokens and faceup damage on every friendly ship. Click the arrow at the right of this strip to collapse or restore the ship controls. The selected ship and its cards stay in view. A red lock marker appears only on the target. Hover over it to identify both ships. You can still spend your lock in the dice panel.

The **FIRST** marker identifies the first player. At equal initiative, that player finishes all their ships before the opponent acts, in both Activation and Engagement. You choose the order of your own ships within that group.

- **Planning** — Set a hidden dial for each ship that needs one. Once both players confirm **Next phase**, the game rolls for first player automatically and enters System. The setup roll stays manual.
- **System** — Resolve effects and use any optional abilities you want to trigger. Click the relevant card to start its ability.
- **Activation** — Reveal and execute a maneuver, then take an action or click **Skip action** before activating the next ship. If you have to roll for both a friendly collision and an obstacle, choose which to resolve first.
- **Engagement** — Use **Attack** for a primary weapon. Click the upgrade card to fire a missile, torpedo or other special weapon. Choose a defender and use **Roll** on your turn. Click individual dice for a lock reroll or a single-result modification. Focus changes all eligible focus results. Proton Torpedoes and Adv. Proton Torpedoes automatically turn the first hit into a critical hit once per attack. Click **Done** in each modification window, even if you pass. The defender applies damage at the end of the sequence.
- **End** — Both players see the points earned this round, including objectives and the points awarded for each damaged or lost ship. Click the score to review earlier rounds. Resolve any pending end-of-round effects. In the 50-point missions, the game checks for elimination, the score threshold and the 12-round limit.

**Attack targets** lists legal ships and remote objects for your weapon, along with range and obstruction. Select a row or click the target on the table.

### Changes in 0.8.25 (browser)

Choose **Blitzwing** on the main menu for Solo or Private 1v1. Draw or import a pair worth 25 points. The game selects the mission automatically.

### Changes in 0.8.24 (browser)

Play [Blitzwing](docs/web.md#blitzwing) in Solo or multiplayer with two ships per side, 25 points and a 15-minute match clock.

### Changes in 0.8.23 (browser)

- All commando teams roll two attack dice at range 1 without a close-range bonus.
- With **Skip empty dice steps** enabled, the defender still clicks **Apply damage**, even on a miss.
- When C1-10P is flipped, choose whether to use **Fine-Tuned Controls** before the range 0–1 overlay appears for the Jam target.
- Choose **Surrender** in the game menu and confirm to award the win to your opponent. This cannot be undone. **Leave game** remains a separate option.
- Choose **Home** on the launch page to return to the main site.

### Changes in 0.8.22 (browser)

- In **Setup**, the queue highlights every ship you can place now. Arrange ships with the same initiative together and switch between them without losing their positions. **Lock ship** confirms the selected base.
- In the **Attack** panel, choose a primary weapon or an equipped missile, torpedo, cannon or turret. Auto uses primary weapons.
- From **Planning**, your own dial choices appear beside your tokens. Your opponent cannot see your private choices.
- Press **Tab** to mark a point on the mat. Both players hear a short ping at their interface volume.
- Reopening **Card support** in Manual no longer shows a Leave button. Both players confirm the settings to continue.

### Changes in 0.8.21 (browser)

- Adjust a ship during setup until you choose **Lock ship**. Your opponent sees the movement and your pointer on the mat. Press **Tab** to ping and **V** to select the next ship.
- Select a pilot in **Preview cards** or **May** to see their cards. Review automatic and manual abilities in the game menu. Reopen **Card support** in **Manual** to change the agreement together.
- **Skip empty dice steps** now covers both players, including the windows before and after neutralization. Attack and defense rolls remain manual.
- **Fine-Tuned Controls** can resolve before choosing the Jam target for **C1-10P (Erratic)**.
- Spectators see faceup critical damage, animated dice trays and who controls each Scramble objective.
- When the match clock expires, finish the current round and confirm **Finish game** in the End phase.
- New desktop profiles start at 100% scale with the full queue and journal on the left and cards and controls on the right.

### Changes in 0.8.20 (browser)

- In **Card support**, preview both squads' cards before confirming. **Skip empty opponent dice steps** works with **None**, **May** and **Queue**. Both players must agree. You still choose **Done** for your own attack and defense dice.
- Choose a turret direction when you place a ship during setup.
- At range 0, **Bo-Katan Kryze (Crew)** can reroll one attack die. **Griff Halloran** can add a hit on a primary attack or an evade on defense when the enemy is in his front arc.
- Use **Fine-Tuned Controls** before choosing the target for **C1-10P (Erratic)**. Jam range is measured from the new position.

### Changes in 0.8.19 (browser)

All 21 AI Made missions now pair Rebel and Imperial squads of equal value. Continue keeps the original squads in older games.

### Changes in 0.8.18 (browser)

- Choose a film below **Classics** in [Campaign](docs/campaign.md#ai-made) for seven missions from that episode. All 21 support Solo, Private and Matchmaking.
- Compete with identical squads for control of moving objectives. The briefing shows the three layouts used during the eight rounds.
- Refresh the game for both players and spectators before connecting.

### Changes in 0.8.15 (browser)

- Choose a battle in [**Campaign**](docs/campaign.md). Each cover opens its own briefing, difficulty settings and saved game. Existing **Battle of Yavin** saves still work.
- Rescue the Chancellor and return to the fleet in **Siege of Coruscant**, or disable both shield generators and strike the bridge in **Battle Over Endor**.
- Replays show objective progress and the mission result. The two new solo missions require 0.8.15 or later.

### Changes in 0.8.14 (browser)

- **Campaign** opens with **Battle of Yavin**, an original solo mission for ICE-Wing. Command four Rebel fighters against the Imperial bot, choose from five difficulty levels and attack the exhaust port within eight rounds.
- Resume from **Campaign** or **Continue**. Replays in **History** show the trench and mission outcome. Campaign saves require a browser version with this mission.

### Changes in 0.8.13 (browser)

- Opening the play screen starts downloading the selected browser client and preparing card data. If your browser reports Data Saver, the game waits for you to select a mode.
- The initial download is about 1.25 MB smaller. The game prepares common table graphics early and loads ship models while you wait for both squads to be ready.

### Changes in 0.8.12 (browser)

- Right-click to read a card. In **Queue** mode, clicking an ability too early adds it to your queue.
- During dice modification, use a missed card to roll extra attack or defense dice while keeping the original results.
- **Manual** now works against the bot. **Facing** turns the ship immediately during setup, and Reinforce shows the protected half.

### Changes in 0.8.11 (browser)

- [Manual control](#manual-control) lets both players edit one list on the table and approve or reverse the changes together.
- [Table controls](#table-controls) include maneuver templates, exact deployment angles and a way to check a completed decloak.
- This update also fixes Loose Stabilizer, Kylo Ren in the TIE Whisper and front/rear turret rotation. The clock sounds three tones when time runs out.

### Changes in 0.8.10 (browser)

- Open **Settings → Layout** to drag and resize eight panels. Right-click two panels to swap them. Save up to three layouts or use **Reset layout** to start over.
- Turn off **Card previews on hover** to hide both previews. Press **J** to show game events alongside player messages in the chat history.
- Drag dialogs by the top edge and resize them from the corner. Maneuver colors beside tokens now match the dial.

#### Combat and setup
- **Back to modifiers** reopens your last dice modification window if combat has not advanced. Revealed rolls and rerolls stay final in live games.
- **Snap Shot** now opens target selection for a legal bonus attack. You can trigger a replacement ship ability from either the configuration or the pilot card.
- Commando teams can move or stay at the start of Activation or Engagement, with one move per round. At initiative 2, the game shows remaining shots and lets you attack or pass.
- Bombs and mines can no longer be locked. In live games, confirming your three obstacles locks the selection. You can still adjust placement during setup.

#### Online play
- Public games refresh every 15 seconds. The new matchmaking queue is separate from older clients.
- If a guest save cannot be replayed, the game keeps a separate copy and starts syncing from the host.

### Changes in 0.8.8

- Switch between three desktop layouts with **Shift+1**, **Shift+2** and **Shift+3**. Start with cards on the right, cards on the left or a compact table. Customize them in **Settings → Layout**. Each layout saves on this device.
- The queue now starts at the top. Enable **Last rolls** to bring back the side dice. Combat dice stay visible during attacks.
- Turn off **Card previews on hover** under **Settings → Play** to suppress both kinds of card preview.
- Find the running game version in the Settings header. Touch devices keep their existing navigation.

### Changes in 0.8.7

- Both players choose obstacles before the host picks or draws the mission.
- Switch between automatic and manual bot play on the table. Undo can reverse the bot’s last action and switches to manual play.
- Practice Refined Gyrostabilizers, Full Throttle, Fire Convergence and Trajectory Simulator in four new lessons.
- Public maneuvers appear beside tokens. Desktop ability prompts open over their cards.
- Large bases can extend beyond range 1 when touching their own edge. Resistance C-3PO can coordinate friendly ships beyond range 2 if they have Calculate on their action bar, including ships that gain it from PZ-4CO.
- Use 0.8.7 on both sides. Finish existing games in the original version before updating.

### Changes in 0.8.6

- Press **L** to hide or restore ship labels. Under **Settings → Play → Interface → Ship labels**, choose which values to show beside each ship. The game remembers your choices for initiative, hull, shields, turret and dial.
- Linked actions after a card effect now preserve the normal action step. The game also checks reroll costs and Padmé’s limit before spending tokens.
- Fixed loadouts, titles and upgrade requirements now work together more reliably when you import a squad.
- Both players need 0.8.6. Finish ongoing matches in the original version before updating. See [save compatibility](#versions-and-older-saves).

### Changes in 0.8.5

- Play in the browser on phones and tablets or install the Android app. It checks for releases at launch and verifies downloaded updates before asking Android to install them.
- Use touch controls and the built-in English keyboard without resizing the table. Mobile devices skip animations and render at a lower resolution.
- Choose **All players** or **Exclude phones** in public matchmaking. This covers tablets too. Private games are unchanged.

### Changes in 0.8.4

- To support development, select [**Donate**](https://ko-fi.com/emilianice) at the bottom of the main menu or in the in-game menu. The browser opens Ko-fi in a separate tab and keeps your game running.

### Changes in 0.8.3

- Click **Stats** next to the clock to check **Dice luck** at any time, including after time runs out. In a **History** replay, press **S** to see rolls up to the current event.
- **Tactical Officer** adds a white **Coordinate** button alongside the ship's red one. Choose the red action to take a stress or the white one to coordinate without that cost.
- In **Play with a bot**, generate a 50-point squad for either side from any of the seven factions. The original two preset patrols remain available to older saves.
- During deployment, drag a ship close to a friendly row or a 20 mm gap to snap into position. Hold **Shift** to place it freely.

### Changes in 0.8.2

- **Coordinate** selects the receiving ship and opens its legal actions.
- **Tallon Roll** lets you choose **Forward**, **Center** or **Back** before you execute the maneuver.
- **Bot pace** stays open. Press **N** in **Next button** mode to let the bot take one step.
- **Report a bug** posts directly to the [public list](https://icewing.net/bugs) without signing in.

### Changes in 0.8.1

- **Tutorial** walks you through three card clicks. Open Servomotor S-foils before revealing the dial, spend Force with Heightened Perception and click Luke’s pilot card to recover Force when defending. In a regular game you decide when to click an optional ability.
- Hover over a grey **Lost** entry on either squad strip to inspect its pilot and upgrades. Click to keep the cards open, even with hover previews off. Click again or press **Esc** to release the preview.
- **Dice luck** appears in the final score and at the end of a completed game in **History**. Each player gets separate red and green scores. Each raw combat die contributes 100 for a critical hit or evade, 80 for a hit, 10 for focus and 0 for blank. The average per die gives the percentage. A typical red die averages 45% and a green die 40%. Each reroll counts as another throw. Changing a face with a token or card leaves the score unchanged.

### Changes in 0.8.0

- **Master** is the fifth [solo difficulty](docs/solo.md). It anticipates enemy formations, plans follow-up moves and weighs card costs and risky plays against the score.
- Assign a YASB or XWS squad to the bot or draw by faction from 28 practice squads and 28 tournament squads. Use **Copy XWS** to practice with the same squad.
- In **Settings → Play → Solo play**, choose **Automatic** or **Next button**. Switch modes on the table with **Bot: auto** or **Bot: manual**. Click **Next** or press **N** for one bot action. **Undo** reverses the latest undoable move by either side and switches to manual play.
- In Salvage, resolve a destroyed carrier’s cache drop before the decision to use an ability that triggers before removal.

### Changes in 0.7.1

- **Tutorial** opens a practice table with a bot. A short prompt and a blue outline guide you through the controls as you play. Try a different maneuver, inspect your tokens or restart the exercise from the table menu.
- Choose **Start tutorial** or **Play now** on first launch. Reopen the tutorial from either menu. **F1** and **Controls** show the shortcut list on demand.

### Changes in 0.7.0

- Choose **Play Public** to find an opponent, **Play Private** to use an invite code or **Play with a bot** to practice at one of four difficulty levels. Open **History** to revisit past games. **Continue** resumes your latest unfinished game as host or against a bot.
- Either player can [share a live observer link](docs/watch.md). Viewers control their own camera. Hidden dials, private choices and chat stay with the players.
- In Scramble, Ancient Knowledge and Salvage, click **Scenario action** to see objectives in range. An attempt with no target uses the action. You can undo it. Ships show their mission tokens, cards show stored tokens and lost ships remain at the bottom of the list.
- The pack includes 42 new Special Operatives card images, including both sides of Power Diverted.

### Changes in 0.6.1

- When **0-0-0** or **Asajj Ventress** targets one of your ships, the decision shows its number and name. The table highlights that ship while you decide.
- Press **J** to open **Journal**. Each faceup damage card gets its own red entry showing its title and the ship that received it. The entry stays visible even if the card repairs itself immediately.
- Guests can finish downloading a long game over a slow connection. After joining, the table opens at the current position. If the host takes more than half a second to confirm an action, the status bar shows how long you have been waiting.

### Changes in 0.6.0

- Both players see the firing arc while you choose a target. Your target list stays private. Press **Esc** to close the preview.
- After Captain Nym's primary attack, click **Veteran Turret Gunner**, then **Attack · Dorsal Turret** or the turret card. Choose a target in the turret arc at range 1–2.
- On a TIE/ph Phantom, open **More → Decloak** in System. After a successful move, click **Evade after decloaking** and choose **Perform Evade** or **Skip Evade**.
- With **Squad Leader**, click the red **Coordinate** icon. If there is no legal recipient, the attempt still costs the action and one stress. Otherwise, select the recipient and choose a shared action under **Fly → Actions**.

<details>
<summary>Mission objectives and scoring</summary>

The host chooses **Mission** during setup. **Random mission** gives each of the five scenarios below an equal chance when none is selected. Both players see **Mission · Random**, the result and the draw number. Until the first-player roll starts, the host can click **Reroll mission**. Each new draw excludes the current scenario. Choosing a different mission by hand clears the random label.

Each mission scores objectives from round two. For multiple objectives, alternate placement starting with the first player. Marker 0 is the center.

| Scenario | Objective |
| --- | --- |
| Chance Engagement | At the start of the End phase, measure from the nearest base edge to the satellite. Within range 0–2 (up to 200 mm), score 4 if alone or 2 each if both players are in range. |
| Assault at the Satellite Array | Place four more satellites. Medium and large ships count twice for control at range 0–1. |
| Scramble the Transmissions | Use **Scramble** to take control of a satellite until another ship captures it. |
| Salvage Mission | Use **Tow** to carry a crate. When you drop it, your opponent sees the placement area on the table. **Place cache** shows the crate outline and checks the chosen spot. |
| Ancient Knowledge | Spend a charge to **Transmit**. Knowledge can be spent in combat. After scoring four objective points in a round, click **Discard** on one of your ships in the score window. **Choose ship** reopens the decision. |

The score panel separates ship points, half points, deficit and objective points. See the [rules notes](docs/rules-notes.md) for implementation details.

</details>

<details>
<summary>Obstacles, deployment and firing lines</summary>

Each player brings three different obstacles. ICE-Wing uses the selection from the imported squad when available. Resolve mission objectives, then take turns placing tokens from the shared pool, starting with the first player.

Select an objective or obstacle to see where its **center** can go. The teal area changes as you rotate the token with **Q** and **E**. Hold **Shift** for one-degree steps. The outline turns green at a legal position and red elsewhere. Click the mat to place the token. **Cancel** or **Esc** returns a selected obstacle to the pool. You can adjust your latest placement until the opponent places the next obstacle.

The entire [obstacle outline](docs/obstacle-geometry.md) must be more than 200 mm from the edges and more than 100 mm from other obstacles. Keep mission objectives clear. Deploy ships within range 1 of your edge in ascending initiative order, with the first player breaking ties. A large base may extend beyond range 1 if it touches your edge and stays on the mat. Choose the initial turret direction in **Attack**.

Drag a ship close to the same row as one of your deployed ships to line up their fronts or centers. Leave about one maneuver template's width between the bases and they snap to a 20 mm gap. Hold **Shift** while dragging for free placement. **Q** and **E** rotate the ship.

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

## Table controls

For exact angles select your ship during deployment and use **Fly → Facing**. Choose straight ahead or turn 22.5°, 45° or 90° in either direction relative to your own edge. The ship and base turn in place as soon as you choose the angle. If the rotated base needs more room, the angle stays in preview until you place the ship in a legal position.

The maneuver templates and range rulers sit beside the mat for reference. During **Setup** you can drag one onto the mat, or click it and then click where it should go. You can also pick one in **Measure → Templates**. Rotate it with **Q** and **E**, hold **Shift** for 1° steps, or use **Tools** on touch screens. **Esc** cancels. Drag the piece off the mat or press **Delete** while holding it to return it. These measurements are local. When Setup ends the pieces return to the sides and stay there.

- For a sideways decloak choose the alignment as for a barrel roll. After moving, select either player's ship and press **Show template** in **Fly** or **More** to see its most recent completed move this round. Press **Hide template** to put it away. A blocked move leaves no template.
- If a ship's turret can face only forward or backward, **Rotate** switches it to the other direction in one click.
- With **Loose Stabilizer**, use **Apply damage** after a non-straight maneuver. The ship takes one hit and repairs the card.
- When an enemy in Kylo Ren's bullseye would receive a facedown damage card, click Kylo's TIE Whisper pilot card to spend one Force and deal it faceup. In combat, wait for the defender to press **Apply damage** first.
- The clock sounds three short tones when time runs out. Adjust the interface volume in **Settings → Audio**.

## Manual control

Use the same build on both sides. Once both squads are visible, press **Manual** on the table. On touch screens use **Tools**. Select either player's ship. Use **Tokens** to add or remove a token, **Fly** to queue a maneuver, and the card dock to edit resources. A template move stays on the list without showing a destination. Both players can see a ship being dragged.

Use **Pass control** to let your opponent edit the same list. **Changes** lets you review, reorder or remove entries. **Next phase** keeps the draft open. Handle phase effects, costs and abilities yourselves. **Accept** opens the shared review. Both players must press **Accept all** before ordinary play resumes. You can discard the draft or go back to editing. **Reverse** asks both players to undo the last manual batch together before another game action. Chat does not prevent reversal.

**Playing solo.** The bot pauses while you edit either squad. Once you choose **Accept all**, the bot confirms the changes or reversal. It resumes at your selected pace. Use manual bot pacing if you want to review the result before its next move.

Manual control supports solo and two-player games with rules enabled. Some docking, reserve and mission effects still require normal play. A disconnect discards the unapproved list.

## Versions and older saves

[All releases](https://github.com/EmilianekIce/ICE-Wing/releases) · [Latest release notes](https://icewing.net/#updates)

Both players need the same protocol and card data. Browser releases 0.8.24 and 0.8.25 use protocol 45 and save format 28 for Blitzwing. Browser release 0.8.23 uses protocol 44. Browser releases 0.8.21 and 0.8.22 use protocol 43. Browser release 0.8.20 uses protocol 42 for the shared dice skip setting. Browser release 0.8.19 uses protocol 41 for Rebel and Imperial campaign squads. Browser release 0.8.18 uses protocol 40 for AI Made missions. Versions 0.8.16 and 0.8.17 use protocol 39 for online campaigns and card support. Browser releases 0.8.12 through 0.8.15 use protocol 37 for additional combat dice. Browser release 0.8.11 uses protocol 36 for shared manual control. Refresh both tabs before connecting. Versions 0.8.6 through 0.8.10 use protocol 35 for the revised card and linked action rules. The current release also reads saves in formats 25–27. When the game checks an older replay, a linked action or another change in the rules can produce a different game state. Keep a backup of your saves and use the original version with its card data to finish those matches.

Versions 0.8.2 through 0.8.5 use protocol 34 for Tallon Roll placement on Windows, Linux and the web. Players on these versions can play together. Versions 0.8.1, 0.8.0, 0.7.1, 0.7.0, 0.6.1 and 0.6.0 share protocol 33 on Windows, Linux and the web. Update both clients to 0.8.0 or later to use the Salvage fix. Versions 0.5.0 and 0.5.1 use protocol 32. Version 0.8.5 writes save format 27 and also reads formats 25 and 26. Use 0.8.2 or later for saves with the new Tallon Roll choice. Use 0.6.0 or later to reopen games that include a failed Coordinate attempt without a target.

<details>
<summary>Check compatibility by version</summary>

| Build | Network protocol | Save format | Observer window |
| --- | --- | --- | --- |
| [Browser 0.8.25](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.25) | `icewing/45`, public queue v4 | 28, reads 25–27 | Yes, v3 |
| [Browser 0.8.24](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.24) | `icewing/45`, public queue v4 | 28, reads 25–27 | Yes, v3 |
| [Browser 0.8.23](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.23) | `icewing/44`, public queue v4 | 27, reads 25 and 26 | Yes, v3 |
| [Browser 0.8.22](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.22) | `icewing/43`, public queue v4 | 27, reads 25 and 26 | Yes, v3 |
| [Browser 0.8.20](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.20) | `icewing/42`, public queue v4 | 27, reads 25 and 26 | Yes, v3 |
| [Browser 0.8.19](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.19) | `icewing/41`, public queue v4 | 27, reads 25 and 26 | Yes, v3 |
| [Browser 0.8.18](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.18) | `icewing/40`, public queue v4 | 27, reads 25 and 26 | Yes, v3 |
| [Browser 0.8.16](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.16) and [0.8.17](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.17) | `icewing/39`, public queue v3 | 27, reads 25 and 26 | Yes, v2 |
| [Browser 0.8.15](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.15) | `icewing/37`, public queue v2 | 27, reads 25 and 26 | Yes |
| [Browser 0.8.14](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.14) | `icewing/37`, public queue v2 | 27, reads 25 and 26 | Yes |
| [Browser 0.8.13](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.13) | `icewing/37`, public queue v2 | 27, reads 25 and 26 | Yes |
| [Browser 0.8.12](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.12) | `icewing/37`, public queue v2 | 27, reads 25 and 26 | Yes |
| [Browser 0.8.11](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.11) | `icewing/36`, public queue v2 | 27, reads 25 and 26 | Yes |
| [Browser 0.8.10](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.10) | `icewing/35`, public queue v2 | 27, reads 25 and 26 | Yes |
| [App notice 0.8.9](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.9) | `icewing/35`, bot only | 27, reads 25 and 26 | Yes |
| [Android, browser and portable release 0.8.8](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.8) | `icewing/35` | 27, reads 25 and 26 | Yes |
| [Android, browser and portable release 0.8.7](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.7) | `icewing/35` | 27, reads 25 and 26 | Yes |
| [Android, browser and portable release 0.8.6](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.6) | `icewing/35` | 27, reads 25 and 26 | Yes |
| [Android, browser and portable release 0.8.5](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.5) | `icewing/34` | 27, reads 25 and 26 | Yes |
| [Browser and portable release 0.8.4](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.4) | `icewing/34` | 27, reads 25 and 26 | Yes |
| [Browser and portable release 0.8.3](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.3) | `icewing/34` | 27, reads 25 and 26 | Yes |
| [Browser and portable release 0.8.2](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.2) | `icewing/34` | 27, reads 25 and 26 | Yes |
| [Browser and portable release 0.8.1](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.1) | `icewing/33` | 27, reads 25 and 26 | Yes |
| [Browser and portable release 0.8.0](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.8.0) | `icewing/33` | 27, reads 25 and 26 | Yes |
| [Browser and portable release 0.7.1](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.7.1) | `icewing/33` | 27, reads 25 and 26 | Yes |
| [Browser and portable release 0.7.0](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.7.0) | `icewing/33` | 27, reads 25 and 26 | Yes |
| [Browser and portable release 0.6.1](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.6.1) | `icewing/33` | 27, reads 25 and 26 | Yes |
| [Browser and portable release 0.6.0](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.6.0) | `icewing/33` | 27, reads 25 and 26 | Yes |
| [Browser and portable release 0.5.1](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.5.1) | `icewing/32` | 27, reads 25 and 26 | Yes |
| [Browser and portable release 0.5.0](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.5.0) | `icewing/32` | 27, reads 25 and 26 | Yes |
| [Portable release 0.4.0](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.4.0) | `icewing/29` | 26, reads 25 | Yes |
| [Portable release 0.3.1](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.3.1) | `icewing/28` | 25 | Yes |
| [Portable release 0.3.0](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.3.0) | `icewing/28` | 25 | Yes |
| [Portable release 0.2.1](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.2.1) | `icewing/27` | 24 | Yes |
| [Portable release 0.2.0](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.2.0) | `icewing/27` | 24 | Yes |
| [Portable release 0.1.0](https://github.com/EmilianekIce/ICE-Wing/releases/tag/v0.1.0) | `icewing/26` | 23 | No |
| [Build from source](#build-from-source) | `icewing/44`, public queue v4 | 27, reads 25 and 26. Both players need the new build for online campaigns. | Yes |

For earlier saves and replays, open the matching version with `--offline`. Multiplayer still works with that flag. The updater keeps the old executable next to the new one in a folder ending in the previous version number.

</details>

## Updates and privacy

Reload the browser game after an update. Your browser stores saves, settings and reconnection keys in the current site profile. Clearing its storage can erase those files. Keep **Local network only** off when inviting a browser player.

Portable builds check for signed application updates before a match can start. Keep the game open while the progress dialog is visible. The updater verifies the signature, size and SHA-256 digest before installing. **When updating from 0.3.1, restart the game yourself.** Starting with 0.4.0, ICE-Wing automatically restarts after installing an update, using the same profile and launch options. The previous executable stays in a folder ending in `.previous-<version>`.

In **Settings → Play → Updates and card data**, you can change application updates and YASB card updates independently. Use `--check-update` to check without installing or `--offline` to disable both update checks. Multiplayer connectivity is separate.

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

For the [eight Special Operatives models](docs/tts-audit.md#special-operatives), run `python docs/scripts/special_ops/build.py --out pack` after building the base media. The script generates the hulls, paint, base silhouettes and engine and weapon positions for all 20 pilots.

For a local network and replay check on Windows, build `icewing-cli` and run `./docs/scripts/test-session.ps1` in PowerShell. It compares both players' state hashes with the replay of each save.

## License and credits

ICE-Wing source code is licensed under [GPL-3.0-only](LICENSE). This unofficial fan project is unaffiliated with Lucasfilm, Disney, Fantasy Flight Games and Atomic Mass Games.

The screenshots show scripted matches in ICE-Wing 0.4.0. Portable releases include card art from Project Goldenrod and models, mats and tokens from the X-Wing Tabletop Simulator mod. Third-party materials remain the property of their respective owners. See [third-party materials](docs/third-party-assets.md), [NOTICE](NOTICE) and [license texts](LICENSES/).
