//! Decided value, instruction, player, and division choices.
use crate::Quantity;
use crate::kir::check::{KirError, RefKind, Walk, kind, unaudited};
use crate::kir::{
    Amount, CounterSelection, Node, PlayerExpr, Ref, SetExpr, ValueDomain, Verb, ZoneExpr,
    colors_within, optional_feasible,
};

impl Walk<'_, '_> {
    pub(super) fn choose_value(
        &mut self,
        var: u32,
        chooser: &PlayerExpr,
        value: &ValueDomain,
        body: &Node,
    ) -> Result<(), KirError> {
        self.control_player(chooser, true)?;
        // CR 608.2d: the controller names the value; another
        // chooser waits for its consumer (CAP-10 slice 5).
        if !chooser.is_you() {
            return unaudited("value choice needs its controller");
        }
        if let ValueDomain::CardType { among } = value
            && (among.is_empty()
                || among
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    != among.len())
        {
            return kind("card type choice needs distinct types");
        }
        // CR 105.4: one to five distinct colors.
        if let ValueDomain::Colors {
            minimum,
            maximum,
            except,
        } = value
            && (!(1..=*maximum).contains(minimum)
                || *maximum as usize + except.len() > 5
                || !colors_within(except, 0, 4))
        {
            return kind("color choice needs one to five colors");
        }
        if matches!(value, ValueDomain::CounterKind)
            && !matches!(body.unnamed(), Node::Do(Verb::TransferCounters {counter:CounterSelection::Chosen{of},..}) if of.answer_var()==Some(var))
        {
            return unaudited("counter kind needs one transfer");
        }
        let Some(named) = value.kind() else {
            return kind("no player names a coin or a die");
        };
        self.bind(var, RefKind::Value(named))?;
        // CR 608.2d: one decision performs its body once.
        let outer = self.value_choice.replace((var, named));
        let result = self.nested_with(body, true, false);
        self.value_choice = outer;
        self.bound.pop();
        result
    }

    pub(super) fn choose_instructions(
        &mut self,
        node: &Node,
        chooser: &PlayerExpr,
        options: &[Node],
        body: &Node,
    ) -> Result<(), KirError> {
        self.control_player(chooser, true)?;
        // Every option is walked, so a scan sees each option's
        // targets and step reads.
        for option in options {
            // CR 608.2d: the one chosen is performed once, at an
            // address that names it.
            self.nested_with(option, true, false)?;
        }
        if self.scan {
            return Ok(());
        }
        if options.len() < 2 || options.len() > usize::from(u8::MAX) {
            return kind("instruction choice needs two to 255 options");
        }
        // The choice binds nothing a body could read.
        if !matches!(body, Node::Seq(nodes) if nodes.is_empty()) {
            return kind("instruction choice has no body");
        }
        // CR 700.3d: either pile may be empty. Both options move
        // exactly the same set of cards, in complementary groups.
        if let Some(pair) = node.pile_pair()
            && self.partition == Some(pair)
            && self.you_or_chosen_opponent(chooser)
        {
            return Ok(());
        }
        if !chooser.is_you() {
            return unaudited("instruction choice needs its controller");
        }
        // CR 608.2d: an option that is impossible now cannot be
        // chosen, so each option is a verb whose possibility the
        // resolving evaluator reads (`optional_feasible`).
        if !options.iter().all(|option| {
            matches!(option, Node::Do(verb) if verb.is_evaluated()
                || matches!(verb, Verb::Continuous(_)
                    | Verb::RemoveCounters { from: SetExpr::One { .. }, counter: Some(_), amount: Some(_) }))
                && optional_feasible(option)
        }) {
            return unaudited("instruction choice option without evaluated feasibility");
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn choose_players(
        &mut self,
        node: &Node,
        var: u32,
        chooser: &PlayerExpr,
        players: &PlayerExpr,
        minimum: &Amount,
        maximum: &Amount,
        body: &Node,
        in_control: bool,
    ) -> Result<(), KirError> {
        self.control_player(chooser, true)?;
        self.control_player(players, false)?;
        self.nonnegative_control_amount(minimum)?;
        // The maximum is the audited domain's count (below).
        self.amount(maximum)?;
        if !self.scan {
            // CR 608.2d: the controller chooses; another chooser
            // waits for its consumer.
            if !chooser.is_you() {
                return unaudited("player choice needs its controller");
            }
            // CR 800.4a: a player who leaves is no longer offered,
            // so only "any number" stays satisfiable, or exactly one
            // opponent, since one remains while the game continues (CR 104.2a).
            let one_opponent = players.is_opponents_of_you()
                && minimum.as_fixed() == Some(&Quantity::from(1))
                && maximum.as_fixed() == Some(&Quantity::from(1));
            if !one_opponent
                && (minimum.as_fixed() != Some(&Quantity::zero())
                    || !matches!(maximum, Amount::CountPlayers { players: counted } if counted == players))
            {
                return unaudited("player choice needs any number");
            }
        }
        self.bind(var, RefKind::Players)?;
        let outer = self.chosen_opponent;
        if let Some((member, _)) = node.chosen_opponent_action() {
            self.chosen_opponent = Some((var, member));
        }
        let result = if !in_control && node.distributes_selection() {
            self.node(body, false)
        } else {
            self.nested_with(body, true, !node.acts_once_for_chosen_opponent())
        };
        self.chosen_opponent = outer;
        self.bound.pop();
        result
    }

    pub(super) fn choose_division(
        &mut self,
        var: u32,
        chooser: &PlayerExpr,
        among: &SetExpr,
        total: &Amount,
        body: &Node,
    ) -> Result<(), KirError> {
        self.control_player(chooser, true)?;
        self.control_set(among)?;
        self.amount(total)?;
        let pool = SetExpr::Pool {
            pool: Ref::BoundVar { id: var },
        };
        let share = Amount::Share { var };
        let places = match body {
            Node::Do(Verb::PutCounters { parts }) => {
                matches!(parts.as_slice(), [part] if part.on == pool && part.amount == share)
            }
            Node::Do(Verb::TransferCounters {
                to,
                amount,
                counter: CounterSelection::Named(_),
                ..
            }) => *to == pool && *amount == share,
            _ => false,
        };
        if !places {
            return kind("a division places each chosen member's share");
        }
        if !self.scan {
            if !chooser.is_you() {
                return unaudited("division needs its controller");
            }
            if !matches!(
                among,
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    ..
                }
            ) {
                return unaudited("division among permanents");
            }
            if total.as_fixed().is_some_and(Quantity::is_negative) {
                return kind("negative division total");
            }
            self.audit_verb_amount(total)?;
        }
        self.bind(var, RefKind::Pool)?;
        self.permanent_choices.push((var, among.clone(), false));
        let outer = self.division.replace(var);
        let result = self.nested(body, true);
        self.division = outer;
        self.permanent_choices.pop();
        self.bound.pop();
        result
    }
}
