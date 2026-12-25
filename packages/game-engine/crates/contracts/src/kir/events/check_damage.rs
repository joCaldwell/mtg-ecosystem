//! Admission checks for damage, damage-prevention, and spared-permanent events.
use crate::kir::KirError;

use super::check::{EventSource, ObjectReads, told};
use super::{EventGroupBy, EventPattern};

pub(super) fn check_shape(
    pattern: &EventPattern,
    depth: usize,
    group: Option<EventGroupBy>,
) -> Result<(), KirError> {
    match pattern {
        EventPattern::DealsDamage {
            recipient: Some(_),
            permanent_recipient: Some(_),
            ..
        } => {
            return Err(KirError::Scope(
                "competing damage recipient selectors".into(),
            ));
        }
        // CR 615.13: a trigger reads one effect's prevention of the damage
        // to its players, in an event that shares no member with another.
        EventPattern::DamagePrevented {
            source,
            recipient,
            permanent_recipient,
        } if source.is_some()
            || recipient.is_none()
            || permanent_recipient.is_some()
            || depth > 0 =>
        {
            return Err(KirError::Unaudited("prevented damage event".into()));
        }
        EventPattern::Spared { .. } => {
            return Err(KirError::Unaudited("spared permanent event".into()));
        }
        EventPattern::DealsDamage {
            permanent_recipient: Some(_),
            ..
        } if group.is_some() => {
            return Err(KirError::Scope("grouped permanent damage recipient".into()));
        }
        EventPattern::DealsDamage {
            recipient,
            permanent_recipient,
            ..
        } if (recipient.is_none() && permanent_recipient.is_none())
            != (group == Some(EventGroupBy::Source)) =>
        {
            return Err(KirError::Scope(
                "unqualified damage groups by source".into(),
            ));
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn check_permanent_recipient(
    pattern: &EventPattern,
    source: EventSource<'_>,
) -> Result<(), KirError> {
    if let EventPattern::DealsDamage {
        permanent_recipient: Some(recipient),
        ..
    } = pattern
    {
        told(
            recipient,
            ObjectReads {
                fought: true,
                commander: source.attachment,
                taken: source.taken,
                ..ObjectReads::default()
            },
        )?;
    }
    Ok(())
}
