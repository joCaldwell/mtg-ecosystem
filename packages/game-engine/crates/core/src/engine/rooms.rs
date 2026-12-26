//! Rooms (CR 709.5): split permanents whose halves are doors. A door's name,
//! mana cost and rules text exist on the battlefield only while it is
//! unlocked; its unlocked mark is gained as the Room enters from that
//! half's spell, or by the unlock special action (CR 709.5d-e, 116.2m).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::SplitHalf;

/// CR 709.5: which of its four battlefield values a Room has, chosen by its
/// own unlocked doors. A key with a state names those values
/// (CR 113.7a).
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LockState {
    Locked,
    Left,
    Right,
    Both,
}

impl LockState {
    /// CR 709.5c: the state an object's unlocked doors give it.
    pub(crate) fn of(marks: &Marks) -> Self {
        let mut doors = marks.halves();
        match (doors.next(), doors.next()) {
            (None, _) => Self::Locked,
            (Some(SplitHalf::Left), None) => Self::Left,
            (Some(SplitHalf::Right), None) => Self::Right,
            (Some(_), Some(_)) => Self::Both,
        }
    }

    pub(crate) const ALL: [Self; 4] = [Self::Locked, Self::Left, Self::Right, Self::Both];

    /// CR 709.5a-b: the values a Room root has in this state. A root
    /// without lock states has none.
    pub(crate) fn values(self, root: &Definition) -> Option<&Definition> {
        let room = root.room.as_deref()?;
        Some(match self {
            Self::Locked => &room.locked,
            Self::Left => root,
            Self::Right => root.back_face.as_deref()?,
            Self::Both => &room.unlocked,
        })
    }

    /// CR 709.5: the names the permanent has, for each unlocked door.
    pub(crate) fn names(self, root: &Definition) -> Vec<&str> {
        let back = root.back_face.as_deref().map_or("", |b| b.name.as_str());
        match self {
            Self::Locked => vec![],
            Self::Left => vec![&root.name],
            Self::Right => vec![back],
            Self::Both => vec![&root.name, back],
        }
    }
}

/// CR 709.5d: a Room entering from a resolving half's spell gets that
/// half's unlocked mark; any other entry gets neither. A card that
/// is no Room itself and enters as a copy of one had neither half cast. The
/// mark is written through `rules_mut`, which drops the layer cache.
pub(super) fn settle_doors(
    txn: &mut RulesTxn,
    id: ObjectId,
    cast: Option<CardFace>,
) -> Result<(), String> {
    let half = match cast {
        Some(CardFace::Front) => SplitHalf::Left,
        Some(CardFace::Back) => SplitHalf::Right,
        _ => return Ok(()),
    };
    if txn.current(id)?.zone != Zone::Battlefield
        || txn.physical_definition(id.card)?.room.is_none()
        || !is_room(txn, id)?
    {
        return Ok(());
    }
    marks::give(txn, AttachmentHost::Object(id), Mark::unlocked(half))?;
    Ok(())
}

/// CR 709.5, 702.140e: whether `id`'s copiable values have a Room's doors.
pub(in crate::engine) fn is_room(txn: &RulesTxn, id: ObjectId) -> Result<bool, String> {
    let live = txn.current(id)?;
    if live.zone == Zone::Battlefield
        && live.face_down.is_none()
        && live.copy.is_none()
        && txn.state.rules.copy_effects().is_empty()
    {
        return Ok(txn.physical_definition(id.card)?.room.is_some());
    }
    Ok(txn
        .copiable_values(CopiableView::Live(id))?
        .doors(txn)?
        .is_some())
}

/// CR 709.5e, 116.2m: the unlock special action's cost: the locked half's
/// mana cost, paid by the Room's controller with priority, an empty stack,
/// in a main phase of their turn.
pub(super) fn unlock_cost(
    txn: &RulesTxn,
    half: SplitHalf,
    player: PlayerId,
    object: ObjectId,
) -> Result<&Definition, String> {
    let o = txn.current(object)?;
    if !o.present_on_battlefield() || o.controller != player || !is_room(txn, object)? {
        return Err("unlocking needs a Room you control".into());
    }
    if o.marks.contains(&Mark::unlocked(half)) {
        return Err("that door is already unlocked".into());
    }
    // Priority is checked as the action starts (`validate_special_action`);
    // the rest holds for the whole payment.
    if txn.state.rules.active != Some(player)
        || !txn.state.rules.stack.is_empty()
        || !matches!(
            txn.state.rules.turn.step,
            TurnStep::PrecombatMain | TurnStep::PostcombatMain
        )
    {
        return Err("unlocking is a sorcery-speed action".into());
    }
    door(txn, object, half)
}

/// CR 709.5e: a Room's door as printed: the half of the Room in its copiable
/// values, whatever is merged over it, or of the physical card once the
/// permanent is gone (a mana ability's cost can remove it mid-payment).
pub(super) fn door(
    txn: &RulesTxn,
    object: ObjectId,
    half: SplitHalf,
) -> Result<&Definition, String> {
    let root = match txn.copiable_values(CopiableView::Live(object)) {
        Ok(values) => values.doors(txn)?,
        Err(_) => Some(txn.physical_definition(object.card)?).filter(|root| root.room.is_some()),
    }
    .ok_or("not a Room")?;
    match half {
        SplitHalf::Left => Ok(root),
        SplitHalf::Right => root
            .back_face
            .as_deref()
            .ok_or_else(|| "Room without its right door".into()),
    }
}

/// A display label for a name: a locked Room has no name (CR 709.5, 201.2a),
/// so labels show both its doors instead, or those of the physical card once
/// the permanent is gone. No label is empty: a nameless token has no doors.
pub(crate) fn label(txn: &RulesTxn, object: ObjectId, name: &str) -> String {
    if !name.is_empty() {
        return name.to_owned();
    }
    let root = match txn.copiable_values(CopiableView::Live(object)) {
        Ok(values) => values.room(txn).map(|room| room.map(|(root, _)| root)),
        Err(_) => txn.physical_definition(object.card).map(Some),
    };
    let names = root.ok().flatten().filter(|root| root.room.is_some());
    names.map_or_else(
        || "Unnamed permanent".into(),
        |root| LockState::Both.names(root).join(" // "),
    )
}
