//! Warunki uzgodnione dla całej partii, także przed pierwszym SetScenario.
//! Zwykła walidacja w core nadal rozlicza kolejność, właściciela i skutki.

use super::*;
use PlayerId::{Guest, Host};

pub(super) struct CampaignGuard<'a> {
    pub(super) battle: Option<Scenario>,
    pub(super) verifier: Option<&'a SquadVerifier>,
}

impl CampaignGuard<'_> {
    pub(super) fn action(&self, actor: PlayerId, action: &Action) -> Result<(), ActionError> {
        if actor == Guest {
            match action {
                Action::SetScenario { scenario } if scenario.is_campaign() => {
                    return Err(RuleError::HostOnly.into());
                }
                Action::RollCommit {
                    spec: RollSpec::ProtonShot { .. } | RollSpec::MissionStrike { .. },
                    ..
                } => return Err(RuleError::HostOnly.into()),
                _ => {}
            }
        }
        let allowed = match action {
            Action::SpawnSquad { player, squad } => {
                if self.battle == Some(Scenario::Blitzwing) {
                    if actor != *player || !squad.is_blitzwing_pair() {
                        return Err(RuleError::BlitzwingSquads.into());
                    }
                } else if let Some(battle) = self.battle
                    && (actor != *player
                        || !self
                            .verifier
                            .and_then(|v| v.campaign.as_ref())
                            .is_some_and(|check| check(battle, *player, squad)))
                {
                    return Err(ActionError::InvalidSquad);
                }
                true
            }
            Action::SetScenario { scenario } => match self.battle {
                Some(battle) => *scenario == battle,
                None => !scenario.is_campaign(),
            },
            Action::SelectObstacles { .. } => !self.battle.is_some_and(Scenario::is_campaign),
            Action::RollCommit { spec, .. } => match spec {
                RollSpec::Mission => self.battle.is_none(),
                RollSpec::FirstPlayer => {
                    !self.battle.is_some_and(Scenario::is_campaign) || actor == Host
                }
                RollSpec::ProtonShot { .. } => self.battle == Some(Scenario::Yavin),
                RollSpec::MissionStrike { .. } => {
                    matches!(self.battle, Some(Scenario::Coruscant | Scenario::Endor))
                }
                _ => true,
            },
            _ => true,
        };
        if !allowed {
            return Err(RuleError::ChooseMission.into());
        }
        Ok(())
    }

    pub(super) fn entries<'a>(
        &self,
        entries: impl IntoIterator<Item = &'a LogEntry>,
    ) -> Result<(), String> {
        for entry in entries {
            self.action(entry.actor, &entry.action)
                .map_err(|e| format!("wpis {}: {e}", entry.seq))?;
        }
        Ok(())
    }

    pub(super) fn save(&self, save: &SaveFile) -> Result<(), String> {
        self.history(
            &save.snapshot,
            save.legacy_setup_until,
            &save.log_since_snapshot,
        )
    }

    pub(super) fn history(
        &self,
        base: &GameState,
        legacy_setup_until: u64,
        entries: &[LogEntry],
    ) -> Result<(), String> {
        if let Some(battle) = self.battle.filter(|s| s.is_campaign()) {
            // Kampanie online zawsze mają pełną historię od pustej planszy.
            if legacy_setup_until != 0 || base.seq != 0 || base.mission.scenario != Scenario::Manual
            {
                return Err("niezgodny początek kampanii".into());
            }
            // Obie listy ujawniamy atomowo. Wznowienie połowy pary
            // ominęłoby zobowiązanie i zatrzymałoby rozstawianie.
            let mut lists = entries.iter().filter_map(|e| match &e.action {
                Action::SpawnSquad { player, squad } => Some((e.actor, *player, e.seq, squad)),
                _ => None,
            });
            match (lists.next(), lists.next(), lists.next()) {
                (None, None, None) => {}
                (Some((Host, Host, a, host)), Some((Guest, Guest, b, guest)), None)
                    if a.checked_add(1) == Some(b) =>
                {
                    // Starszy zestaw jest ważny tylko w całości. Reszta logu
                    // nadal musi odpowiadać bitwie ustalonej podczas Hello.
                    if self
                        .verifier
                        .and_then(|v| v.legacy_campaign_pair.as_ref())
                        .is_some_and(|check| check(battle, host, guest))
                    {
                        return self.entries(
                            entries
                                .iter()
                                .filter(|e| !matches!(e.action, Action::SpawnSquad { .. })),
                        );
                    }
                }
                _ => return Err("niezgodna para eskadr kampanii".into()),
            }
        } else if base.mission.scenario.is_campaign() {
            return Err("zapis kampanii wymaga odpowiedniej bitwy".into());
        }
        self.entries(entries)
    }
}
