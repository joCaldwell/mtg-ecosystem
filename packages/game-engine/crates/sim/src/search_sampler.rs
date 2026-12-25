//! Strategy-side hypotheses use only a sealed permitted capture. No actual Game,
//! match seed, physical identity, or private RNG is available to this module.
use mtg_contracts::{canonical, sha256};
use mtg_core::{
    HypotheticalCard, PlayerStatus, SEARCH_SAMPLER, SearchCapture, SeatHypothesis, WorldProposal,
};
use std::collections::BTreeMap;

pub const ASSIGNMENT_RNG: &str = "sha256-counter-le32-rejection-fisher-yates-v1";
pub const MAX_DISTINCT_ATTEMPTS: u64 = 256;

fn seed_bytes(parts: &impl serde::Serialize) -> Result<[u8; 32], String> {
    let hex = sha256(canonical(parts)?.as_bytes());
    let mut bytes = [0; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte =
            u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).map_err(|e| e.to_string())?;
    }
    Ok(bytes)
}
struct Words {
    seed: [u8; 32],
    block: u64,
    words: [u32; 8],
    cursor: usize,
}
impl Words {
    fn new(seed: [u8; 32]) -> Self {
        Self {
            seed,
            block: 0,
            words: [0; 8],
            cursor: 8,
        }
    }
    fn next(&mut self, check: &mut dyn FnMut() -> Result<(), String>) -> Result<u32, String> {
        check()?;
        if self.cursor == 8 {
            let bytes = seed_bytes(&(ASSIGNMENT_RNG, self.seed, self.block))?;
            self.block = self
                .block
                .checked_add(1)
                .ok_or("sampler random counter exhausted")?;
            for (index, word) in self.words.iter_mut().enumerate() {
                *word = u32::from_le_bytes(
                    bytes[index * 4..index * 4 + 4]
                        .try_into()
                        .map_err(|_| "random block width")?,
                );
            }
            self.cursor = 0;
        }
        let word = self.words[self.cursor];
        self.cursor += 1;
        Ok(word)
    }
    fn below(
        &mut self,
        bound: usize,
        check: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<usize, String> {
        let bound = u64::try_from(bound).map_err(|_| "sampler bound overflow")?;
        if bound == 0 || bound > 400 {
            return Err("sampler bound outside finite card pool".into());
        }
        let range = 1u64 << 32;
        let limit = range - range % bound;
        loop {
            let word = u64::from(self.next(check)?);
            if word < limit {
                return usize::try_from(word % bound).map_err(|_| "sampler index overflow".into());
            }
        }
    }
}
fn remove(counts: &mut BTreeMap<String, u32>, oracle: &str) -> Result<(), String> {
    let count = counts
        .get_mut(oracle)
        .ok_or("observed/remembered card absent from open deck")?;
    *count = count
        .checked_sub(1)
        .ok_or("observed/remembered cards exceed open deck multiplicity")?;
    Ok(())
}

/// Uniform remaining physical-copy permutations, conditioned on permitted facts;
/// output hand order and interchangeable copy labels are subsequently quotiented.
/// This sampling assumption is not a certified posterior or opponent policy.
pub fn propose(
    capture: &SearchCapture,
    public_job_seed: &[u8; 32],
    world_index: u64,
    attempt: u64,
    check: &mut dyn FnMut() -> Result<(), String>,
) -> Result<WorldProposal, String> {
    let data = capture.data();
    let view = &data.context.observation.view;
    let mut words = Words::new(seed_bytes(&(
        SEARCH_SAMPLER,
        ASSIGNMENT_RNG,
        capture.sampler_identity(),
        public_job_seed,
        world_index,
        attempt,
    ))?);
    let mut seats: [SeatHypothesis; 4] = std::array::from_fn(|_| SeatHypothesis {
        hidden_hand: vec![],
        ordered_library: vec![],
    });
    for (seat, hypothesis) in seats.iter_mut().enumerate() {
        check()?;
        let player = view
            .players
            .iter()
            .find(|p| usize::from(p.player.0) == seat)
            .ok_or("capture omits a seat")?;
        if player.status != PlayerStatus::Live {
            continue;
        }
        let mut remaining = BTreeMap::<String, u32>::new();
        for entry in &data.profile.decks[seat].cards {
            let count = remaining.entry(entry.oracle_id.clone()).or_default();
            *count = count
                .checked_add(entry.count)
                .ok_or("deck count overflow")?;
        }
        for object in view.objects.iter().filter(|o| o.owner == player.player) {
            check()?;
            remove(&mut remaining, &object.oracle_id)?;
        }
        let mut hand = vec![];
        if player.player != view.viewer {
            for known in data
                .known_hands
                .iter()
                .filter(|k| k.player == player.player)
            {
                check()?;
                remove(&mut remaining, &known.oracle_id)?;
                hand.push(known.oracle_id.clone());
            }
        }
        // CR 701.20e: cards this seat looked at stay where it saw them.
        let mut known_tops = data
            .known_library_tops
            .iter()
            .filter(|k| k.library_owner == player.player)
            .collect::<Vec<_>>();
        known_tops.sort_by_key(|k| k.position);
        for known in &known_tops {
            check()?;
            remove(&mut remaining, &known.oracle_id)?;
        }
        let known_bottom = if player.player == view.viewer {
            data.known_bottom
                .iter()
                .map(|k| k.oracle_id.clone())
                .collect::<Vec<_>>()
        } else {
            vec![]
        };
        for oracle in &known_bottom {
            check()?;
            remove(&mut remaining, oracle)?;
        }
        let mut unknown = vec![];
        for (oracle, count) in remaining {
            for _ in 0..count {
                check()?;
                unknown.push(oracle.clone());
            }
        }
        if unknown.len() > 100 {
            return Err("sample exceeds per-seat physical card bound".into());
        }
        for index in (1..unknown.len()).rev() {
            let other = words.below(index + 1, check)?;
            unknown.swap(index, other);
        }
        let hand_slots = if player.player == view.viewer {
            0
        } else {
            usize::try_from(player.hand_count)
                .map_err(|_| "hand count overflow")?
                .checked_sub(hand.len())
                .ok_or("known hand exceeds public count")?
        };
        if hand_slots > unknown.len() {
            return Err("not enough unknown cards for public hand count".into());
        }
        hand.extend(unknown.drain(..hand_slots));
        hand.sort();
        unknown.extend(known_bottom);
        for known in known_tops {
            let index = usize::try_from(known.position)
                .ok()
                .and_then(|p| p.checked_sub(1))
                .filter(|index| *index <= unknown.len())
                .ok_or("remembered library position outside the library")?;
            unknown.insert(index, known.oracle_id.clone());
        }
        if unknown.len()
            != usize::try_from(player.library_count).map_err(|_| "library count overflow")?
        {
            return Err("unknown cards do not account for the whole library".into());
        }
        hypothesis.hidden_hand = hand
            .into_iter()
            .enumerate()
            .map(|(index, oracle_id)| HypotheticalCard {
                symbol: format!("w{world_index}-a{attempt}-p{seat}-h{index}"),
                oracle_id,
            })
            .collect();
        hypothesis.ordered_library = unknown
            .into_iter()
            .enumerate()
            .map(|(index, oracle_id)| HypotheticalCard {
                symbol: format!("w{world_index}-a{attempt}-p{seat}-l{index}"),
                oracle_id,
            })
            .collect();
    }
    Ok(WorldProposal {
        proposal_version: mtg_core::formats::PROPOSAL_VERSION,
        context_id: capture.context_id().into(),
        sampler_version: SEARCH_SAMPLER.into(),
        world_index,
        seats: seats.into(),
        // Independent of assignment retries, candidate IDs, worker scheduling,
        // actual MatchConfig.seed and actual match RNG position.
        future_seed: seed_bytes(&(
            "foundations-future-rng-v1",
            capture.sampler_identity(),
            public_job_seed,
            world_index,
        ))?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampler_stream_and_indistinguishable_capture_determinism() {
        use mtg_core::*;
        let seed = seed_bytes(&("job", 7u64)).unwrap();
        let (mut a, mut b) = (Words::new(seed), Words::new(seed));
        let exp: Vec<_> = (0..64).map(|_| a.next(&mut || Ok(())).unwrap()).collect();
        let act: Vec<_> = [1, 7, 13, 43]
            .into_iter()
            .flat_map(|w| {
                (0..w)
                    .map(|_| b.next(&mut || Ok(())).unwrap())
                    .collect::<Vec<_>>()
            })
            .collect();
        assert!(
            act == exp
                && seed != seed_bytes(&("future", 7u64)).unwrap()
                && b.next(&mut || Err("x".into())).is_err()
        );

        let cat = mtg_compiler::catalog::embedded_catalog("match").unwrap();
        let root = |idx: u16| {
            let hex = sha256(format!("p7-independent-capture/{idx}").as_bytes());
            let s =
                std::array::from_fn(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap());
            let cfg = MatchConfig::for_profile("commander-foundations-v1", s, PlayerId(0)).unwrap();
            let mut g = Game::with_trace(
                Prepared::admit_pod(cat.clone(), cfg).unwrap(),
                TraceMode::Off,
            );
            loop {
                let Advance::AwaitingDecision(req) = g.advance(Budget::unlimited()) else {
                    panic!()
                };
                let QueryResult::Complete(QueryValue::Observation(obs)) =
                    g.observe(req.player, Budget::unlimited())
                else {
                    panic!()
                };
                if req.player == PlayerId(0)
                    && obs.view.active == Some(req.player)
                    && obs.view.turn.step == TurnStep::PrecombatMain
                {
                    return (
                        g.fork(),
                        super::super::search_roots::capture(&g, req.player).unwrap(),
                    );
                }
                let d = obs.decision.unwrap();
                let ans = match d.reason {
                    Reason::OpeningHand { .. } => {
                        d.pick_one(&Candidate::Flag { flag: Flag::Keep }).unwrap()
                    }
                    Reason::Priority => d
                        .pick_one(&Candidate::Action {
                            action: Action::Pass,
                        })
                        .unwrap(),
                    Reason::OpeningHandAction => Answer::Pick {
                        picks: vec![vec![]],
                    },
                    other => panic!("unexpected {other:?}"),
                };
                let QueryResult::Complete(QueryValue::Validated(rc)) =
                    g.check_player_response(req.player, d.id, ans, Budget::unlimited())
                else {
                    panic!()
                };
                g.submit(rc).unwrap();
            }
        };
        let ((ra, ca), (rb, cb)) = (root(1), root(2));
        assert!(
            ca.data() == cb.data()
                && ca.context_id() == cb.context_id()
                && ra.state_digest().unwrap() != rb.state_digest().unwrap()
        );
        let (pa, pb) = (
            propose(&ca, &[9; 32], 0, 0, &mut || Ok(())).unwrap(),
            propose(&cb, &[9; 32], 0, 0, &mut || Ok(())).unwrap(),
        );
        assert_eq!(canonical(&pa).unwrap(), canonical(&pb).unwrap());
        let mut rel = pa.clone();
        (rel.future_seed, rel.world_index) = ([17; 32], 99);
        for s in &mut rel.seats {
            s.hidden_hand.reverse();
            s.hidden_hand
                .iter_mut()
                .chain(&mut s.ordered_library)
                .for_each(|c| c.symbol.push_str("-x"));
        }
        assert_eq!(
            pa.assignment_digest().unwrap(),
            rel.assignment_digest().unwrap()
        );
        let build = |cap: &SearchCapture, prop| {
            let mut out = SampledGame::build(cat.clone(), cap, prop, Budget::new(1024));
            loop {
                match out {
                    SampleBuildOutcome::Complete { game, root_map } => return (game, root_map),
                    SampleBuildOutcome::Incomplete { work, .. } => {
                        out = work.resume(Budget::new(1024))
                    }
                    SampleBuildOutcome::Rejected(r) => panic!("rejected {r:?}"),
                }
            }
        };
        let ((sa, ma), (sb, mb)) = (build(&ca, pa), build(&cb, pb));
        assert_eq!(sa.state_digest().unwrap(), sb.state_digest().unwrap());
        for (sample, map, cap) in [(&sa, &ma, &ca), (&sb, &mb, &cb)] {
            let QueryResult::Complete(QueryValue::Observation(v)) =
                sample.observe(PlayerId(0), Budget::unlimited())
            else {
                panic!()
            };
            assert_eq!(
                map.mapped_observation(&v).unwrap(),
                cap.data().context.observation
            );
        }
        assert!(propose(&ca, &[9; 32], 0, 0, &mut || Err("x".into())).is_err());
    }
}
