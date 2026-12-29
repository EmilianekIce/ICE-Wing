# Play against the computer

Solo play is available in ICE-Wing 0.7.0 or later.

1. Select **Play with a bot**, choose the **opponent’s** squad and difficulty, then click **Start game**.
2. Open **Import squad**. Pick a practice squad or paste your own YASB link or XWS. Check the points in the preview and place the squad.
3. Choose or draw the mission. Select your three obstacles and roll for the first player. Place objectives, obstacles and ships when it is your turn.
4. Set your dials and confirm Planning. The game rolls for initiative once both sides confirm. Reveal your maneuvers and take or skip actions as usual. In combat, use **Done** for your own windows.
5. To pause the opponent, pause the match clock. To come back later, open the same profile and choose **History → Continue** for your game. If it is your latest unfinished game, you can also use **Continue** at the bottom of the main menu.

| Difficulty | What to expect |
| --- | --- |
| Cadet | Aims at current positions and favors nearby targets. |
| Pilot | Anticipates a few replies, weighs danger and plays for objectives. |
| Ace | Coordinates fire, considers linked actions and uses selected optional abilities. |
| Expert | Searches more squad plans, estimates how both sides might respond, considers next-round exits and adjusts risk to the score. It learns broad maneuver preferences from up to five rounds of publicly completed moves. |

The [Imperial patrol](scripts/solo-empire.json) brings six ships, including a Defender with Juke and two TIE fighters with Outmaneuver. The [Rebel patrol](scripts/solo-rebels.json) brings four ships, including three torpedo carriers. Both squads cost 50 points on XWA 50P-2.2. The active card pack supplies their stats and points. The opponent’s squad is fixed before it sees your list. It can miss card combinations and unusual placements. The difficulty names describe search strategies. They do not certify a tournament rating.

## Fair play and saves

Solo connects two live sessions in memory. It creates no invitation or matchmaking entry. Each session keeps its own hidden dials, rolls and card choices. The [decision code](../crates/icewing-ai/src/lib.rs) receives the shared game state. Both sides contribute randomness through the standard session protocol. The opponent spends tokens, Force and locks through normal game actions. Changing the difficulty leaves the dice distribution and card data intact.

Keep the original filename and both private files next to the save. For example, `host-ai-expert-empire-<id>.icesave` uses `.icesecret` and `.ai.icesecret`. Only share the public replay. The opponent rebuilds its short-term tactical estimates as play proceeds after a restart.

## Developer checks

```powershell
cargo test --locked -p icewing-ai
cargo test --locked -p icewing-app --bin icewing -- game::solo
```

For the full squad comparison, set `ICEWING_EFFECTIVE_DIR` to an installed **effective** pack directory containing `manifest.json`, with the YASB overlay already applied.

```powershell
cargo test --locked -p icewing-app --bin icewing -- game::solo::arena::play_all_missions --ignored --nocapture
```

This runs all five missions with Expert on each squad against each lower level. It checks for rejected actions, stalled play, mismatched state hashes and invalid replays. The dice are random, so win counts vary. Compare repeated series using the same card version. Record the squad, mission and side for human playtests too.
