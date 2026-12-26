//! CR 115.1, 601.2c, 603.3d, 608.2d, 800.4g: targets another player or chance
//! picks, and a player chosen at random.
use mtg_witness::{record, run_cases};

const CUOMBAJJ_WITCHES: &str = record!("638eeb16-9e0e-4cc6-b97e-8ff0df81ca58");
const EVANGELIZE: &str = record!("23a60803-6b0f-48ee-aa3b-12a3c5fc62cf");
const GOBLIN_TEST_PILOT: &str = record!("4760bb87-56e9-47eb-b5ec-6fa4dd19156e");
const MAGUS_OF_THE_ABYSS: &str = record!("66958c48-3ac7-4f41-aa3e-adacaa24ea4f");
const RUHAN: &str = record!("82d109ea-3421-46eb-9bbf-f7f28b548ea6");
const SILUMGAR: &str = record!("b26c91d9-87de-45f7-a24c-bbe0cef3a35c");

#[test]
fn targets_another_player_or_chance_picks() {
    run_cases(&[
        (
            "the opponent you ask picks what you could target, and can't cancel",
            &[CUOMBAJJ_WITCHES, SILUMGAR],
            "any; 0B Cuombajj Witches; 0B Silumgar, the Drifting Death; 1B Silumgar, the Drifting Death; libs Forest*4",
            "act 0; t p1; restore; t p2; chk reason=2:Targets; chk cancel=n; chk has_offer=1; chk no_offer=2; recover; t 1; settle",
            "life 1=39; dmg 1=1",
        ),
        (
            "when the opponent you asked leaves, you ask another",
            &[CUOMBAJJ_WITCHES],
            "any; 0B Cuombajj Witches; libs Forest*4",
            "act 0; t p1; t p2; leaves; concede 2; chk reason=0:Targets; t p3; chk reason=3:Targets; t p0; settle",
            "life 1=39; life 0=39",
        ),
        (
            "an opponent picks among what they control, then you pay",
            &[EVANGELIZE],
            "any; 0H Evangelize; 0B Plains*5; 1B Grizzly Bears*2; libs Forest*4",
            "cast 0; add_cost -; t 7; chk reason=0:Mana; pay 1..=5; settle",
            "ctrl 6=1; ctrl 7=0",
        ),
        (
            "\"that player\" picks in their own upkeep",
            &[MAGUS_OF_THE_ABYSS],
            "any; step=End; 0B Magus of the Abyss; 1B Grizzly Bears*2; libs Forest*4",
            "choice; chk reason=1:Targets; t 2; restore; settle_stack",
            "zone 1=B; zone 2=G1; zone 0=B",
        ),
        (
            "a target at random is the same after loading",
            &[GOBLIN_TEST_PILOT],
            "any; seed=3; 0B Goblin Test Pilot; 1B Grizzly Bears; libs Forest*4",
            "act 0; restore; recover; settle",
            "life 1=38",
        ),
        (
            "an opponent at random is attacked",
            &[RUHAN],
            "any; seed=3; 0B Ruhan of the Fomori; libs Forest*4",
            "to DeclareAttackers; refuse -; refuse 0->1; refuse 0->3; atk 0->2; to PostcombatMain",
            "life 2=33",
        ),
    ]);
}

const BLATANT_THIEVERY: &str = record!("8bb51dd2-cc62-48ea-ae8e-52351073a8c9");
const FRENZIED_GORESPAWN: &str = record!("197809b7-1ddb-4329-8d82-7651696538a8");
const MEGA_FLARE: &str = record!("891c6ca5-d238-4ac2-8df4-c6dc9a807562");

#[test]
fn a_target_required_for_each_opponent() {
    run_cases(&[
        (
            "one for each opponent, and one who leaves takes only their own",
            &[BLATANT_THIEVERY],
            "any; 0H Blatant Thievery; 0B Island*7; 1B Sol Ring; 2B Sol Ring; 3B Sol Ring*2; libs Forest*4",
            "cast 0; restore; t 8|9|11; pay 1..=7; concede 2; settle",
            "ctrl 8=0; ctrl 10=3; ctrl 11=0",
        ),
        (
            "a copy targets the original caster's permanent for its opponent",
            &[
                BLATANT_THIEVERY,
                record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb"),
            ],
            "any; players=2; 0H Blatant Thievery; 0B Island*7; 1B Sol Ring; 1H Twincast; 1B Island*2",
            "cast 0; t 8; pay 1..=7; pass; cast 9; t s0; pay 10,11; choice; chk no_offer=10; restore; t 1; settle",
            "ctrl 1=1; ctrl 8=0",
        ),
        (
            "an opponent with nothing to pick stops the cast",
            &[BLATANT_THIEVERY],
            "any; 0H Blatant Thievery; 0B Island*7; 1B Sol Ring; 2B Sol Ring; libs Forest*4",
            "chk can_cast 0=n; concede 3",
            "can_cast 0=y",
        ),
        (
            "and removes the trigger",
            &[FRENZIED_GORESPAWN],
            "any; 0H Frenzied Gorespawn; 0B Mountain*4; 0B Swamp; 1B Grizzly Bears; 2B Grizzly Bears; libs Forest*4",
            "play 0 pay=1..=5 prio; settle",
            "zone 0=B; stack=0",
        ),
        (
            "\"the chosen creatures\" of a declaration for each opponent",
            &[MEGA_FLARE],
            "any; 0H Mega Flare; 0B Mountain*8; 0B Grizzly Bears; 1B Grizzly Bears*2; 2B Grizzly Bears; libs Forest*4",
            "cast 0; add_cost -; t 10|-|-; pay 1..=3; settle",
            "zone 10=G1; zone 11=B; zone 12=B",
        ),
    ]);
}
