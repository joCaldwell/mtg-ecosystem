//! "Do this only once each turn": Nykthos Paragon and Ondu Spiritdancer.
//! CR 603.2h.
use super::*;

const NYKTHOS_PARAGON: &str = record!("367ac7e2-5056-48f3-a296-87d6cb1f7b54");
const ONDU_SPIRITDANCER: &str = record!("d2ae893f-52af-4645-8712-d62fb78f901e");

/// CR 603.2h: a declined action spends nothing; once taken, the ability
/// doesn't trigger again that turn, and next turn it does. Ondu's copy
/// entering doesn't trigger it again: the action was taken as it began.
#[test]
fn action_limited_to_once_each_turn() {
    run(
        &[NYKTHOS_PARAGON],
        "0B Nykthos Paragon; 0B Pristine Talisman*3",
        "mana 1; to_choice; opt n; settle; chk ctr 0:+1=0; \
         mana 2; to_choice; opt y; settle; chk ctr 0:+1=1; restore; mana 3; req; chk stack=0; \
         to_main 0; mana 1; to_choice; opt y; settle",
        "ctr 0:+1=2",
    );
    run(
        &[ONDU_SPIRITDANCER],
        "0B Ondu Spiritdancer; 0H Rhystic Study*2; 0B Island*6",
        "play 1 pay=3,4,5 prio; to_choice; opt y; req; chk stack=0; restore; play 2 pay=6,7,8",
        "tok 0:Rhystic Study=1; zone 2=B",
    );
}
