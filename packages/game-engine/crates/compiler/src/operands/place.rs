//! The places a card's words stand in. A place gives names and nothing else:
//! it never says which terms a description may have.
use super::*;

/// What the place a number, a description or a player is printed at names.
pub(crate) trait Place {
    /// CR 109.5: "you".
    fn you(&self) -> PlayerExpr;
    /// A name for the member of a set.
    fn member(&self) -> u32;
    fn object(&mut self, what: &ast::ObjectRef) -> Result<Ref, Failure>;
    /// CR 608.2c: the one player a reference names, where a word alone
    /// doesn't say ([`players`]).
    fn target_player(
        &mut self,
        _who: &ast::PlayerRef,
        _among: PlayerExpr,
    ) -> Result<PlayerExpr, Failure> {
        Err(operand("player", "target outside announcement"))
    }
    fn that_one(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
        Err(operand("player", format!("base:{}", variant(who))))
    }
    /// The player this place already knows `who` to be, before its words are
    /// read: a member of an instruction's group, or whom a result names.
    fn known(&mut self, _who: &ast::PlayerRef) -> Result<Option<PlayerExpr>, Failure> {
        Ok(None)
    }
    /// CR 102.1: whom "other" sets apart from the group `of`.
    fn another(&self, _of: &Who) -> PlayerExpr {
        self.you()
    }
    /// The names of its ability's members, where one can be told apart.
    fn vars(&self) -> Option<&crate::compose::vars::VarIds<'_>> {
        None
    }
    /// "The number of [filter]".
    fn count(&mut self, of: &ast::ObjectFilter) -> Result<Amount, Failure>;
    /// A number no other place has, or reads its own way.
    fn own(&mut self, _amount: &ast::Amount) -> Result<Option<Amount>, Failure> {
        Ok(None)
    }
    /// CR 607.2d, 608.2c-d: whether its words are read once a resolution has
    /// ended, when only what the source keeps is still known.
    fn lasting(&self) -> bool {
        true
    }
    /// CR 400.1, 608.2c: whose zone `of`'s things are in, where only the
    /// account says so.
    fn owner(&mut self, _of: &ast::ObjectFilter) -> Result<Option<PlayerExpr>, Failure> {
        Ok(None)
    }
    /// The set "among [objects]" names.
    fn among(&mut self, among: &ast::ObjectRef) -> Result<SetExpr, Failure> {
        let filter = match among {
            ast::ObjectRef::Each(each) => &each.filter,
            ast::ObjectRef::All(all) => &all.filter,
            other => {
                return Ok(SetExpr::One {
                    object: self.object(other)?,
                });
            }
        };
        counted(self.count(filter)?)
    }
    /// CR 109.1, 201.5, 608.2c: what "other" leaves out: the account's
    /// answer, or without one the source of a permanent's own ability. A
    /// spell's "other" needs an answer.
    fn other(&mut self, of: &ast::ObjectFilter) -> Result<Option<Ref>, Failure> {
        let other = excluded_object(of)?;
        if other == Some(Ref::Source)
            && crate::references::other(of).is_none()
            && self.you() == PlayerExpr::you(Context::Spell)
        {
            return Err(operand("describe", "other:unnamed"));
        }
        Ok(other)
    }
    /// What "with lesser power" is less than, where it isn't said.
    fn implicit(&mut self, named: &crate::resolution::ResolvedRef) -> Result<Ref, Failure> {
        use crate::resolution::ResolvedRef;
        match named {
            ResolvedRef::Source(_) => Ok(Ref::Source),
            ResolvedRef::AttachedTo(_) => Ok(Ref::AttachedTo),
            _ => Err(operand("describe", "implicit_object")),
        }
    }
    /// CR 608.2c: whom "that player controls" in `of` names.
    fn that_player(&mut self, _of: &ast::ObjectFilter) -> Result<PlayerExpr, Failure> {
        Err(operand("describe", "control:that_player"))
    }
    /// Who controls a described thing, where `player` is whom the words name.
    fn controls(&self, player: PlayerExpr) -> PlayerExpr {
        player
    }
    /// The other permanent of "attached to it", "blocking it".
    fn related(&mut self, what: &ast::ObjectRef) -> Result<Ref, Failure> {
        self.object(what)
    }
    /// CR 613.4c: the permanent a continuous effect is changing.
    fn changed(&self) -> Option<Ref> {
        None
    }
    /// CR 201.2a, 105.2c, 205.3m: what a described thing shares a value with.
    fn shared(&mut self, with: &ast::CharacteristicOperand) -> Result<SetExpr, Failure> {
        use crate::compose::links;
        use ast::CharacteristicOperandObjectWhat::{AffectedObject, ObjectRef};
        let refused = || operand("describe", "compared");
        match with {
            ast::CharacteristicOperand::Object(object) => match object.what.as_ref() {
                ObjectRef(what) if links::read(what) => Ok(SetExpr::linked(Pred::default())),
                // CR 903.3, 702.124e: either one, with two.
                ObjectRef(what)
                    if let ast::ObjectRef::Commander(yours) = &**what
                        && matches!(*yours.owner, ast::PlayerRef::You(_))
                        && fixed_count(&yours.count) == Some(1) =>
                {
                    Ok(SetExpr::Matching {
                        zone: kir::ZoneExpr::Anywhere,
                        filter: Pred(vec![Atom::CommanderOf { player: self.you() }]),
                    })
                }
                ObjectRef(what) => Ok(SetExpr::One {
                    object: self.object(what)?,
                }),
                AffectedObject(_) => Ok(SetExpr::One {
                    object: self.changed().ok_or_else(refused)?,
                }),
            },
            ast::CharacteristicOperand::MatchingSet(set)
                if set.quantifier == ast::CharacteristicOperandMatchingSetQuantifier::Any =>
            {
                match links::counted(&set.filter)? {
                    Some(linked) => Ok(linked),
                    None => counted(self.count(&set.filter)?),
                }
            }
            _ => Err(refused()),
        }
    }
}

/// The set a count is of.
pub(crate) fn counted(count: Amount) -> Result<SetExpr, Failure> {
    match count {
        Amount::Count { set } => Ok(set),
        _ => Err(operand("amount", "among")),
    }
}

/// A place that knows its ability and what the game shows, and nothing an
/// earlier instruction did: a cost, an event, a trigger's or a rule's words.
pub(crate) struct Printed<'a> {
    you: PlayerExpr,
    vars: Option<&'a crate::compose::vars::VarIds<'a>>,
    lasting: bool,
    whose: Option<PlayerExpr>,
    changed: Option<Ref>,
}

impl<'a> Printed<'a> {
    pub(crate) fn of(context: Context) -> Self {
        Self::by(PlayerExpr::you(context))
    }
    /// The words of a trigger event.
    pub(crate) fn event() -> Self {
        Self::of(Context::Triggered)
    }
    /// The words of a cost.
    pub(crate) fn cost() -> Self {
        Self::of(Context::Activated)
    }
    /// The words of a static ability, or of a rule an effect makes.
    pub(crate) fn rule() -> Self {
        Self::by(PlayerExpr::static_controller())
    }
    /// Where "you" is `you`.
    pub(crate) fn by(you: PlayerExpr) -> Self {
        Self {
            you,
            vars: None,
            lasting: true,
            whose: None,
            changed: None,
        }
    }
    /// Inside an ability that names its own members.
    pub(crate) fn within(context: Context, vars: &'a crate::compose::vars::VarIds<'a>) -> Self {
        Self::of(context).naming(vars)
    }
    pub(crate) fn naming(self, vars: &'a crate::compose::vars::VarIds<'a>) -> Self {
        Self {
            vars: Some(vars),
            ..self
        }
    }
    /// CR 608.2c-d: whether its words outlast the resolution they are in.
    pub(crate) fn lasting_if(self, lasting: bool) -> Self {
        Self { lasting, ..self }
    }
    /// CR 613.4c: the permanent an effect changes is `changed`.
    pub(crate) fn changing(self, changed: Ref) -> Self {
        Self {
            changed: Some(changed),
            ..self
        }
    }
    /// CR 400.1, 608.2c: "their hand" and "that player controls" name `whose`.
    pub(crate) fn whose(self, whose: Option<PlayerExpr>) -> Self {
        Self { whose, ..self }
    }
    pub(crate) fn describe(
        mut self,
        filter: &ast::ObjectFilter,
        of: Thing<'_>,
    ) -> Result<Pred, Failure> {
        describe(filter, of, &mut self)
    }
}

impl Place for Printed<'_> {
    fn you(&self) -> PlayerExpr {
        self.you.clone()
    }
    fn lasting(&self) -> bool {
        self.lasting
    }
    fn owner(&mut self, _of: &ast::ObjectFilter) -> Result<Option<PlayerExpr>, Failure> {
        Ok(self.whose.clone())
    }
    fn that_player(&mut self, _of: &ast::ObjectFilter) -> Result<PlayerExpr, Failure> {
        (self.whose.clone()).ok_or_else(|| operand("describe", "control:that_player"))
    }
    fn changed(&self) -> Option<Ref> {
        self.changed
    }
    // Without an ability around it, no binder encloses it.
    fn member(&self) -> u32 {
        self.vars.map_or(0, |vars| vars.bind().id())
    }
    fn object(&mut self, what: &ast::ObjectRef) -> Result<Ref, Failure> {
        match what {
            ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_)
                if !crate::references::grantor(what) =>
            {
                Ok(Ref::Source)
            }
            _ if let Some(changed) = self.changed()
                && matches!(crate::references::object(what).map(|r| r.entry),
                    Some(crate::resolution::RefEntry::Ref(entry))
                    if matches!(*entry.r#ref, crate::resolution::ResolvedRef::BoundVar(_))) =>
            {
                Ok(changed)
            }
            _ => standing_object(what),
        }
    }
    fn vars(&self) -> Option<&crate::compose::vars::VarIds<'_>> {
        self.vars
    }
    fn count(&mut self, of: &ast::ObjectFilter) -> Result<Amount, Failure> {
        count(of, self)
    }
    fn own(&mut self, amount: &ast::Amount) -> Result<Option<Amount>, Failure> {
        Ok(match amount {
            ast::Amount::X(_) if crate::references::announced_x(amount) => {
                Some(Amount::announced_x())
            }
            _ => None,
        })
    }
}

/// CR 109.1, 201.5, 608.2c: the object a printed "other" leaves out where
/// no instruction binds one: the ability's source, the permanent it is
/// attached to or the object its trigger event names.
pub(crate) fn excluded_object(filter: &ast::ObjectFilter) -> Result<Option<kir::Ref>, Failure> {
    use crate::resolution::vocabulary::{RefEntry, ResolvedRef};
    match filter.other {
        None => return Ok(None),
        Some(false) => return Err(operand("filter", "other:false")),
        Some(true) => {}
    }
    let Some(resolved) = crate::references::other(filter) else {
        return Ok(Some(kir::Ref::Source));
    };
    if let Some(role) = resolved.event_object_role() {
        return Ok(Some(kir::Ref::EventObject { role }));
    }
    Ok(Some(match &resolved.entry {
        RefEntry::Ref(entry) if matches!(*entry.r#ref, ResolvedRef::Source(_)) => kir::Ref::Source,
        RefEntry::Ref(entry) if matches!(*entry.r#ref, ResolvedRef::AttachedTo(_)) => {
            kir::Ref::AttachedTo
        }
        _ => return Err(operand("filter", "other:referent")),
    }))
}

/// CR 201.5, 303.4, 301.5, 608.2c: the object `node` names where no
/// instruction binds one: the ability's source, what that is attached to or
/// the object its trigger event names.
pub(crate) fn standing_object(node: &ast::ObjectRef) -> Result<kir::Ref, Failure> {
    if crate::references::grantor(node) {
        return Err(operand("filter", "relation:grantor"));
    }
    if crate::references::names_source(node) {
        return Ok(kir::Ref::Source);
    }
    if crate::references::names_attached_host(node) {
        return Ok(kir::Ref::AttachedTo);
    }
    // CR 601.2h, 602.2b: what the ability's own cost took, as it was.
    if let Some(of) = crate::references::paid_as(node) {
        return Ok(kir::Ref::Past {
            of,
            role: kir::StepRole::Objects,
            side: Some(kir::Side::Was),
        });
    }
    crate::references::object(node)
        .and_then(|resolved| resolved.event_object_role())
        .map(|role| kir::Ref::EventObject { role })
        .ok_or_else(|| operand("filter", "relation:referent"))
}
