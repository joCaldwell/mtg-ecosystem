//! CR 113.7a, 113.10a, 201.5a, 302.6, 602.1a/5d, 608.2h, 611.2c, 613.1f/7, 701.21a, 702.6a/122a, 708.2a: granted activated abilities.
use mtg_contracts::kir::{Change, StaticEffect};
use mtg_core::{ActivatedAbilityIdentity, GrantedAbilityId, testkit::*};
use mtg_witness::{check, exec, record, reject_forged, setup};

const HOLD_FOR_RANSOM: &str = record!("0c9336c0-c0ec-4fb4-af7c-a7766265e927");
const HERMETIC_STUDY: &str = record!("792d7818-ee5c-4254-b969-7b50f475c629");
const ARCHERY_TRAINING: &str = record!("acab4fa9-d9ab-4a89-a50f-0cee9d7ca0c3");
const PURESTEEL_PALADIN: &str = record!("74a62c7b-4753-4af2-b7a1-9a4ae8988801");
const KOTORI: &str = record!("0659a5b0-9807-4e4c-8af3-b6e233051ad6");
const WINGED_BOOTS: &str = record!("a178a789-1f5f-46ca-a90b-574bd236a671");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const SKYBOX_FERRY: &str = record!("09726c3d-f700-4bf4-a9e7-326fe41b0a4a");
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
const HERD_HEIRLOOM: &str = record!("78b6dd40-c182-4037-a4d3-9fd012b2c584");
const LIGHTNING_VOLLEY: &str = record!("93b6083b-f49a-4641-b76f-8ccbec22f91d");
const TURN_TO_FROG: &str = record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const EXALTED_ANGEL: &str = record!("2f6e9ab8-6951-4c5f-bcde-0e96e0fe87f2");
const WANDERING_FUMAROLE: &str = record!("741c51f1-cfbe-4c29-ac8f-ca6bcd2652f9");

/// Identify the first quoted ability granted by a static on this card.
pub(super) fn grant_of(g: &Game, grantor: u32) -> GrantedAbilityId<ObjectId, mtg_core::EffectKey> {
    let (s, c) = g
        .definition(CardId(grantor))
        .unwrap()
        .static_abilities
        .iter()
        .enumerate()
        .find_map(|(s, a)| match &a.effect {
            StaticEffect::Continuous { changes, .. } => changes
                .iter()
                .position(|c| matches!(c, Change::GrantAbility { .. }))
                .map(|c| (s as u32, c as u32)),
            _ => None,
        })
        .expect("quoted grant");
    GrantedAbilityId::Static {
        grantor: g.obj(grantor),
        static_ability: s,
        change: c,
    }
}

pub(super) fn act_grant(
    object: ObjectId,
    grant: GrantedAbilityId<ObjectId, mtg_core::EffectKey>,
) -> Action<Rules> {
    Action::ActivateAbility {
        object,
        ability: ActivatedAbilityIdentity::Granted { grant },
    }
}

fn offered_grants(g: &mut Game) -> Vec<Action<Rules>> {
    let d = g.req();
    assert_eq!(d.reason, Reason::Priority, "{d:?}");
    d.candidates
        .into_iter()
        .filter_map(|c| match c {
            Candidate::Action {
                action:
                    a @ Action::ActivateAbility {
                        ability: ActivatedAbilityIdentity::Granted { .. },
                        ..
                    },
            } => Some(a),
            _ => None,
        })
        .collect()
}

#[test]
fn aura_granted_activated_abilities_and_last_known_grantor_state() {
    // Hold for Ransom: recipient's controller pays {7} -> Aura's controller sacrifices Aura & draws.
    let mut g = setup(
        &[HOLD_FOR_RANSOM],
        "any; profile=granted-activated-witness; 0H Hold for Ransom; 0B Plains*2; 1B Grizzly Bears; 1B Forest*7; libs Forest*6",
    );
    exec(&mut g, "play 0 t=3 pay=1,2; chk attach 0=3");
    assert!(offered_grants(&mut g).is_empty());
    let (bears, grant) = (g.obj(3), grant_of(&g, 0));
    exec(&mut g, "to_main 1");
    assert_eq!(offered_grants(&mut g), vec![act_grant(bears, grant)]);
    Driver::action(&mut g, act_grant(bears, grant));
    exec(&mut g, "pay 4..=10");
    assert_eq!(g.state.rules.stack.last().unwrap().controller, PlayerId(1));
    exec(
        &mut g,
        "recover; settle_stack; chk zone 3=B; chk zone 0=G0; chk hand 0=1; chk hand 1=1; recover",
    );
    assert!(offered_grants(&mut g).is_empty());

    // Hermetic Study: ends when Disenchant destroys Aura; forged missing grantor field rejected.
    let mut g = setup(
        &[HERMETIC_STUDY, DISENCHANT],
        "any; profile=granted-activated-witness; 0H Hermetic Study; 0B Grizzly Bears; 0B Island*2; 1B Grizzly Bears; 0H Disenchant; 0B Plains*2; libs Forest*6",
    );
    let bears = g.obj(1);
    exec(&mut g, "play 0 t=1 pay=2,3");
    let grant = grant_of(&g, 0);
    assert_eq!(offered_grants(&mut g), vec![act_grant(bears, grant)]);
    Driver::action(&mut g, act_grant(bears, grant));
    exec(&mut g, "t 4; req; recover");
    reject_forged(
        &g,
        |s| {
            s["stack"][0]["kind"]
                .as_object_mut()
                .unwrap()
                .remove("grantor");
        },
        "snapshot granted activation grantor invariant",
    );
    exec(
        &mut g,
        "settle_stack; chk dmg 4=1; play 5 t=0 pay=6,7; recover",
    );
    assert!(g.granted_activated_abilities(bears).is_empty() && offered_grants(&mut g).is_empty());

    // CR 708.2a, 113.10a: a face-down creature activates its granted ability; the grantor's program resolves.
    let mut g = setup(
        &[HERMETIC_STUDY, EXALTED_ANGEL],
        "any; 0H Exalted Angel; 0B Plains*3; 0H Hermetic Study; 0B Island*2; libs Island*8",
    );
    exec(
        &mut g,
        "cast_down 0; pay 1,2,3; settle; play 4 t=0 pay=5,6; next_turn; to_main 0",
    );
    let action = act_grant(g.obj(0), grant_of(&g, 4));
    Driver::action(&mut g, action);
    exec(
        &mut g,
        "t p1; settle_stack; chk life 1=39; chk face_down 0=y",
    );

    // Archery Training: 2 arrow counters on Aura, Disenchant in response -> still deals 2 from last-known arrows.
    let mut g = setup(
        &[ARCHERY_TRAINING, DISENCHANT],
        "any; profile=granted-activated-witness; 0H Archery Training; 0B Plains; 0B Grizzly Bears; 1B Colossal Dreadmaw; 0H Disenchant; 0B Plains*2; libs Forest*6",
    );
    exec(&mut g, "play 0 t=2 pay=1");
    let (bears, grant) = (g.obj(2), grant_of(&g, 0));
    let aura = *grant.grantor().unwrap();
    for _ in 0..2 {
        exec(&mut g, "to_choice; opt y; to_main 0");
    }
    check(&g, "ctr 0:arrow=2; ctr 2:arrow=0");
    exec(&mut g, "to_main 1; atk 3->0; pass 3; req");
    Driver::action(&mut g, act_grant(bears, grant));
    exec(&mut g, "t 3; play 4 t=0 pay=5,6 prio");
    g.pass_until(|g, d| g.state.rules.stack.len() == 1 && d.reason == Reason::Priority);
    assert!(g.current(aura).is_err());
    exec(
        &mut g,
        "recover; settle_stack; chk stack=0; chk dmg 3=2; recover",
    );
}

// CR 113.7, 608.2h: "other" excludes the holder. Its power is read on resolution.
#[test]
fn other_permanents_exclude_the_ability_holder() {
    let mut g = setup(
        &[record!("93e40d56-18fd-42e1-a598-636aab79b836")],
        "any; 0B Dragon Throne of Tarkir; 0B Grizzly Bears*2; 0B Forest*6; 0H Giant Growth",
    );
    exec(&mut g, "use 0 t=1 pay=3,4,5");
    let activation = act_grant(g.obj(1), grant_of(&g, 0));
    Driver::action(&mut g, activation);
    exec(&mut g, "pay 6,7; cast 9; t 1; pay 8; recover; settle_stack");
    check(&g, "pt 1=5/5; no_kw 1=Trample; pt 2=7/7; has_kw 2=Trample");

    mtg_witness::run(
        &[record!("69b52907-8aff-4f2a-a391-7d1ab2669b5c")],
        "any; 0H End-Raze Forerunners; 0B Grizzly Bears; 0B Forest*8",
        "play 0 pay=2..=9; settle_stack",
        "pt 0=7/7; pt 1=4/4; has_kw 1=Trample",
    );
}

#[test]
fn granted_equip_crew_and_resolved_effect_grants() {
    // Puresteel Paladin (metalcraft equip {0}) + Kotori (crew 2) both resolve after grantor/count removed.
    let mut g = setup(
        &[PURESTEEL_PALADIN, WINGED_BOOTS, ORNITHOPTER, DISENCHANT],
        "any; profile=granted-activated-witness; 0B Puresteel Paladin; 0B Winged Boots; 0B Ornithopter; 0B Sol Ring; 0H Disenchant; 0B Plains*2; libs Forest*6",
    );
    let equip = act_grant(g.obj(1), grant_of(&g, 0));
    assert_eq!(offered_grants(&mut g), vec![equip.clone()]);
    Driver::action(&mut g, equip);
    exec(
        &mut g,
        "t 2; cast 4; t 3; pay 5,6; chk stack=2; recover; settle_stack; chk zone 3=G0; chk attach 1=2",
    );
    assert!(offered_grants(&mut g).is_empty());

    let mut g = setup(
        &[KOTORI, SKYBOX_FERRY],
        "any; profile=granted-activated-witness; 0B Kotori, Pilot Prodigy; 0B Skybox Ferry; 0B Grizzly Bears; 0H Murder; 0B Swamp*3; libs Forest*6",
    );
    let crew = act_grant(g.obj(1), grant_of(&g, 0));
    assert_eq!(offered_grants(&mut g), vec![crew.clone()]);
    Driver::action(&mut g, crew);
    exec(
        &mut g,
        "pickc 2; pick -; req; chk reason=Priority; chk tap 2=y; cast 3; t 0; pay 4..=6; settle_stack; chk zone 0=G0; chk has_type 1=Artifact; chk has_type 1=Creature",
    );

    // Herd Heirloom: trample + draw trigger outlives Disenchant, expires next turn; Turn to Frog removes both.
    for (spell, lands, alive) in [
        ("Disenchant", "0B Plains*2", true),
        ("Turn to Frog", "0B Island*2", false),
    ] {
        let mut g = setup(
            &[HERD_HEIRLOOM, DISENCHANT, TURN_TO_FROG],
            &format!(
                "any; profile=granted-activated-witness; 0B Herd Heirloom; 0B Yargle and Multani; 0H {spell}; {lands}; libs Forest*6"
            ),
        );
        exec(
            &mut g,
            &format!(
                "use 0 t=1; chk has_kw 1=trample; play 2 t={} pay=3,4",
                if alive { 0 } else { 1 }
            ),
        );
        check(
            &g,
            if alive {
                "zone 0=G0; has_kw 1=trample"
            } else {
                "no_kw 1=trample"
            },
        );
        exec(&mut g, "atk 1->1; blk -; to Main2; chk stack=0");
        check(&g, if alive { "hand 0=1" } else { "hand 0=0" });
        if alive {
            exec(&mut g, "to_main 1; chk no_kw 1=trample; recover");
            assert!(g.state.rules.effects.is_empty());
        }
    }

    // Lightning Volley: captured Elves get effect-granted ping; later Elf & opp Bears don't; outlives dead Elf; ends next turn.
    let mut g = setup(
        &[LIGHTNING_VOLLEY],
        "any; profile=granted-activated-witness; 0H Lightning Volley; 0B Mountain*4; 0B Llanowar Elves*2; 0H Llanowar Elves; 0B Forest; 1B Grizzly Bears; libs Forest*6",
    );
    exec(&mut g, "play 0 pay=1..=4; play 7 pay=8");
    let [first, second, later, bears] = [5, 6, 7, 9].map(|i| g.obj(i));
    let [shot, ping] = [first, second].map(|elf| {
        let [gr] = <[_; 1]>::try_from(g.granted_activated_abilities(elf)).unwrap();
        assert!(matches!(gr, GrantedAbilityId::Effect { .. }));
        act_grant(elf, gr)
    });
    assert!(
        offered_grants(&mut g) == [shot.clone(), ping.clone()]
            && g.granted_activated_abilities(later).is_empty()
            && g.granted_activated_abilities(bears).is_empty()
    );
    Driver::action(&mut g, shot);
    exec(&mut g, "t p1");
    Driver::action(&mut g, ping);
    exec(
        &mut g,
        "t 5; req; recover; settle_stack; chk zone 5=G0; chk life 1=39; to_main 1; recover",
    );
    assert!(g.granted_activated_abilities(second).is_empty());

    // CR 613.4d: Wandering Fumarole's own switch, then a second that cancels it.
    let mut g = setup(
        &[WANDERING_FUMAROLE],
        "0B Wandering Fumarole; 0B Island*2; 0B Mountain*2",
    );
    exec(&mut g, "act 0; pay 1..=4; settle; chk pt 0=1/4");
    for want in ["pt 0=4/1", "pt 0=1/4"] {
        let land = g.obj(0);
        let grant = g.granted_activated_abilities(land)[0].clone();
        Driver::action(&mut g, act_grant(land, grant));
        exec(&mut g, "settle; recover");
        check(&g, want);
    }
}
