//! Decided value, instruction, player, and division choices.
use crate::Quantity;
use crate::kir::check::{KirError, RefKind, Walk, kind, unaudited};
use crate::kir::{
    Amount, CounterSelection, Node, PlayerExpr, Ref, SetExpr, ValueDomain, Verb, ZoneExpr,
    optional_feasible,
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
        if !value.offers() {
            return kind("a value choice offers distinct values");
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
        {
            return Ok(());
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
            // CR 609.3, 800.4a: one player, if any is left, or any number.
            if node.chosen_player().is_none()
                && (minimum.as_fixed() != Some(&Quantity::zero())
                    || !matches!(maximum, Amount::CountPlayers { players: counted } if counted == players))
            {
                return unaudited("player choice needs one player or any number");
            }
        }
        self.bind(
            var,
            if node.chosen_player().is_some() {
                RefKind::Player
            } else {
                RefKind::Players
            },
        )?;
        // CR 608.2d: one choice performs its body once.
        let result = if !in_control && node.distributes_selection() {
            self.node(body, false)
        } else {
            self.nested_with(body, true, false)
        };
        let read = self.bound_reads.remove(&var);
        if result.is_ok()
            && !self.scan
            && !read
            && matches!(node, Node::Choose { keep: None, .. })
            && node.chosen_player().is_some()
        {
            return unaudited("a chosen player nobody reads");
        }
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
