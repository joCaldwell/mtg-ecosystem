//! CR 107.3a/608.2b-d/701.9a-b: discard from the announced player's hand,
//! or pick objects from a public set, at random; CR 705-706: flip a coin or
//! roll a die. Every draw is one word of the seat's seeded stream.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatSampleProgress {
    pub stream: u64,
    // Canonical order records only membership, including exact incarnations.
    pub selected: Vec<ObjectId>,
}

impl RulesTxn {
    #[inline]
    pub(super) fn validate_seat_sample(
        &self,
        player: PlayerId,
        pool: &[ObjectId],
        count: &Quantity,
        progress: &SeatSampleProgress,
    ) -> Result<(), String> {
        validate_seat_sample(self, player, pool, count, progress)
    }

    /// Sample without replacement using at most one word of the seat's seeded
    /// stream per engine step. Progress and card identities stay trusted.
    #[inline]
    pub(super) fn advance_seat_sample(
        &mut self,
        player: PlayerId,
        pool: Vec<ObjectId>,
        count: &Quantity,
        saved: &mut Option<SeatSampleProgress>,
    ) -> Result<Option<Vec<ObjectId>>, String> {
        advance_seat_sample(self, player, pool, count, saved)
    }

    /// CR 706.1a-706.2: roll one die with `sides` faces for `player`. Each
    /// call draws one word; a word outside the largest whole multiple of
    /// `sides` is rejected and the roll stays suspended on `saved`, so a
    /// roll settles (returning its natural result, 1 to `sides`) only in
    /// the step whose word lands.
    #[inline]
    pub(super) fn advance_die_roll(
        &mut self,
        player: PlayerId,
        sides: u32,
        saved: &mut Option<SeatSampleProgress>,
    ) -> Result<Option<u32>, String> {
        advance_die_roll(self, player, sides, saved)
    }

    /// The progress of a suspended die roll: its stream is the seat's
    /// latest and still open, and it selects no objects.
    #[inline]
    pub(super) fn validate_die_roll(
        &self,
        player: PlayerId,
        progress: &SeatSampleProgress,
    ) -> Result<(), String> {
        validate_die_roll(self, player, progress)
    }

    /// CR 705.1-705.2: flip one coin for `player`: the face that landed
    /// (true for heads) and, when `called`, the flipper's call. One word of
    /// the player's seeded stream settles both in this step.
    #[inline]
    pub(super) fn flip_coin(
        &mut self,
        player: PlayerId,
        called: bool,
    ) -> Result<(bool, Option<mtg_view::CoinFace>), String> {
        flip_coin(self, player, called)
    }
}

impl RulesTxn {
    /// One of `size` ranks, all as likely, drawn for `player` within this
    /// step: a word outside the largest whole multiple of `size` is drawn
    /// again.
    pub(super) fn random_rank(&mut self, player: PlayerId, size: u32) -> Result<u32, String> {
        if size < 2 {
            return Err("invalid random sampling range".into());
        }
        let random = &mut self
            .rules_mut()
            .match_state
            .as_mut()
            .ok_or("random selection requires a seeded match")?
            .random;
        if random.open.is_some() {
            return Err("a random rank inside an open random stream".into());
        }
        let seating = random.seat_random.seating();
        let ordinal = &mut random.seat_random[player];
        let stream = setup::stream_id(seating, setup::SEAT_RANDOM, player, *ordinal)?;
        *ordinal += 1;
        let rank = loop {
            if let Some(rank) = setup::sample_bounded_word(random.word(stream)?, size) {
                break rank;
            }
        };
        random.open = None;
        Ok(rank)
    }
}

#[inline]
fn validate_die_roll(
    txn: &RulesTxn,
    player: PlayerId,
    progress: &SeatSampleProgress,
) -> Result<(), String> {
    if !progress.selected.is_empty() || !open_seat_stream(txn, player, progress) {
        return Err("invalid die roll progress".into());
    }
    Ok(())
}

fn flip_coin(
    txn: &mut RulesTxn,
    player: PlayerId,
    called: bool,
) -> Result<(bool, Option<mtg_view::CoinFace>), String> {
    let random = &mut txn
        .rules_mut()
        .match_state
        .as_mut()
        .ok_or("a coin flip requires a seeded match")?
        .random;
    if random.open.is_some() {
        return Err("coin flip inside an open random stream".into());
    }
    let seating = random.seat_random.seating();
    let ordinal = &mut random.seat_random[player];
    let stream = setup::stream_id(seating, setup::SEAT_RANDOM, player, *ordinal)?;
    *ordinal += 1;
    let word = random.word(stream)?;
    random.open = None;
    // Four faces never reject (4 divides 2^32): the low bit is the face that
    // landed, the high bit the call. CR 705.2: the flipper calls; with a
    // fair coin every call wins half the time, so the engine samples the
    // call instead of asking, and publishes it.
    let face = setup::sample_bounded_word(word, 4).ok_or("invalid coin sample")?;
    let call = called.then_some(if face & 2 == 2 {
        mtg_view::CoinFace::Heads
    } else {
        mtg_view::CoinFace::Tails
    });
    Ok((face & 1 == 1, call))
}

fn advance_die_roll(
    txn: &mut RulesTxn,
    player: PlayerId,
    sides: u32,
    saved: &mut Option<SeatSampleProgress>,
) -> Result<Option<u32>, String> {
    if sides < 2 {
        return Err("invalid die sides".into());
    }
    let ongoing = saved.is_some();
    let mut progress = saved.take().unwrap_or_default();
    let random = &mut txn
        .rules_mut()
        .match_state
        .as_mut()
        .ok_or("a die roll requires a seeded match")?
        .random;
    if !ongoing {
        if random.open.is_some() {
            return Err("die roll inside an open random stream".into());
        }
        let seating = random.seat_random.seating();
        let ordinal = &mut random.seat_random[player];
        progress.stream = setup::stream_id(seating, setup::SEAT_RANDOM, player, *ordinal)?;
        *ordinal += 1;
    }
    match setup::sample_bounded_word(random.word(progress.stream)?, sides) {
        Some(face) => {
            random.open = None;
            Ok(Some(face + 1))
        }
        None => {
            *saved = Some(progress);
            Ok(None)
        }
    }
}

/// The seat's latest stream is `progress`'s, and it is the open one.
fn open_seat_stream(txn: &RulesTxn, player: PlayerId, progress: &SeatSampleProgress) -> bool {
    txn.is_live(player)
        && txn.state.rules.match_state.as_ref().is_some_and(|s| {
            s.random.open.is_some_and(|p| p.stream == progress.stream)
                && s.random.seat_random[player.0 as usize]
                    .checked_sub(1)
                    .and_then(|n| {
                        setup::stream_id(txn.seating(), setup::SEAT_RANDOM, player, n).ok()
                    })
                    == Some(progress.stream)
        })
}

fn validate_seat_sample(
    txn: &RulesTxn,
    player: PlayerId,
    pool: &[ObjectId],
    count: &Quantity,
    progress: &SeatSampleProgress,
) -> Result<(), String> {
    if !open_seat_stream(txn, player, progress)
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
fn advance_seat_sample(
    txn: &mut RulesTxn,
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
        let random = &mut txn
            .rules_mut()
            .match_state
            .as_mut()
            .ok_or("random selection requires a seeded match")?
            .random;
        if !ongoing {
            let seating = random.seat_random.seating();
            let ordinal = &mut random.seat_random[player];
            progress.stream = setup::stream_id(seating, setup::SEAT_RANDOM, player, *ordinal)?;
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
        txn.rules_mut().match_state.as_mut().unwrap().random.open = None;
    }
    Ok(Some(objects))
}
