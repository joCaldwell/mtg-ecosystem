//! CR 115.1, 601.2c, 608.2c, 701.14: "choose target ..." in any sentence, and
//! the later words that name what it chose.
use mtg_witness::{record, run_cases};

const MALAMET_BATTLE_GLYPH: &str = record!("483a0caa-e912-41e9-aaa3-bcea9369ec06");
const DUEL_FOR_DOMINANCE: &str = record!("5064a55a-9692-4a67-9e82-16250b9140d1");
const JOUST: &str = record!("8584e96f-a3e7-475c-bfd1-2c9a72bee774");
const WORTHY_KNIGHT: &str = record!("37733e29-3ade-4bfd-89c9-efd13b548a53");
const CENTAUR_COURSER: &str = record!("2f5bf099-2e01-4e1c-9ebf-0ce0ac66939e");
const SCION_OF_STYGIA: &str = record!("a73e1f0a-8895-4eb2-9780-94951a8f227b");
const BLAST_OF_GENIUS: &str = record!("cfe82e0f-7ac0-4de3-b1b3-a2d519b00bbd");

#[test]
fn declared_targets_are_told_apart_by_their_words() {
    run_cases(&[
        (
            "\"it\" after a leading condition is your creature, which fights with its counter on",
            &[MALAMET_BATTLE_GLYPH],
            "any; 0H Malamet Battle Glyph; 0H Grizzly Bears; 0B Forest*3; 1B Grizzly Bears; libs Forest*4",
            "play 1 pay=2,3; cast 0; t 1,5; pay 4; settle",
            "ctr 1:+1=1; ctr 5:+1=0; zone 1=B; zone 5=G1",
        ),
        (
            "\"it\" in a trailing condition is the Knight the sentence pumps",
            &[JOUST, WORTHY_KNIGHT, CENTAUR_COURSER],
            "any; 0H Joust; 0B Worthy Knight; 0B Mountain*2; 1B Centaur Courser; libs Forest*4",
            "cast 0; t 1,4; pay 2,3; settle",
            "zone 1=G0; zone 4=G1",
        ),
        (
            "with their creature gone, yours is still pumped and nobody fights",
            &[JOUST, WORTHY_KNIGHT, CENTAUR_COURSER],
            "any; 0H Joust; 0B Worthy Knight; 0B Mountain*2; 1B Centaur Courser; 1H Unsummon; 1B Island; libs Forest*4",
            "cast 0; t 1,4; pay 2,3; pass; play 5 t=4 pay=6; settle",
            "zone 4=H1; pt 1=4/3; dmg 1=0",
        ),
        (
            "\"the chosen creature you control\" of two",
            &[DUEL_FOR_DOMINANCE, CENTAUR_COURSER],
            "any; 0H Duel for Dominance; 0B Grizzly Bears; 0B Llanowar Elves; 0B Centaur Courser; 0B Forest*2; 1B Grizzly Bears; libs Forest*4",
            "cast 0; t 1,6; pay 4,5; settle",
            "ctr 1:+1=1; ctr 6:+1=0; zone 1=B; zone 6=G1",
        ),
        (
            "a player declared as any target, after cards were drawn and discarded",
            &[BLAST_OF_GENIUS, CENTAUR_COURSER],
            "any; 0H Blast of Genius; 0H Centaur Courser; 0B Island*4; 0B Mountain*2; libs Forest*4",
            "cast 0; t p2; pay 2..=7; choice; pickc 1; settle",
            "life 2=37; hand 0=3",
        ),
        (
            "a declaration read in the rows of a die, one of two sentences",
            &[SCION_OF_STYGIA],
            "any; seed=3; 0H Scion of Stygia; 0B Island*3; 1B Grizzly Bears; libs Island*8",
            "play 0 pay=1,2,3 prio; choice; t 4; settle; chk tap 4=y; to_main 1",
            "tap 4=y",
        ),
        (
            "\"those cards\" of the search in the row \"9 or less\"",
            &[record!("acf54a85-0e9e-43fb-99d9-c223c02f13c4")],
            "any; seed=9; 0H Druid of the Emerald Grove; 0B Forest*4; libs Forest*4",
            "play 0 pay=1..=4 prio; choice; pickc 5,6; settle",
            "zone 5=H0; zone 6=H0",
        ),
    ]);
}
