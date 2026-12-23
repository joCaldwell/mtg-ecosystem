//! Draft-check and payment-advice wire DTOs and observation helpers.
use super::{
    Counter, MAX_STAGED, PROTOCOL_VERSION, PlannedMana, ReservePick, ResumeState, SeatResume,
};
use mtg_core::{Answer, DecisionToken, Observation, Reason, Staging};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaymentAdviceRequest {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    pub expected_revision: Counter,
    pub token: DecisionToken,
    /// The seat's staged activations, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 32))] // MAX_STAGED
    pub staged: Vec<PlannedMana>,
    /// The reserve mana the seat picked. When present, even empty, the seat
    /// pays by hand and no other reserve mana is spent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 32))] // MAX_STAGED
    pub reserve: Option<Vec<ReservePick>>,
}

/// Bind a read to the acting seat's committed public decision, without stepping it.
fn current_observation(
    resume: SeatResume,
    revision: &Counter,
    token: &DecisionToken,
) -> Option<Box<Observation>> {
    let ResumeState::Available { observation } = resume.state else {
        return None;
    };
    (resume.next == *revision && observation.decision.as_ref()?.id == *token).then_some(observation)
}

#[mtg_de::via_value]
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "answer", rename_all = "snake_case", deny_unknown_fields)]
pub enum Draft {
    Pick {
        picks: Vec<Vec<u32>>,
    },
    Distribute {
        amounts: Vec<mtg_contracts::Quantity>,
    },
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DraftCheckRequest {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    pub expected_revision: Counter,
    pub token: DecisionToken,
    pub draft: Draft,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DraftCheckResponse {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    pub revision: Counter,
    pub token: DecisionToken,
    pub admissible: bool,
    pub gates_met: Vec<bool>,
    /// CR 508.1c-d, 509.1b-c: why an attack or block draft is refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// `Observation.combat_forecast` as if this attack or block were declared.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub forecast: Vec<mtg_core::CombatForecast>,
}

/// An attack or block being picked, for the worker to forecast.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CombatDraft {
    pub seat: u8,
    pub expected_revision: Counter,
    pub token: DecisionToken,
    pub picks: Vec<Vec<u32>>,
}

impl DraftCheckRequest {
    /// The verdict without its forecast, and the draft to forecast.
    #[doc(hidden)]
    pub fn check(self, resume: SeatResume) -> Option<(DraftCheckResponse, Option<CombatDraft>)> {
        let seat = resume.viewer.0;
        let revision = self.expected_revision;
        let token = self.token;
        let observation = current_observation(resume, &revision, &token)?;
        let decision = observation.decision?;
        let answer = match self.draft {
            Draft::Pick { picks } => Answer::Pick { picks },
            Draft::Distribute { amounts } => Answer::Distribute { amounts },
        };
        let combat = match (&decision.reason, &answer) {
            (Reason::Attackers | Reason::Blockers, Answer::Pick { picks }) => Some(CombatDraft {
                seat,
                expected_revision: revision.clone(),
                token: token.clone(),
                picks: picks.clone(),
            }),
            _ => None,
        };
        let verdict = DraftCheckResponse {
            protocol_version: PROTOCOL_VERSION,
            revision,
            token,
            admissible: decision.check(&answer).is_ok(),
            gates_met: decision.shape.gates_met(&answer),
            reason: (observation.decision_context.as_ref())
                .and_then(|context| mtg_core::refusal_reason(context, &decision.shape, &answer)),
            forecast: vec![],
        };
        Some((verdict, combat))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaymentActivation {
    pub source: mtg_core::ObjectHandle,
    /// `PlannedMana.option` and `.output` for this activation.
    pub option: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<mtg_contracts::Color>,
    /// `PlannedMana.hybrid`: the announced half of each hybrid symbol.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid: Vec<mtg_contracts::HybridPayment>,
}

/// Core's whole-payment advice for the payment its anchor names.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PaymentAdvice {
    None,
    Plan {
        anchor: mtg_core::PaymentAnchor,
        #[schemars(length(max = 32))]
        activations: Vec<PaymentActivation>,
        /// Explicit replacement reservations, at most one per cost symbol.
        /// At least one activation or tap is required for a plan.
        taps: Vec<mtg_core::TapPick>,
    },
    Answer {
        anchor: mtg_core::PaymentAnchor,
        answer: Answer,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaymentAdviceResponse {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    pub revision: Counter,
    pub token: DecisionToken,
    pub advice: PaymentAdvice,
    /// The request's staged activations judged, for the viewer's own
    /// producing step whatever `advice` is. Absent when a pick can't pay the
    /// part it was picked for, or when they surely leave too few untapped
    /// permanents for a cost that taps ones the seat chooses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged: Option<mtg_core::StagedPayment>,
}
impl PaymentAdviceResponse {
    #[doc(hidden)]
    pub fn for_publication(
        catalog: &mtg_contracts::Catalog,
        request: PaymentAdviceRequest,
        resume: SeatResume,
    ) -> Option<Self> {
        use mtg_core::mana_advice::{
            PaymentAdvice as Core, advice_around, payment_advice, starves_taps, surely_made,
        };
        let revision = request.expected_revision;
        let observation = current_observation(resume, &revision, &request.token)?;
        let decision = observation.decision.as_ref()?;
        let reserved = request.reserve.as_ref().map_or(0, Vec::len);
        if request.staged.len() > MAX_STAGED || reserved > MAX_STAGED {
            return None;
        }
        let whole = payment_advice(catalog, &observation);
        let advice = match whole.clone() {
            None => PaymentAdvice::None,
            Some(Core::Answer { anchor, answer }) => PaymentAdvice::Answer { anchor, answer },
            Some(Core::Plan {
                anchor,
                activations,
                taps,
                ..
            }) => PaymentAdvice::Plan {
                taps,
                anchor,
                activations: activations
                    .into_iter()
                    .map(|row| PaymentActivation {
                        source: row.source,
                        option: row.option,
                        output: row.output,
                        color: row.color,
                        hybrid: row.hybrid,
                    })
                    .collect(),
            },
        };
        let judge = || {
            let made = surely_made(catalog, &observation);
            let reserve = request.reserve.as_deref();
            let staging = Staging::new(decision, &request.staged, &[], reserve, &made)?;
            // Around the seat's picks the rest is planned anew.
            let suggested = if staging.picked() {
                advice_around(catalog, &observation, &staging)
            } else {
                // Steps that name no part aren't counted against a chosen tap.
                whole.filter(|advice| {
                    request.staged.is_empty()
                        || !matches!(
                            advice,
                            Core::Plan {
                                seat_taps: true,
                                ..
                            }
                        )
                })
            };
            let (fill, taps) = match suggested {
                Some(Core::Plan {
                    activations, taps, ..
                }) => (activations.into_iter().map(Into::into).collect(), taps),
                _ => (vec![], vec![]),
            };
            staging.judge(&fill, &taps)
        };
        let own = decision.player == observation.view.viewer;
        let staged = own.then(judge).flatten().filter(|judged| {
            let mut used = request.staged.clone();
            used.retain(|step| !judged.paid.idle.contains(&step.source));
            starves_taps(catalog, &observation, &used) != Some(true)
        });
        Some(Self {
            protocol_version: PROTOCOL_VERSION,
            revision,
            token: request.token,
            advice,
            staged,
        })
    }
}
