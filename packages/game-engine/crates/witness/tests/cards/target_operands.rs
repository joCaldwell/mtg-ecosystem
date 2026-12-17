//! Target and selection operands: controller-qualified targets, self-bounce incarnation (CR 400.7),
//! commander return replacement (CR 903.9b), and announced-X distinct targets (CR 115.3).
//! CR 109.5, 115.1d, 115.3, 400.7, 601.2b-c, 603.3d, 608.2b, 903.9b.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

mod descriptions;
mod graveyard;
mod resolution_selections;
mod target_groups;

const BLOSSOMING_DEFENSE: &str = record!("5a851367-1c4a-4cc9-a9c3-3d2775986b4c");
const EXCLUSION_MAGE: &str = record!("fd28fe55-36cd-4242-8dd4-edb58fbb9895");
const BLINKING_SPIRIT: &str = record!("a26f6958-9bc8-46f8-8ca7-7f55098e1291");
const SELENIA: &str = record!("3db1ac09-e35a-4f50-97c4-f65dbc28daef");
const BY_FORCE: &str = record!("7ce950fb-e065-45d3-aeff-f8c475460754");
const BURGEONING: &str = record!("88cf4c1a-5863-45fc-b76d-7ad33b175b2b");
const ARCANE_DENIAL: &str = record!("ab1cc360-b9de-48d9-9983-4dfe4a7d2a37");
const DENIAL_BOARD: &str = "0H Burgeoning; 1H Arcane Denial; 0B Forest; 1B Island*2; libs Island*6";
const DENIAL_CAST: &str = "cast 0; pay 2; pass; cast 1; t s0; pay 3..=4; settle";

#[test]
fn controller_qualified_self_commander_and_x_targets() {
    // Blossoming Defense offers only own creature; grants +2/+2 and hexproof.
    let mut g = setup(
        &[BLOSSOMING_DEFENSE],
        "empty; 0H Blossoming Defense; 0B Forest; 0B Grizzly Bears; 1B Grizzly Bears; 1H Unsummon; 1B Island",
    );
    exec(&mut g, "pass; cast 4; t 2; pay 5; pass 3; cast 0");
    let d = g.req();
    assert_eq!(d.objects_offered(), [g.obj(2)]);
    exec(&mut g, "t 2; pay 1; pass 4; req");
    let target = &g.observe_seat(1).view.stack[0].targets[0];
    assert_eq!(
        (&target.current, target.legal),
        (&Some(target.announced.clone()), Some(false))
    );
    exec(&mut g, "settle");
    check(&g, "pt 2=4/4; has_kw 2=hexproof; no_kw 3=hexproof");

    // Exclusion Mage ETB offers only opponent's creature (not own Bears, not self).
    let mut g = setup(
        &[EXCLUSION_MAGE],
        "empty; 0H Exclusion Mage; 0B Island*3; 0B Grizzly Bears; 1B Grizzly Bears",
    );
    exec(&mut g, "play 0 pay=1,2,3 prio; choice");
    assert_eq!(g.req().objects_offered(), [g.obj(5)]);
    exec(&mut g, "t 5; settle");
    check(&g, "zone 5=H1; zone 4=B");

    // Blinking Spirit: two {0} activations (no mana step); first bounces it, second is a no-op.
    let mut g = setup(&[BLINKING_SPIRIT], "0B Blinking Spirit; libs Plains*2");
    exec(&mut g, "act 0");
    assert_eq!(g.req().reason, Reason::Priority);
    exec(&mut g, "act 0");
    assert_eq!(g.req().reason, Reason::Priority);
    check(&g, "stack=2");
    exec(&mut g, "restore");
    while g.state.rules.stack.len() == 2 {
        Driver::pass(&mut g);
    }
    check(&g, "zone 0=H0; stack=1");
    exec(&mut g, "restore; settle");
    check(&g, "zone 0=H0");

    // Selenia commander self-bounce offers CommandZone vs Hand (CR 903.9b).
    for (flag, expected_zone) in [("cmd", "C0"), ("dest", "H0")] {
        let mut g = setup(&[SELENIA], "empty; 0B! Selenia, Dark Angel");
        exec(&mut g, "act 0; choice");
        assert!(matches!(
            &g.req().reason,
            Reason::CommanderReturn { destination, .. } if *destination == Zone::Hand { owner: PlayerId(0) }
        ));
        exec(&mut g, &format!("recover; flag {flag}; settle"));
        check(&g, &format!("life 0=38; zone 0={expected_zone}"));
    }

    // By Force: X bounded by legal artifact count (2), rejects duplicate targets, destroys both.
    let mut g = setup(
        &[BY_FORCE],
        "empty; 0H By Force; 0B Mountain*3; 1B Sol Ring; 0B Sol Ring",
    );
    exec(&mut g, "cast 0");
    let x = g.expect_decision(0, Reason::AnnounceX);
    assert!(matches!(&x.shape, Shape::Number { max: Some(m), .. } if *m == 2.into()));
    exec(&mut g, "x 2; recover");
    let d = g.req();
    let i0 = d.index(&Candidate::Object { object: g.obj(4) }).unwrap();
    assert!(
        g.respond(
            d.player,
            d.id,
            Answer::Pick {
                picks: vec![vec![i0, i0]]
            }
        )
        .is_err()
    );
    exec(&mut g, "t 4,5; pay 1,2,3; settle");
    check(&g, "zone 4=G1; zone 5=G0");
}

/// CR 115.3, 601.2c, 602.2b, 603.3d, 608.2b–c, 700.2c–d, 701.6a.
#[test]
fn independent_target_domains() {
    let heritage = record!("09955b4b-6052-4c27-8b63-9548482b3c5c");
    let reclaim = "0H Heritage Reclamation*2; 0G Forest; 0B Forest*4; libs Forest*3";
    mtg_witness::run_cases(&[
        (
            "a target's mana value must equal the announced X",
            &[record!("b1f2b26c-91b2-4f3c-9f48-6429ec3fde48")],
            "empty; 0H Repeal; 0B Island*3; 1B Grizzly Bears; 1B Sol Ring; libs Island*2",
            "cast 0; x 2; recover; chk offer_objs=4; t 4; pay 1..=3; settle",
            "zone 4=H1; zone 5=B",
        ),
        (
            "declining the only target still draws",
            &[heritage],
            reclaim,
            "cast 0; t -; pay 3,4; settle",
            "hand 0=2; zone 2=G0",
        ),
        (
            "only the first spell to exile the chosen card resolves and draws",
            &[heritage],
            reclaim,
            "cast 0; t 2; pay 3,4; cast 1; t 2; pay 5,6; settle",
            "hand 0=1; zone 2=E",
        ),
        (
            "omit the graveyard occurrence",
            &[record!("836d074a-8888-42a0-8dce-11ffce00d2f5")],
            "0H Cruel Revival; 1B Grizzly Bears; 0B Swamp*5",
            "cast 0; t 1|-; pay 2..=6; settle",
            "zone 1=G1",
        ),
        (
            "a vanished enchantment leaves the graveyard mode legal",
            &[
                record!("c7a98058-b40d-4d74-9b97-6f04adf3c684"),
                record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a"),
            ],
            "any; 0H Dawn to Dusk; 0G Glorious Anthem; 1B Glorious Anthem; 0H Disenchant; 0B Plains*6",
            "cast 0; mode 0,1; t 1,2; pay 4..=7; play 3 t=2 pay=8,9",
            "zone 1=H0; zone 2=G1",
        ),
        (
            "counter the spell and ability before bouncing and drawing",
            &[
                record!("56148ae7-a9df-4771-8d53-d9ffb815c884"),
                record!("6bc8fd7e-7616-484a-ac23-04d37c93733b"),
            ],
            "any; 0H Sublime Epiphany; 0H Lightning Bolt; 1B Grizzly Bears; 0B Island*6; 0B Mountain; 0H Piranha Marsh",
            "land 10; t p1; cast 1; t p1; pay 9; cast 0; mode 0,1,2,4; t s1,s0,2,p1; pay 3..=8; restore; settle",
            "life 1=40; zone 1=G0; zone 2=H1; hand 1=2",
        ),
        (
            "missing stack target leaves the bounce legal",
            &[
                record!("7052fbd6-94df-41a9-a382-641701086804"),
                record!("cc187110-1148-4090-bbb8-e205694a39f5"),
            ],
            "any; 0H Silumgar's Command; 0H Sol Ring; 1B Forest; 0H Counterspell; 0B Swamp; 0B Island*7",
            "cast 1; pay 5; cast 0; t s0,2; pay 4,6..=9; cast 3; t s0; pay 10,11; settle",
            "zone 1=G0; zone 2=H1",
        ),
        (
            "only discard and damage have legal targets",
            &[record!("45f1e957-09f0-4d46-8e32-238f26060a87")],
            "0H Kolaghan's Command; 0B Mountain*2; 0B Swamp; 1H Forest",
            "cast 0; chk reason=0:Targets; t p1,p2; pay 1..=3; restore; pass 4; settle",
            "zone 4=G1; life 2=38",
        ),
        (
            "return a creature card and deal damage to a player",
            &[record!("45f1e957-09f0-4d46-8e32-238f26060a87")],
            "0H Kolaghan's Command; 0G Grizzly Bears; 0B Mountain*2; 0B Swamp",
            "cast 0; mode 0,3; t 1,p2; pay 2..=4; restore; settle",
            "zone 1=H0; life 2=38",
        ),
        (
            "any target and target player may name the same player",
            &[record!("fa3e28b1-131c-4223-81e0-18dfbab22c26")],
            "0H Prismari Command; 0B Island*2; 0B Mountain",
            "cast 0; mode 0,2; t p2,p2; pay 1..=3; settle",
            "life 2=38; tok 2=1",
        ),
        (
            "each repeat chooses its own player beside a graveyard card",
            &[record!("fb430640-81b6-4720-84d6-b8ec3af6a2c3")],
            "0H Wretched Confluence; 0G Grizzly Bears; 0B Swamp*5",
            "cast 0; mode 0,0,2; t p1,p2,1; pay 2..=6; settle",
            "life 1=39; hand 1=1; life 2=39; hand 2=1; zone 1=H0",
        ),
        (
            "the trigger and its retargeted copy both omit the creature",
            &[
                record!("45866598-4ee4-46b6-ade2-ffcdbe98e58f"),
                record!("cf751552-156f-4f81-ac94-9814dce099f9"),
            ],
            "any; 0H Necron Deathmark; 0B Swamp*7; 0B Strionic Resonator; libs Island*5",
            "cast 0; pay 1..=5; choice; t -|p1; req; restore; act 8; t s0; pay 6,7; choice; pickp 2; req; restore; settle",
            "zone 0=B; gy 1=3; gy 2=3",
        ),
        (
            "activate with an opponent and a controlled artifact",
            &[record!("514179c0-a50b-4565-8e71-9dad256edd85")],
            "0B Zedruu the Greathearted; 0B Sol Ring; 0B Island; 0B Mountain; 0B Plains",
            "act 0; t p1,1; pay 2..=4; restore; settle",
            "ctrl 1=1",
        ),
        (
            "a divided share to an illegal target is not dealt",
            &[
                record!("07b222d7-24f2-4994-9004-ff6672ebe161"),
                record!("6bc8fd7e-7616-484a-ac23-04d37c93733b"),
            ],
            "any; 0H Electrolyze; 0H Lightning Bolt; 1B Grizzly Bears; 0B Island; 0B Mountain*3; libs Island*3",
            "cast 0; t 2,p2; pay 3..=5; cast 1; t 2; pay 6; settle",
            "zone 2=G1; life 2=39; hand 0=1",
        ),
        (
            "a spell divides among target creatures",
            &[record!("66107cfd-4bdb-4266-a650-940743555ea4")],
            "0H Forked Lightning; 1B Grizzly Bears*3; 0B Mountain*4",
            "cast 0; t 1,2,3; div =; pay 4..=7; settle",
            "zone 1=G1; dmg 2=1; dmg 3=1",
        ),
        (
            "the trigger divides among two of its three targets",
            &[record!("0ce47c8b-1e1f-463f-94f0-35ca00be89e6")],
            "0H Inferno Titan; 1B Grizzly Bears; 0B Mountain*6",
            "cast 0; pay 2..=7; choice; t 1,p2; div 1,1,p2; settle",
            "zone 1=G1; life 2=39",
        ),
        (
            "zero targets distribute nothing; the trigger distributes counters among its targets",
            &[
                record!("ae7643ea-ef1c-43a3-9605-4e8585239ea3"),
                record!("3765e8bb-e70d-4503-b8dc-1e684e434c18"),
            ],
            "0H Storm the Seedcore; 0H Verdurous Gearhulk; 0B Grizzly Bears*3; 0B Forest*9",
            "cast 0; t -; pay 5..=8; settle; cast 1; pay 9..=13; choice; t 2,3,4; div =; settle",
            "kw 2=vigilance,trample; ctr 2:+1=2; ctr 3:+1=1; ctr 4:+1=1",
        ),
    ]);
}

// CR 608.2h, 603.7c, 107.1c: a countered spell's controller, a delayed
// destroy of the captured target, and each player's own "up to N" draw.
#[test]
fn departed_targets_and_chosen_counts() {
    mtg_witness::run_cases(&[
        (
            "the countered enchantment's controller gets the Bird",
            &[
                record!("8ddfc283-c9b4-41a5-af88-cf0068e986cc"),
                record!("88cf4c1a-5863-45fc-b76d-7ad33b175b2b"),
            ],
            "0H Burgeoning; 1H Swan Song; 0B Forest; 1B Island",
            "cast 0; pay 2; pass; cast 1; t s0; pay 3; settle",
            "zone 0=G0; zone 1=G1; tok 0=1; tok 1=0",
        ),
        (
            "the captured creature is destroyed at the next end step",
            &[record!("710a51e1-a305-49b5-a429-0ff1a10244fa")],
            "0B Mogg Cannon; 0B Grizzly Bears",
            "use 0 t=1; settle; chk pt 1=3/2; recover; to End; settle",
            "zone 1=G0",
        ),
        (
            "each other player draws the count they chose",
            &[record!("8ccb3bca-73da-450d-a9d0-61d3e2bd05a5")],
            "0H Indentured Djinn; 0B Island*3; libs Island*6",
            "cast 0; pay 1..=3; choice; recover; chk offer_submit=yes; num 3; num 0; choice; chk choosing 0=3,3,0,1y,2n; chk choosing 3=3,3,0,1y,2n; num 1; settle",
            "hand 1=3; hand 2=0; hand 3=1",
        ),
        (
            "the countered spell's controller and the caster draw at the next upkeep",
            &[BURGEONING, ARCANE_DENIAL],
            DENIAL_BOARD,
            &format!("{DENIAL_CAST}; to_choice; recover; num 2; settle"),
            "zone 0=G0; hand 0=2; hand 1=1",
        ),
    ]);
    // CR 603.7d, 603.10a: each departed source's trigger is ordered under
    // its own printed block, never a bare "Card".
    let order = |records: &[&str], board: &str, script: &str| -> Vec<String> {
        let mut g = setup(records, board);
        exec(&mut g, script);
        let d = g.next_test_decision();
        let ctx = crate::checked_decision_labels(&g, &d).decision_context;
        let candidates = ctx.unwrap().candidates;
        candidates.into_iter().map(|l| l.text).collect()
    };
    let denial = format!("{DENIAL_CAST}; to End; choice; chk reason=1:OrderTriggers");
    assert_eq!(
        order(&[BURGEONING, ARCANE_DENIAL], DENIAL_BOARD, &denial),
        [
            "Its controller may draw up to two cards at the beginning of the next turn's upkeep.",
            "You draw a card at the beginning of the next turn's upkeep.",
        ]
    );
    let verdict = order(
        &[
            record!("0230de18-8d15-4cfa-9d42-7ccddd9f9570"),
            record!("b544f690-e4bf-4a5b-984d-9256518fd574"),
            record!("0cee5539-d10b-4de2-aee8-e02f0e24ac26"),
        ],
        "any; empty; 0H Supreme Verdict; 0B Filigree Familiar; 0B Ministrant of Obligation; 0B Plains*3; 0B Island; libs Island*6",
        "cast 0; pay 3..=6; choice; chk reason=0:OrderTriggers",
    );
    assert!(verdict.len() == 2 && verdict[0] != verdict[1] && !verdict.contains(&"Card".into()));
}
