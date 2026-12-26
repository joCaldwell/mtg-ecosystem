//! State, characteristic, view, stack, and offer expectations (`check_one`).

use std::collections::BTreeMap;

use crate::names;
use mtg_contracts::Quantity;
use mtg_contracts::kir::PlayerCounterKind;
use mtg_core::testkit::*;
use serde_json::json;

use super::cmd::{granted_action, priority_action};
use super::parse::{
    items, parse_bool, parse_color, parse_counter, parse_i64, parse_keyword, parse_mana_cost,
    parse_step, parse_target_candidates, parse_u8, parse_u32, parse_u32_list, parse_zone,
    resolve_card, resolve_card_list, resolve_obj, split_eq, values,
};

#[track_caller]
fn check_state(g: &Game, raw: &str, key: &str, arg: &str, rhs: &str) -> bool {
    let obj = || g.current(resolve_obj(g, arg)).unwrap();
    match key {
        "life" | "poison" | "energy" | "experience" | "rad" => {
            let player = &g.state.rules.players[usize::from(parse_u8(arg))];
            let zero = Quantity::zero();
            let balance = match PlayerCounterKind::named(key) {
                Some(kind) => player.counters.get(&kind).unwrap_or(&zero),
                None => &player.life,
            };
            assert_eq!(*balance, Quantity::from(parse_i64(rhs)), "{raw}");
        }
        "zone" => {
            let card = resolve_card(g, arg);
            if rhs == "gone" {
                assert!(g.object_id(card).is_none(), "{raw}");
            } else {
                assert_eq!(g.card_zone(card.0), Some(parse_zone(rhs)), "{raw}");
            }
        }
        "inc" => assert_eq!(resolve_obj(g, arg).incarnation, parse_u32(rhs), "{raw}"),
        "pt" => {
            let (p, t) = rhs.split_once('/').expect("pt P/T");
            let want = (Quantity::from(parse_i64(p)), Quantity::from(parse_i64(t)));
            assert_eq!(g.pt(resolve_obj(g, arg)), want, "{raw}");
        }
        "ctr" => {
            let (c, kind) = arg.split_once(':').expect("ctr C:KIND");
            let got = g
                .current(resolve_obj(g, c))
                .unwrap()
                .counter_count(&parse_counter(kind));
            assert_eq!(got, Quantity::from(parse_i64(rhs)), "{raw}");
        }
        "tap" => assert_eq!(obj().tapped, parse_bool(rhs), "{raw}"),
        "dmg" => assert_eq!(obj().marked_damage, Quantity::from(parse_i64(rhs)), "{raw}"),
        "ctrl" => assert_eq!(obj().controller, PlayerId(parse_u8(rhs)), "{raw}"),
        "attach" => {
            let obj = obj();
            let want = if rhs == "-" {
                None
            } else if let Some(p) = rhs.strip_prefix('p') {
                Some(AttachmentHost::Player {
                    player: PlayerId(parse_u8(p)),
                })
            } else {
                Some(AttachmentHost::Object(resolve_obj(g, rhs)))
            };
            assert_eq!(obj.attached_to, want, "{raw}");
        }
        "phased" => assert_eq!(obj().phased_out.is_some(), parse_bool(rhs), "{raw}"),
        "hand" | "gy" | "exile" | "lib" | "lib_order" => {
            let owner = PlayerId(if key == "exile" { 0 } else { parse_u8(arg) });
            let library = g
                .state
                .rules
                .libraries
                .get(&owner)
                .cloned()
                .unwrap_or_default();
            let zone = match key {
                "lib_order" => {
                    let want: Vec<_> = parse_u32_list(rhs).into_iter().map(CardId).collect();
                    assert_eq!(library, want, "{raw}");
                    return true;
                }
                "lib" => {
                    assert_eq!(library.len(), parse_u32(rhs) as usize, "{raw}");
                    return true;
                }
                "hand" => Zone::Hand { owner },
                "gy" => Zone::Graveyard { owner },
                _ => Zone::Exile,
            };
            let count = g.state.rules.objects.values().filter(|o| o.zone == zone);
            assert_eq!(count.count(), parse_u32(rhs) as usize, "{raw}");
        }
        "stack" | "triggers" => {
            let rules = &g.state.rules;
            let triggered = |s: &&StackInstance| matches!(s.kind, StackKind::Triggered { .. });
            let count = match key {
                "stack" => rules.stack.len(),
                _ => rules.stack.iter().filter(triggered).count() + rules.pending_triggers.len(),
            };
            assert_eq!(count, parse_u32(rhs) as usize, "{raw}");
        }
        "tok" => {
            let mut parts = arg.splitn(2, ':');
            let (seat, name) = (parts.next().unwrap(), parts.next());
            let count = g.tokens(parse_u8(seat), name).len();
            assert_eq!(count, parse_u32(rhs) as usize, "{raw}");
        }
        "room" | "completed" => {
            let p = &g.state.rules.players[usize::from(parse_u8(arg))];
            if key == "room" {
                assert_eq!(
                    p.dungeon
                        .and_then(|d| d.current())
                        .map_or("-", |room| room.name),
                    rhs,
                    "{raw}"
                );
            } else {
                assert_eq!(p.completed.values().sum::<u32>(), parse_u32(rhs), "{raw}");
            }
        }
        "marks" => {
            let marks = g.state.rules.players[usize::from(parse_u8(arg))]
                .marks
                .iter();
            let shown = marks.map(|mark| {
                let name = json!(mark.name).as_str().unwrap().to_owned();
                (mark.number).map_or(name.clone(), |number| format!("{name}:{number}"))
            });
            assert!(shown.eq(values(rhs)), "{raw}");
        }
        "monarch" => {
            let want = (rhs != "-").then(|| PlayerId(parse_u8(rhs)));
            assert_eq!(player_with(g, MarkName::Monarch), want, "{raw}");
        }
        "live" => assert_eq!(g.is_live(PlayerId(parse_u8(arg))), parse_bool(rhs), "{raw}"),
        "step" => assert_eq!(g.state.rules.turn.step, parse_step(rhs), "{raw}"),
        "turn" => {
            let expected = u64::from(parse_u32(rhs));
            assert_eq!(g.state.rules.turn.number, expected, "{raw}");
        }
        "face_down" => {
            let obj = obj();
            // CR 708.2, 406.3: a face-down permanent or spell, or exiled card.
            let face_down = obj.face_down.is_some() || obj.exiled_face_down.is_some();
            assert_eq!(face_down, parse_bool(rhs), "{raw}");
        }
        "transforms" => assert_eq!(obj().transforms, parse_u32(rhs), "{raw}"),
        _ => return false,
    }
    true
}

#[track_caller]
fn check_characteristics(g: &Game, raw: &str, key: &str, arg: &str, rhs: &str) -> bool {
    let obj = || g.current(resolve_obj(g, arg)).unwrap();
    let keywords = |s: &str| values(s).map(parse_keyword).collect::<Vec<_>>();
    let shown = |got: &[mtg_core::VisibleKeyword], want: &str| {
        let want = values(want).map(|k| k.replace('_', " ").to_lowercase());
        assert!(
            got.iter().map(|k| k.text.clone()).eq(want),
            "{raw}: {got:?}"
        );
    };
    let colors = || values(rhs).map(parse_color).collect::<Vec<_>>();
    match key {
        "player_kw" => {
            let got = &g.observe_seat(0).view.players[parse_u8(arg) as usize].keywords;
            assert!(got.iter().map(String::as_str).eq(values(rhs)), "{raw}");
        }
        "kw" => {
            let mut got = g.current_keywords(resolve_obj(g, arg));
            got.sort();
            let mut want = keywords(rhs);
            want.sort();
            assert_eq!(got, want, "{raw}");
        }
        "blocks" => {
            let attacker = resolve_obj(g, rhs.trim_start_matches('!'));
            let can = g.can_block(obj().id, attacker);
            assert_eq!(can, !rhs.starts_with('!'), "{raw}");
        }
        "kw_changes" | "qualities" | "level" | "bears" | "statics" | "limited" | "kept" => {
            let (arg, seat) = arg.split_once('@').unwrap_or((arg, "0"));
            let view = g.observe_seat(parse_u8(seat)).view;
            let handle = g.handle_for(view.viewer, resolve_obj(g, arg)).unwrap();
            let row = view.objects.iter().find(|o| o.handle == handle).unwrap();
            if key == "statics" {
                let mut want = values(rhs);
                let shown = row.statics.iter().all(|s| {
                    let answer = s.holds.map_or("?", |holds| if holds { "+" } else { "-" });
                    let index = s.index.to_string();
                    (want.next()).is_some_and(|w| w == index || w == index.clone() + answer)
                });
                assert!(shown && want.next().is_none(), "{raw}: {:?}", row.statics);
            } else if key == "kept" {
                let shown = row.choices.iter().map(|choice| {
                    let shown = json!(choice.value);
                    let named = shown
                        .as_object()
                        .unwrap()
                        .iter()
                        .find(|(k, _)| *k != "chosen");
                    named.unwrap().1.to_string().replace('"', "")
                });
                assert!(shown.eq(values(rhs)), "{raw}: {:?}", row.choices);
            } else if key == "limited" {
                let rows = row.limited_abilities.iter();
                let got: Vec<_> = rows
                    .map(|a| if a.used { "used" } else { "ready" })
                    .collect();
                assert_eq!(got, values(rhs).collect::<Vec<_>>(), "{raw}");
            } else if key == "bears" {
                let named = json!(row.marks.iter().map(|m| m.name).collect::<Vec<_>>());
                let shown = named
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|n| n.as_str().unwrap());
                assert!(shown.eq(values(rhs)), "{raw}: {named}");
            } else if key == "level" {
                let expected = (rhs != "-").then(|| parse_u8(rhs));
                let level = (row.marks.iter()).find(|mark| mark.name == MarkName::Level);
                let level = level.and_then(|mark| mark.number);
                assert_eq!(level.map(|level| level as u8), expected, "{raw}");
            } else if key == "qualities" {
                let changes = row.keyword_changes.as_ref();
                let lost = changes.map_or(&[][..], |c| &c.lost_qualities);
                let rows = [&row.protection_qualities[..], lost];
                for (got, want) in rows.iter().zip(rhs.split('/')) {
                    let names = got.iter().map(String::as_str);
                    assert!(names.eq(values(want)), "{raw}");
                }
            } else if let Some(changes) = &row.keyword_changes {
                let (gained, lost) = rhs.split_once('/').expect("gained/lost");
                shown(&changes.gained, gained);
                shown(&changes.lost, lost);
            } else {
                assert_eq!(rhs, "-", "{raw}");
            }
        }
        "has_kw" | "no_kw" => {
            let got = g.current_keywords(resolve_obj(g, arg));
            assert_eq!(got.contains(&parse_keyword(rhs)), key == "has_kw", "{raw}");
        }
        "col" | "mana_abils" => {
            let c = resolve_obj(g, arg);
            let got = match key {
                "col" => g.characteristics(c).unwrap().colors,
                _ => g.mana_abilities(c).unwrap(),
            };
            assert_eq!(got, colors(), "{raw}");
        }
        // `mv O=N`: O's mana value (CR 202.3).
        "mv" => {
            let got = g.characteristics(resolve_obj(g, arg)).unwrap();
            let want = Quantity::from(parse_i64(rhs));
            assert_eq!(got.printed_mana_value(), want, "{raw}");
        }
        "mana" => {
            let mut want = BTreeMap::new();
            if rhs != "-" {
                for entry in items(rhs) {
                    let (c, n) = entry.split_once(':').expect("mana C:N");
                    want.insert(parse_color(c), Quantity::from(parse_i64(n)));
                }
            }
            let pool = &g.state.rules.players[usize::from(parse_u8(arg))].mana;
            let pool = pool.only(|kind| kind.rule.is_none()).by_color();
            assert_eq!(pool, want, "{raw}");
        }
        "subtypes" => {
            let got = g.characteristics(resolve_obj(g, arg)).unwrap().subtypes;
            assert_eq!(got, values(rhs).collect::<Vec<_>>(), "{raw}");
        }
        "has_type" | "kind" => {
            let kind: CardKind = serde_json::from_value(json!(rhs.to_ascii_lowercase()))
                .unwrap_or_else(|_| panic!("unknown CardKind {rhs:?}"));
            let c = g.characteristics(resolve_obj(g, arg)).unwrap();
            let exact = (c.kind, c.additional_types.as_slice()) == (kind, &[][..]);
            let ok = if key == "kind" {
                exact
            } else {
                c.has_type(kind)
            };
            assert!(ok, "{raw}");
        }
        "no_pt" => {
            let c = g.characteristics(resolve_obj(g, arg)).unwrap();
            let none = c.power.is_none() && c.toughness.is_none();
            assert_eq!(none, parse_bool(rhs), "{raw}");
        }
        _ => return false,
    }
    true
}

#[track_caller]
fn check_view_and_stack(g: &Game, raw: &str, key: &str, arg: &str, rhs: &str) -> bool {
    let context = || g.observe_seat(parse_u8(arg)).decision_context.unwrap();
    let top = || g.state.rules.stack.last().expect("empty stack");
    let permission = |name: &str| (name != "-").then(|| oracle_id(&g.prepared.catalog, name));
    match key {
        "depth" => assert_eq!(context().depth, Some(parse_u32(rhs)), "{raw}"),
        "detail" => assert_eq!(context().detail.as_deref(), Some(rhs), "{raw}"),
        "fate" => assert_eq!(json!(context().fate).as_str().unwrap_or("-"), rhs, "{raw}"),
        "instr" => assert_eq!(context().instruction.unwrap().text, rhs, "{raw}"),
        "then" => assert_eq!(context().then.as_deref().unwrap_or("-"), rhs, "{raw}"),
        "prompt" => assert_eq!(context().prompt, rhs, "{raw}"),
        "priced" => {
            let at = g
                .next_test_decision()
                .index(&Candidate::Flag { flag: Flag::Accept })
                .unwrap();
            assert_eq!(
                context().candidates[at as usize].priced,
                parse_bool(rhs),
                "{raw}"
            );
        }
        "vote" => {
            let vote = context().vote.map_or("-".into(), |id| id.to_string());
            assert_eq!(vote, rhs, "{raw}");
        }
        "mode_chooser" => {
            let view = g.observe_seat(0).view;
            let chooser = view.stack.last().and_then(|entry| entry.mode_chooser);
            assert_eq!(chooser, Some(PlayerId(parse_u8(rhs))), "{raw}");
        }
        "progress" => assert_eq!(serde_json::to_string(&context().progress).unwrap(), rhs),
        "slot_modes" => {
            let slots = context().slots;
            let modes = slots.iter().map(|s| s.mode.as_deref().unwrap_or("-"));
            assert_eq!(modes.collect::<Vec<_>>().join("|"), rhs, "{raw}");
        }
        "must" => {
            let slots = context().slots;
            let must = slots.iter().filter_map(|s| s.requirement.as_deref());
            assert_eq!(must.collect::<Vec<_>>().join("|"), rhs, "{raw}");
        }
        "title" => assert_eq!(context().name, rhs, "{raw}"),
        // Who is asked now.
        "asks" => assert_eq!(
            g.next_test_decision().player,
            PlayerId(parse_u8(rhs)),
            "{raw}"
        ),
        "choosing" => {
            let got = g.observe_seat(parse_u8(arg)).view.choosing.map(|c| {
                let mut text = format!("{},{},{}", c.chooser.0, c.member.0, c.picks.len());
                if let Some(f) = c.fate {
                    text.push_str([",k", ",s"][(f == VisiblePickFate::Sacrificed) as usize]);
                }
                for (p, yes) in c.answers {
                    text.push_str(&format!(",{}{}", p.0, if yes { 'y' } else { 'n' }));
                }
                for named in c.named {
                    if let VisibleAnswer::Word { word } = named.answer {
                        text.push_str(&format!(",{}={word}", named.player.0));
                    }
                }
                text + ["", ",p"][c.paying as usize]
            });
            assert_eq!(got.as_deref().unwrap_or("-"), rhs, "{raw}");
        }
        // `seen V,O=N`: seat V identifies N cards in seat O's hand, or in exile for `E`.
        "seen" => {
            let (viewer, owner) = arg.split_once(',').expect("seen V,O=N");
            let zone = match owner {
                "E" => Zone::Exile,
                seat => Zone::Hand {
                    owner: PlayerId(parse_u8(seat)),
                },
            };
            let view = g.observe_seat(parse_u8(viewer)).view;
            let seen = view
                .objects
                .iter()
                .filter(|o| o.zone == zone && !o.oracle_id.is_empty());
            assert_eq!(seen.count(), parse_u32(rhs) as usize, "{raw}");
        }
        // `known V=N/O:P,…`: seat V knows N searched cards in hands (CR 701.23a)
        // and the cards at owner O’s library positions P (CR 401.5, 701.20e); none is empty.
        "known" => {
            let view = g.observe_seat(parse_u8(arg)).view;
            let rows = view.known_library_positions.iter();
            let pos: Vec<_> = rows
                .map(|r| format!("{}:{}", r.library_owner.0, r.position))
                .collect();
            let got = format!("{}/{}", view.known_searched_hand.len(), pos.join(","));
            assert_eq!(got, rhs, "{raw}");
        }
        // `ability V=<card>/<source|->`: the top entry's ability as seat V sees it: the
        // card that prints it, and its source when that is another card (CR 113.7a).
        "ability" => {
            let mut stack = g.observe_seat(parse_u8(arg)).view.stack;
            let row = stack.pop().unwrap().ability.unwrap();
            let (card, source) = rhs.split_once('/').expect("card/source");
            assert_eq!(Some(&*row.oracle_id), permission(card), "{raw}");
            assert_eq!(row.source_oracle_id.as_deref(), permission(source), "{raw}");
        }
        "trigger_origin" => {
            let stack = g.observe_seat(parse_u8(arg)).view.stack;
            let ability = json!(stack.last().unwrap().triggered.as_ref().unwrap().ability);
            let fields = ["origin", "name", "dungeon", "room"];
            let shown: Vec<_> = fields
                .iter()
                .filter_map(|key| ability[*key].as_str())
                .collect();
            assert_eq!(shown.join("/"), rhs, "{raw}");
        }
        // `reads V=<role:c|role:pS|stack:c|amount:N|…:!|…:Grizzly Bears 3/3,…|->`: seat V's event reads
        // of the top entry (CR 603.3b), a stack read by its spell's card; one gone as `!` or what it `was`.
        "reads" => {
            let viewer = PlayerId(parse_u8(arg));
            let stack = g.observe_seat(viewer.0).view.stack;
            let card = |h: &str| {
                let row = stack.iter().find(|e| json!(e.handle) == h);
                let spell = row.and_then(|e| e.spell.clone());
                let h = spell.unwrap_or(ObjectHandle(h.into()));
                g.resolve_handle(viewer, &h).unwrap().card.0
            };
            let got: Vec<_> = (stack.last().unwrap().event_reads.iter())
                .map(|read| {
                    let v = json!(read);
                    let w = &v["was"];
                    let at = match (&v["gone"], &v["player"], v.get("object").or(v.get("stack"))) {
                        _ if w.is_object() => {
                            format!("{} {}/{}", w["name"], w["power"], w["toughness"])
                        }
                        (serde_json::Value::Bool(true), ..) => "!".into(),
                        (_, serde_json::Value::Number(p), _) => format!("p{p}"),
                        (.., Some(h)) => card(h.as_str().unwrap()).to_string(),
                        _ => v["amount"].to_string(),
                    };
                    let label = v.get("role").unwrap_or(&v["kind"]).as_str().unwrap();
                    format!("{label}:{at}").replace('"', "")
                })
                .collect();
            assert!(got.iter().eq(values(rhs)), "{raw}: {got:?}");
        }
        // `receipt V=<action:name|remove:N kind|put:N kind|loyalty:N|life:N|->`: seat V's
        // paid costs of the top entry; `src` is its own source, `~` an object V can't name.
        "receipt" => {
            let stack = g.observe_seat(parse_u8(arg)).view.stack;
            let (v, mut got) = (json!(stack.last().unwrap().paid_costs), vec![]);
            let t = |v: &serde_json::Value| v.to_string().replace('"', "");
            for o in v["objects"].as_array().into_iter().flatten() {
                let named = ["", "~"][o["handle"].is_null() as usize].to_owned() + &t(&o["name"]);
                let who = if o["source"] == true { "src" } else { &named };
                got.push(format!("{}:{who}", t(&o["action"])));
            }
            for c in v["counters"].as_array().into_iter().flatten() {
                let verb = if c["removed"] == false {
                    "put"
                } else {
                    "remove"
                };
                let kind = c["counter"].get("name").unwrap_or(&c["counter"]);
                got.push(format!("{verb}:{} {}", t(&c["count"]), t(kind)));
            }
            for k in ["loyalty", "life"].into_iter().filter(|k| !v[*k].is_null()) {
                got.push(format!("{k}:{}", t(&v[k])));
            }
            assert_eq!(got.join("|"), rhs.trim_start_matches('-'), "{raw}");
        }
        "cost" => assert_eq!(top().payment.total, parse_mana_cost(rhs), "{raw}"),
        "paid" => assert_eq!(
            top().payment.paid,
            (rhs != "-").then(|| parse_mana_cost(rhs)),
            "{raw}"
        ),
        "chosen_costs" | "stack_cast" => {
            let mut next = g.fork();
            next.req();
            let view = next.observe_seat(parse_u8(arg)).view;
            let entry = view.stack.last().expect("empty stack");
            if key == "stack_cast" {
                let (route, name) = rhs.split_once('@').unwrap();
                let cast = ["-", "flashback"][entry.flashback as usize];
                assert_eq!(cast, route, "{raw}");
                let by = entry.permission_oracle_id.as_deref();
                assert_eq!(by, permission(name), "{raw}");
            } else {
                let chosen = entry.declared.as_deref().unwrap();
                assert_eq!(
                    chosen.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
                    rhs.split('|').collect::<Vec<_>>(),
                    "{raw}"
                );
            }
        }
        "private" => {
            let chooser = parse_u8(arg);
            let want_cards = parse_u32(rhs) as usize;
            let d = g.next_test_decision();
            assert_eq!(d.player, PlayerId(chooser), "{raw}");
            for seat in g.live_players().into_iter().map(|p| p.0) {
                let o = g.observe_seat(seat);
                let lib_n = o
                    .view
                    .objects
                    .iter()
                    .filter(|obj| matches!(obj.zone, Zone::Library { .. }))
                    .count();
                if seat == chooser {
                    assert_eq!(lib_n, want_cards, "{raw}: chooser library count");
                    assert!(o.decision.is_some(), "{raw}: chooser missing decision");
                } else {
                    assert_eq!(lib_n, 0, "{raw}: seat {seat} leaked library");
                    assert!(o.decision.is_none(), "{raw}: seat {seat} saw decision");
                }
            }
        }
        "shuffles" => {
            let seat = usize::from(parse_u8(arg));
            let got = g.state.rules.match_state.as_ref().unwrap().library_shuffles[seat];
            assert_eq!(got, u64::from(parse_u32(rhs)), "{raw}");
        }
        _ => return false,
    }
    true
}

#[track_caller]
fn check_reason(g: &Game, raw: &str, arg: &str, rhs: &str) {
    let d = g.next_test_decision();
    let kind = rhs.split_once(':').map_or(rhs, |(seat, kind)| {
        assert_eq!(d.player, PlayerId(parse_u8(seat)), "{raw}: {d:?}");
        kind.trim()
    });
    let ok = match kind {
        "Priority" => matches!(d.reason, Reason::Priority),
        "Attackers" => matches!(d.reason, Reason::Attackers),
        "Blockers" => matches!(d.reason, Reason::Blockers),
        "Targets" => matches!(d.reason, Reason::Targets { .. }),
        "Pay" => matches!(&d.shape, Shape::Pay { life, .. }
            if arg.is_empty() || *life == (arg != "-").then(|| Quantity::from(parse_i64(arg)))),
        "AdditionalCosts" => matches!(d.reason, Reason::AdditionalCosts),
        "Modes" | "ChooseModes" => matches!(d.reason, Reason::ChooseModes),
        "OptionalEffect" => matches!(d.reason, Reason::OptionalEffect),
        "SearchLibrary" => matches!(d.reason, Reason::SearchLibrary),
        "ChooseInspected" => matches!(d.reason, Reason::ChooseInspected),
        "SeparatePiles" => matches!(d.reason, Reason::SeparatePiles),
        "ResolveCardChoice" => matches!(d.reason, Reason::ResolveCardChoice),
        "ResolveObjectChoice" => matches!(d.reason, Reason::ResolveObjectChoice),
        "ResolveEntityChoice" => matches!(d.reason, Reason::ResolveEntityChoice),
        "ResolveDiscard" => matches!(d.reason, Reason::ResolveDiscard),
        "OrderTriggers" => matches!(d.reason, Reason::OrderTriggers),
        "OrderCosts" => matches!(d.reason, Reason::OrderCosts),
        "Discard" => matches!(d.reason, Reason::Discard),
        "LibraryPartitionBottom" | "LibraryPartitionGraveyard" => {
            use mtg_core::LibraryPartitionEnd as D;
            let want = if kind == "LibraryPartitionBottom" {
                D::Bottom
            } else {
                D::Graveyard
            };
            matches!(d.reason, Reason::LibraryPartition { destination } if destination == want)
        }
        "OrderLibraryTop" => matches!(d.reason, Reason::OrderLibraryTop),
        "OrderLibraryBottom" => matches!(d.reason, Reason::OrderLibraryBottom),
        "ManaColor" => matches!(&d.reason, Reason::ManaColor { amount, .. }
            if arg.is_empty() || *amount == (arg != "-").then(|| Quantity::from(parse_i64(arg)))),
        "AnnounceX" => matches!(d.reason, Reason::AnnounceX),
        "Mana" => matches!(d.reason, Reason::Mana { .. }),
        "ManaCostChoices" => matches!(d.reason, Reason::ManaCostChoices),
        "ChooseValue" => matches!(d.reason, Reason::ChooseValue { .. }),
        "SacrificeCost" => matches!(d.reason, Reason::SacrificeCost),
        "Things" => matches!(d.reason, Reason::ChosenObjectCost { .. }),
        "CounterRemovalCost" => matches!(d.reason, Reason::CounterRemovalCost { .. }),
        "Replacement" => matches!(d.reason, Reason::Replacement { .. }),
        "EntryAttachment" => matches!(d.reason, Reason::EntryAttachment),
        "CommanderReturn" => matches!(d.reason, Reason::CommanderReturn { .. }),
        _ => panic!("unknown reason {kind:?} in {raw:?}"),
    };
    assert!(ok, "{raw}: got {:?}", d.reason);
}

#[track_caller]
fn check_offers(g: &Game, raw: &str, key: &str, arg: &str, rhs: &str) -> bool {
    let permission = |name: &str| (name != "-").then(|| oracle_id(&g.prepared.catalog, name));
    match key {
        "can_act_grant" => assert_eq!(granted_action(g, arg).is_some(), parse_bool(rhs), "{raw}"),
        "can_cast" | "can_cast_back" | "can_cast_down" | "can_exile_hand" | "can_cast_grant"
        | "can_land" | "can_mana" | "can_act" | "can_face_up" | "can_face_up_cost" => {
            let action = priority_action(g, &key[4..], arg);
            let candidate = Candidate::Action { action };
            if let Some((text, rest)) = rhs.split_once('=') {
                let mut next = g.fork();
                let d = next.req();
                let ctx = next.observe_seat(d.player.0).decision_context.unwrap();
                let label = &ctx.candidates[d.index(&candidate).unwrap() as usize];
                let rest = if let Some((cost, name)) = rest.split_once('@') {
                    assert_eq!(
                        label.permission_oracle_id.as_deref(),
                        permission(name),
                        "{raw}"
                    );
                    cost
                } else {
                    rest
                };
                let (mana, terms) = rest.split_once('=').unwrap_or((rest, ""));
                assert_eq!(label.text, text, "{raw}");
                let (x, mana) = mana.split_at(mana.len() - mana.trim_start_matches('X').len());
                let (mana, less) = match mana.split_once('~') {
                    Some((mana, less)) => (mana, Some(i64::from(parse_u32(less)).into())),
                    None => (mana, None),
                };
                assert_eq!((label.x as usize, &label.less), (x.len(), &less), "{raw}");
                let mana = (mana != "-").then(|| parse_mana_cost(mana));
                assert_eq!(label.mana, mana, "{raw}");
                assert_eq!(label.terms.join("|"), terms, "{raw}");
            } else {
                let offered = g.next_test_decision().index(&candidate).is_some();
                assert_eq!(offered, parse_bool(rhs), "{raw}");
            }
        }
        "offer_to" => {
            use mtg_contracts::kir::Destination as D;
            let got = match g.pick_route() {
                None => "-".into(),
                Some(D::OwnerHand) => "hand".into(),
                Some(D::Battlefield { tapped, .. }) => {
                    format!("battlefield{}", if *tapped { "+tapped" } else { "" })
                }
                Some(to) => format!("{to:?}"),
            };
            assert_eq!(got, rhs, "{raw}");
        }
        "reason" => check_reason(g, raw, arg, rhs),
        "cancel" => assert_eq!(g.next_test_decision().cancel, rhs == "y", "{raw}"),
        "offer_objs" => {
            let d = g.next_test_decision();
            let want: Vec<ObjectId> = resolve_card_list(g, rhs)
                .into_iter()
                .map(|c| g.obj(c))
                .collect();
            assert_eq!(d.objects_offered(), want, "{raw}");
        }
        "target_prices" => {
            let mut next = g.fork();
            let player = next.req().player;
            let seen = next.observe_seat(player.0);
            let d = seen.decision.unwrap();
            let short = match &d.mana_hint {
                Some(ManaHint::ShortCasts { candidates, .. }) => &candidates[..],
                _ => &[],
            };
            let labels = seen.decision_context.unwrap().candidates;
            for want in rhs.split(' ') {
                let (card, price) = want.split_once(':').expect("card:price");
                let object = (next.handle_for(player, resolve_obj(g, card))).unwrap();
                let at = (d.candidates.iter())
                    .position(|c| {
                        *c == Candidate::Object {
                            object: object.clone(),
                        }
                    })
                    .expect(want);
                let price_of = parse_mana_cost(price.trim_end_matches('!'));
                assert_eq!(labels[at].mana, Some(price_of), "{raw}: {want}");
                let is_short = short.contains(&(at as u32));
                assert_eq!(is_short, price.ends_with('!'), "{raw}: {want}");
            }
        }
        // The written abilities a copy's exceptions, then face-down values, are shown to give it.
        "written" => {
            let handle = g.handle_for(PlayerId(0), resolve_obj(g, arg)).unwrap();
            let seen = g.observe_seat(0).view.objects;
            let row = seen.iter().find(|row| row.handle == handle).unwrap();
            let added = (row.copy_exceptions.iter()).flat_map(|c| c.added_abilities.iter());
            let down = row.face_down_abilities.iter().map(|line| line.0.as_str());
            let lines: Vec<_> = added.map(String::as_str).chain(down).collect();
            let got = if lines.is_empty() {
                "-".into()
            } else {
                lines.join(" / ")
            };
            assert_eq!(got, rhs, "{raw}");
        }
        // Whether that seat is told which card it is.
        "sees" => {
            let (seat, card) = arg.split_once(':').expect("seat:card");
            let viewer = PlayerId(parse_u8(seat));
            let handle = g.handle_for(viewer, resolve_obj(g, card));
            let seen = g.observe_seat(viewer.0).view.objects;
            let told = handle.is_ok_and(|handle| {
                (seen.iter()).any(|row| row.handle == handle && !row.oracle_id.is_empty())
            });
            assert_eq!(told, parse_bool(rhs), "{raw}");
        }
        // Each rule that switches off its abilities, as another seat sees it.
        "bans" => {
            let id = resolve_obj(g, arg);
            let viewer = g.seating().next(g.current(id).unwrap().controller);
            let handle = g.handle_for(viewer, id).unwrap();
            let seen = g.observe_seat(viewer.0).view.objects;
            let row = seen.iter().find(|row| row.handle == handle).unwrap();
            let bans = (row.activation_bans.iter())
                .map(|ban| format!("{}/{:?}", ban.name.as_deref().unwrap_or("?"), ban.abilities));
            let got = bans.collect::<Vec<_>>().join("|");
            assert_eq!(got, if rhs == "-" { "" } else { rhs }, "{raw}");
        }
        "back" => {
            let want = match rhs {
                "-" => None,
                "targets" => Some(BackTo::Targets),
                "announcement" => Some(BackTo::Announcement),
                _ => panic!("{raw}"),
            };
            assert_eq!(g.next_test_decision().back, want, "{raw}");
        }
        "stopped" => {
            let seat = parse_u8(arg);
            let rows = g.observe_seat(seat).decision_context.unwrap().stopped;
            let cards = |list: &str| {
                let mut handles: Vec<_> = (resolve_card_list(g, list).into_iter())
                    .map(|c| g.handle_for(PlayerId(seat), g.obj(c)).unwrap())
                    .collect();
                handles.sort();
                handles
            };
            let want: Vec<_> = (rhs.split('|').filter(|row| *row != "-"))
                .map(|row| row.split_once('/').expect("cards/abilities"))
                .map(|(casts, abilities)| (cards(casts), cards(abilities)))
                .collect();
            let got = rows.into_iter().map(|row| (row.cards, row.abilities));
            assert_eq!(got.collect::<Vec<_>>(), want, "{raw}");
        }
        "offer_modes" | "offer_count" => {
            let d = g.next_test_decision();
            let n = [d.candidates.len(), d.mode_answers().len()][(key == "offer_modes") as usize];
            assert_eq!(n, parse_u32(rhs) as usize, "{raw}");
        }
        "x_max" => {
            let Shape::Number { max, .. } = g.next_test_decision().shape else {
                panic!("{raw}: no number is asked")
            };
            assert_eq!(
                max.map(|max| max.to_string()).unwrap_or("-".into()),
                rhs,
                "{raw}"
            );
        }
        "offer_submit" => {
            let mut next = g.fork();
            let player = next.req().player;
            let ctx = next.observe_seat(player.0).decision_context.unwrap();
            assert_eq!(ctx.submit.is_some(), parse_bool(rhs), "{raw}");
        }
        "offer_cost" => {
            let mut next = g.fork();
            let d = next.req();
            let (want_id, want_mana) = match rhs.split_once('=') {
                Some((id, m)) => (id.trim(), Some(parse_mana_cost(m))),
                None => (rhs, None),
            };
            let seen = next.observe_seat(d.player.0);
            let offered = seen.decision.unwrap().candidates;
            assert!(
                matches!(offered.as_slice(), [Candidate::CastOption { label, .. }]
                if names(label, want_id)),
                "{raw}: got {offered:?}"
            );
            let label = &seen.decision_context.unwrap().candidates[0];
            assert!(
                label.source.is_none() && want_mana.is_none_or(|m| label.mana.as_ref() == Some(&m))
            );
        }
        "offer_slot" => {
            let d = g.next_test_decision();
            let idx = parse_u32(arg) as usize;
            let needed = |rows: &Vec<Vec<u32>>| rows[idx].len() as u32;
            let offered = match &d.shape {
                Shape::Pick { slots, .. } => (slots[idx].min, slots[idx].max),
                Shape::Declare(p) => (p.default.as_ref().map_or(0, needed), p.rows[idx].most),
                other => panic!("{raw}: got {other:?}"),
            };
            let (min_s, max_s) = rhs.split_once("..").expect("min..max");
            assert_eq!(offered, (parse_u32(min_s), parse_u32(max_s)), "{raw}");
        }
        "has_offer" | "no_offer" => {
            let d = g.next_test_decision();
            let cand = parse_target_candidates(g, rhs).remove(0);
            let present = d.index(&cand).is_some();
            assert_eq!(present, key == "has_offer", "{raw}: {d:?}");
        }
        _ => return false,
    }
    true
}

#[track_caller]
pub(super) fn check_one(g: &Game, raw: &str) {
    let (lhs, rhs) = split_eq(raw);
    let (key, arg) = lhs.split_once(' ').unwrap_or((lhs, ""));
    let arg = arg.trim();
    if check_state(g, raw, key, arg, rhs)
        || check_characteristics(g, raw, key, arg, rhs)
        || check_view_and_stack(g, raw, key, arg, rhs)
        || check_offers(g, raw, key, arg, rhs)
    {
        return;
    }
    panic!("unknown expectation {raw:?}");
}

/// The first player who has `name`.
pub fn player_with(g: &Game, name: MarkName) -> Option<PlayerId> {
    let has = |row: &Player| row.marks.has(name);
    let seat = g.state.rules.players.iter().position(has)?;
    Some(PlayerId(seat as u8))
}
