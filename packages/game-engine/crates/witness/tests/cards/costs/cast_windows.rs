//! CR 506.8, 601.3: spells that may be cast only at certain times, only if something happened, or only so often each turn.
use super::*;

const FRENZY: &str = record!("8d3d5e87-8b12-4549-a46e-70a103dbcf44");
const ASSAULT: &str = record!("dc1c0e8c-d0c1-445c-968f-7dec91e5d5fc");
const STAND: &str = record!("05e61628-cdae-4664-b866-be438fb3a6ba");
const RESET: &str = record!("4faa5a70-ac0c-4a29-8bec-218a35a29fdf");
const SILENCE: &str = record!("6284ef01-d17d-4584-aecb-1b841ae638e5");
const ANGEL: &str = record!("6ee32b5e-3b29-47ff-87f8-913ec05f6b2f");

#[test]
fn a_spell_says_when_it_may_be_cast() {
    run_cases(&[
        (
            "before the combat damage step means the turn's first",
            &[FRENZY, ASSAULT],
            "any; 0H Blood Frenzy; 0H Relentless Assault; 0B Grizzly Bears; 0B Mountain*6",
            "atk 2->1; chk can_cast 0=y; to CombatDamage; chk can_cast 0=n; to Main2; cast 1; pay 3..=6; settle; atk 2->1; chk can_cast 0=n",
            "zone 2=B",
        ),
        (
            "only the player who was attacked this step may cast it",
            &[STAND],
            "any; 0B Grizzly Bears; 1H Defiant Stand; 1B Plains*2; 2H Defiant Stand; 2B Plains*2",
            "atk 0->1; pass 1; chk can_cast 1=y; pass 1; chk can_cast 4=n",
            "zone 0=B",
        ),
        (
            "an opponent's turn after their upkeep step",
            &[RESET],
            "any; 0H Reset; 0B Island*2; libs Island*4",
            "chk can_cast 0=n; to_turn 1; pass 3; chk can_cast 0=n; to Draw; pass 3; chk can_cast 0=y",
            "zone 0=H0",
        ),
        (
            "one noncreature spell each turn, cast before the rule began; and a spell that needs another",
            &[SILENCE, ANGEL],
            "any; 0H Deafening Silence*2; 0H Illusory Angel; 0B Plains*2; 0B Island*3; libs Island*4",
            "chk can_cast 2=n; cast 0; pay 3; settle; chk can_cast 1=n; chk can_cast 2=y; cast 2; pay 5..=7; settle; to_turn 1; to_turn 0; to Main; chk can_cast 1=y; chk can_cast 2=n",
            "zone 2=B",
        ),
    ]);
}
