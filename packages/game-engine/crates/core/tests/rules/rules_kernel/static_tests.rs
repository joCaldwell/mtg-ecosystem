//! CR 305.2, 508.1c–d, 509.1b, 514.1, 601.2f, 611.3, 613 and 700.5.
use super::*;
use CardKind::*;
use Color::*;
use KeywordAbility::*;
use mtg_contracts::kir::*;

const RELIC: &str = "Darksteel Relic";
const RING: &str = "Sol Ring";
const ICY: &str = "Icy Manipulator";
const BEAR: &str = "Grizzly Bears";
const SIGNET: &str = "Izzet Signet";
const ISA: &str = "Isamaru, Hound of Konda";

fn board(ab: Vec<(&str, StaticEffect)>) -> Board {
    let mut cat = FixtureCatalog::Witness.get().clone();
    for (name, effect) in ab {
        let d = cat.definitions.iter_mut().find(|d| d.name == name).unwrap();
        d.source_labels = None;
        let sa = StaticAbility {
            functioning_zone: FunctioningZone::Battlefield,
            effect,
        };
        d.static_abilities.push(sa);
        d.capabilities = d.requirements();
    }
    Board::new(cat, "static-rules")
}
fn run(b: Board) -> Game {
    Game::new(b.empty_libraries().prepare())
}
fn ty(kind: CardKind) -> Atom {
    Atom::Type { kind }
}
fn sc() -> PlayerExpr {
    PlayerExpr::static_controller()
}
fn scope(atoms: Vec<Atom>) -> Scope {
    Scope::matching(Pred(atoms))
}
fn creatures() -> Scope {
    Scope::matching(Pred::creatures())
}
fn cont(a: Scope, c: Vec<Change>) -> StaticEffect {
    StaticEffect::continuous(a, c)
}
fn chars(g: &Game, card: u32) -> Characteristics {
    g.characteristics(g.obj(card)).unwrap()
}
fn set_pt(pow: i64, tgh: i64) -> Change {
    let (power, toughness) = (Some(Amount::fixed(pow)), Some(Amount::fixed(tgh)));
    Change::SetPowerToughness { power, toughness }
}
fn kw(k: KeywordAbility) -> Change {
    Change::AddKeywords {
        keywords: vec![k.into()],
    }
}
fn add_ty(k: CardKind) -> Change {
    Change::AddTypes { kinds: vec![k] }
}

#[test]
fn static_layers_reapply_in_order_and_later_timestamps_win() {
    let color_pt = |col, pow, tgh| {
        let colors = ColorsValue::Listed { colors: vec![col] };
        let ch = vec![
            Change::Colors {
                op: ChangeOp::Set,
                colors,
            },
            set_pt(pow, tgh),
        ];
        cont(creatures(), ch)
    };
    let blue = scope(vec![ty(Creature), Atom::Color { color: U }]);
    let pt = Change::PowerToughness {
        power: Amount::fixed(2),
        toughness: Amount::fixed(-1),
    };
    let e3 = cont(blue, vec![pt, kw(Flying)]);
    let mut b = board(vec![
        (RELIC, color_pt(R, 3, 4)),
        (RING, color_pt(U, 5, 6)),
        (ICY, e3),
    ]);
    b = b.battlefield(0, BEAR).battlefield(0, ICY).hand(0, RELIC);
    let mut g = run(b.hand(0, RING).battlefield(0, "Forest"));
    g.play_spell(2).pay(&[]).to_priority();
    pass_round(&mut g);
    let r = chars(&g, 0);
    assert!(r.colors == [R] && r.power == Some(q(3)) && r.toughness == Some(q(4)));
    g.play_spell(3).pay(&[4]).to_priority();
    pass_round(&mut g);
    let ch = chars(&g, 0);
    assert!(ch.colors == [U] && ch.power == Some(q(7)) && ch.toughness == Some(q(5)));
    assert!(g.current_keywords(g.obj(0)).contains(&Flying));
}

#[test]
fn static_cost_modification_freezes_total_and_preserves_printed_mana_value() {
    let cr = |change| {
        let rule = Rule::CostChange {
            of: Priced::Spells {
                affects: creatures(),
                caster: sc(),
                cast_from: None,
                casts: Default::default(),
                paid: None,
            },
            change: CostChange::of(change, None),
        };
        StaticEffect::rule(rule)
    };
    let inc = mtg_contracts::kir::ManaChange::Increase {
        mana: mcost(2, &[G]),
    };
    let dec = mtg_contracts::kir::ManaChange::Reduce {
        mana: mcost(10, &[W]),
        floor: false,
        colored_only: false,
    };
    let mut b = board(vec![(RELIC, cr(inc)), (RING, cr(dec))]);
    b = b.battlefield(0, RELIC).battlefield(0, RING).hand(0, BEAR);
    let mut g = run(b.battlefield_n(0, "Forest", 2));
    Driver::cast(&mut g, c(2));
    assert!(matches!(g.req().reason, Reason::Mana { .. }));
    let paid = mcost(0, &[G, G]);
    assert!(g.top().unwrap().payment.total == paid && chars(&g, 2).printed_mana_value() == q(2));
    Driver::pay(&mut g, &[3, 4]);
    assert_eq!(g.top().unwrap().payment.paid, Some(paid));
    assert_recoverable(JournalCase::from(&g));
}

#[test]
fn static_combat_restrictions_override_attack_requirements() {
    let rule = |rule| {
        StaticEffect::rule(Rule::Combat {
            affects: Scope::Source.into(),
            rules: vec![rule],
        })
    };
    let atk = CombatRule::must(CombatAct::Attack, CombatOther::Any);
    let ab = vec![
        (BEAR, rule(atk.clone())),
        (ISA, rule(atk)),
        (ISA, rule(CombatRule::cant(CombatAct::Attack))),
    ];
    let b = board(ab).step(TurnStep::BeginningCombat);
    let mut g = run(b.battlefield(0, BEAR).battlefield(0, ISA));
    pass_round(&mut g);
    let d = g.req();
    assert!(d.reason == Reason::Attackers && g.respond(d.player, d.id, d.attack(vec![])).is_err());
    let bear = g.obj(0);
    g.reply(&d, d.attack(vec![(bear, p(1))]));
    g.req();
    assert!(g.state.rules.combat.len() == 1 && g.state.rules.combat[0].attacker == bear);
}

#[test]
fn static_type_changes_feed_layer_six_and_flash_permission_respects_caster() {
    let ctrl = Atom::ControlledBy { player: sc() };
    let art_c = scope(vec![ty(Creature), ty(Artifact)]);
    let flash = Rule::SpellAbility(SpellRule {
        caster: sc(),
        spells: Pred(vec![ty(Creature)]),
        from: None,
        casts: SpellCasts::Every,
        gives: SpellRuleGift::AsThoughFlash { targets: None },
    });
    let ab = vec![
        (RELIC, cont(scope(vec![ctrl]), vec![add_ty(Artifact)])),
        (RELIC, cont(art_c, vec![kw(Reach)])),
        (RELIC, StaticEffect::rule(flash)),
    ];
    let mut b = board(ab).step(TurnStep::Upkeep).battlefield(0, RELIC);
    b = b.hand(0, BEAR).battlefield_n(0, "Forest", 2).hand(1, BEAR);
    let mut g = run(b);
    assert!(!chars(&g, 1).has_type(Artifact));
    g.play_spell(1).pay(&[2, 3]).to_priority();
    let d = pass_n(&mut g, 1);
    let cast4 = Candidate::Action {
        action: Action::Cast { card: g.obj(4) },
    };
    assert!(d.player == p(1) && d.index(&cast4).is_none());
    pass_n(&mut g, 3);
    assert!(chars(&g, 1).has_type(Artifact) && g.current_keywords(g.obj(1)).contains(&Reach));
}

#[test]
fn a_layer_four_gate_counts_after_the_effects_it_depends_on() {
    let arts = |other: bool| {
        let mut a = vec![ty(Artifact), Atom::ControlledBy { player: sc() }];
        if other {
            a.push(Atom::IsNot {
                object: Ref::Source,
            });
        }
        Pred(a)
    };
    let set = SetExpr::Matching {
        zone: ZoneExpr::Battlefield,
        filter: arts(false),
    };
    let cond = Cond::Compare {
        left: Amount::Count { set },
        cmp: Cmp::AtLeast,
        right: Amount::fixed(5),
    };
    let gated = StaticEffect::Continuous(kir::Lasting {
        hold: kir::Open {
            scope: Scope::matching(arts(true)),
            condition: Some(cond),
        },
        changes: vec![add_ty(Creature), set_pt(2, 2)],
    });
    let land = cont(
        Scope::Source,
        vec![Change::SetCardTypes { kinds: vec![Land] }],
    );
    let statics = || board(vec![(ICY, gated.clone()), (SIGNET, land.clone())]);
    let relics = |g: &Game, cards: &[u32]| -> Vec<_> {
        cards
            .iter()
            .map(|&i| (chars(g, i).has_type(Creature), chars(g, i).power))
            .collect()
    };
    for (bf, cast, forests, lands) in [
        (ICY, SIGNET, 2, &[5, 6][..]),
        (SIGNET, ICY, 4, &[5, 6, 7, 8][..]),
    ] {
        let mut b = statics().battlefield(0, bf).battlefield_n(0, RELIC, 3);
        b = b.hand(0, cast).battlefield_n(0, "Forest", forests);
        let mut g = Game::new(b.libraries("Forest", 2).prepare());
        g.play_spell(4).pay(lands).to_priority();
        pass_round(&mut g);
        assert_eq!(g.card_zone(4), Some(Zone::Battlefield));
        if cast == SIGNET {
            let sig = chars(&g, 4);
            assert!(sig.has_type(Land) && !sig.has_type(Artifact));
        }
        assert_eq!(relics(&g, &[1, 2, 3]), vec![(false, None); 3]);
    }
    let b = statics().battlefield(0, SIGNET).battlefield_n(0, RELIC, 4);
    let g = Game::new(b.battlefield(0, ICY).libraries("Forest", 2).prepare());
    assert_eq!(relics(&g, &[1, 2, 3, 4]), vec![(true, Some(q(2))); 4]);
    assert!(!chars(&g, 0).has_type(Creature));
}
