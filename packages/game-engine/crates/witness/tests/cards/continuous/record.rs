//! CR 113.10, 205.1b, 514.2, 611.2a/c, 613.1d–f, 613.4b, 701.47: continuous records, forged ability-loss, indefinite Amass, partial P/T, locked sets.
use super::*;
use mtg_witness::{check, exec, record as r7, setup};

const TURN_TO_FROG: &str = r7!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const SARUMANS_TRICKERY: &str = r7!("1b415806-a3e3-4d87-b4c1-ccd11a8ee589");
const LAZOTEP_REAVER: &str = r7!("85643f9b-49ea-434b-9f27-c1431064345e");
const SINGING_TREE: &str = r7!("23f9bee4-ac7e-4828-82c0-576fee0d29b7");
const AMBUSH_VIPER: &str = r7!("8957f7c2-040c-4048-9f21-efa7c97682b7");

fn settle_choosing(g: &mut Game) {
    for _ in 0..60 {
        let r = g.req();
        let ans = match &r.reason {
            Reason::Priority
                if g.state.rules.stack.is_empty() && g.state.rules.pending_triggers.is_empty() =>
            {
                return g.checked_recoverable();
            }
            Reason::Priority => default_answer(&r),
            Reason::ResolveObjectChoice => r.pick_object(r.objects_offered()[0]),
            x => panic!("settle {x:?}"),
        };
        g.reply(&r, ans);
    }
    panic!("stack did not settle");
}

#[test]
fn resolved_continuous_records_ability_loss_amass_partial_pt_and_locked_sets() {
    // CR 611.2e, 603.6a: the Bear is already a black Zombie when
    // Wayward Servant checks the return, even from another graveyard.
    let mut g = setup(
        &[
            r7!("4e769107-0f32-4181-9e57-ffebc2228d3a"),
            r7!("2916f041-f080-450f-ae79-dc09076d971a"),
        ],
        "0H Rise from the Grave; 1G Grizzly Bears; 0B Wayward Servant; 0B Swamp*5; libs Forest*6",
    );
    exec(
        &mut g,
        "play 0 t=1 pay=3..=7 prio; pass 4; req; chk ctrl 1=0; chk stack=1; recover; settle",
    );
    check(
        &g,
        "subtypes 1=Bear,Zombie; life 0=41; life 1=39; life 2=39; life 3=39",
    );
    assert_eq!(
        g.characteristics(g.obj(1)).unwrap().colors,
        [Color::B, Color::G]
    );

    // Turn to Frog: blue 1/1 Frog, loses abilities, forged except_own_grants rejected, cleanup restores Vampire 2/3 Flying.
    let mut g = setup(
        &[TURN_TO_FROG],
        "0H Turn to Frog; 1B Vampire Nighthawk; 0B Island*2; libs Forest*6",
    );
    let hawk = g.obj(1);
    exec(&mut g, "play 0 t=1 pay=2..=3 check; chk pt 1=1/1");
    let frog = g.characteristics(hawk).unwrap();
    assert!(
        frog.colors == [Color::U] && frog.subtypes == ["Frog"] && keywords(&g, hawk).is_empty()
    );
    let mut forged = g.fork();
    let ResolvedEffectKind::Continuous { changes, .. } = &mut forged.state.rules.effects[0].kind
    else {
        panic!("cont")
    };
    let [ResolvedChange::RemoveAllAbilities { except_own_grants }] = changes.as_mut_slice() else {
        panic!("rem")
    };
    *except_own_grants = true;
    assert!(forged.validate_state().is_err());
    exec(
        &mut g,
        "next_turn; recover; chk pt 1=2/3; chk has_kw 1=Flying",
    );
    let back = g.characteristics(hawk).unwrap();
    assert!(
        back.colors == [Color::B]
            && back.has_subtype("Vampire")
            && !back.has_subtype("Frog")
            && g.state.rules.effects.is_empty()
    );

    // Saruman's Trickery + Lazotep Reaver: Army becomes Orc indefinitely past cleanup (1 effect persists).
    let mut g = setup(
        &[SARUMANS_TRICKERY, LAZOTEP_REAVER],
        "0H Lazotep Reaver; 0H Saruman's Trickery; 0H Grizzly Bears; 0B Swamp*2; 0B Forest*2; 0B Island*2; 0B Swamp; libs Forest*6",
    );
    exec(&mut g, "cast 0; pay 3..=4");
    settle_choosing(&mut g);
    let army = g
        .state
        .rules
        .objects
        .values()
        .find(|o| g.state.rules.tokens.contains_key(&o.id.card))
        .unwrap()
        .id;
    let z = g.characteristics(army).unwrap();
    assert!(z.has_subtype("Army") && !z.has_subtype("Orc"));
    exec(&mut g, "cast 2; pay 5..=6; req; cast 1; t s0; pay 7..=9");
    settle_choosing(&mut g);
    let orc = g.characteristics(army).unwrap();
    assert!(orc.has_subtype("Zombie") && orc.has_subtype("Orc") && orc.power == Some(2.into()));
    exec(&mut g, "next_turn; recover");
    let orc = g.characteristics(army).unwrap();
    assert!(
        orc.has_subtype("Zombie")
            && orc.has_subtype("Army")
            && orc.has_subtype("Orc")
            && g.state.rules.effects.len() == 1
    );

    // Singing Tree: sets only base power to 0 (toughness stays 2); cleanup restores 2/2.
    let mut g = setup(
        &[SINGING_TREE],
        "0B Singing Tree; 0B Grizzly Bears; libs Forest*6",
    );
    exec(
        &mut g,
        "atk 1->1; act 0; t 1; settle; chk pt 1=0/2; blk -; next_turn; recover; chk pt 1=2/2",
    );

    // Vedalken Humiliator locks opponents' creatures at resolution; Ambush Viper flashed in afterward keeps 2/1 Deathtouch.
    let mut g = setup(
        &[VEDALKEN_HUMILIATOR, AMBUSH_VIPER],
        "0B Vedalken Humiliator; 0B Sol Ring*3; 1B Vampire Nighthawk; 1H Ambush Viper; 1B Forest*2; libs Forest*6",
    );
    exec(&mut g, "atk 0->1");
    g.pass_until(|g, d| {
        d.reason == Reason::Priority && g.state.rules.stack.is_empty() && d.player == PlayerId(1)
    });
    check(&g, "pt 4=1/1");
    assert!(keywords(&g, g.obj(4)).is_empty());
    exec(
        &mut g,
        "play 5 pay=6..=7; recover; chk zone 5=B; chk pt 5=2/1; chk has_kw 5=Deathtouch; chk pt 4=1/1",
    );
}
