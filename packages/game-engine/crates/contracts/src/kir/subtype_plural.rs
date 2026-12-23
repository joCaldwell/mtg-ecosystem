//! CR 205.3: a subtype's plural as cards print it.

/// Plurals that are not the subtype with an "s". Every one is printed on a
/// card but Homunculi, which the oracle parser also reads.
fn irregular(subtype: &str) -> Option<&'static str> {
    Some(match subtype {
        "Ally" => "Allies",
        "Army" => "Armies",
        "Child" => "Children",
        "Dwarf" => "Dwarves",
        "Elf" => "Elves",
        "Fox" => "Foxes",
        "Fungus" => "Fungi",
        "Hero" => "Heroes",
        "Homunculus" => "Homunculi",
        "Leech" => "Leeches",
        "Mercenary" => "Mercenaries",
        "Mouse" => "Mice",
        "Nautilus" => "Nautiluses",
        "Octopus" => "Octopuses",
        "Ox" => "Oxen",
        "Pegasus" => "Pegasi",
        "Sphinx" => "Sphinxes",
        "Werewolf" => "Werewolves",
        "Wolf" => "Wolves",
        _ => return None,
    })
}

/// Printed alike for one and for several.
const UNCHANGED: &str = "Aetherborn Eldrazi Elk Equipment Fish Kavu Kithkin Merfolk Myr Nephilim Plains Samurai \
    Sheep Treefolk";

/// Regular to look at, but no card prints a plural and an "s" may be wrong.
const UNSETTLED: &str = "Arcane Bison Blood Borg C'tan Caribou Cyberman Dauthi Ferengi Gamma Gith Gold Graveborn \
    Heartwood Hirogen Jem'Hadar Junk Kirin Kor Kree Lammasu Metathran Moonfolk Na'kuhl \
    Ocampa Q Qu Sand Shi'ar Slith Soltari Spacecraft Squid Trill Vau-N'Akat Vedalken \
    Vibranium Vorta Xindi";

/// "Elves", "Mountains", "Merfolk"; `None` when the plural is not certain.
pub fn subtype_plural(subtype: &str) -> Option<String> {
    if let Some(plural) = irregular(subtype) {
        return Some(plural.into());
    }
    if UNCHANGED.split(' ').any(|one| one == subtype) {
        return Some(subtype.into());
    }
    let consonant_y = subtype
        .strip_suffix('y')
        .is_some_and(|stem| !stem.ends_with(['a', 'e', 'o', 'u']));
    let unsure = consonant_y
        || subtype.ends_with(['f', 's', 'x', 'z'])
        || subtype.ends_with("ch")
        || subtype.ends_with("sh")
        || UNSETTLED.split(' ').any(|one| one == subtype);
    (!unsure).then(|| format!("{subtype}s"))
}
