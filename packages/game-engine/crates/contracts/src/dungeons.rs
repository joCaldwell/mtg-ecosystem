//! CR 309, 701.49. The dungeon cards brought from outside the game.
//! Rooms, arrows and text from the Oracle Cards snapshot pinned in inputs.lock.json.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::kir::*;
use crate::{
    CardKind, Chooser, Color, EvaluationStage, FunctioningZone, Instruction, KeywordAbility,
    PredefinedToken, PrintedAbilities, SpellProgram, SpellTiming, TargetSpec, TokenRecipe,
    TriggerCondition, TriggeredAbility,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DungeonName {
    LostMineOfPhandelver,
    DungeonOfTheMadMage,
    TombOfAnnihilation,
    Undercity,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Dungeon {
    pub name: DungeonName,
    pub room: u8,
}

pub struct Room {
    pub name: &'static str,
    pub text: &'static str,
    pub exits: &'static [u8],
    pub ability: TriggeredAbility,
}

impl Dungeon {
    pub fn current(self) -> Option<&'static Room> {
        self.name.rooms().get(usize::from(self.room))
    }
}

impl DungeonName {
    /// CR 309.2a, 701.49d. Undercity forbids ordinary entry.
    pub const OPEN: &'static [Self] = &[
        Self::LostMineOfPhandelver,
        Self::DungeonOfTheMadMage,
        Self::TombOfAnnihilation,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::LostMineOfPhandelver => "Lost Mine of Phandelver",
            Self::DungeonOfTheMadMage => "Dungeon of the Mad Mage",
            Self::TombOfAnnihilation => "Tomb of Annihilation",
            Self::Undercity => "Undercity",
        }
    }

    pub fn rooms(self) -> &'static [Room] {
        match self {
            Self::LostMineOfPhandelver => &MINE,
            Self::DungeonOfTheMadMage => &MAGE,
            Self::TombOfAnnihilation => &TOMB,
            Self::Undercity => &UNDERCITY,
        }
    }
}

fn you() -> PlayerExpr {
    PlayerExpr::you(Context::Triggered)
}

fn room(
    name: &'static str,
    text: &'static str,
    exits: &'static [u8],
    target: Option<TargetKind>,
    nodes: Vec<Node>,
) -> Room {
    let targets = target.map(|kind| TargetSpec {
        slot: 0,
        selection_id: "line:0:0".into(),
        mode: None,
        chooser: Chooser::Controller,
        stage: EvaluationStage::Announcement,
        things: vec![kind],
        number: Default::default(),
        distinct_from: vec![],
        together: None,
    });
    let program = SpellProgram::instructions(SpellTiming::Instant)
        .with_targets(targets)
        .with_instructions(nodes.into_iter().map(|node| Instruction::Kernel {
            node,
            source_block: 0,
        }));
    Room {
        name,
        text,
        exits,
        ability: TriggeredAbility {
            chapter: None,
            modal: None,
            functioning_zone: FunctioningZone::Command,
            condition: TriggerCondition::Event {
                pattern: EventPattern::KeywordAction {
                    subject: ActionSubject::Player(you()),
                    action: KeywordAction::Venture,
                },
                intervening_if: None,
                match_if: None,
                once_each_turn: false,
                action_once_each_turn: false,
                turn: None,
            },
            program,
        },
    }
}

fn creature() -> Option<TargetKind> {
    Some(TargetKind::permanent(Pred::creatures()))
}
fn scry(n: i64) -> Node {
    Node::Do(Verb::PartitionLibraryTop {
        player: you(),
        amount: Amount::fixed(n),
        destination: LibraryPartitionDestination::Bottom,
    })
}
fn draw(n: i64) -> Node {
    Node::Do(Verb::Draw {
        player: you(),
        amount: Amount::fixed(n),
    })
}
fn gain() -> Node {
    Node::Do(Verb::GainLife {
        player: you(),
        amount: Amount::fixed(1),
    })
}
fn lose(player: PlayerExpr, n: i64) -> Node {
    Node::Do(Verb::LoseLife {
        player,
        amount: Amount::fixed(n),
    })
}
fn counters(n: i64) -> Node {
    Node::Do(Verb::put_counters(
        SetExpr::target(0),
        CounterKind::PlusOnePlusOne,
        Amount::fixed(n),
    ))
}
fn tokens(recipe: TokenRecipe, n: i64) -> Node {
    Node::Do(Verb::CreateTokens {
        controller: you(),
        parts: vec![TokenPart {
            count: Amount::fixed(n),
            token: TokenSpec::Recipe(recipe),
        }],
        tapped: false,
        attacking: None,
        counters: vec![],
        attached: None,
    })
}
fn treasure() -> Node {
    tokens(PredefinedToken::Treasure.recipe().clone(), 1)
}
fn skeleton(power: i64, keywords: Vec<KeywordAbility>) -> TokenRecipe {
    let mut token = TokenRecipe::creature(
        vec![Color::B],
        vec!["Skeleton".into()],
        power.into(),
        1.into(),
    );
    token.abilities = PrintedAbilities::of_keywords(keywords);
    token
}
fn until_next(what: SetExpr, change: Change) -> Node {
    Node::Do(Verb::Continuous(Lasting {
        hold: Fixed {
            what,
            until: Until::ControllerNextTurn,
        },
        changes: vec![change],
    }))
}
fn shown(var: u32) -> SetExpr {
    SetExpr::past(Past::Shown { var })
}
fn shuffle() -> Node {
    Node::Do(Verb::Shuffle {
        player: you(),
        except: None,
    })
}

fn inspect_one(
    source: InspectSource,
    visibility: InspectVisibility,
    filter: Pred,
    body: Vec<Node>,
) -> Node {
    Node::Inspect {
        var: 0,
        viewer: you(),
        source,
        visibility,
        body: Box::new(Node::Choose {
            var: 1,
            chooser: ChoiceBy::Decision {
                player: you(),
                secret: false,
            },
            domain: ChoiceDomain::Objects {
                set: SetExpr::shown(0, filter),
                minimum: Amount::fixed(1),
                maximum: Amount::fixed(1),
                together: None,
            },
            keep: None,
            body: Box::new(Node::Seq(body)),
        }),
    }
}

fn entrance() -> Node {
    inspect_one(
        InspectSource::Search {
            of: you(),
            zones: vec![SearchZone::Library],
        },
        InspectVisibility::Private,
        Pred(vec![
            Atom::Type {
                kind: CardKind::Land,
            },
            Atom::Supertype {
                supertype: Supertype::Basic,
            },
        ]),
        vec![Node::Inspect {
            var: 3,
            viewer: you(),
            source: InspectSource::Objects { set: shown(1) },
            visibility: InspectVisibility::Public,
            body: Box::new(Node::Do(Verb::Move {
                what: shown(1),
                to: Destination::OwnerHand,
            })),
        }],
    )
}

fn throne() -> Node {
    let mut to = Destination::battlefield(you());
    if let Destination::Battlefield { counters, .. } = &mut to {
        counters.push(EntryCounter {
            counter: CounterKind::PlusOnePlusOne,
            amount: Amount::fixed(3),
            only: None,
        });
    }
    let entrant = SetExpr::Past {
        of: Past::Step { id: 0 },
        reached: Some(ZoneExpr::Battlefield),
        filter: Pred::default(),
    };
    inspect_one(
        InspectSource::LibraryTop {
            player: you(),
            count: Amount::fixed(10),
            until: None,
        },
        InspectVisibility::Public,
        Pred::creatures(),
        vec![
            Node::Do(Verb::Move { what: shown(1), to }).keep(0),
            until_next(
                entrant,
                Change::AddKeywords {
                    keywords: vec![KeywordAbility::Hexproof.into()],
                },
            ),
        ],
    )
}
static MINE: LazyLock<Vec<Room>> = LazyLock::new(|| {
    vec![
        room("Cave Entrance", "Scry 1.", &[1, 2], None, vec![scry(1)]),
        room(
            "Goblin Lair",
            "Create a 1/1 red Goblin creature token.",
            &[3, 4],
            None,
            vec![tokens(
                TokenRecipe::creature(vec![Color::R], vec!["Goblin".into()], 1.into(), 1.into()),
                1,
            )],
        ),
        room(
            "Mine Tunnels",
            "Create a Treasure token.",
            &[4, 5],
            None,
            vec![treasure()],
        ),
        room(
            "Storeroom",
            "Put a +1/+1 counter on target creature.",
            &[6],
            creature(),
            vec![counters(1)],
        ),
        room(
            "Dark Pool",
            "Each opponent loses 1 life and you gain 1 life.",
            &[6],
            None,
            vec![lose(PlayerExpr::opponents_of(you()), 1), gain()],
        ),
        room(
            "Fungi Cavern",
            "Target creature gets -4/-0 until your next turn.",
            &[6],
            creature(),
            vec![until_next(
                SetExpr::target(0),
                Change::PowerToughness {
                    power: Amount::fixed(-4),
                    toughness: Amount::fixed(0),
                },
            )],
        ),
        room(
            "Temple of Dumathoin",
            "Draw a card.",
            &[],
            None,
            vec![draw(1)],
        ),
    ]
});
static UNDERCITY: LazyLock<Vec<Room>> = LazyLock::new(|| {
    vec![
        room(
            "Secret Entrance",
            "Search your library for a basic land card, reveal it, put it into your hand, then shuffle.",
            &[1, 2],
            None,
            vec![entrance(), shuffle()],
        ),
        room(
            "Forge",
            "Put two +1/+1 counters on target creature.",
            &[3, 4],
            creature(),
            vec![counters(2)],
        ),
        room("Lost Well", "Scry 2.", &[4, 5], None, vec![scry(2)]),
        room(
            "Trap!",
            "Target player loses 5 life.",
            &[6],
            Some(TargetKind::player(PlayerExpr::EachPlayer)),
            vec![lose(PlayerExpr::target(0), 5)],
        ),
        room(
            "Arena",
            "Goad target creature.",
            &[6, 7],
            creature(),
            vec![Node::Do(Verb::give_mark(
                SetExpr::target(0),
                MarkName::Goaded,
            ))],
        ),
        room(
            "Stash",
            "Create a Treasure token.",
            &[7],
            None,
            vec![treasure()],
        ),
        room("Archives", "Draw a card.", &[8], None, vec![draw(1)]),
        room(
            "Catacombs",
            "Create a 4/1 black Skeleton creature token with menace.",
            &[8],
            None,
            vec![tokens(skeleton(4, vec![KeywordAbility::Menace]), 1)],
        ),
        room(
            "Throne of the Dead Three",
            "Reveal the top ten cards of your library. Put a creature card from among them onto the battlefield with three +1/+1 counters on it. It gains hexproof until your next turn. Then shuffle.",
            &[],
            None,
            vec![throne(), shuffle()],
        ),
    ]
});

// CR 118.12a, 101.4. Each player may pay. Only the nonpayers lose life.
fn unless(act: Act, filter: Pred) -> Vec<Node> {
    let pay = Pay::may(
        PlayerExpr::EachPlayer,
        CostTerm::Things(Things::new(act, filter, 1)),
    );
    let others = pay.payers(0, 0, false);
    vec![
        Node::Pay(pay).keep(0),
        Node::If {
            condition: Cond::Compare {
                left: Amount::CountPlayers {
                    players: others.clone(),
                },
                cmp: Cmp::AtLeast,
                right: Amount::fixed(1),
            },
            then: Box::new(lose(others, 2)),
            otherwise: None,
        },
    ]
}

const OFFERINGS: [CardKind; 3] = [CardKind::Creature, CardKind::Artifact, CardKind::Land];
fn offerings() -> Atom {
    Atom::AnyType {
        kinds: OFFERINGS.to_vec(),
    }
}

// CR 608.2f, 609.3. Choose distinct permanents filling as many of the
// three roles as possible, then sacrifice them simultaneously.
fn oubliette() -> Vec<Node> {
    let of = OFFERINGS
        .map(|kind| Pred(vec![Atom::Type { kind }]))
        .to_vec();
    vec![
        Node::Do(Verb::Discard {
            player: you(),
            amount: Some(Amount::fixed(1)),
            up_to: false,
            random: false,
            what: None,
        }),
        Node::Choose {
            var: 0,
            chooser: ChoiceBy::Decision {
                player: you(),
                secret: false,
            },
            keep: None,
            domain: ChoiceDomain::Objects {
                set: SetExpr::battlefield(Pred(vec![
                    offerings(),
                    Atom::ControlledBy { player: you() },
                ])),
                minimum: Amount::fixed(3),
                maximum: Amount::fixed(3),
                together: Some(crate::Together::Each { of }),
            },
            body: Box::new(Node::Do(Verb::Sacrifice {
                player: you(),
                count: None,
                up_to: false,
                what: SetExpr::Pool {
                    pool: Ref::BoundVar { id: 0 },
                },
            })),
        },
    ]
}
fn atropal() -> Node {
    let mut token = TokenRecipe::creature(
        vec![Color::B],
        vec!["God".into(), "Horror".into()],
        4.into(),
        4.into(),
    );
    token.name = Some("The Atropal".into());
    token.legendary = true;
    token.abilities = PrintedAbilities::of_keywords([KeywordAbility::Deathtouch]);
    tokens(token, 1)
}

// CR 608.2g. Both permissions are used during resolution. Only the
// Lair gives an alternative cost, and its reveal names actual draws.
fn runestone() -> Vec<Node> {
    let cards = SetExpr::Past {
        of: Past::Step { id: 0 },
        reached: Some(ZoneExpr::Exile),
        filter: Pred::default(),
    };
    vec![
        Node::Do(Verb::ExileLibraryTop {
            player: you(),
            amount: Amount::fixed(2),
            until: None,
            linked: false,
        })
        .keep(0),
        Node::Do(Verb::Play {
            permit: Permit::new(cards, you(), PlayAction::Play),
        }),
    ]
}
fn lair() -> Vec<Node> {
    let cards = SetExpr::Past {
        of: Past::Step { id: 0 },
        reached: Some(ZoneExpr::Hand { of: you() }),
        filter: Pred::default(),
    };
    vec![
        draw(3).keep(0),
        Node::Inspect {
            var: 1,
            viewer: you(),
            source: InspectSource::Objects { set: cards },
            visibility: InspectVisibility::Public,
            body: Box::new(Node::Do(Verb::Play {
                permit: Permit::cast_one(shown(1), you(), PlayPrice::free()),
            })),
        },
    ]
}
static TOMB: LazyLock<Vec<Room>> = LazyLock::new(|| {
    vec![
        room(
            "Trapped Entry",
            "Each player loses 1 life.",
            &[1, 3],
            None,
            vec![lose(PlayerExpr::EachPlayer, 1)],
        ),
        room(
            "Veils of Fear",
            "Each player loses 2 life unless they discard a card.",
            &[2],
            None,
            unless(Act::Discard, Pred::default()),
        ),
        room(
            "Sandfall Cell",
            "Each player loses 2 life unless they sacrifice a creature, artifact, or land of their choice.",
            &[4],
            None,
            unless(Act::Sacrifice, Pred(vec![offerings()])),
        ),
        room(
            "Oubliette",
            "Discard a card and sacrifice a creature, an artifact, and a land.",
            &[4],
            None,
            oubliette(),
        ),
        room(
            "Cradle of the Death God",
            "Create The Atropal, a legendary 4/4 black God Horror creature token with deathtouch.",
            &[],
            None,
            vec![atropal()],
        ),
    ]
});
static MAGE: LazyLock<Vec<Room>> = LazyLock::new(|| {
    vec![
        room(
            "Yawning Portal",
            "You gain 1 life.",
            &[1],
            None,
            vec![gain()],
        ),
        room("Dungeon Level", "Scry 1.", &[2, 3], None, vec![scry(1)]),
        room(
            "Goblin Bazaar",
            "Create a Treasure token.",
            &[4],
            None,
            vec![treasure()],
        ),
        room(
            "Twisted Caverns",
            "Target creature can't attack until your next turn.",
            &[4],
            creature(),
            vec![Node::Do(Verb::SetCombatRules {
                affects: CombatScope::Target {
                    target: SetExpr::target(0),
                },
                rules: vec![CombatRule::cant(CombatAct::Attack)],
                until: Until::ControllerNextTurn,
            })],
        ),
        room("Lost Level", "Scry 2.", &[5, 6], None, vec![scry(2)]),
        room(
            "Runestone Caverns",
            "Exile the top two cards of your library. You may play them.",
            &[7],
            None,
            runestone(),
        ),
        room(
            "Muiral's Graveyard",
            "Create two 1/1 black Skeleton creature tokens.",
            &[7],
            None,
            vec![tokens(skeleton(1, vec![]), 2)],
        ),
        room("Deep Mines", "Scry 3.", &[8], None, vec![scry(3)]),
        room(
            "Mad Wizard's Lair",
            "Draw three cards and reveal them. You may cast one of them without paying its mana cost.",
            &[],
            None,
            lair(),
        ),
    ]
});
