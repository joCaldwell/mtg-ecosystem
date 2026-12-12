//! Token copies with exceptions and referenced originals. CR 707.2, 707.9a-b, 707.9d, 608.2h.
use super::*;

const IRENICUS: &str = record!("a3faf698-1dac-45ef-9c43-c8cead489ffc");
const URZA: &str = record!("6a448862-e8d8-4a08-8e3d-5460afa29b4d");
const JUGGERNAUT: &str = record!("4893a301-29a8-4a0e-845c-8ddb5cb8db25");
const NECRODUALITY: &str = record!("d36acdfe-2b1b-4c19-8b81-0b3127e480fe");
const GRAVECRAWLER: &str = record!("09ff28b1-b6c9-48e6-b12e-2f0e644f709f");

/// CR 707.9a-b: Irenicus's copy has flying and isn't legendary, so it stays
/// beside its legendary original and restores from its recipe. CR 707.9b,
/// 707.9d: Urza's copy is a 1/1 Soldier artifact creature (then +2/+2), of
/// a noncreature artifact or of a creature whose defining ability is not
/// copied. CR 608.2h: Necroduality copies the Zombie that entered.
#[test]
fn token_copy_exceptions_and_referenced_originals() {
    run(
        &[IRENICUS, KRENKO_MOB_BOSS],
        "0B Krenko, Mob Boss; 0H Irenicus's Vile Duplication; 0B Island*4",
        "play 1 t=0 pay=2,3,4,5; settle; restore",
        "tok 0:Krenko, Mob Boss=1; zone 0=B; kw T0=flying; kw 0=-",
    );
    run(
        &[URZA],
        "0B Urza, Prince of Kroog; 0B Sol Ring; 0B Island*6",
        "use 0 t=1 pay=2,3,4,5,6,7; settle; restore",
        "tok 0:Sol Ring=1; subtypes T0=Soldier; has_type T0=Artifact; pt T0=3/3; no_pt 1=y",
    );
    run(
        &[URZA, JUGGERNAUT],
        "0B Urza, Prince of Kroog; 0B Darksteel Juggernaut; 0B Island*6",
        "use 0 t=1 pay=2,3,4,5,6,7; settle",
        "tok 0:Darksteel Juggernaut=1; subtypes T0=Juggernaut,Soldier; pt T0=3/3; pt 1=4/4",
    );
    run(
        &[NECRODUALITY, GRAVECRAWLER],
        "0B Necroduality; 0H Gravecrawler; 0B Swamp",
        "play 1 pay=2; settle; restore",
        "tok 0:Gravecrawler=1; zone 1=B; subtypes T0=Zombie",
    );
}
