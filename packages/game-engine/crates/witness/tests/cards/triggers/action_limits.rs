//! "Do this only once each turn": Nykthos Paragon and Ondu Spiritdancer.
//! CR 603.2h.
use super::*;

const NYKTHOS_PARAGON: &str = record!("367ac7e2-5056-48f3-a296-87d6cb1f7b54");
const ONDU_SPIRITDANCER: &str = record!("d2ae893f-52af-4645-8712-d62fb78f901e");

/// CR 603.2h: a declined action spends nothing; once taken, the ability
/// doesn't trigger again that turn, and next turn it does. Ondu's copy
/// entering doesn't trigger it again: the action was taken as it began.
#[test]
fn action_limited_to_once_each_turn() {
    run(
        &[NYKTHOS_PARAGON],
        "0B Nykthos Paragon; 0B Pristine Talisman*3",
        "mana 1; to_choice; opt n; settle; chk ctr 0:+1=0; \
         mana 2; to_choice; opt y; settle; chk ctr 0:+1=1; restore; mana 3; req; chk stack=0; \
         to_main 0; mana 1; to_choice; opt y; settle",
        "ctr 0:+1=2",
    );
    run(
        &[ONDU_SPIRITDANCER],
        "0B Ondu Spiritdancer; 0H Rhystic Study*2; 0B Island*6",
        "play 1 pay=3,4,5 prio; to_choice; opt y; req; chk stack=0; restore; play 2 pay=6,7,8",
        "tok 0:Rhystic Study=1; zone 2=B",
    );
}

/// CR 113.7a, 602.2, 605.3b, 608.2, 707.10.
#[test]
fn how_often_this_ability_was_activated_or_has_resolved() {
    mtg_witness::run_cases(&[
        (
            "A copy resolving counts, and so does the ability whose source has left",
            &[
                record!(witness_only "3ceca713-38de-4428-a4f1-2146f6e98393"), // Rumor Gatherer
                record!("cf751552-156f-4f81-ac94-9814dce099f9"),              // Strionic Resonator
            ],
            "any; 0B Rumor Gatherer; 0B Strionic Resonator; 0H Llanowar Elves; 0H Lightning Bolt; 0B Forest; 0B Island*2; 0B Mountain; libs Island*6",
            "cast 2; pay 4; to_pending; act 1; t s0; pay 5,6; pass 8; choice; chk reason=0:LibraryPartitionBottom; pickc -; cast 3; t 0; pay 7; pass 4; req; chk zone 0=G0; restore; settle",
            "hand 0=1",
        ),
        (
            "Each source counts its own, so their order is asked",
            &[record!(witness_only "3ceca713-38de-4428-a4f1-2146f6e98393")], // Rumor Gatherer
            "any; 0B Rumor Gatherer*2; 0H Llanowar Elves; 0B Forest; libs Island*6",
            "cast 2; pay 3; choice",
            "reason=0:OrderTriggers",
        ),
        (
            // Four resolved, and three were activated.
            "A copy of an ability was not activated",
            &[
                record!(witness_only "705a1985-ed39-4a4b-812e-a677170b596e"), // Dragon Whelp
                record!(witness_only "0bf299da-1854-4153-baea-3cee2eb01ee8"), // Lithoform Engine
            ],
            "any; 0B Dragon Whelp; 0B Lithoform Engine; 0B Mountain*7",
            "use 0 pay=2; use 0 pay=3; use 0 pay=4 prio; act 1.0; t s0; pay 5,6; settle; chk pt 0=6/3; next_turn; chk zone 0=B; to_main 0; use 0 pay=2; use 0 pay=3; use 0 pay=4; use 0 pay=5; restore; next_turn",
            "zone 0=G0",
        ),
        (
            "A mana ability counts its activations",
            &[record!(witness_only "3ee18e5f-3d12-489e-b337-29208caaed7a")], // Farrelite Priest
            "any; 0B Farrelite Priest; 0B Plains*4",
            "mana 0; chk can_mana 0=n; chk can_mana 1=y; pay 1; mana 0; pay 2; mana 0; pay 3; req; restore; mana 0; pay 4; next_turn",
            "zone 0=G0",
        ),
    ]);
}
