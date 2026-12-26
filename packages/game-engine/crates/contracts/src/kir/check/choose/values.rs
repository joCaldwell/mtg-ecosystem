//! Decided value, instruction, player, and division choices.
use crate::Quantity;
use crate::kir::check::{KirError, Read, RefKind, Walk, kind, unaudited};
use crate::kir::{
    Amount, CounterPick, Divided, Node, PlayerExpr, Ref, SetExpr, ValueDomain, Verb, ZoneExpr,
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
        if let ValueDomain::CounterKind { on } = value {
            self.expect(on, &[RefKind::Object], "whose counter")?;
            // CR 122.5, 609.3: what is moved or taken comes off there.
            let from = match body.unnamed().verb() {
                Some(Verb::TransferCounters { from, .. }) => Some(from),
                Some(Verb::RemoveCounters { from, .. }) => match from {
                    SetExpr::One { object } => Some(object),
                    _ => return unaudited("a chosen kind from several permanents"),
                },
                _ => None,
            };
            if from.is_some_and(|from| from != on) {
                return unaudited("a chosen kind from another permanent");
            }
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
        self.nonnegative_question_amount(minimum)?;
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
        among: &Divided,
        total: &Amount,
        body: &Node,
    ) -> Result<(), KirError> {
        self.control_player(chooser, true)?;
        match among {
            Divided::Objects(among) => self.control_set(among)?,
            Divided::Kinds { of, .. } => {
                self.expect(of, &[RefKind::Object], "divided counter kinds")?;
            }
        }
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
                counter: CounterPick::Named(_),
                ..
            }) => *to == pool && *amount == share,
            // CR 609.3: the kinds' shares are what is removed of each.
            Node::Do(Verb::RemoveCounters {
                from: SetExpr::One { object },
                counter: CounterPick::Each,
                amount: Some(amount),
            }) => matches!(among, Divided::Kinds { of, .. } if of == object) && *amount == share,
            _ => false,
        };
        let kinds = matches!(among, Divided::Kinds { .. });
        if !places || kinds != matches!(body, Node::Do(Verb::RemoveCounters { .. })) {
            return kind("a division places each chosen member's share");
        }
        if !self.scan {
            if !matches!(
                among,
                Divided::Kinds { .. }
                    | Divided::Objects(SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    })
            ) {
                return unaudited("division among permanents");
            }
            if total.as_fixed().is_some_and(Quantity::is_negative) {
                return kind("negative division total");
            }
            self.counts(Read::QUANTITY, total)?;
        }
        self.bind(var, RefKind::Pool)?;
        if let Divided::Objects(among) = among {
            self.permanent_choices.push((var, among.clone(), false));
        }
        let outer = self.division.replace(var);
        let result = self.nested(body, true);
        self.division = outer;
        if !kinds {
            self.permanent_choices.pop();
        }
        self.bound.pop();
        result
    }
}
