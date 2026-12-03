//! A suspended node names its location in the admitted instruction. Sequences
//! and iterations save their remaining work on the same stack as rule frames.
//! No snapshot supplies an executable node.
//!
//! A value choice binds a CR 205.3m creature type or CR 205.2a card type for
//! its child to read (CR 608.2d). A singleton optional effect is skipped when its chooser leaves
//! (CR 800.4a). When each player or each opponent may draw, collect choices
//! in APNAP order and show earlier answers to the next chooser. Then draw in
//! APNAP order, keeping card identities private. A later instruction can read
//! the players who actually drew (CR 101.4, 121.2c, 608.2e).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
mod execution;
mod queries;
use mtg_contracts::kir::{
    ChoiceDomain, ChosenValue, Cond, CreatureType, Domain, ManaRequirement, ResolutionCost,
    Resolved, StepDecision, ValueDomain,
};
mod evaluated;
pub(super) use evaluated::denoted_players;
mod procedure;
use evaluated::{StepDecisions, StepProgress, StepResults};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Binding {
    Player(PlayerId),
    Objects(Vec<ObjectId>),
    Revealed(Vec<ObjectId>),
    /// CR 608.2d: a named value, not an object.
    Value(ChosenValue),
}

/// CR 608.2c-d: `filter` with each value an enclosing choice bound read as
/// the one type atom that value names ([`ChosenValue::atom`]), the same
/// reading a source-linked choice gets.
fn bound_values(task: &Task, filter: &Pred) -> Result<Pred, String> {
    fn bind(pred: &mut Pred, task: &Task) -> Result<(), String> {
        for atom in &mut pred.0 {
            match atom {
                Atom::ChosenValue { var } => {
                    let Some(Binding::Value(value)) = task.bindings.get(var) else {
                        return Err("missing chosen value".into());
                    };
                    *atom = value.atom();
                }
                Atom::AnyOf { alternatives } => {
                    for alternative in alternatives {
                        bind(alternative, task)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    let mut pred = filter.clone();
    bind(&mut pred, task)?;
    Ok(pred)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case", deny_unknown_fields)]
enum Stage {
    #[default]
    Run,
    AwaitProcedure,
    Complete {
        outcomes: Vec<InstructionOutcome>,
        results: StepResults,
        /// CR 118.12: each decision step's record, for a later sibling's
        /// "if you do/don't" (`decide`).
        #[serde(default, skip_serializing_if = "StepDecisions::is_empty")]
        decisions: StepDecisions,
        first_batch: u64,
    },
    Step(StepProgress),
    #[serde(untagged)]
    Ask(AskKind),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case", deny_unknown_fields)]
enum AskKind {
    Optional {
        chooser: PlayerId,
    },
    /// CR 101.4, 121.2c: finish every optional draw choice before
    /// performing any player's draws in APNAP order.
    OptionalDraws {
        remaining: Vec<PlayerId>,
        choices: Vec<(PlayerId, bool)>,
    },
    /// CR 608.2d: name one value of the node's domain.
    Value {
        chooser: PlayerId,
    },
    ObjectPayment {
        payer: PlayerId,
    },
    #[serde(rename = "life")]
    PayLife {
        payer: PlayerId,
        amount: Quantity,
    },
    #[serde(rename = "choose")]
    Pick {
        chooser: PlayerId,
        remaining: Vec<ObjectId>,
        selected: Vec<ObjectId>,
        minimum: usize,
        maximum: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub(in crate::engine) resume: FrameLink,
    path: Vec<u32>,
    iterations: Vec<u32>,
    #[serde(deserialize_with = "read_bindings")]
    bindings: BTreeMap<u32, Binding>,
    stage: Stage,
}

// A tagged Frame buffers its payload before passing it to Task. Its map
// keys arrive as strings, so decode canonical numeric keys explicitly.
fn read_bindings<'de, D>(decoder: D) -> Result<BTreeMap<u32, Binding>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    BTreeMap::<String, Binding>::deserialize(decoder)?
        .into_iter()
        .map(|(key, value)| {
            let index = key.parse::<u32>().map_err(serde::de::Error::custom)?;
            if key != index.to_string() {
                return Err(serde::de::Error::custom(
                    "noncanonical kernel binding index",
                ));
            }
            Ok((index, value))
        })
        .collect()
}

impl Task {
    pub(in crate::engine) fn with_player(
        &self,
        var: u32,
        player: PlayerId,
    ) -> Result<Self, String> {
        let mut task = self.clone();
        if task.bindings.insert(var, Binding::Player(player)).is_some() {
            return Err("kernel player binding already in scope".into());
        }
        Ok(task)
    }

    fn single_pick(&self) -> Option<(PlayerId, &[ObjectId])> {
        match &self.stage {
            Stage::Ask(AskKind::Pick {
                chooser,
                remaining,
                minimum: 1,
                maximum: 1,
                ..
            }) => Some((*chooser, remaining)),
            _ => None,
        }
    }
    pub(in crate::engine) fn captured_selection(&self) -> Option<&evaluated::CapturedSelection> {
        match &self.stage {
            Stage::Step(StepProgress::SelectCaptured { captured }) => Some(captured),
            _ => None,
        }
    }
    pub(in crate::engine) fn private_library_prefix(&self) -> Option<(PlayerId, &[ObjectId])> {
        match &self.stage {
            Stage::Step(StepProgress::SelectCaptured { captured }) => {
                Some((captured.chooser, &captured.pool))
            }
            Stage::Step(StepProgress::PartitionCaptured { captured }) => {
                Some((captured.chooser, &captured.pool))
            }
            _ => None,
        }
    }
    fn search_progress(&self) -> Option<&evaluated::SearchProgress> {
        match &self.stage {
            Stage::Step(StepProgress::Search { search: progress }) => Some(progress),
            _ => None,
        }
    }
    pub(in crate::engine) fn has_library_choice(&self) -> bool {
        self.private_library_prefix().is_some() || self.search_progress().is_some()
    }
    pub(in crate::engine) fn publicly_reveals(&self, object: ObjectId) -> bool {
        self.bindings
            .values()
            .any(|binding| matches!(binding, Binding::Revealed(cards) if cards.contains(&object)))
    }
    pub(in crate::engine) fn sacrifice_choices(&self) -> &[(PlayerId, ObjectId)] {
        match &self.stage {
            Stage::Step(StepProgress::Collect {
                chosen,
                private: false,
                ..
            }) => chosen,
            _ => &[],
        }
    }

    pub(in crate::engine) fn random_stream(&self) -> Option<u64> {
        match &self.stage {
            Stage::Step(
                StepProgress::Sample {
                    sampling: Some(progress),
                    ..
                }
                | StepProgress::SampleCards {
                    sampling: progress, ..
                },
            ) => Some(progress.stream),
            _ => None,
        }
    }

    fn child(&self, index: u32) -> Self {
        let mut path = self.path.clone();
        path.push(index);
        Self {
            path,
            iterations: self.iterations.clone(),
            bindings: self.bindings.clone(),
            resume: self.resume,
            stage: Stage::Run,
        }
    }

    pub(in crate::engine) fn candidate(&self) -> Option<ObjectId> {
        if self.single_pick().is_some() {
            return None;
        }
        if let Stage::Ask(AskKind::Pick { remaining, .. }) = &self.stage {
            remaining.last().copied()
        } else {
            None
        }
    }

    fn chooser(&self) -> Option<PlayerId> {
        match self.stage {
            Stage::Step(StepProgress::Search {
                search: ref progress,
            }) => Some(progress.chooser),
            Stage::Step(StepProgress::SelectCaptured { ref captured }) => Some(captured.chooser),
            Stage::Step(StepProgress::PartitionCaptured { ref captured }) => Some(captured.chooser),
            Stage::Step(StepProgress::Collect { ref remaining, .. }) => remaining.first().copied(),
            Stage::Step(StepProgress::Plays { ref play }) => Some(play.chooser),
            Stage::Step(StepProgress::Moves {
                ref remaining,
                controller,
                ..
            }) => remaining.first().map(|(owner, _)| *owner).or(controller),
            Stage::Run | Stage::AwaitProcedure | Stage::Complete { .. } | Stage::Step(_) => None,
            Stage::Ask(AskKind::Optional { chooser })
            | Stage::Ask(AskKind::Value { chooser })
            | Stage::Ask(AskKind::Pick { chooser, .. }) => Some(chooser),
            Stage::Ask(AskKind::OptionalDraws { ref remaining, .. }) => remaining.first().copied(),
            Stage::Ask(AskKind::PayLife { payer, .. })
            | Stage::Ask(AskKind::ObjectPayment { payer }) => Some(payer),
        }
    }
}
