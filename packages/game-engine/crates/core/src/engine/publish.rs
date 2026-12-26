//! Publication of each viewer's permitted knowledge after a state change.
//!
//! A publication updates every viewer's handles and decision token, projects
//! the permitted view and appends it to that viewer's history when it differs
//! from the last one. The complete projection (`publish_full`, in
//! `visibility.rs`) is the definition. The incremental path reuses
//! unchanged viewer rows and projects dirty object chunks against the
//! committed layer epoch.
//!
//! In builds with `debug_assertions`, every publication is also run as a
//! complete projection of the same prior state and the two results must be
//! equal, so every test proves the incremental path against its definition.
use super::*;

pub mod handles;
mod paid_costs;
mod reads;
pub(in crate::engine) use reads::{AmountRead, ObjectRead, PaymentReads, StackBound};
pub(in crate::engine) mod table_events;
pub(in crate::engine) use handles::HandleId;
pub type StoredObjectHandle = HandleId<b'o'>;
/// Public aliases for old objects that an open choice still names.
pub(in crate::engine) type DepartedOffers = BTreeMap<ObjectId, Seats<Option<StoredObjectHandle>>>;
pub mod permitted_history;
mod reuse;
mod static_rows;
pub mod stored_history;
pub mod visibility;

pub use reuse::Published;

impl RulesTxn {
    /// Publishes the current rules state to every viewer.
    #[inline]
    pub fn refresh_visibility(&mut self) -> Result<(), String> {
        refresh_visibility(self)
    }

    #[inline]
    fn publish(&mut self) -> Result<(), String> {
        publish(self)
    }

    /// The prior state, to be published by the complete projection alone.
    #[cfg(debug_assertions)]
    #[inline]
    fn complete_publication(&self) -> RulesTxn {
        complete_publication(self)
    }

    /// Proves this publication against the complete projection of the same
    /// prior state: the same outcome, and on success the same knowledge and
    /// history retention charge for every viewer.
    #[cfg(debug_assertions)]
    #[inline]
    fn assert_matches_complete_publication(
        &self,
        reference: RulesTxn,
        previous: Option<&Published>,
        published: &Result<(), String>,
    ) {
        assert_matches_complete_publication(self, reference, previous, published)
    }
}

fn refresh_visibility(_txn: &mut RulesTxn) -> Result<(), String> {
    #[cfg(debug_assertions)]
    let check_projection = {
        #[cfg(any(test, feature = "testkit"))]
        {
            !_txn.skip_projection_check
        }
        #[cfg(not(any(test, feature = "testkit")))]
        {
            true
        }
    };
    #[cfg(debug_assertions)]
    let reference = check_projection.then(|| (_txn.complete_publication(), _txn.published.clone()));
    let published = _txn.publish();
    #[cfg(debug_assertions)]
    if let Some((reference, previous)) = reference {
        _txn.assert_matches_complete_publication(reference, previous.as_deref(), &published);
    }
    published
}
fn publish(txn: &mut RulesTxn) -> Result<(), String> {
    if txn.setup_automatic() {
        return Ok(());
    }
    let decider = txn.state.rules.frame.decider(txn)?;
    let cache = if txn.republish_rows(decider.as_ref())? {
        txn.published
            .as_ref()
            .expect("reused a published view")
            .cache
            .clone()
    } else {
        txn.publish_full(decider.as_ref(), false)?
    };
    txn.publish_trigger_options(decider.as_ref())?;
    txn.published = Some(Arc::new(Published::of(&txn.state, cache)));
    Ok(())
}
#[cfg(debug_assertions)]
fn complete_publication(txn: &RulesTxn) -> RulesTxn {
    let mut reference = txn.fork();
    reference.published = None;
    reference
}
#[cfg(debug_assertions)]
fn assert_matches_complete_publication(
    txn: &RulesTxn,
    mut reference: RulesTxn,
    previous: Option<&Published>,
    published: &Result<(), String>,
) {
    // The reference publishes nothing incrementally and builds each view
    // row by row in table order.
    let complete = if reference.setup_automatic() {
        Ok(())
    } else {
        reference
            .state
            .rules
            .frame
            .decider(&reference)
            .map_err(String::from)
            .and_then(|decider| {
                reference.publish_full(decider.as_ref(), true)?;
                reference.publish_trigger_options(decider.as_ref())
            })
    };
    assert_eq!(
        *published, complete,
        "incremental publication outcome differs from the complete projection"
    );
    if complete.is_err() {
        return;
    }
    assert_eq!(
        txn.state.rules.pending_triggers, reference.state.rules.pending_triggers,
        "incremental publication differs from the complete trigger order reads"
    );
    for (v, (incremental, complete)) in txn
        .state
        .knowledge
        .visibility
        .iter()
        .zip(&reference.state.knowledge.visibility)
        .enumerate()
    {
        assert!(
            incremental == complete,
            "incremental publication differs from the complete projection for viewer {v}\n\
                 incremental: {:?}\ncomplete: {:?}",
            incremental.last_view,
            complete.last_view,
        );
        assert_eq!(
            incremental
                .last_view
                .as_ref()
                .map_or(0, |view| view.standalone_retention_charge()),
            complete
                .last_view
                .as_ref()
                .map_or(0, |view| view.standalone_retention_charge()),
            "last view retention charge differs from the complete projection for viewer {v}"
        );
        if let Some(prev_view) = previous.and_then(|p| p.last_view_for(v))
            && let Some(curr_view) = incremental.last_view.as_ref()
            && !prev_view.shares_data(curr_view)
        {
            let mut synced = prev_view.to_public();
            curr_view.sync_public_view(prev_view, &mut synced);
            assert_eq!(
                synced,
                curr_view.to_public(),
                "incremental sync_public_view differs from full projection for viewer {v}"
            );
        }
    }
}
