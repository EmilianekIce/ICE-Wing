# Play against the computer

Solo play is available from ICE-Wing 0.7.0. Version 0.8.0 adds Master, the expanded opponent roster and adjustable response time.

1. Select **Play with a bot**, choose the **opponent’s** squad and difficulty, set **Bot pace**, then click **Start game**.
2. Open **Import squad**. Select **Random faction** or one of the seven factions and click **Random squad** for a 50-point list. You can also paste your own YASB link or XWS. Check the preview and place the squad.
3. Confirm your [card support](web.md#card-support) settings. Choose or draw the mission. Select your three obstacles and roll for the first player. Place objectives, obstacles and ships when it is your turn.
4. Set your dials and confirm Planning. The game rolls for initiative once both sides confirm. Reveal your maneuvers and take or skip actions as usual. In combat, use **Done** for your own windows.
5. To pause the opponent, pause the match clock. To come back later, open the same profile and choose **History → Continue** for your game. If it is your latest unfinished game, you can also use **Continue** at the bottom of the main menu.

| Difficulty | What to expect |
| --- | --- |
| Cadet | Aims at current positions and favors nearby targets. |
| Pilot | Anticipates a few replies, weighs danger and plays for objectives. |
| Ace | Coordinates fire, considers linked actions and uses selected optional abilities. |
| Expert | Searches more squad plans, estimates how both sides might respond, considers next-round exits and adjusts risk to the score. It learns broad maneuver preferences from up to five rounds of publicly completed moves. |
| Master | Compares whole formations against coordinated replies and less likely moves. It looks a second dial ahead for close decisions, evaluates volleys in initiative order and can risk a ship to win on objectives. |

## Time to use a card

**Bot pace** is always visible below the difficulty setting before a game. During play, go to **Settings → Solo play**. The choice is saved in your local profile.

- **Next button** waits for you to click **Next** in the top bar or press **N**. Play your card first, resolve any prompts, then let the opponent take one step. Each press applies only to the current position. The shortcut is inactive while typing or while the clock is paused.
- **Timed** waits 0.5–30 seconds per step. The default is 2.5 seconds. Click the countdown to continue early. The timer waits for movement and dice animations and restarts after a card menu closes or an action changes the position.

The pause is the same whether or not you have a playable card. It does not extend the legal window once the game advances. Hidden dial commitments, roster obstacle selection, phase confirmations and the session's roll protocol run automatically. Both sides still have to confirm each phase. **Next** controls the opponent only. Pause the match clock separately if needed. The tutorial uses its own timing.

## What Master considers

Master plans with the public board and each ship’s printed dial. It adjusts its expectations from completed maneuvers and compares probable counterplays by the opposing squad. Once activation begins, it projects six possible formations again in initiative order, incorporating public reveals, moved blockers and actual positions. It uses those projections to compare actions such as a barrel roll or a lock.

The pilot weighs the cost of selected optional abilities, legal targets and follow-up choices. For example, it can preserve a lock by using Fire-Control System for a single reroll, use Networked Calculations from an ally that already engaged, or save a charge when a bonus attack has no legal shot. It also checks friendly fire when evaluating bombs and mines.

Crossing an asteroid and landing on it have different consequences. The search estimates damage and whether the pilot can still act, shoot and score. Near the end it compares possible surviving formations, including half points, destroyed carriers and elimination. This can justify flying onto an asteroid if it secures a decisive objective. The search samples a limited set of responses. Unusual combinations, critical damage and the opponent’s choices can still overturn its forecast.

## Choose the opponent

| Tab | What you can play against |
| --- | --- |
| **Random** | Generate a new 50-point squad from a random faction or any faction you choose. |
| **Practice** | [28 practice squads](scripts/solo/practice), four for each faction, ranging from three ships to eight. |
| **Tournament** | [28 squads](scripts/solo/tournaments) from 13 events in the [ListFortress archive](https://listfortress.com/), across all seven factions. |
| **YASB / XWS** | Paste a YASB squad link, one XWS JSON object or a JSON array of 1–128 XWS objects up to 256 KiB combined. |

**Random** chooses the faction first, with equal chances for each, then combines pilots from the practice and tournament lists. Each pilot keeps an equipment set from one of those lists. The game uses current card costs, checks the complete squad for restrictions and includes three obstacles. **Draw again** changes the lineup. Your faction choice at the table is independent of the bot's choice.

In the other collections you can draw by faction or choose an entry by name. Open **Squad details** to inspect pilots, upgrades, obstacles and warnings. **Copy XWS** lets you keep the exact roster or fly it yourself.

The built-in pools are offline snapshots. The active pack must import a roster at 50 points without warnings for it to appear. Both pools were checked against XWA 50P-2.2. In your own pool, unreadable entries are skipped and legal-format warnings remain visible. Missing or invalid obstacle sets use three default asteroids. The same importer handles both players.

The tournament labels give the event ID and Swiss rank. For example, [LF 11783 #4](https://listfortress.com/tournaments/11783) includes Deathrain with two bomb cards. The source for each file is `https://listfortress.com/tournaments/<event ID>`. Only the faction, pilots, ships, upgrades and obstacles are taken from the archived XWS. The AI plays the roster using its own strategy. It can miss multi-card combinations, unusual openings, indirect effects and delayed device plays. Difficulty names do not certify a tournament rating.

## Fair play and saves

Solo connects two live sessions in memory. It creates no invitation or matchmaking entry. The opponent locks in its squad before you import yours. Drawing a roster uses randomness separate from gameplay. Each session keeps its own hidden dials, rolls and card choices. The [decision code](../crates/icewing-ai/src/lib.rs) receives the shared game state. Forecasts use printed dials, publicly completed maneuvers and the bot's own plan. Both sides contribute randomness through the standard session protocol. The opponent spends tokens, Force and locks through normal game actions. Changing the difficulty leaves the dice distribution and card data intact.

Keep the original filename and both private files next to the save. For example, `host-ai-expert-empire-<id>.icesave` uses `.icesecret` and `.ai.icesecret`. Only share the public replay. After squad exchange, Continue restores the chosen roster from the game log without drawing a new one. The filename records difficulty and the bot's obstacle IDs for imported squads. The opponent rebuilds its short-term tactical estimates as play proceeds after a restart.

## Developer checks

```powershell
cargo test --locked -p icewing-ai
cargo test --locked -p icewing-app --bin icewing -- game::solo
```

For the full squad comparison, set `ICEWING_EFFECTIVE_DIR` to an installed **effective** pack directory containing `manifest.json`, with the YASB overlay already applied.

```powershell
cargo test --locked -p icewing-ai -- --include-ignored
cargo test --locked -p icewing-app --bin icewing -- game::solo::random:: game::solo::arena::generated_squads --ignored --nocapture
cargo test --locked -p icewing-app --bin icewing -- game::solo::arena::play_all_missions --ignored --nocapture
cargo test --locked -p icewing-app --bin icewing -- game::solo::arena::republic_card_interactions_both_seats_all_missions --ignored --nocapture
```

The generator test checks at least 500 distinct pilot lineups per faction against XWA 50P-2.2. The arena runs seven games with generated squads. The separate `play_all_missions` test uses the two original saved-game fixtures to compare Expert against each lower level. The Republic test plays [a squad with Ric Olié and C-3PO](scripts/solo/qa-republic.json) from both seats in each of the five missions. Each series runs one game at a time by default. To run independent games in parallel, set `ICEWING_AI_WORKERS` to the number of workers per series.

For the practice and tournament pools, run the paired Master and Expert comparison. The default runs 56 games across all five missions. Set `ICEWING_AI_MISSION` to an index from 0 to 4 to run every roster on that mission with rotated matchups. A full pass is 280 games.

```powershell
try {
    foreach ($mission in 0..4) {
        $env:ICEWING_AI_MISSION = "$mission"
        cargo test --locked -p icewing-app --bin icewing -- game::solo::arena::master_vs_expert --ignored --nocapture
        if ($LASTEXITCODE) { throw "Mission $mission failed" }
    }
} finally {
    Remove-Item Env:ICEWING_AI_MISSION -ErrorAction SilentlyContinue
}
```

To give both pilots identical ships and upgrades, set `ICEWING_AI_MIRROR=1` for the same test. This plays each of the 56 squads twice, swapping seats, for a total of 112 games. With this option the mission index filters the 112 games by their assigned mission. Clear the variable before returning to regular matchups.

Each match checks for rejected actions, stalled play, mismatched state hashes and invalid replays. The Master comparison also resumes from a save after squad exchange. The dice are random, so win counts vary. Compare repeated series using the same card version. Record the squad, mission and side for human playtests too.
