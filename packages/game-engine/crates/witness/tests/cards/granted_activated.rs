//! CR 113.7a, 113.10a, 201.5a, 302.6, 602.1a/5d, 608.2h, 611.2c, 613.1f/7, 701.21a, 702.6a: granted activated abilities.
use mtg_contracts::kir::{Change, StaticEffect};
use mtg_core::{ActivatedAbilityIdentity, GrantedAbilityId, testkit::*};
use mtg_witness::{check, exec, record, run_cases, setup};

const HOLD_FOR_RANSOM: &str = record!("0c9336c0-c0ec-4fb4-af7c-a7766265e927");
const HERMETIC_STUDY: &str = record!("792d7818-ee5c-4254-b969-7b50f475c629");
const ARCHERY_TRAINING: &str = record!("acab4fa9-d9ab-4a89-a50f-0cee9d7ca0c3");
const PURESTEEL_PALADIN: &str = record!("74a62c7b-4753-4af2-b7a1-9a4ae8988801");
const WINGED_BOOTS: &str = record!("a178a789-1f5f-46ca-a90b-574bd236a671");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
const HERD_HEIRLOOM: &str = record!("78b6dd40-c182-4037-a4d3-9fd012b2c584");
const LIGHTNING_VOLLEY: &str = record!("93b6083b-f49a-4641-b76f-8ccbec22f91d");
const TURN_TO_FROG: &str = record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const WANDERING_FUMAROLE: &str = record!("741c51f1-cfbe-4c29-ac8f-ca6bcd2652f9");

const DARK_IMPOSTOR: &str = record!(witness_only "96e25887-e556-423a-8a69-0cd148216f6a");
const STEWARD_OF_THE_HARVEST: &str = record!(witness_only "1bb7a942-c4b9-47a2-9782-3ec3efcdaff5");
const TIDAL_VISIONARY: &str = record!("8fc72080-8d4d-427d-ae30-065bc8ee9a28");
const HAZELS_BREWMASTER: &str = record!("e8180024-1979-4677-9a0d-e08d4b7c825a");
const TORCH_COURIER: &str = record!("34e2d6eb-aad4-4776-872e-cebab3938aa0");
const VAMPIRE_HOUNDS: &str = record!("0184d74b-e9aa-4b5a-8db0-b15cecbc17fb");

/// Identify the first quoted ability granted by a static on this card.
pub(super) fn grant_of(
    g: &Game,
    grantor: u32,
) -> GrantedAbilityId<ObjectId, mtg_core::GrantEffect> {
    let (s, c) = g
        .definition(CardId(grantor))
        .unwrap()
        .static_abilities
        .iter()
        .enumerate()
        .find_map(|(s, a)| match &a.effect {
            StaticEffect::Continuous(kir::Lasting { changes, .. }) => changes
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
        inner: None,
    }
}

pub(super) fn act_grant(
    object: ObjectId,
    grant: GrantedAbilityId<ObjectId, mtg_core::GrantEffect>,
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
fn granted_activated_abilities_aura_static_and_resolved_effects() {
    // Hold for Ransom: recipient's controller activates -> Aura's controller sacrifices Aura & draws.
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
    exec(
        &mut g,
        "pay 4..=10; recover; settle_stack; chk zone 3=B; chk zone 0=G0; chk hand 0=1; chk hand 1=1; recover",
    );
    assert!(offered_grants(&mut g).is_empty());

    // Archery Training: Disenchant in response still deals damage equal to last-known arrow counters.
    let mut g = setup(
        &[ARCHERY_TRAINING, DISENCHANT],
        "any; profile=granted-activated-witness; 0H Archery Training; 0B Plains; 0B Grizzly Bears; 1B Colossal Dreadmaw; 0H Disenchant; 0B Plains*2; libs Forest*6",
    );
    exec(&mut g, "play 0 t=2 pay=1");
    let (bears, grant) = (g.obj(2), grant_of(&g, 0));
    for _ in 0..2 {
        exec(&mut g, "to_choice; opt y; to_main 0");
    }
    exec(&mut g, "to_main 1; atk 3->0; pass 3; req");
    Driver::action(&mut g, act_grant(bears, grant));
    exec(
        &mut g,
        "t 3; play 4 t=0 pay=5,6 prio; recover; settle_stack; chk dmg 3=2",
    );

    // Hermetic Study grant ends when Disenchant removes Aura.
    let mut g = setup(
        &[HERMETIC_STUDY, DISENCHANT],
        "any; profile=granted-activated-witness; 0H Hermetic Study; 0B Grizzly Bears; 0B Island*2; 1B Grizzly Bears; 0H Disenchant; 0B Plains*2; libs Forest*6",
    );
    let bears = g.obj(1);
    exec(&mut g, "play 0 t=1 pay=2,3");
    assert_eq!(
        offered_grants(&mut g),
        vec![act_grant(bears, grant_of(&g, 0))]
    );
    exec(&mut g, "play 5 t=0 pay=6,7; recover");
    assert!(g.granted_activated_abilities(bears).is_empty());

    // Puresteel Paladin metalcraft equip {0} resolves even after metalcraft drops.
    let mut g = setup(
        &[PURESTEEL_PALADIN, WINGED_BOOTS, ORNITHOPTER, DISENCHANT],
        "any; profile=granted-activated-witness; 0B Puresteel Paladin; 0B Winged Boots; 0B Ornithopter; 0B Sol Ring; 0H Disenchant; 0B Plains*2; libs Forest*6",
    );
    let equip = act_grant(g.obj(1), grant_of(&g, 0));
    Driver::action(&mut g, equip);
    exec(
        &mut g,
        "t 2; cast 4; t 3; pay 5,6; recover; settle_stack; chk zone 3=G0; chk attach 1=2",
    );
    assert!(offered_grants(&mut g).is_empty());

    // Herd Heirloom: granted trigger outlives Disenchant, lost to Turn to Frog.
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
                "use 0 t=1; chk has_kw 1=trample; play 2 t={} pay=3,4; chk {}; atk 1->1; blk -; to Main2",
                if alive { 0 } else { 1 },
                if alive {
                    "has_kw 1=trample"
                } else {
                    "no_kw 1=trample"
                }
            ),
        );
        check(&g, if alive { "hand 0=1" } else { "hand 0=0" });
    }

    // Lightning Volley locks effect-granted ping to current creatures; expires next turn.
    let mut g = setup(
        &[LIGHTNING_VOLLEY],
        "any; profile=granted-activated-witness; 0H Lightning Volley; 0B Mountain*4; 0B Llanowar Elves*2; 0H Llanowar Elves; 0B Forest; libs Forest*6",
    );
    exec(&mut g, "play 0 pay=1..=4; play 7 pay=8");
    let [first, second, later] = [5, 6, 7].map(|i| g.obj(i));
    assert!(
        g.granted_activated_abilities(later).is_empty()
            && g.granted_activated_abilities(second).len() == 1
    );
    let shot = act_grant(first, g.granted_activated_abilities(first)[0]);
    Driver::action(&mut g, shot);
    exec(
        &mut g,
        "t p1; recover; settle_stack; chk life 1=39; to_main 1; recover",
    );
    assert!(g.granted_activated_abilities(second).is_empty());

    // Wandering Fumarole P/T switch activates and toggles.
    let mut g = setup(
        &[WANDERING_FUMAROLE],
        "0B Wandering Fumarole; 0B Island*2; 0B Mountain*2",
    );
    exec(&mut g, "act 0; pay 1..=4; settle; chk pt 0=1/4");
    for want in ["pt 0=4/1", "pt 0=1/4"] {
        let land = g.obj(0);
        let grant = g.granted_activated_abilities(land)[0];
        Driver::action(&mut g, act_grant(land, grant));
        exec(&mut g, "settle; recover");
        check(&g, want);
    }
}

#[test]
fn abilities_of_public_objects() {
    const INITIATES: &str = record!(witness_only "0bf359ef-669f-41dc-8ab5-ba8e58b2f398");
    const KRAJ: &str = record!(witness_only "93cfa771-067f-44ed-9e29-6caf698ee9aa");
    const MERCENARIES: &str = record!(witness_only "1d8c8c71-d569-450d-adc1-1a1b9aea0123");
    const ELVES: &str = record!("68954295-54e3-4303-a6bc-fc4547a4e3a3");
    const OOZE: &str = record!(witness_only "2fdeb920-2e48-4308-9517-743eec219c04");
    run_cases(&[
        (
            "CR 607.5: a different copy cannot read a borrowed pair’s exiles",
            &[
                KRAJ,
                record!("1916f120-4418-404a-aed5-b95ebf60d3a3"),
                record!(witness_only "4993e373-4b76-4582-a789-6a3123e7ca89"),
                record!(witness_only "a88f3881-4f43-4473-965f-f5c24ae5752f"),
            ],
            "any; 0B Experiment Kraj; 0B Dimir Doppelganger; 0G Bane Alley Broker; 0G Bomat Courier; 0H Island; 0B Island*2; 0B Swamp; 0B Mountain; 0H Forest; libs Island*8",
            "use 1 t=2 pay=5..=7; use 0 t=1; to_main 0; act_grant 0; choice; pickc 4; settle; chk zone 4=E; act 1.g0; t 3; pay 5..=7; settle; act_grant 0; pay 8; recover; settle",
            "zone 0=G0; zone 9=G0; zone 4=E",
        ),
        (
            "borrowed modes are independent",
            &[
                OOZE,
                record!(witness_only "045bf1fd-f375-47a0-9983-7e2ebfed7854"),
            ],
            "any; 0B Necrotic Ooze; 0G Kargan Intimidator; 1G Kargan Intimidator; 0B Island*2; libs Island*8",
            "act_grant 0; mode 0; pay 3; settle; recover; act_grant 0.1; mode 0; pay 4; settle",
            "pt 0=6/5",
        ),
        (
            "count each borrowed mana ability separately",
            &[KRAJ, OOZE, INITIATES],
            "any; 0B Experiment Kraj; 0B Necrotic Ooze*2; 1G Initiates of the Ebon Hand; 0B Island*4; libs Island*8",
            "use 0 t=1; to_main 0; use 0 t=2; mana 0; pick 0; pay 4; req; mana 0; pick 0; pay 5; req; recover; mana 0; pick 1; pay 6; req; mana 0; pick 1; pay 7; req; to End; settle",
            "zone 0=B",
        ),
        (
            "a lender can leave during nested payment",
            &[
                KRAJ,
                OOZE,
                INITIATES,
                record!("4d18bcba-a346-445e-a182-6cc30b7e066d"),
            ],
            "any; 0B Experiment Kraj; 0B Necrotic Ooze; 1G Initiates of the Ebon Hand; 0B Ashnod's Altar; libs Island*8",
            "use 0 t=1; mana 0; mana 3; pickc 1; req; recover; finish; req; recover",
            "zone 1=G0; mana 0=B:1,C:1",
        ),
        (
            "CR 707.9a: borrow a copy exception with its own X",
            &[
                KRAJ,
                record!(witness_only "52fdfe4b-10a7-421d-80ea-f6c39013062b"),
            ],
            "any; 0B Experiment Kraj; 0B Grizzly Bears; 0H Gigantoplasm; 0B Island*7; 0H Unsummon; 0B Island; libs Forest*8",
            "cast 2; pay 3..=6; choice; pickc 1; settle; use 0 t=2; act_grant 0; x 3; pay 7..=9; cast 10; t 2; pay 11; pass 4; recover; settle",
            "pt 0=3/3",
        ),
        (
            "CR 113.7a, 607.5: a return activation keeps its own links when the source changes copies",
            &[
                record!("1916f120-4418-404a-aed5-b95ebf60d3a3"),
                record!(witness_only "4993e373-4b76-4582-a789-6a3123e7ca89"),
                record!(witness_only "cb9d557a-fc06-428c-8be6-7d28add33028"),
            ],
            "any; 0B Dimir Doppelganger; 0G Bane Alley Broker; 0G Fiend Hunter; 0H Island; 0B Island*3; 0B Swamp*2; 0H Unsummon; 0B Island; libs Forest*10",
            "use 0 t=1 pay=4,5,7; act 0; choice; pickc 3; settle; chk zone 3=E; to_main 0; act 0.1; pay 4,7; req; act 0.g0; t 2; pay 5,6,8; pass 4; recover; cast 9; t 0; pay 10; settle",
            "zone 0=H0; zone 3=H0",
        ),
        (
            "CR 602.5c: all eight uses through three borrowing creatures remain available",
            &[
                KRAJ,
                record!(witness_only "7c9c3060-ca9d-4868-84c6-2a95b0fa8885"),
                record!("0452be2a-e97a-4269-a9e3-b616265ecb2e"),
            ],
            "any; 0B Mirror Gallery; 0B Experiment Kraj*4; 0B Vivi Ornitier; libs Forest*8",
            &format!(
                "use 4 t=5; use 1 t=1; use 2 t=2; use 3 t=3; {}recover",
                "mana 4; pick 0; cols U,U,U,U; req; ".repeat(8)
            ),
            "mana 0=U:32; can_mana 4=n",
        ),
        (
            "CR 607.5: borrowed activations share exiles but grant no static permission to look",
            &[
                record!(witness_only "4993e373-4b76-4582-a789-6a3123e7ca89"),
                OOZE,
            ],
            "any; 0B Necrotic Ooze; 1G Bane Alley Broker*2; 0H Island; 0B Island; 0B Swamp; libs Forest*12",
            "act_grant 0; choice; pickc 3; settle; to_main 0; recover; chk seen 0,E=0; act_grant 0.3; pay 4,5; settle; chk zone 3=E; to_main 0; act_grant 0.1; pay 4,5; recover; settle",
            "zone 3=H0",
        ),
        (
            "CR 606.3: a borrowed loyalty activation uses the permanent’s turn allowance",
            &[
                record!(witness_only "813c19f5-3580-488d-9eee-c7a563def532"),
                MERCENARIES,
            ],
            "any; 0B Robaran Mercenaries; 0B Gideon Blackblade; libs Forest*12",
            "act_grant 0; t -; settle; recover",
            "ctr 0:loyalty=1; can_act_grant 0=n",
        ),
        (
            "CR 607.5a: the borrowed tap ability has no chosen color",
            &[
                record!(witness_only "3b4b6af2-f929-4082-a5ae-61a4e074bf14"),
                OOZE,
            ],
            "any; 0B Necrotic Ooze; 1G Silhana Starfletcher; libs Forest*12",
            "mana 0; req; recover",
            "tap 0=y",
        ),
        (
            "CR 607.5a: produce restricted mana even without a chosen type",
            &[
                record!(witness_only "ae3517db-bb96-4c29-91dc-5bd68683dced"),
                record!("89ca686a-7c72-4d8f-9290-e89635624a83"),
            ],
            "any; 0B Manascape Refractor; 1B Cavern of Souls; libs Forest*12",
            "mana 0; pick 1; cols U; req; recover",
            "tap 0=y",
        ),
        (
            "CR 613.8b: Kraj applies first in the loop, then the Mercenaries copy its borrowed mana ability",
            &[KRAJ, MERCENARIES, ELVES],
            "any; 0B Experiment Kraj; 0B Robaran Mercenaries; 0B Llanowar Elves; libs Forest*8",
            "use 0 t=2; act_grant 1; t 1; settle; to_turn 1; to_main 0; restore; mana 1; req",
            "mana 0=G:1; tap 1=y",
        ),
        (
            "CR 613.8b: the older Mercenaries wait for the two Krajs in a loop",
            &[MERCENARIES, KRAJ, ELVES],
            "any; 0B Robaran Mercenaries; 0B Experiment Kraj; 1B Experiment Kraj; 0B Llanowar Elves; libs Forest*12",
            "use 1 t=1; settle; to_main 0; use 1 t=2; settle; to_main 0; use 1 t=3; settle; mana 0; req",
            "mana 0=G:1",
        ),
        (
            "CR 113.7a: a borrowed quote can be activated and survives recovery",
            &[KRAJ, HERMETIC_STUDY],
            "any; 0B Experiment Kraj; 0B Grizzly Bears; 0H Hermetic Study; 0B Island*2; libs Forest*8",
            "use 0 t=1; settle; play 2 t=1 pay=3,4; to_main 0; act_grant 0; t p1; recover; settle",
            "life 1=39; tap 0=y",
        ),
        (
            "CR 707.2: the mana receipt keeps the copied Elves' ability through recovery",
            &[KRAJ, ELVES, record!("42226b87-0746-4ebf-9fd0-108d508462af")],
            "any; 0B Experiment Kraj; 0B Llanowar Elves; 0H Clone; 0H Grizzly Bears; 0B Island*4; libs Forest*8",
            "play 2 pay=4..=7 prio; choice; pickc 1; settle; use 0 t=2; settle; to_main 0; cast 3; mana 0; req; restore; pay 4; settle",
            "zone 3=B; tap 0=y",
        ),
        (
            "CR 602.5c, 702.177a: a copied Engineer lends Kraj a separate exhaust ability",
            &[
                KRAJ,
                record!(witness_only "2f920bf2-6a49-47c2-be3c-9787c377673b"),
                record!("42226b87-0746-4ebf-9fd0-108d508462af"),
            ],
            "any; 0B Experiment Kraj; 0B Skystreak Engineer; 0H Clone; 0B Island*10; libs Forest*12",
            "play 2 pay=3..=6 prio; choice; pickc 1; settle; use 0 t=1; settle; to_main 0; use 0 t=2; settle; act_grant 0; pay 3..=7; settle; recover; chk limited 0=used,ready; act_grant 0; pay 8..=12; settle",
            "limited 0=used,used; can_act_grant 0=n",
        ),
        (
            "CR 602.5c: two Oozes lend separate uses to Kraj and on to the Mercenaries",
            &[
                OOZE,
                KRAJ,
                MERCENARIES,
                record!("0452be2a-e97a-4269-a9e3-b616265ecb2e"),
            ],
            "any; 0B Necrotic Ooze*2; 0B Experiment Kraj; 0B Robaran Mercenaries; 1G Vivi Ornitier; libs Forest*12",
            "use 2 t=0; settle; to_main 0; use 2 t=1; settle; mana 2; pick 0; cols U,U,U,U; req; recover; mana 2; pick 0; cols R,R,R,R; req; chk can_mana 2=n; mana 3; pick 0; cols U,U,U; req; recover; mana 3; pick 0; cols R,R,R; req",
            "mana 0=U:7,R:7; can_mana 3=n",
        ),
        (
            "CR 113.10: the graveyard card lends its ability, the borrower gains the bonus",
            &[OOZE, VAMPIRE_HOUNDS],
            "any; 0B Necrotic Ooze; 1G Vampire Hounds; 0H Grizzly Bears; libs Island*6",
            "act_grant 0; pickc 2; recover; settle",
            "zone 2=G0; pt 0=6/5",
        ),
        (
            "dark impostor activates an exiled creature's ability as its own until the card leaves with its owner (CR 607.2a, 113.10, 800.4a)",
            &[DARK_IMPOSTOR, VAMPIRE_HOUNDS],
            "any; 0B Dark Impostor; 1B Vampire Hounds; 0H Grizzly Bears; 0B Swamp*6; libs Island*6",
            "chk can_act_grant 0=n; use 0 t=1 pay=3..=8; settle; chk pt 0=3/3; chk can_act_grant 0=y; act_grant 0; pickc 2; recover; settle; chk zone 2=G0; chk pt 0=5/5; concede 1; settle",
            "zone 1=gone; can_act_grant 0=n; pt 0=5/5",
        ),
        (
            "a borrowed ability keeps naming dark impostor once it left; its own ability names no other source (CR 113.7a, 608.2h)",
            &[DARK_IMPOSTOR, VAMPIRE_HOUNDS],
            "any; 0B Dark Impostor; 1B Vampire Hounds; 0H Grizzly Bears; 0H Murder; 0B Swamp*9; libs Island*6",
            "use 0 t=1 pay=4..=9 prio; chk ability 1=Dark Impostor/-; settle; act_grant 0; pickc 2; chk ability 1=Vampire Hounds/Dark Impostor; play 3 t=0 pay=10..=12 prio; pass 4; req; chk zone 0=G0; chk stack=1; recover",
            "ability 1=Vampire Hounds/Dark Impostor",
        ),
        (
            "steward of the harvest gives your creatures an exiled land's mana ability (CR 305.6, 302.6)",
            &[STEWARD_OF_THE_HARVEST],
            "any; 0H Steward of the Harvest; 0B Grizzly Bears; 1B Grizzly Bears; 0G Forest; 0B Forest*4; libs Island*6",
            "chk mana_abils 1=-; cast 0; pay 4..=7; choice; t 3; settle; chk zone 3=E; chk mana_abils 2=-; chk can_mana 0=n; mana 1; req",
            "mana 0=G:1; tap 1=y",
        ),
    ]);
}

/// CR 113.7a, 113.10, 608.2h: a borrowed ability and the effect it made name
/// the source that had the ability, a card or a token, once it is gone.
#[test]
fn a_departed_borrower_names_its_ability_and_effect() {
    let mut g = setup(
        &[DARK_IMPOSTOR, TIDAL_VISIONARY],
        "any; 0B Dark Impostor; 1B Tidal Visionary; 1B Grizzly Bears; 0H Murder; 0B Swamp*9; libs Island*6",
    );
    exec(
        &mut g,
        "use 0 t=1 pay=4..=9; act_grant 0; t 2; choice; col U; settle; chk col 2=U; \
         play 3 t=0 pay=10..=12; chk zone 0=G0; recover",
    );
    let card = |card: u32| g.state.rules.cards[&CardId(card)].oracle_id.clone();
    let origin = g.observe_seat(1).view.effects.remove(0).origin;
    assert_eq!(origin.oracle_id, card(1));
    assert_eq!(origin.source_oracle_id, Some(card(0)));

    let mut g = setup(
        &[HAZELS_BREWMASTER, TORCH_COURIER],
        "any; 0B Hazel's Brewmaster; 0G Torch Courier; 0B Grizzly Bears; libs Island*6",
    );
    exec(
        &mut g,
        "atk 0->1; choice; t 1; settle_stack; act_grant T0; t 2; req; chk tok 0:Food Token=0; chk stack=1; recover",
    );
    let ability = g.observe_seat(1).view.stack.pop().unwrap().ability.unwrap();
    assert_eq!(ability.source_name.as_deref(), Some("Food Token"));
}
