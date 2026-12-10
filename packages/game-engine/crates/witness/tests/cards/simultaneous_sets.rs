//! Simultaneous compound sets: target + filtered Auras, required + up-to-one targets,
//! union creature/planeswalker wipe, and target + attached Equipment. CR 608.2c, 700.1, 704.5m.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const WORD_OF_UNDOING: &str = record!("2597a1ee-fe9e-44b5-a5e3-d34332c6c123");
const RELIC_CRUSH: &str = record!("92381398-94f6-471f-874a-b5894e6f9487");
const IN_GARRUKS_WAKE: &str = record!("a6899b94-427d-4851-a474-4087e0a0918a");
const EATEN_BY_SPIDERS: &str = record!("d4c04cec-3a0d-4e86-95ed-8d367fe7220d");
const SENTINELS_EYES: &str = record!("0a7d6489-b239-4ce8-aea3-7b5d0e436f70");
const BRIAR_SHIELD: &str = record!("9d437391-d476-4976-8714-6a1d3185ab52");
const PARADISE_MANTLE: &str = record!("c1121b83-1ba2-473d-89c9-e3bbd4529072");

fn attach(g: &mut Game, pairs: &[(u32, u32)]) {
    for &(att, host) in pairs {
        let host = g.obj(host);
        let o = g.state.rules.objects.get_mut(&CardId(att)).unwrap();
        o.attached_to = Some(AttachmentHost::Object(host));
        o.attachment_timestamp = Some(1);
    }
}

/// CR 608.2c, 700.1, 704.5m: Relic Crush (1 or 2 targets), In Garruk's Wake (opponents' creatures &
/// planeswalkers), Word of Undoing (target + caster's white Auras), and Eaten by Spiders (flier + Equipment).
#[test]
fn simultaneous_sets_targets_wipes_and_attachments() {
    run_cases(&[
        (
            "Relic Crush destroys both chosen targets",
            &[RELIC_CRUSH],
            "any; 0H Relic Crush; 1B Sol Ring; 1B Glorious Anthem; 0B Forest*5; libs Plains*4",
            "cast 0; t 1,2; pay 3,4,5,6,7; settle",
            "zone 1=G1; zone 2=G1",
        ),
        (
            "In Garruk's Wake destroys only opponents' creatures and planeswalkers",
            &[IN_GARRUKS_WAKE, super::planeswalker::JACE],
            "any; 0H In Garruk's Wake; 1B Grizzly Bears; 1B Jace Beleren; 0B Grizzly Bears; 0B Jace Beleren; 1B Sol Ring; 0B Swamp*9; libs Plains*4",
            "play 0 pay=6,7,8,9,10,11,12,13,14 check",
            "zone 1=G1; zone 2=G1; zone 3=B; zone 4=B; zone 5=B",
        ),
    ]);

    // Relic Crush with optional 2nd target omitted.
    let mut g = setup(
        &[RELIC_CRUSH],
        "any; 0H Relic Crush; 1B Sol Ring; 1B Glorious Anthem; 0B Forest*5; libs Plains*4",
    );
    exec(&mut g, "cast 0");
    let d = g.req();
    let idx = d.index(&Candidate::Object { object: g.obj(1) }).unwrap();
    g.reply(
        &d,
        Answer::Pick {
            picks: vec![vec![idx], vec![]],
        },
    );
    exec(&mut g, "pay 3,4,5,6,7; settle");
    check(&g, "zone 1=G1; zone 2=B");

    // Word of Undoing: returns Bears (H1) & own white Sentinel's Eyes (H0); other Auras fall off.
    let mut g = setup(
        &[WORD_OF_UNDOING, SENTINELS_EYES, BRIAR_SHIELD],
        "any; 0H Word of Undoing; 0B Island; 1B Grizzly Bears; 0>1B Sentinel's Eyes; \
         1B Sentinel's Eyes; 0>1B Briar Shield; 1B Colossal Dreadmaw; 0>1B Sentinel's Eyes; libs Plains*4",
    );
    attach(&mut g, &[(3, 2), (4, 2), (5, 2), (7, 6)]);
    exec(&mut g, "play 0 t=2 pay=1 resolve");
    check(&g, "zone 2=H1; zone 3=H0; zone 4=G1; zone 5=G0; zone 7=B");
    g.validate_state().unwrap();

    // Eaten by Spiders: destroys Storm Crow & attached Paradise Mantle; Mantle on Bears stays.
    let mut g = setup(
        &[EATEN_BY_SPIDERS, PARADISE_MANTLE],
        "any; 0H Eaten by Spiders; 1B Storm Crow; 1B Paradise Mantle; 1B Grizzly Bears; 1B Paradise Mantle; 0B Forest*3; libs Plains*4",
    );
    attach(&mut g, &[(2, 1), (4, 3)]);
    exec(&mut g, "play 0 t=1 pay=5,6,7 resolve");
    check(&g, "zone 1=G1; zone 2=G1; zone 4=B");
    g.validate_state().unwrap();
}
