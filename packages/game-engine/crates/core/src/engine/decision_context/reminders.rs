//! CR 207.2, 702: the reminder text of a triggered keyword, for a line that
//! names the keyword and leaves out what it does. The words are those printed
//! on cards; a card may print none, and its labels never hold them.
use std::borrow::Cow;

/// `#`: the keyword's number as a count in words, `N`: as digits, `~`: "s"
/// for more than one, `@`: the rest of the line (a cost or a quality).
const REMINDERS: &[(&str, &str)] = &[
    // Asked as the permanent enters.
    (
        "riot",
        "This creature enters with your choice of a +1/+1 counter or haste.",
    ),
    (
        "unleash",
        "You may have this creature enter with a +1/+1 counter on it. It can't block as long as it has a +1/+1 counter on it.",
    ),
    (
        "afflict",
        "Whenever this creature becomes blocked, defending player loses N life.",
    ),
    (
        "afterlife",
        "When this creature dies, create # 1/1 white and black Spirit creature token~ with flying.",
    ),
    (
        "annihilator",
        "Whenever this creature attacks, defending player sacrifices # permanent~ of their choice.",
    ),
    (
        "backup",
        "When this creature enters, put # +1/+1 counter~ on target creature. If that's another creature, it gains the following ability until end of turn.",
    ),
    (
        "battle cry",
        "Whenever this creature attacks, each other attacking creature gets +1/+0 until end of turn.",
    ),
    (
        "bushido",
        "Whenever this creature blocks or becomes blocked, it gets +N/+N until end of turn.",
    ),
    (
        "cascade",
        "When you cast this spell, exile cards from the top of your library until you exile a nonland card that costs less. You may cast it without paying its mana cost. Put the exiled cards on the bottom in a random order.",
    ),
    (
        "casualty",
        "As you cast this spell, you may sacrifice a creature with power N or greater. When you do, copy this spell.",
    ),
    (
        "conspire",
        "As you cast this spell, you may tap two untapped creatures you control that share a color with it. When you do, copy it.",
    ),
    (
        "cumulative upkeep",
        "At the beginning of your upkeep, put an age counter on this permanent, then sacrifice it unless you pay its upkeep cost for each age counter on it.",
    ),
    (
        "demonstrate",
        "When you cast this spell, you may copy it. If you do, choose an opponent to also copy it.",
    ),
    (
        "dethrone",
        "Whenever this creature attacks the player with the most life or tied for most life, put a +1/+1 counter on it.",
    ),
    (
        "echo",
        "At the beginning of your upkeep, if this came under your control since the beginning of your last upkeep, sacrifice it unless you pay its echo cost.",
    ),
    (
        "evolve",
        "Whenever a creature you control enters, if that creature has greater power or toughness than this creature, put a +1/+1 counter on this creature.",
    ),
    (
        "exalted",
        "Whenever a creature you control attacks alone, that creature gets +1/+1 until end of turn.",
    ),
    (
        "exploit",
        "When this creature enters, you may sacrifice a creature.",
    ),
    (
        "extort",
        "Whenever you cast a spell, you may pay {W/B}. If you do, each opponent loses 1 life and you gain that much life.",
    ),
    (
        "fabricate",
        "When this creature enters, put # +1/+1 counter~ on it or create # 1/1 colorless Servo artifact creature token~.",
    ),
    (
        "fading",
        "At the beginning of your upkeep, remove a fade counter from this permanent. If you can't, sacrifice it.",
    ),
    (
        "flanking",
        "Whenever a creature without flanking blocks this creature, the blocking creature gets -1/-1 until end of turn.",
    ),
    (
        "frenzy",
        "Whenever this creature attacks and isn't blocked, it gets +N/+0 until end of turn.",
    ),
    (
        "graft",
        "Whenever another creature enters, you may move a +1/+1 counter from this creature onto it.",
    ),
    (
        "gravestorm",
        "When you cast this spell, copy it for each permanent put into a graveyard from the battlefield this turn.",
    ),
    (
        "hideaway",
        "When this permanent enters, look at the top N cards of your library, exile one face down, then put the rest on the bottom in a random order.",
    ),
    (
        "increment",
        "Whenever you cast a spell, if the amount of mana you spent is greater than this creature's power or toughness, put a +1/+1 counter on this creature.",
    ),
    (
        "ingest",
        "Whenever this creature deals combat damage to a player, that player exiles the top card of their library.",
    ),
    (
        "job select",
        "When this Equipment enters, create a 1/1 colorless Hero creature token, then attach this to it.",
    ),
    (
        "living weapon",
        "When this Equipment enters, create a 0/0 black Phyrexian Germ creature token, then attach this to it.",
    ),
    (
        "melee",
        "Whenever this creature attacks, it gets +1/+1 until end of turn for each opponent you attacked this combat.",
    ),
    (
        "mentor",
        "Whenever this creature attacks, put a +1/+1 counter on target attacking creature with lesser power.",
    ),
    (
        "mobilize",
        "Whenever this creature attacks, create # tapped and attacking 1/1 red Warrior creature token~. Sacrifice them at the beginning of the next end step.",
    ),
    (
        "modular",
        "When this creature dies, you may put its +1/+1 counters on target artifact creature.",
    ),
    (
        "myriad",
        "Whenever this creature attacks, for each opponent other than defending player, you may create a token copy that's tapped and attacking that player or a planeswalker they control. Exile the tokens at end of combat.",
    ),
    (
        "partner with",
        "When this creature enters, target player may put @ into their hand from their library, then shuffle.",
    ),
    (
        "persist",
        "When this creature dies, if it had no -1/-1 counters on it, return it to the battlefield under its owner's control with a -1/-1 counter on it.",
    ),
    (
        "prowess",
        "Whenever you cast a noncreature spell, this creature gets +1/+1 until end of turn.",
    ),
    (
        "provoke",
        "Whenever this creature attacks, you may have target creature defending player controls untap and block it if able.",
    ),
    (
        "rampage",
        "Whenever this creature becomes blocked, it gets +N/+N until end of turn for each creature blocking it beyond the first.",
    ),
    (
        "recover",
        "When a creature is put into your graveyard from the battlefield, you may pay @. If you do, return this card from your graveyard to your hand. Otherwise, exile this card.",
    ),
    (
        "renown",
        "When this creature deals combat damage to a player, if it isn't renowned, put # +1/+1 counter~ on it and it becomes renowned.",
    ),
    (
        "replicate",
        "When you cast this spell, copy it for each time you paid its replicate cost.",
    ),
    (
        "ripple",
        "When you cast this spell, you may reveal the top N cards of your library. You may cast spells with the same name as this spell from among those cards without paying their mana costs. Put the rest on the bottom of your library.",
    ),
    (
        "soulbond",
        "You may pair this creature with another unpaired creature when either enters. They remain paired for as long as you control both of them.",
    ),
    (
        "soulshift",
        "When this creature dies, you may return target Spirit card with mana value N or less from your graveyard to your hand.",
    ),
    (
        "storm",
        "When you cast this spell, copy it for each spell cast before it this turn.",
    ),
    (
        "training",
        "Whenever this creature attacks with another creature with greater power, put a +1/+1 counter on this creature.",
    ),
    (
        "undying",
        "When this creature dies, if it had no +1/+1 counters on it, return it to the battlefield under its owner's control with a +1/+1 counter on it.",
    ),
    (
        "vanishing",
        "At the beginning of your upkeep, remove a time counter from this permanent. When the last is removed, sacrifice it.",
    ),
];

/// A triggered ability's line, with reminder text where it is a keyword
/// ("Provoke") or gives one ("All Sliver creatures have provoke.").
pub(super) fn with_reminder(line: Cow<'_, str>) -> Cow<'_, str> {
    match reminder(&line) {
        Some(reminder) => Cow::Owned(format!("{line} ({reminder})")),
        None => line,
    }
}

fn reminder(line: &str) -> Option<String> {
    if line.contains('(') {
        return None;
    }
    let line = line.trim_end_matches('.');
    let given = [" have ", " has ", " gain ", " gains "];
    let given = (given.iter()).filter_map(|verb| Some(line.rfind(verb)? + verb.len()));
    // The list a grant ends in; otherwise the whole line is the keyword, since
    // an ability word or a name may begin with one.
    let Some(at) = given.max() else {
        return named(line);
    };
    let list = &line[at..];
    let list = list.strip_suffix(" until end of turn").unwrap_or(list);
    (list.split(", ").flat_map(|part| part.split(" and ")))
        .find_map(|part| named(part.trim_start_matches("and ")))
}

/// The reminder of `part` when it is a keyword with its number, cost or name.
fn named(part: &str) -> Option<String> {
    REMINDERS.iter().find_map(|(keyword, words)| {
        let head = part.get(..keyword.len())?;
        let rest = &part[keyword.len()..];
        let argument = rest.trim_start_matches([' ', '—']);
        let number_or_cost =
            argument.starts_with(|c: char| c.is_ascii_digit() || c == 'X' || c == '{');
        let whole = rest.is_empty()
            || rest.starts_with('—')
            || (rest.starts_with(' ') && (number_or_cost || *keyword == "partner with"));
        (whole && head.eq_ignore_ascii_case(keyword))
            .then(|| filled(words, argument.trim_matches('"')))?
    })
}

/// `None` when the words want a number the line doesn't have.
fn filled(words: &str, rest: &str) -> Option<String> {
    let mut words = words.to_owned();
    if words.contains(['#', 'N', '~']) {
        let number = rest.split(' ').next()?;
        let count = match number {
            "1" => "a",
            "2" => "two",
            "3" => "three",
            _ => number,
        };
        // Any other rest is prose that begins with the keyword's name.
        if number != "X" && number.parse::<u32>().is_err() {
            return None;
        }
        let plural = if number == "1" { "" } else { "s" };
        words = (words.replace('N', number).replace('#', count)).replace('~', plural);
    }
    if words.contains('@') {
        words = words.replace('@', rest);
    }
    Some(words)
}
