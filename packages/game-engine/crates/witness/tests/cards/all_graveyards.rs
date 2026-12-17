//! CAP-268: one instruction moves the cards of every graveyard in one event.
//! CR 101.4, 110.2a, 303.4f-g, 400.7, 603.6a, 608.2c.
use mtg_contracts::{
    CardKind,
    kir::{Atom, Node, SetExpr, Verb},
};
use mtg_core::testkit::*;
use mtg_witness::{exec, record, run_cases};

const LIVING_DEATH: &str = record!(witness_only "9e6a3df4-67a3-452e-a6ef-f04dbadb21ef");
const OPEN_THE_VAULTS: &str = record!(witness_only "1e9c473e-bd65-4e1f-b2ab-cac58dc581c9");
const RISE_OF_THE_DARK_REALMS: &str = record!(witness_only "e5223a09-f732-4747-8914-e6546ab0ef4c");
const THRILLING_ENCORE: &str = record!(witness_only "2a114ff8-fa7d-41b8-b412-6232fbb68efc");
const SMALLPOX: &str = record!("7bd22c98-0782-447f-a5fa-4281585a3eab");
const ESSENCE_WARDEN: &str = record!("6ca2a89e-7032-4864-b4e9-66f3178f90ab");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const ENSOUL_ARTIFACT: &str = record!("02628058-c9d8-4265-afd1-3fb697ec89f7");

#[test]
fn every_graveyard_moves_in_one_event() {
    run_cases(&[
        (
            "exiled creatures swap with the sacrificed ones, each under its owner, all seen entering",
            &[LIVING_DEATH, ESSENCE_WARDEN],
            "any; 0H Living Death; 0G Grizzly Bears; 1G Grizzly Bears; 1G Essence Warden; 0B Llanowar Elves; \
             1B Llanowar Elves; 1G Forest; 0B Swamp*5",
            "play 0 pay=7..=11 check",
            "zone 1=B; ctrl 1=0; zone 2=B; ctrl 2=1; zone 3=B; ctrl 3=1; zone 4=G0; zone 5=G1; zone 6=G1; life 1=42",
        ),
        (
            "each owner picks their own Aura's host in turn order; an Aura with no host stays",
            &[OPEN_THE_VAULTS, PACIFISM, ENSOUL_ARTIFACT],
            "any; 0H Open the Vaults; 1G Pacifism; 0G Pacifism; 1G Ensoul Artifact; 1G Sol Ring; 0B Grizzly Bears; \
             1B Llanowar Elves; 0B Plains*6",
            "play 0 pay=7..=12 prio; to_choice; chk reason=0:EntryAttachment; chk zone 4=G1; pickc 6; \
             chk reason=1:EntryAttachment; recover; pickc 5; settle; recover",
            "attach 2=6; ctrl 2=0; attach 1=5; ctrl 1=1; zone 3=G1; zone 4=B; ctrl 4=1",
        ),
        (
            "another player's creature enters under your control",
            &[RISE_OF_THE_DARK_REALMS],
            "any; 0H Rise of the Dark Realms; 1G Grizzly Bears; 0G Llanowar Elves; 1G Forest; 0B Swamp*9",
            "play 0 pay=4..=12 check",
            "zone 1=B; ctrl 1=0; zone 2=B; ctrl 2=0; zone 3=G1",
        ),
        (
            "a creature that died this turn returns; a discarded or older card stays",
            &[THRILLING_ENCORE, SMALLPOX],
            "any; 0H Thrilling Encore; 0H Smallpox; 1H Grizzly Bears; 1B Grizzly Bears; 1G Grizzly Bears; \
             0H Island; 0B Swamp*8",
            "cast 1; pay 6,7; to_choice; pickc 5; to_choice; pickc 8; settle; chk zone 3=G1; \
             play 0 pay=9..=13 check",
            "zone 3=B; ctrl 3=0; zone 2=G1; zone 4=G1",
        ),
    ]);
}

/// CR 303.4f, 608.2c: a match saved while an owner picks an Aura's host in
/// the return after the exile and the sacrifice asks the same question. No
/// printed creature or artifact card asks one, so this spell exiles
/// enchantments instead.
#[test]
fn a_return_after_an_exile_saves_its_entry_choice() {
    let mut spell = mtg_witness::lower(LIVING_DEATH);
    let Some(Instruction::Kernel {
        node: Node::Seq(steps),
        ..
    }) = spell.spell.as_mut().map(|spell| &mut spell.instructions[0])
    else {
        panic!("Living Death is one sequence");
    };
    let Node::Do(Verb::Move {
        what: SetExpr::Matching { filter, .. },
        ..
    }) = &mut steps[0]
    else {
        panic!("Living Death exiles first");
    };
    filter.0 = vec![Atom::Type {
        kind: CardKind::Enchantment,
    }];
    spell.capabilities = spell.requirements();
    let mut g = mtg_witness::board_defs([spell, mtg_witness::lower(ENSOUL_ARTIFACT)])
        .hand(0, "Living Death")
        .card(
            "Ensoul Artifact",
            1,
            1,
            Zone::Graveyard { owner: PlayerId(1) },
        )
        .card(
            "Ensoul Artifact",
            0,
            0,
            Zone::Graveyard { owner: PlayerId(0) },
        )
        .battlefield_n(0, "Sol Ring", 2)
        .battlefield_n(0, "Swamp", 5)
        .libraries("Forest", 8)
        .start();
    exec(
        &mut g,
        "play 0 pay=5..=9 prio; to_choice; chk reason=0:EntryAttachment; pickc 3; \
         chk reason=1:EntryAttachment; chk zone 2=E; restore; recover; pickc 4; settle; recover; \
         chk attach 2=3; chk ctrl 2=0; chk attach 1=4; chk ctrl 1=1",
    );
}
