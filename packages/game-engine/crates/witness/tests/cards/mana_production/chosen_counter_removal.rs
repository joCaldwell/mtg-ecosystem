//! CR 106.12a, 118.3, 601.2b/h, 602.2b, 605.3, 734.1: chosen counter removal cost in mana abilities.
use super::*;
use mtg_witness::run_cases;

const FOUNTAIN: &str = record!("0799df10-b489-4f79-bf98-7a0c500b46a1");
const WHITE_KNIGHT: &str = record!("ddb021df-ae4a-4ac1-8353-d0b375761714");
const RASPUTIN: &str = record!("c16fd2b9-9147-43bc-aa08-6d1bddf1d3e8");
const REEF: &str = record!("130a8cf5-1354-4d17-91c8-c073642eb3db");

#[test]
fn chosen_counter_removal_mana_abilities() {
    run_cases(&[
        (
            "rasputin removes dream counters for colorless mana and stops at zero",
            &[RASPUTIN],
            "any; profile=mana-production; 0H Rasputin, the Oneiromancer; 0B Plains; 0B Island; 0B Mountain; 0L Plains*12; 1L Island*12; 2L Swamp*12; 3L Mountain*12",
            "play 0 pay=1..=3 prio; pass 4; req; chk stack=1; settle_stack; to_main 0; mana 0; req; chk reason=CounterRemovalCost; num 3; req; chk reason=OrderCosts; pick 0; req; chk reason=Priority; chk tap 0=y; chk ctr 0:dream=0; chk mana 0=C:3; recover; to_main 0",
            "tap 0=n; ctr 0:dream=0; can_mana 0=n",
        ),
        (
            "fountain pays white knight from storage counters and reverses on underpayment",
            &[FOUNTAIN, WHITE_KNIGHT],
            "any; profile=mana-production; 0H Fountain of Cho; 0H White Knight; 0L Plains*12; 1L Island*12; 2L Swamp*12; 3L Mountain*12",
            "land 0; req; to_main 0; use 0; to_main 0; use 0; to_main 0; cast 1; mana 0; num 1; pick 0; pay -; req; chk reason=Priority; chk zone 1=H0; chk tap 0=n; chk ctr 0:storage=2; chk mana 0=-; recover; cast 1; mana 0; num 2; pick 0; pay -; pass 4; req",
            "zone 1=B; ctr 0:storage=0; mana 0=-",
        ),
        (
            "dreadship reef pays one after announcing X and splits the mana",
            &[REEF],
            "any; profile=mana-production; 0B Dreadship Reef; 0B Swamp*3; 0L Plains*12; 1L Island*12; 2L Swamp*12; 3L Mountain*12",
            "use 0 pay=1; to_main 0; use 0 pay=2; to_main 0; chk ctr 0:storage=2; mana 0; req; pick 1; req; chk reason=CounterRemovalCost; num 2; req; chk reason=Mana; restore; recover; mana 1; pay -; req; chk reason=ManaColor; cols U,B; req",
            "reason=Priority; mana 0=U:1,B:1; ctr 0:storage=0; tap 0=n; tap 1=y",
        ),
    ]);
}
