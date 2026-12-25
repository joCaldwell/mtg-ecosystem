//! CR 101.4, 608.2d: "unless [its controller / a player] has [this] deal N
//! damage to them", and "any opponent may have it deal N damage to them. If a
//! player does, ...".
//!
//! Each player it asks answers in APNAP order; those who said yes are dealt
//! the damage together, and the instruction then reads whether anyone was.
use super::*;

impl Site<'_> {
    pub(super) fn accepts(
        &self,
        path: &str,
        printed: &ast::ConditionHasDamageDealt,
        unless: bool,
        then: Box<Node>,
    ) -> Result<Node, Failure> {
        let ast::ConditionHasDamageDealt {
            who,
            source,
            amount,
        } = printed;
        let asked = match &**who {
            ast::PlayerRef::APlayer(_) => PlayerExpr::EachPlayer,
            ast::PlayerRef::AnOpponent(_) => PlayerExpr::opponents(self.context),
            _ => self.player(&format!("{path}/who"))?,
        };
        let roles = self
            .trigger
            .map(|trigger| trigger.roles)
            .unwrap_or_default();
        if !crate::compose::condition::names_own_source(source, roles) {
            return reject("damage_acceptance:source");
        }
        let amount = match &**amount {
            fixed @ ast::Amount::Fixed(_) => kir::Amount::Fixed {
                value: crate::operands::fixed_positive_amount(fixed)?,
            },
            amount => crate::operands::lower_number(
                &mut crate::operands::Printed {
                    context: self.context,
                    vars: self.vars,
                },
                amount,
            )?,
        };
        let bound = |id| PlayerExpr::Is {
            who: Ref::BoundVar { id },
        };
        let (member, accepted, any) = (self.vars.bind(), self.vars.bind(), self.vars.bind());
        let name = self.vars.names.next();
        let dealt = Node::Do(Verb::Damage {
            source: Ref::Source,
            hits: vec![kir::DamageHit {
                to: vec![kir::DamageTo::Players {
                    players: bound(accepted.id()),
                }],
                amount,
            }],
            unpreventable: false,
        });
        let choice = Node::Choose {
            var: accepted.id(),
            chooser: kir::ChoiceBy::each(member.id(), asked),
            domain: kir::ChoiceDomain::Players {
                players: bound(member.id()),
                minimum: kir::Amount::fixed(0),
                maximum: kir::Amount::fixed(1),
            },
            body: Box::new(dealt),
            keep: None,
        };
        let took = Cond::Among {
            player: bound(any.id()),
            players: PlayerExpr::Is {
                who: Ref::kept(name, kir::StepRole::Player),
            },
        };
        let anyone = Cond::some_player(any.id(), PlayerExpr::EachPlayer, took);
        // Nobody left to ask is nobody who accepted.
        let step = Node::If {
            condition: anyone,
            then: match unless {
                true => Box::new(Node::Seq(vec![])),
                false => then.clone(),
            },
            otherwise: unless.then_some(then),
        };
        Ok(Node::Seq(vec![choice.keep(name), step]))
    }
}
