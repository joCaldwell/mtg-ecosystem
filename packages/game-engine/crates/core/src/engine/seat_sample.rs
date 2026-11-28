//! CR 107.3a/608.2b-d/701.9a-b: discard from the announced player's hand,
//! or select matching cards of the controller's graveyard, at random.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatSampleProgress {
    pub stream: u64,
    // Canonical order records only membership, including exact incarnations.
    pub selected: Vec<ObjectId>,
}

/// Frozen candidate pool and progress of a private random selection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchSample {
    pub(in crate::engine) player: PlayerId,
    pub(in crate::engine) source_block: u32,
    pub(in crate::engine) pool: Vec<ObjectId>,
    pub(in crate::engine) count: Quantity,
    pub(in crate::engine) progress: Option<SeatSampleProgress>,
}

impl RulesTxn {
    pub(super) fn validate_seat_sample(
        &self,
        player: PlayerId,
        pool: &[ObjectId],
        count: &Quantity,
        progress: &SeatSampleProgress,
    ) -> Result<(), String> {
        if !self.is_live(player)
            || !self.state.rules.match_state.as_ref().is_some_and(|s| {
                s.random.open.is_some_and(|p| p.stream == progress.stream)
                    && s.random.seat_random[player.0 as usize]
                        .checked_sub(1)
                        .and_then(|n| setup::stream_id(setup::SEAT_RANDOM, player, n).ok())
                        == Some(progress.stream)
            })
            || !progress.selected.windows(2).all(|pair| pair[0] < pair[1])
            || !progress
                .selected
                .iter()
                .all(|id| pool.binary_search(id).is_ok())
            || Quantity::from(progress.selected.len() as i64) > *count
            || *count >= Quantity::from(pool.len() as i64)
        {
            return Err("invalid random seat sample progress".into());
        }
        Ok(())
    }

    /// Sample without replacement using at most one word of the seat's seeded
    /// stream per engine step. Progress and card identities stay trusted.
    pub(super) fn advance_seat_sample(
        &mut self,
        player: PlayerId,
        mut pool: Vec<ObjectId>,
        count: &Quantity,
        saved: &mut Option<SeatSampleProgress>,
    ) -> Result<Option<Vec<ObjectId>>, String> {
        let ongoing = saved.is_some();
        let mut progress = saved.take().unwrap_or_default();
        let objects = if *count >= Quantity::from(pool.len() as i64) {
            pool
        } else if *count == Quantity::from(progress.selected.len() as i64) {
            progress.selected
        } else {
            // Each accepted word samples one rank among the remaining cards.
            // Every ordered sample is equiprobable, hence so is its subset.
            pool.retain(|id| progress.selected.binary_search(id).is_err());
            let upper = u32::try_from(pool.len()).map_err(|_| "random sample range overflow")?;
            if upper < 2 {
                return Err("invalid random sampling range".into());
            }
            let random = &mut self
                .rules_mut()
                .match_state
                .as_mut()
                .ok_or("random selection requires a seeded match")?
                .random;
            if !ongoing {
                let ordinal = &mut random.seat_random[player.0 as usize];
                progress.stream = setup::stream_id(setup::SEAT_RANDOM, player, *ordinal)?;
                *ordinal += 1;
            }
            if let Some(index) = setup::sample_bounded_word(random.word(progress.stream)?, upper) {
                let id = pool[index as usize];
                let position = progress.selected.partition_point(|selected| *selected < id);
                progress.selected.insert(position, id);
            }
            *saved = Some(progress);
            return Ok(None);
        };

        if ongoing {
            self.rules_mut().match_state.as_mut().unwrap().random.open = None;
        }
        Ok(Some(objects))
    }
}
