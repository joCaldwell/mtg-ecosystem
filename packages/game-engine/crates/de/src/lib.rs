//! Non-generic JSON `Value` deserialization boundary attribute.
//!
//! `#[mtg_de::via_value]` (or `#[mtg_de::via_value(crate)]` inside `mtg-contracts`)
//! removes `Deserialize` from the item's `#[derive(...)]` and generates a
//! `serde::Deserialize` impl that:
//! 1. Reads any `D: serde::Deserializer` into a duplicate-rejecting
//!    `strict_value::StrictValue` (O(1) passthrough when already inside a
//!    `VerifiedValue` tree, so nested types never re-walk or re-allocate);
//! 2. Dispatches internally-tagged (`tag`), adjacently-tagged (`tag` + `content`),
//!    and `untagged` enums directly on `serde_json::Value` instead of
//!    `serde::private::de::content` (eliminating single-CGU LLVM explosions);
//! 3. Compiles concrete deserialization bodies once (`#[inline(never)]`) against
//!    the single `VerifiedValue` deserializer inside the defining crate.
use proc_macro::{Delimiter, Group, Ident, Punct, Spacing, Span, TokenStream, TokenTree};

#[proc_macro_attribute]
pub fn via_value(attr: TokenStream, item: TokenStream) -> TokenStream {
    let sv_path = parse_sv_path(attr);
    match expand(item, &sv_path) {
        Ok(ts) => ts,
        Err(msg) => {
            let escaped = format!("{msg:?}");
            format!("compile_error!({escaped});").parse().unwrap()
        }
    }
}

/// Replace derived `#[inline]` `PartialEq`, `Clone`, and `Debug` (and, with
/// `#[mtg_de::outline(serialize)]`, braced-struct `Serialize`) on concrete
/// non-`Copy` types with `#[inline(never)]` impls compiled once in the
/// defining crate. Small `Copy` types are left untouched so they stay inline.
#[proc_macro_attribute]
pub fn outline(attr: TokenStream, item: TokenStream) -> TokenStream {
    match expand_outline(attr, item) {
        Ok(ts) => ts,
        Err(msg) => {
            let escaped = format!("{msg:?}");
            format!("compile_error!({escaped});").parse().unwrap()
        }
    }
}

fn parse_sv_path(attr: TokenStream) -> String {
    let s = attr.to_string();
    let trimmed = s.trim();
    if trimmed == "crate" {
        "crate::strict_value".to_owned()
    } else if trimmed.is_empty() {
        "::mtg_contracts::strict_value".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn to_snake_case(variant: &str) -> String {
    let mut snake = String::new();
    for (i, ch) in variant.char_indices() {
        if i > 0 && ch.is_uppercase() {
            snake.push('_');
        }
        snake.push(ch.to_ascii_lowercase());
    }
    snake
}

fn apply_variant_rename_all(variant: &str, rule: Option<&str>) -> Result<String, String> {
    let ident = variant.trim_start_matches("r#");
    match rule {
        None => Ok(ident.to_owned()),
        Some("snake_case") => Ok(to_snake_case(ident)),
        Some(other) => Err(format!(
            "via_value: unsupported rename_all `{other}` (only `snake_case` on enum variants is supported)"
        )),
    }
}

#[derive(Clone)]
struct Attr {
    name: String,
    tokens: Vec<TokenTree>,
    inner: TokenStream,
}

fn flatten_invisible(stream: TokenStream) -> Vec<TokenTree> {
    let mut out = Vec::new();
    for tt in stream {
        match tt {
            TokenTree::Group(g) if g.delimiter() == Delimiter::None => {
                out.extend(flatten_invisible(g.stream()));
            }
            other => out.push(other),
        }
    }
    out
}

fn parse_attrs(tokens: &[TokenTree], pos: &mut usize) -> Vec<Attr> {
    let mut out = Vec::new();
    while *pos + 1 < tokens.len() {
        if let TokenTree::Punct(p) = &tokens[*pos]
            && p.as_char() == '#'
            && let TokenTree::Group(g) = &tokens[*pos + 1]
            && g.delimiter() == Delimiter::Bracket
        {
            let inner_tokens = flatten_invisible(g.stream());
            let name = match inner_tokens.first() {
                Some(TokenTree::Ident(id)) => id.to_string(),
                _ => String::new(),
            };
            let mut flattened_inner = TokenStream::new();
            flattened_inner.extend(inner_tokens);
            out.push(Attr {
                name,
                tokens: vec![tokens[*pos].clone(), tokens[*pos + 1].clone()],
                inner: flattened_inner,
            });
            *pos += 2;
            continue;
        }
        break;
    }
    out
}

fn split_top_level_commas(stream: TokenStream) -> Vec<Vec<TokenTree>> {
    let mut parts = Vec::new();
    let mut cur = Vec::new();
    let mut angle = 0usize;
    for tt in stream {
        match &tt {
            TokenTree::Punct(p) if p.as_char() == '<' => {
                angle += 1;
                cur.push(tt);
            }
            TokenTree::Punct(p) if p.as_char() == '>' => {
                angle = angle.saturating_sub(1);
                cur.push(tt);
            }
            TokenTree::Punct(p) if p.as_char() == ',' && angle == 0 => {
                parts.push(std::mem::take(&mut cur));
            }
            _ => cur.push(tt),
        }
    }
    if !cur.is_empty() {
        parts.push(cur);
    }
    parts
}

fn is_derive_path(joined: &str, name: &str) -> bool {
    joined == name || joined.ends_with(&format!("::{name}"))
}

fn has_derive(outer_attrs: &[Attr], name: &str) -> bool {
    for attr in outer_attrs {
        if attr.name != "derive" {
            continue;
        }
        let inner = flatten_invisible(attr.inner.clone());
        if inner.len() == 2
            && let TokenTree::Group(g) = &inner[1]
        {
            for part in split_top_level_commas(g.stream()) {
                let joined: String = part
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("");
                if is_derive_path(&joined, name) {
                    return true;
                }
            }
        }
    }
    false
}

#[derive(Default, Clone, Copy)]
struct StripDerives {
    deserialize: bool,
    partial_eq: bool,
    clone: bool,
    debug: bool,
    serialize: bool,
}

fn strip_from_derive(attr: &Attr, strip: StripDerives) -> Option<Option<TokenStream>> {
    let inner: Vec<TokenTree> = attr.inner.clone().into_iter().collect();
    if inner.len() != 2 {
        return None;
    }
    let TokenTree::Ident(id) = &inner[0] else {
        return None;
    };
    if id.to_string() != "derive" {
        return None;
    }
    let TokenTree::Group(g) = &inner[1] else {
        return None;
    };
    let parts = split_top_level_commas(g.stream());
    let mut kept = Vec::new();
    for part in parts {
        let joined: String = part
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("");
        if (strip.deserialize && is_derive_path(&joined, "Deserialize"))
            || (strip.partial_eq && is_derive_path(&joined, "PartialEq"))
            || (strip.clone && is_derive_path(&joined, "Clone"))
            || (strip.debug && is_derive_path(&joined, "Debug"))
            || (strip.serialize && is_derive_path(&joined, "Serialize"))
        {
            continue;
        }
        kept.push(part);
    }
    if kept.is_empty() {
        return Some(None);
    }
    let mut inner_out = TokenStream::new();
    for (idx, part) in kept.into_iter().enumerate() {
        if idx > 0 {
            inner_out.extend(std::iter::once(TokenTree::Punct(Punct::new(
                ',',
                Spacing::Alone,
            ))));
        }
        inner_out.extend(part);
    }
    let mut bracket_inner = TokenStream::new();
    bracket_inner.extend(std::iter::once(TokenTree::Ident(Ident::new(
        "derive",
        Span::call_site(),
    ))));
    bracket_inner.extend(std::iter::once(TokenTree::Group(Group::new(
        Delimiter::Parenthesis,
        inner_out,
    ))));
    let mut out = TokenStream::new();
    out.extend(std::iter::once(TokenTree::Punct(Punct::new(
        '#',
        Spacing::Alone,
    ))));
    out.extend(std::iter::once(TokenTree::Group(Group::new(
        Delimiter::Bracket,
        bracket_inner,
    ))));
    Some(Some(out))
}

#[derive(Default)]
struct SerdeMeta {
    tag: Option<String>,
    content: Option<String>,
    untagged: bool,
    transparent: bool,
    has_default: bool,
    default_fn: Option<String>,
    rename_all: Option<String>,
    rename: Option<String>,
    aliases: Vec<String>,
    deserialize_with: Option<String>,
    deny_unknown_fields: bool,
    bound_empty: bool,
    deserialize_bound: Option<String>,
    skip_serializing: bool,
    skip_serializing_if: Option<String>,
    serialize_with: Option<String>,
    unsupported: Option<String>,
}

impl SerdeMeta {
    fn first_de_attr(&self) -> Option<&'static str> {
        if self.tag.is_some() {
            Some("tag")
        } else if self.content.is_some() {
            Some("content")
        } else if self.untagged {
            Some("untagged")
        } else if self.transparent {
            Some("transparent")
        } else if self.default_fn.is_some() {
            Some("default = \"...\"")
        } else if self.has_default {
            Some("default")
        } else if self.rename_all.is_some() {
            Some("rename_all")
        } else if self.rename.is_some() {
            Some("rename")
        } else if !self.aliases.is_empty() {
            Some("alias")
        } else if self.deserialize_with.is_some() {
            Some("deserialize_with")
        } else if self.deny_unknown_fields {
            Some("deny_unknown_fields")
        } else if self.bound_empty || self.deserialize_bound.is_some() {
            Some("bound")
        } else {
            None
        }
    }

    fn note_unsupported(&mut self, name: String) {
        if self.unsupported.is_none() {
            self.unsupported = Some(name);
        }
    }
}

/// Parse a plain double-quoted Rust string literal with no escape sequences.
/// Raw strings and escaped strings are rejected so literals can never be
/// silently misread.
fn unquote_plain_string_literal(tt: &TokenTree) -> Result<String, &'static str> {
    let s = tt.to_string();
    if !(s.starts_with('"') && s.ends_with('"') && s.len() >= 2) {
        return Err(
            "expected plain quoted string literal (raw/non-string literals are unsupported)",
        );
    }
    let inner = &s[1..s.len() - 1];
    if inner.contains('\\') {
        return Err("escaped string literals are unsupported");
    }
    Ok(inner.to_owned())
}

fn parse_serde_meta(attrs: &[Attr]) -> SerdeMeta {
    let mut meta = SerdeMeta::default();
    for attr in attrs {
        if attr.name != "serde" {
            continue;
        }
        let inner: Vec<TokenTree> = attr.inner.clone().into_iter().collect();
        if inner.len() != 2 {
            meta.note_unsupported("serde(...)".to_owned());
            continue;
        }
        let TokenTree::Group(g) = &inner[1] else {
            meta.note_unsupported("serde(...)".to_owned());
            continue;
        };
        for item in split_top_level_commas(g.stream()) {
            if item.is_empty() {
                continue;
            }
            let key = item[0].to_string();
            if item.len() == 1 {
                match key.as_str() {
                    "deny_unknown_fields" => meta.deny_unknown_fields = true,
                    "untagged" => meta.untagged = true,
                    "transparent" => meta.transparent = true,
                    "default" => meta.has_default = true,
                    "skip_serializing" => meta.skip_serializing = true,
                    _ => meta.note_unsupported(key),
                }
            } else if item.len() == 3 && item[1].to_string() == "=" {
                if matches!(key.as_str(), "skip_serializing_if" | "serialize_with") {
                    if let Ok(val) = unquote_plain_string_literal(&item[2]) {
                        if key == "skip_serializing_if" {
                            meta.skip_serializing_if = Some(val);
                        } else {
                            meta.serialize_with = Some(val);
                        }
                    } else {
                        meta.note_unsupported(key);
                    }
                    continue;
                }
                match unquote_plain_string_literal(&item[2]) {
                    Ok(val) => match key.as_str() {
                        "tag" => meta.tag = Some(val),
                        "content" => meta.content = Some(val),
                        "rename_all" => meta.rename_all = Some(val),
                        "rename" => meta.rename = Some(val),
                        "alias" => meta.aliases.push(val),
                        "default" => {
                            meta.has_default = true;
                            meta.default_fn = Some(val);
                        }
                        "deserialize_with" => meta.deserialize_with = Some(val),
                        "bound" => {
                            if val.trim().is_empty() {
                                meta.bound_empty = true;
                            } else {
                                meta.deserialize_bound = Some(val);
                            }
                        }
                        _ => meta.note_unsupported(key),
                    },
                    Err(reason) => meta.note_unsupported(format!("{key} ({reason})")),
                }
            } else if item.len() == 2
                && key == "bound"
                && let TokenTree::Group(bg) = &item[1]
            {
                for sub in split_top_level_commas(bg.stream()) {
                    if sub.is_empty() {
                        continue;
                    }
                    if sub.len() == 3
                        && sub[1].to_string() == "="
                        && sub[0].to_string() == "serialize"
                    {
                        continue;
                    }
                    if sub.len() == 3
                        && sub[0].to_string() == "deserialize"
                        && sub[1].to_string() == "="
                    {
                        match unquote_plain_string_literal(&sub[2]) {
                            Ok(val) => {
                                if val.trim().is_empty() {
                                    meta.bound_empty = true;
                                } else {
                                    meta.deserialize_bound = Some(val);
                                }
                            }
                            Err(reason) => {
                                meta.note_unsupported(format!("bound(deserialize) ({reason})"));
                            }
                        }
                    } else {
                        meta.note_unsupported(format!("bound({})", sub[0]));
                    }
                }
            } else {
                meta.note_unsupported(key);
            }
        }
    }
    meta
}

fn keep_cfg_attrs(attrs: &[Attr]) -> TokenStream {
    let mut out = TokenStream::new();
    for attr in attrs {
        if attr.name == "cfg" {
            out.extend(attr.tokens.clone());
        }
    }
    out
}

fn skip_visibility(tokens: &[TokenTree], pos: &mut usize) {
    if *pos < tokens.len() && tokens[*pos].to_string() == "pub" {
        *pos += 1;
        if *pos < tokens.len()
            && let TokenTree::Group(g) = &tokens[*pos]
            && g.delimiter() == Delimiter::Parenthesis
        {
            *pos += 1;
        }
    }
}

struct GenericsInfo {
    impl_params: Vec<Vec<TokenTree>>,
    type_args: Vec<Ident>,
    where_clause: Vec<TokenTree>,
}

fn parse_generics(tokens: &[TokenTree], pos: &mut usize) -> Result<GenericsInfo, String> {
    let mut impl_params = Vec::new();
    let mut type_args = Vec::new();
    if *pos < tokens.len()
        && let TokenTree::Punct(p) = &tokens[*pos]
        && p.as_char() == '<'
    {
        *pos += 1;
        let mut depth = 1usize;
        let mut cur = Vec::new();
        while *pos < tokens.len() && depth > 0 {
            let tt = &tokens[*pos];
            *pos += 1;
            match tt {
                TokenTree::Punct(p) if p.as_char() == '<' => {
                    depth += 1;
                    cur.push(tt.clone());
                }
                TokenTree::Punct(p) if p.as_char() == '>' => {
                    depth -= 1;
                    if depth > 0 {
                        cur.push(tt.clone());
                    }
                }
                TokenTree::Punct(p) if p.as_char() == ',' && depth == 1 => {
                    if !cur.is_empty() {
                        push_param(&mut impl_params, &mut type_args, std::mem::take(&mut cur))?;
                    }
                }
                _ => cur.push(tt.clone()),
            }
        }
        if !cur.is_empty() {
            push_param(&mut impl_params, &mut type_args, cur)?;
        }
    }
    Ok(GenericsInfo {
        impl_params,
        type_args,
        where_clause: Vec::new(),
    })
}

fn push_param(
    impl_params: &mut Vec<Vec<TokenTree>>,
    type_args: &mut Vec<Ident>,
    param: Vec<TokenTree>,
) -> Result<(), String> {
    let mut stripped = Vec::new();
    let mut angle = 0usize;
    for tt in param {
        match &tt {
            TokenTree::Punct(p) if p.as_char() == '<' => {
                angle += 1;
                stripped.push(tt);
            }
            TokenTree::Punct(p) if p.as_char() == '>' => {
                angle = angle.saturating_sub(1);
                stripped.push(tt);
            }
            TokenTree::Punct(p) if p.as_char() == '=' && angle == 0 => break,
            _ => stripped.push(tt),
        }
    }
    let Some(TokenTree::Ident(id)) = stripped.first() else {
        return Err("via_value: only type parameters are supported in generics".into());
    };
    if id.to_string() == "const" {
        return Err("via_value: const generics are not supported".into());
    }
    type_args.push(id.clone());
    impl_params.push(stripped);
    Ok(())
}

fn parse_where_clause(tokens: &[TokenTree], pos: &mut usize) -> Vec<TokenTree> {
    let mut out = Vec::new();
    if *pos < tokens.len() && tokens[*pos].to_string() == "where" {
        *pos += 1;
        while *pos < tokens.len() {
            if let TokenTree::Group(g) = &tokens[*pos]
                && g.delimiter() == Delimiter::Brace
            {
                break;
            }
            if let TokenTree::Punct(p) = &tokens[*pos]
                && p.as_char() == ';'
            {
                break;
            }
            out.push(tokens[*pos].clone());
            *pos += 1;
        }
    }
    out
}

fn ts_to_string(tokens: &[TokenTree]) -> String {
    let mut ts = TokenStream::new();
    ts.extend(tokens.iter().cloned());
    ts.to_string()
}

fn has_serde_consumer_derive(outer_attrs: &[Attr]) -> bool {
    for attr in outer_attrs {
        if attr.name != "derive" {
            continue;
        }
        let inner = flatten_invisible(attr.inner.clone());
        if inner.len() == 2
            && let TokenTree::Group(g) = &inner[1]
        {
            for part in split_top_level_commas(g.stream()) {
                let joined: String = part
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("");
                if joined.ends_with("Serialize") || joined.ends_with("JsonSchema") {
                    return true;
                }
            }
        }
    }
    false
}

fn strip_serde_attrs_deep(tokens: &[TokenTree]) -> TokenStream {
    let mut out = TokenStream::new();
    let mut i = 0;
    while i < tokens.len() {
        if i + 1 < tokens.len()
            && let TokenTree::Punct(p) = &tokens[i]
            && p.as_char() == '#'
            && let TokenTree::Group(g) = &tokens[i + 1]
            && g.delimiter() == Delimiter::Bracket
        {
            let inner = flatten_invisible(g.stream());
            if matches!(inner.first(), Some(TokenTree::Ident(id)) if id.to_string() == "serde") {
                i += 2;
                continue;
            }
        }
        match &tokens[i] {
            TokenTree::Group(g) => {
                let sub = flatten_invisible(g.stream());
                let mut ng = Group::new(g.delimiter(), strip_serde_attrs_deep(&sub));
                ng.set_span(g.span());
                out.extend(std::iter::once(TokenTree::Group(ng)));
            }
            other => out.extend(std::iter::once(other.clone())),
        }
        i += 1;
    }
    out
}

fn expand(item: TokenStream, sv_path: &str) -> Result<TokenStream, String> {
    let tokens = flatten_invisible(item);
    let mut pos = 0;
    let outer_attrs = parse_attrs(&tokens, &mut pos);
    let serde_meta = parse_serde_meta(&outer_attrs);
    let keep_serde = has_serde_consumer_derive(&outer_attrs);

    let item_start = pos;
    skip_visibility(&tokens, &mut pos);
    let kind = tokens
        .get(pos)
        .map(ToString::to_string)
        .ok_or("via_value: unexpected end of item")?;
    pos += 1;
    let name = match tokens.get(pos) {
        Some(TokenTree::Ident(id)) => id.clone(),
        _ => return Err("via_value: expected item name".into()),
    };
    pos += 1;

    let mut generics = parse_generics(&tokens, &mut pos)?;
    generics.where_clause = parse_where_clause(&tokens, &mut pos);

    // Outline PartialEq and Clone on concrete non-Copy items with no inner #[cfg]
    // so derived #[inline] bodies are compiled once in their defining crate instead
    // of copied into dozens of CGUs in downstream crates.
    let can_outline_traits = generics.type_args.is_empty()
        && !has_derive(&outer_attrs, "Copy")
        && !tokens_have_cfg(&tokens[pos..]);
    let outline_peq = can_outline_traits && has_derive(&outer_attrs, "PartialEq");
    let outline_clone = can_outline_traits && has_derive(&outer_attrs, "Clone");

    let mut orig_out = TokenStream::new();
    let strip = StripDerives {
        deserialize: true,
        partial_eq: outline_peq,
        clone: outline_clone,
        debug: false,
        serialize: false,
    };
    for attr in &outer_attrs {
        if let Some(rewritten) = strip_from_derive(attr, strip) {
            if let Some(ts) = rewritten {
                orig_out.extend(ts);
            }
        } else if keep_serde || attr.name != "serde" {
            orig_out.extend(attr.tokens.clone());
        }
    }
    if keep_serde {
        orig_out.extend(tokens[item_start..].iter().cloned());
    } else {
        orig_out.extend(strip_serde_attrs_deep(&tokens[item_start..]));
    }

    validate_container_meta(&kind, &name, &generics, &serde_meta)?;

    let generated = match kind.as_str() {
        "enum" if serde_meta.tag.is_some() && serde_meta.content.is_none() => {
            let Some(TokenTree::Group(body)) = tokens.get(pos) else {
                return Err(format!("via_value: expected enum body for {name}"));
            };
            expand_tagged_enum(&name, &generics, &serde_meta, body.stream(), sv_path)?
        }
        "enum" if serde_meta.tag.is_some() && serde_meta.content.is_some() => {
            let Some(TokenTree::Group(body)) = tokens.get(pos) else {
                return Err(format!("via_value: expected enum body for {name}"));
            };
            expand_adjacent_enum(&name, &generics, &serde_meta, body.stream(), sv_path)?
        }
        "enum" if serde_meta.untagged => {
            let Some(TokenTree::Group(body)) = tokens.get(pos) else {
                return Err(format!("via_value: expected enum body for {name}"));
            };
            expand_untagged_enum(&name, &generics, &serde_meta, body.stream(), sv_path)?
        }
        "struct" => {
            if !generics.type_args.is_empty() {
                return Err(format!("via_value: generic struct {name} is not supported"));
            }
            expand_remote_struct(&name, &serde_meta, &tokens[pos..], sv_path)?
        }
        "enum" => {
            if !generics.type_args.is_empty() {
                return Err(format!(
                    "via_value: generic externally-tagged enum {name} is not supported"
                ));
            }
            expand_remote_enum(&name, &serde_meta, &tokens[pos..], sv_path)?
        }
        other => return Err(format!("via_value: unsupported item kind `{other}`")),
    };

    orig_out.extend(generated);
    if outline_peq || outline_clone {
        let outlined = emit_outline_traits(
            &kind,
            &name,
            &serde_meta,
            &tokens[pos..],
            OutlineFlags {
                partial_eq: outline_peq,
                clone: outline_clone,
                debug: false,
                serialize: false,
            },
        )?;
        orig_out.extend(outlined);
    }
    Ok(orig_out)
}

fn expand_outline(attr: TokenStream, item: TokenStream) -> Result<TokenStream, String> {
    let attr_str = attr.to_string();
    let want_serialize = match attr_str.trim() {
        "" => false,
        "serialize" => true,
        other => return Err(format!("outline: unsupported argument `{other}`")),
    };
    let tokens = flatten_invisible(item);
    let mut pos = 0;
    let outer_attrs = parse_attrs(&tokens, &mut pos);
    let serde_meta = parse_serde_meta(&outer_attrs);

    let item_start = pos;
    skip_visibility(&tokens, &mut pos);
    let kind = tokens
        .get(pos)
        .map(ToString::to_string)
        .ok_or("outline: unexpected end of item")?;
    pos += 1;
    let name = match tokens.get(pos) {
        Some(TokenTree::Ident(id)) => id.clone(),
        _ => return Err("outline: expected item name".into()),
    };
    pos += 1;

    let mut generics = parse_generics(&tokens, &mut pos)?;
    generics.where_clause = parse_where_clause(&tokens, &mut pos);

    let can_outline = generics.type_args.is_empty()
        && !has_derive(&outer_attrs, "Copy")
        && !tokens_have_cfg(&tokens[pos..]);
    let flags = OutlineFlags {
        partial_eq: can_outline && has_derive(&outer_attrs, "PartialEq"),
        clone: can_outline && has_derive(&outer_attrs, "Clone"),
        debug: can_outline && has_derive(&outer_attrs, "Debug"),
        serialize: want_serialize
            && can_outline
            && kind == "struct"
            && has_derive(&outer_attrs, "Serialize"),
    };

    let strip = StripDerives {
        deserialize: false,
        partial_eq: flags.partial_eq,
        clone: flags.clone,
        debug: flags.debug,
        serialize: flags.serialize,
    };
    let keep_serde = has_derive(&outer_attrs, "Deserialize")
        || has_derive(&outer_attrs, "JsonSchema")
        || (has_derive(&outer_attrs, "Serialize") && !flags.serialize);

    let mut orig_out = TokenStream::new();
    for attr in &outer_attrs {
        if let Some(rewritten) = strip_from_derive(attr, strip) {
            if let Some(ts) = rewritten {
                orig_out.extend(ts);
            }
        } else if keep_serde || attr.name != "serde" {
            orig_out.extend(attr.tokens.clone());
        }
    }
    if keep_serde {
        orig_out.extend(tokens[item_start..].iter().cloned());
    } else {
        orig_out.extend(strip_serde_attrs_deep(&tokens[item_start..]));
    }

    if flags.any() {
        let outlined = emit_outline_traits(&kind, &name, &serde_meta, &tokens[pos..], flags)?;
        orig_out.extend(outlined);
    }
    Ok(orig_out)
}

struct GenericsStrings {
    is_generic: bool,
    fn_generics: String,
    impl_generics: String,
    type_args: String,
    where_str: String,
    inline_attr: &'static str,
}

fn generics_strings(generics: &GenericsInfo, serde_meta: &SerdeMeta) -> GenericsStrings {
    let is_generic = !generics.type_args.is_empty();
    let impl_params_str = if is_generic {
        generics
            .impl_params
            .iter()
            .map(|p| ts_to_string(p))
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        String::new()
    };
    let raw_args = generics
        .type_args
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let type_args = if is_generic {
        format!("<{raw_args}>")
    } else {
        String::new()
    };
    let fn_generics = if is_generic {
        format!("<'__de, {impl_params_str}>")
    } else {
        String::new()
    };
    let impl_generics = if is_generic {
        format!("<'__de, {impl_params_str}>")
    } else {
        "<'__de>".to_owned()
    };
    let where_str = build_where_bounds(generics, serde_meta, "'__de");
    GenericsStrings {
        is_generic,
        fn_generics,
        impl_generics,
        type_args,
        where_str,
        inline_attr: if is_generic { "" } else { "#[inline(never)]" },
    }
}

fn build_de_bound_list(generics: &GenericsInfo, serde_meta: &SerdeMeta, lt: &str) -> String {
    if let Some(bound) = &serde_meta.deserialize_bound {
        bound.replace("'de", lt)
    } else if serde_meta.bound_empty {
        String::new()
    } else {
        generics
            .type_args
            .iter()
            .map(|arg| format!("{arg}: ::serde::Deserialize<{lt}>"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn build_where_bounds(generics: &GenericsInfo, serde_meta: &SerdeMeta, lt: &str) -> String {
    let mut clauses = Vec::new();
    if !generics.where_clause.is_empty() {
        let w = ts_to_string(&generics.where_clause);
        let w = w.trim().trim_end_matches(',');
        if !w.is_empty() {
            clauses.push(w.to_owned());
        }
    }
    let de_bounds = build_de_bound_list(generics, serde_meta, lt);
    if !de_bounds.is_empty() {
        clauses.push(de_bounds);
    }
    if clauses.is_empty() {
        String::new()
    } else {
        format!("where {}", clauses.join(", "))
    }
}

struct ParsedField {
    name: String,
    ty: String,
    meta: SerdeMeta,
    has_cfg: bool,
}

enum VariantBody {
    Unit,
    Struct { fields: Vec<ParsedField> },
    Tuple(Vec<(String, SerdeMeta, bool)>),
}

struct ParsedVariant {
    name: Ident,
    meta: SerdeMeta,
    cfg_prefix: String,
    body: VariantBody,
}

fn tokens_have_cfg(tokens: &[TokenTree]) -> bool {
    let mut i = 0;
    while i < tokens.len() {
        if i + 1 < tokens.len()
            && let TokenTree::Punct(p) = &tokens[i]
            && p.as_char() == '#'
            && let TokenTree::Group(g) = &tokens[i + 1]
            && g.delimiter() == Delimiter::Bracket
        {
            let inner = flatten_invisible(g.stream());
            if matches!(inner.first(), Some(TokenTree::Ident(id)) if id.to_string() == "cfg") {
                return true;
            }
        }
        if let TokenTree::Group(g) = &tokens[i] {
            let sub = flatten_invisible(g.stream());
            if tokens_have_cfg(&sub) {
                return true;
            }
        }
        i += 1;
    }
    false
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EnumMode {
    External,
    InternalTag,
    Adjacent,
    Untagged,
}

fn validate_container_meta(
    kind: &str,
    name: &Ident,
    generics: &GenericsInfo,
    meta: &SerdeMeta,
) -> Result<(), String> {
    if let Some(attr) = &meta.unsupported {
        return Err(format!(
            "via_value({name}): unsupported serde attribute `{attr}`"
        ));
    }
    if meta.rename.is_some() {
        return Err(format!(
            "via_value({name}): container-level `rename` is not supported"
        ));
    }
    if !meta.aliases.is_empty() {
        return Err(format!(
            "via_value({name}): container-level `alias` is not supported"
        ));
    }
    if meta.deserialize_with.is_some() {
        return Err(format!(
            "via_value({name}): container-level `deserialize_with` is not supported"
        ));
    }
    if (meta.bound_empty || meta.deserialize_bound.is_some()) && generics.type_args.is_empty() {
        return Err(format!(
            "via_value({name}): `bound` is only supported on generic enums"
        ));
    }
    match kind {
        "enum" => {
            if meta.transparent {
                return Err(format!(
                    "via_value({name}): `transparent` is not supported on enums"
                ));
            }
            if meta.has_default || meta.default_fn.is_some() {
                return Err(format!(
                    "via_value({name}): container-level `default` is not supported on enums"
                ));
            }
            if meta.content.is_some() && meta.tag.is_none() {
                return Err(format!("via_value({name}): `content` requires `tag`"));
            }
            if meta.untagged && (meta.tag.is_some() || meta.content.is_some()) {
                return Err(format!(
                    "via_value({name}): `untagged` cannot be combined with `tag` or `content`"
                ));
            }
            if meta.untagged && meta.rename_all.is_some() {
                return Err(format!(
                    "via_value({name}): `rename_all` is not supported on untagged enums"
                ));
            }
            if let Some(rule) = &meta.rename_all
                && rule != "snake_case"
            {
                return Err(format!(
                    "via_value({name}): unsupported `rename_all = \"{rule}\"` (only `snake_case` on enum variants is supported)"
                ));
            }
        }
        "struct" => {
            if meta.tag.is_some() {
                return Err(format!(
                    "via_value({name}): `tag` is not supported on structs"
                ));
            }
            if meta.content.is_some() {
                return Err(format!(
                    "via_value({name}): `content` is not supported on structs"
                ));
            }
            if meta.untagged {
                return Err(format!(
                    "via_value({name}): `untagged` is not supported on structs"
                ));
            }
            if meta.default_fn.is_some() {
                return Err(format!(
                    "via_value({name}): container-level `default = \"...\"` is not supported"
                ));
            }
            if let Some(rule) = &meta.rename_all {
                return Err(format!(
                    "via_value({name}): struct-level `rename_all = \"{rule}\"` is not supported"
                ));
            }
            if meta.transparent && (meta.deny_unknown_fields || meta.has_default) {
                let attr = if meta.deny_unknown_fields {
                    "deny_unknown_fields"
                } else {
                    "default"
                };
                return Err(format!(
                    "via_value({name}): `transparent` cannot be combined with `{attr}`"
                ));
            }
        }
        _ => {}
    }
    Ok(())
}

fn validate_named_fields(ctx: &str, fields: &[ParsedField]) -> Result<(), String> {
    for f in fields {
        let fname = &f.name;
        if f.has_cfg {
            return Err(format!(
                "via_value({ctx}.{fname}): `#[cfg]` on fields is not supported"
            ));
        }
        if let Some(attr) = &f.meta.unsupported {
            return Err(format!(
                "via_value({ctx}.{fname}): unsupported serde attribute `{attr}`"
            ));
        }
        for (bad, label) in [
            (f.meta.tag.is_some(), "tag"),
            (f.meta.content.is_some(), "content"),
            (f.meta.untagged, "untagged"),
            (f.meta.transparent, "transparent"),
            (f.meta.rename_all.is_some(), "rename_all"),
            (f.meta.deny_unknown_fields, "deny_unknown_fields"),
            (
                f.meta.bound_empty || f.meta.deserialize_bound.is_some(),
                "bound",
            ),
        ] {
            if bad {
                return Err(format!(
                    "via_value({ctx}.{fname}): serde attribute `{label}` is not supported on fields"
                ));
            }
        }
    }
    Ok(())
}

fn validate_tuple_fields(
    ctx: &str,
    fields: &[(String, SerdeMeta, bool)],
    allow_empty: bool,
) -> Result<(), String> {
    if !allow_empty && fields.is_empty() {
        return Err(format!(
            "via_value({ctx}): empty tuple struct/variant `()` is not supported"
        ));
    }
    for (idx, (_, meta, has_cfg)) in fields.iter().enumerate() {
        if *has_cfg {
            return Err(format!(
                "via_value({ctx}.{idx}): `#[cfg]` on tuple fields is not supported"
            ));
        }
        if let Some(attr) = &meta.unsupported {
            return Err(format!(
                "via_value({ctx}.{idx}): unsupported serde attribute `{attr}`"
            ));
        }
        if let Some(attr) = meta.first_de_attr() {
            return Err(format!(
                "via_value({ctx}.{idx}): serde attribute `{attr}` is not supported on tuple fields"
            ));
        }
    }
    Ok(())
}

fn validate_variant_meta(name: &Ident, v: &ParsedVariant, mode: EnumMode) -> Result<(), String> {
    let vn = &v.name;
    let m = &v.meta;
    if let Some(attr) = &m.unsupported {
        return Err(format!(
            "via_value({name}::{vn}): unsupported serde attribute `{attr}` on variant"
        ));
    }
    for (bad, label) in [
        (m.tag.is_some(), "tag"),
        (m.content.is_some(), "content"),
        (m.transparent, "transparent"),
        (m.has_default || m.default_fn.is_some(), "default"),
        (m.bound_empty || m.deserialize_bound.is_some(), "bound"),
        (m.rename_all.is_some(), "rename_all"),
    ] {
        if bad {
            return Err(format!(
                "via_value({name}::{vn}): serde attribute `{label}` is not supported on variants"
            ));
        }
    }
    if m.untagged && mode != EnumMode::InternalTag {
        return Err(format!(
            "via_value({name}::{vn}): variant-level `untagged` is only supported on internally-tagged enums"
        ));
    }
    if (mode == EnumMode::Untagged || m.untagged) && (m.rename.is_some() || !m.aliases.is_empty()) {
        let attr = if m.rename.is_some() {
            "rename"
        } else {
            "alias"
        };
        return Err(format!(
            "via_value({name}::{vn}): `{attr}` is not supported on untagged variants"
        ));
    }
    if m.deserialize_with.is_some()
        && !(mode == EnumMode::InternalTag && !m.untagged && matches!(v.body, VariantBody::Unit))
    {
        return Err(format!(
            "via_value({name}::{vn}): variant-level `deserialize_with` is only supported on unit variants of internally-tagged enums"
        ));
    }
    if m.deny_unknown_fields && !matches!(v.body, VariantBody::Struct { .. }) {
        return Err(format!(
            "via_value({name}::{vn}): `deny_unknown_fields` is only supported on struct variants"
        ));
    }
    if let VariantBody::Tuple(fields) = &v.body {
        validate_tuple_fields(&format!("{name}::{vn}"), fields, false)?;
    }
    Ok(())
}

fn emit_direct_map_body(
    map_var: &str,
    ctor: &str,
    fields: &[ParsedField],
    deny_unknown: bool,
    container_default: bool,
    sv_path: &str,
    de_lt: &str,
    type_args: &str,
) -> Result<String, String> {
    let mut stmts = String::new();
    let mut expected_keys = Vec::with_capacity(fields.len());
    for f in fields {
        let key = if let Some(r) = &f.meta.rename {
            r.clone()
        } else {
            f.name.trim_start_matches("r#").to_owned()
        };
        expected_keys.push(format!("{key:?}"));
        let raw_lookup = if f.meta.aliases.is_empty() {
            format!("let __raw = {map_var}.remove({key:?});\n")
        } else {
            let aliases: Vec<String> = f.meta.aliases.iter().map(|a| format!("{a:?}")).collect();
            format!(
                "let mut __raw = {map_var}.remove({key:?});\n\
                for __alias in [{aliases}] {{\n\
                    if let ::core::option::Option::Some(__v) = {map_var}.remove(__alias) {{\n\
                        if __raw.is_some() {{\n\
                            return ::core::result::Result::Err(::serde::de::Error::duplicate_field({key:?}));\n\
                        }}\n\
                        __raw = ::core::option::Option::Some(__v);\n\
                    }}\n\
                }}\n",
                aliases = aliases.join(", ")
            )
        };
        let de_present = if let Some(de_fn) = &f.meta.deserialize_with {
            format!("{de_fn}({sv_path}::VerifiedValue(__v))?")
        } else {
            format!(
                "<{} as ::serde::Deserialize{de_lt}>::deserialize({sv_path}::VerifiedValue(__v))?",
                f.ty
            )
        };
        let fname = &f.name;
        let fty = &f.ty;
        if container_default {
            stmts.push_str(&format!(
                "{raw_lookup}\
                let {fname}: ::core::option::Option<{fty}> = match __raw {{\n\
                    ::core::option::Option::Some(__v) => ::core::option::Option::Some({de_present}),\n\
                    ::core::option::Option::None => ::core::option::Option::None,\n\
                }};\n"
            ));
        } else {
            let missing_arm = if let Some(def_fn) = &f.meta.default_fn {
                format!("{def_fn}()")
            } else if f.meta.has_default {
                "::core::default::Default::default()".to_owned()
            } else if f.meta.deserialize_with.is_some() {
                format!(
                    "return ::core::result::Result::Err(::serde::de::Error::missing_field({key:?}))"
                )
            } else {
                format!(
                    "<{fty} as ::serde::Deserialize{de_lt}>::deserialize({sv_path}::MissingField({key:?}))?"
                )
            };
            stmts.push_str(&format!(
                "{raw_lookup}\
                let {fname}: {fty} = match __raw {{\n\
                    ::core::option::Option::Some(__v) => {de_present},\n\
                    ::core::option::Option::None => {missing_arm},\n\
                }};\n"
            ));
        }
    }
    if deny_unknown {
        let expected_arr = expected_keys.join(", ");
        stmts.push_str(&format!(
            "{sv_path}::reject_unknown_fields(&{map_var}, &[{expected_arr}])?;\n"
        ));
    }
    if container_default && !fields.is_empty() {
        let any_none = fields
            .iter()
            .map(|f| format!("{}.is_none()", f.name))
            .collect::<Vec<_>>()
            .join(" || ");
        let with_def = fields
            .iter()
            .map(|f| {
                if let Some(def_fn) = &f.meta.default_fn {
                    format!("{}: {}.unwrap_or_else({def_fn})", f.name, f.name)
                } else if f.meta.has_default {
                    format!("{}: {}.unwrap_or_default()", f.name, f.name)
                } else {
                    format!("{}: {}.unwrap_or(__def.{})", f.name, f.name, f.name)
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        let all_some = fields
            .iter()
            .map(|f| format!("{}: {}.unwrap()", f.name, f.name))
            .collect::<Vec<_>>()
            .join(", ");
        stmts.push_str(&format!(
            "if {any_none} {{\n\
                let __def = <{ctor}{type_args} as ::core::default::Default>::default();\n\
                ::core::result::Result::Ok({ctor} {{ {with_def} }})\n\
            }} else {{\n\
                ::core::result::Result::Ok({ctor} {{ {all_some} }})\n\
            }}"
        ));
    } else {
        let pat_fields = fields
            .iter()
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        stmts.push_str(&format!(
            "::core::result::Result::Ok({ctor} {{ {pat_fields} }})"
        ));
    }
    Ok(stmts)
}

fn parse_variants(enum_name: &Ident, body: TokenStream) -> Result<Vec<ParsedVariant>, String> {
    let tokens = flatten_invisible(body);
    let mut pos = 0;
    let mut out = Vec::new();
    while pos < tokens.len() {
        let v_attrs = parse_attrs(&tokens, &mut pos);
        if pos >= tokens.len() {
            break;
        }
        let v_name = match &tokens[pos] {
            TokenTree::Ident(id) => id.clone(),
            other => {
                return Err(format!(
                    "via_value({enum_name}): expected variant name, got {other}"
                ));
            }
        };
        pos += 1;
        let meta = parse_serde_meta(&v_attrs);
        let cfg_prefix = keep_cfg_attrs(&v_attrs).to_string();
        let v_body = if pos < tokens.len()
            && let TokenTree::Group(g) = &tokens[pos]
            && g.delimiter() == Delimiter::Brace
        {
            pos += 1;
            let fields = parse_struct_fields(g.stream())?;
            VariantBody::Struct { fields }
        } else if pos < tokens.len()
            && let TokenTree::Group(g) = &tokens[pos]
            && g.delimiter() == Delimiter::Parenthesis
        {
            pos += 1;
            VariantBody::Tuple(parse_tuple_fields(g.stream())?)
        } else {
            VariantBody::Unit
        };
        out.push(ParsedVariant {
            name: v_name,
            meta,
            cfg_prefix,
            body: v_body,
        });
        if pos < tokens.len()
            && let TokenTree::Punct(p) = &tokens[pos]
            && p.as_char() == ','
        {
            pos += 1;
        }
    }
    Ok(out)
}

fn deserialize_struct_variant_code(
    name: &Ident,
    v: &ParsedVariant,
    fields: &[ParsedField],
    deny_unknown: bool,
    g: &GenericsStrings,
    sv_path: &str,
    map_or_val: Result<&str, &str>,
) -> Result<String, String> {
    let v_name = &v.name;
    let effective_deny = deny_unknown || v.meta.deny_unknown_fields;
    let de_lt = if g.is_generic { "<'__de>" } else { "" };
    let ctor = format!("{name}::{v_name}");
    validate_named_fields(&ctor, fields)?;
    match map_or_val {
        Ok(map_var) => {
            let body = emit_direct_map_body(
                map_var,
                &ctor,
                fields,
                effective_deny,
                false,
                sv_path,
                de_lt,
                &g.type_args,
            )?;
            Ok(format!("{{\n{body}\n}}"))
        }
        Err(val_expr) => {
            let body = emit_direct_map_body(
                "__map",
                &ctor,
                fields,
                effective_deny,
                false,
                sv_path,
                de_lt,
                &g.type_args,
            )?;
            Ok(format!(
                "{{\nlet mut __map = {sv_path}::expect_object({val_expr})?;\n{body}\n}}"
            ))
        }
    }
}

fn deserialize_tuple_variant_code(
    name: &Ident,
    v: &ParsedVariant,
    fields: &[(String, SerdeMeta, bool)],
    g: &GenericsStrings,
    sv_path: &str,
    raw_value_expr: &str,
) -> Result<String, String> {
    let v_name = &v.name;
    let de_lt = if g.is_generic { "<'__de>" } else { "" };
    validate_tuple_fields(&format!("{name}::{v_name}"), fields, false)?;
    if fields.len() == 1 {
        let f_ty = &fields[0].0;
        return Ok(format!(
            "{{\n\
                let __0 = <{f_ty} as ::serde::Deserialize{de_lt}>::deserialize({sv_path}::VerifiedValue({raw_value_expr}))?;\n\
                ::core::result::Result::Ok({name}::{v_name}(__0))\n\
            }}"
        ));
    }
    let n = fields.len();
    let mut stmts = format!("let mut __it = {sv_path}::expect_array({raw_value_expr}, {n})?;\n");
    let mut vars = Vec::with_capacity(n);
    for (i, (f_ty, _, _)) in fields.iter().enumerate() {
        stmts.push_str(&format!(
            "let __{i} = <{f_ty} as ::serde::Deserialize{de_lt}>::deserialize({sv_path}::VerifiedValue(__it.next().unwrap()))?;\n"
        ));
        vars.push(format!("__{i}"));
    }
    Ok(format!(
        "{{\n{stmts}::core::result::Result::Ok({name}::{v_name}({}))\n}}",
        vars.join(", ")
    ))
}

fn wrap_impl(
    name: &Ident,
    g: &GenericsStrings,
    sv_path: &str,
    from_value_body: &str,
) -> Result<TokenStream, String> {
    let inline_attr = g.inline_attr;
    let fn_generics = &g.fn_generics;
    let impl_generics = &g.impl_generics;
    let type_args = &g.type_args;
    let where_str = &g.where_str;
    let code = format!(
        "const _: () = {{\n\
            {inline_attr}\n\
            #[allow(unused_mut, clippy::redundant_closure_call, clippy::manual_map, clippy::collapsible_else_if)]\n\
            fn __from_value{fn_generics}(value: {sv_path}::JsonValue) -> ::core::result::Result<{name}{type_args}, {sv_path}::JsonError> {where_str} {{\n\
                {from_value_body}\n\
            }}\n\
            #[automatically_derived]\n\
            impl{impl_generics} ::serde::Deserialize<'__de> for {name}{type_args} {where_str} {{\n\
                fn deserialize<__D: ::serde::Deserializer<'__de>>(deserializer: __D) -> ::core::result::Result<Self, __D::Error> {{\n\
                    let value = <{sv_path}::StrictValue as ::serde::Deserialize>::deserialize(deserializer)?.0;\n\
                    __from_value(value).map_err(::serde::de::Error::custom)\n\
                }}\n\
            }}\n\
        }};"
    );
    code.parse()
        .map_err(|e| format!("via_value({name}): parse generated code failed: {e}"))
}

fn expand_tagged_enum(
    name: &Ident,
    generics: &GenericsInfo,
    serde_meta: &SerdeMeta,
    body: TokenStream,
    sv_path: &str,
) -> Result<TokenStream, String> {
    let tag_key = serde_meta.tag.as_deref().unwrap();
    let rename_all = serde_meta.rename_all.as_deref();
    let deny_unknown = serde_meta.deny_unknown_fields;
    let g = generics_strings(generics, serde_meta);
    let variants = parse_variants(name, body)?;
    if variants.is_empty() {
        return Err(format!("via_value({name}): empty enum is not supported"));
    }

    let mut match_arms = String::new();
    let mut expected_variants: Vec<String> = Vec::new();
    let mut untagged_variants: Vec<&ParsedVariant> = Vec::new();

    for v in &variants {
        validate_variant_meta(name, v, EnumMode::InternalTag)?;
        if v.meta.untagged {
            untagged_variants.push(v);
            continue;
        }
        let primary_tag = if let Some(r) = &v.meta.rename {
            r.clone()
        } else {
            apply_variant_rename_all(&v.name.to_string(), rename_all)?
        };
        expected_variants.push(primary_tag.clone());
        let mut pat = format!("{primary_tag:?}");
        for alias in &v.meta.aliases {
            pat.push_str(&format!(" | {alias:?}"));
        }
        let cfg_prefix = &v.cfg_prefix;
        let raw_obj = format!("{sv_path}::JsonValue::Object(map)");
        match &v.body {
            VariantBody::Struct { fields } => {
                let arm = deserialize_struct_variant_code(
                    name,
                    v,
                    fields,
                    deny_unknown,
                    &g,
                    sv_path,
                    Ok("map"),
                )?;
                match_arms.push_str(&format!("{cfg_prefix} {pat} => {arm}\n"));
            }
            VariantBody::Tuple(fields) => {
                if fields.len() != 1 {
                    return Err(format!(
                        "via_value({name}::{}): internally-tagged tuple variant must have 1 field",
                        v.name
                    ));
                }
                let arm = deserialize_tuple_variant_code(name, v, fields, &g, sv_path, &raw_obj)?;
                match_arms.push_str(&format!("{cfg_prefix} {pat} => {arm}\n"));
            }
            VariantBody::Unit => {
                let v_name = &v.name;
                let check = if let Some(de_fn) = &v.meta.deserialize_with {
                    format!("{de_fn}({sv_path}::VerifiedValue({raw_obj}))?;")
                } else if deny_unknown {
                    format!("{sv_path}::reject_extra_fields(&map)?;")
                } else {
                    String::new()
                };
                match_arms.push_str(&format!(
                    "{cfg_prefix} {pat} => {{ {check} ::core::result::Result::Ok({name}::{v_name}) }}\n"
                ));
            }
        }
    }

    let expected_list: Vec<String> = expected_variants.iter().map(|v| format!("{v:?}")).collect();
    let expected_arr = expected_list.join(", ");

    let body_code = if untagged_variants.is_empty() {
        format!(
            "let (tag, mut map) = {sv_path}::extract_tag(value, {tag_key:?})?;\n\
            match tag.as_str() {{\n\
                {match_arms}\n\
                other => ::core::result::Result::Err(::serde::de::Error::unknown_variant(other, &[{expected_arr}])),\n\
            }}"
        )
    } else {
        let mut try_untagged = String::new();
        for (i, uv) in untagged_variants.iter().enumerate() {
            let is_last = i + 1 == untagged_variants.len();
            let raw_expr = if is_last {
                "__fallback".to_owned()
            } else {
                "__fallback.clone()".to_owned()
            };
            let attempt = match &uv.body {
                VariantBody::Struct { fields } => deserialize_struct_variant_code(
                    name,
                    uv,
                    fields,
                    deny_unknown,
                    &g,
                    sv_path,
                    Err(&raw_expr),
                )?,
                VariantBody::Tuple(fields) => {
                    deserialize_tuple_variant_code(name, uv, fields, &g, sv_path, &raw_expr)?
                }
                VariantBody::Unit => format!(
                    "if __fallback.is_null() {{ ::core::result::Result::Ok({name}::{}) }} else {{ ::core::result::Result::Err(::serde::de::Error::custom(\"expected null\")) }}",
                    uv.name
                ),
            };
            let cfg_prefix = &uv.cfg_prefix;
            try_untagged.push_str(&format!(
                "{cfg_prefix} if let ::core::result::Result::Ok(__ok) = (|| -> ::core::result::Result<{name}{}, {sv_path}::JsonError> {{ {attempt} }})() {{\n\
                    return ::core::result::Result::Ok(__ok);\n\
                }}\n",
                g.type_args
            ));
        }
        format!(
            "let (tag, mut map) = {sv_path}::extract_tag(value, {tag_key:?})?;\n\
            match tag.as_str() {{\n\
                {match_arms}\n\
                _ => {{\n\
                    map.insert({tag_key:?}.to_owned(), {sv_path}::JsonValue::String(tag.clone()));\n\
                    let __fallback = {sv_path}::JsonValue::Object(map);\n\
                    {try_untagged}\n\
                    ::core::result::Result::Err(::serde::de::Error::unknown_variant(&tag, &[{expected_arr}]))\n\
                }}\n\
            }}"
        )
    };

    wrap_impl(name, &g, sv_path, &body_code)
}

fn expand_adjacent_enum(
    name: &Ident,
    generics: &GenericsInfo,
    serde_meta: &SerdeMeta,
    body: TokenStream,
    sv_path: &str,
) -> Result<TokenStream, String> {
    let tag_key = serde_meta.tag.as_deref().unwrap();
    let content_key = serde_meta.content.as_deref().unwrap();
    let rename_all = serde_meta.rename_all.as_deref();
    let deny_unknown = serde_meta.deny_unknown_fields;
    let g = generics_strings(generics, serde_meta);
    let variants = parse_variants(name, body)?;
    if variants.is_empty() {
        return Err(format!("via_value({name}): empty enum is not supported"));
    }

    let mut match_arms = String::new();
    let mut expected_variants: Vec<String> = Vec::new();
    for v in &variants {
        validate_variant_meta(name, v, EnumMode::Adjacent)?;
        let primary_tag = if let Some(r) = &v.meta.rename {
            r.clone()
        } else {
            apply_variant_rename_all(&v.name.to_string(), rename_all)?
        };
        expected_variants.push(primary_tag.clone());
        let mut pat = format!("{primary_tag:?}");
        for alias in &v.meta.aliases {
            pat.push_str(&format!(" | {alias:?}"));
        }
        let cfg_prefix = &v.cfg_prefix;
        match &v.body {
            VariantBody::Unit => {
                let v_name = &v.name;
                match_arms.push_str(&format!(
                    "{cfg_prefix} {pat} => {{\n\
                        if __content_opt.is_some() {{\n\
                            return ::core::result::Result::Err(::serde::de::Error::custom(\"unexpected content for unit variant\"));\n\
                        }}\n\
                        ::core::result::Result::Ok({name}::{v_name})\n\
                    }}\n"
                ));
            }
            VariantBody::Struct { fields } => {
                let arm = deserialize_struct_variant_code(
                    name,
                    v,
                    fields,
                    deny_unknown,
                    &g,
                    sv_path,
                    Err("__content"),
                )?;
                match_arms.push_str(&format!(
                    "{cfg_prefix} {pat} => {{\n\
                        let __content = __content_opt.ok_or_else(|| ::serde::de::Error::missing_field({content_key:?}))?;\n\
                        {arm}\n\
                    }}\n"
                ));
            }
            VariantBody::Tuple(fields) => {
                let arm =
                    deserialize_tuple_variant_code(name, v, fields, &g, sv_path, "__content")?;
                match_arms.push_str(&format!(
                    "{cfg_prefix} {pat} => {{\n\
                        let __content = __content_opt.ok_or_else(|| ::serde::de::Error::missing_field({content_key:?}))?;\n\
                        {arm}\n\
                    }}\n"
                ));
            }
        }
    }
    let expected_list: Vec<String> = expected_variants.iter().map(|v| format!("{v:?}")).collect();
    let expected_arr = expected_list.join(", ");
    let body_code = format!(
        "let (tag, __content_opt) = {sv_path}::extract_tag_content(value, {tag_key:?}, {content_key:?}, {deny_unknown})?;\n\
        match tag.as_str() {{\n\
            {match_arms}\n\
            other => ::core::result::Result::Err(::serde::de::Error::unknown_variant(other, &[{expected_arr}])),\n\
        }}"
    );
    wrap_impl(name, &g, sv_path, &body_code)
}

fn expand_untagged_enum(
    name: &Ident,
    generics: &GenericsInfo,
    serde_meta: &SerdeMeta,
    body: TokenStream,
    sv_path: &str,
) -> Result<TokenStream, String> {
    let deny_unknown = serde_meta.deny_unknown_fields;
    let g = generics_strings(generics, serde_meta);
    let variants = parse_variants(name, body)?;
    if variants.is_empty() {
        return Err(format!("via_value({name}): empty enum is not supported"));
    }

    let mut attempts = String::new();
    for (i, v) in variants.iter().enumerate() {
        validate_variant_meta(name, v, EnumMode::Untagged)?;
        let is_last = i + 1 == variants.len();
        let raw_expr = if is_last {
            "value".to_owned()
        } else {
            "value.clone()".to_owned()
        };
        let attempt = match &v.body {
            VariantBody::Struct { fields } => deserialize_struct_variant_code(
                name,
                v,
                fields,
                deny_unknown,
                &g,
                sv_path,
                Err(&raw_expr),
            )?,
            VariantBody::Tuple(fields) => {
                deserialize_tuple_variant_code(name, v, fields, &g, sv_path, &raw_expr)?
            }
            VariantBody::Unit => format!(
                "if value.is_null() {{ ::core::result::Result::Ok({name}::{}) }} else {{ ::core::result::Result::Err(::serde::de::Error::custom(\"expected null\")) }}",
                v.name
            ),
        };
        let cfg_prefix = &v.cfg_prefix;
        attempts.push_str(&format!(
            "{cfg_prefix} if let ::core::result::Result::Ok(__ok) = (|| -> ::core::result::Result<{name}{}, {sv_path}::JsonError> {{ {attempt} }})() {{\n\
                return ::core::result::Result::Ok(__ok);\n\
            }}\n",
            g.type_args
        ));
    }
    let err_msg = format!("data did not match any variant of untagged enum {name}");
    let body_code = format!(
        "{attempts}\n\
        ::core::result::Result::Err(::serde::de::Error::custom({err_msg:?}))"
    );
    wrap_impl(name, &g, sv_path, &body_code)
}

fn parse_struct_fields(body: TokenStream) -> Result<Vec<ParsedField>, String> {
    let tokens = flatten_invisible(body);
    let mut pos = 0;
    let mut out = Vec::new();
    while pos < tokens.len() {
        let f_attrs = parse_attrs(&tokens, &mut pos);
        if pos >= tokens.len() {
            break;
        }
        skip_visibility(&tokens, &mut pos);
        let f_name = match &tokens[pos] {
            TokenTree::Ident(id) => id.clone(),
            other => return Err(format!("via_value: expected field name, got {other}")),
        };
        pos += 1;
        if pos >= tokens.len() || tokens[pos].to_string() != ":" {
            return Err(format!("via_value: expected `:` after field `{f_name}`"));
        }
        pos += 1;
        let mut ty = Vec::new();
        let mut angle = 0usize;
        while pos < tokens.len() {
            match &tokens[pos] {
                TokenTree::Punct(p) if p.as_char() == '<' => {
                    angle += 1;
                    ty.push(tokens[pos].clone());
                }
                TokenTree::Punct(p) if p.as_char() == '>' => {
                    angle = angle.saturating_sub(1);
                    ty.push(tokens[pos].clone());
                }
                TokenTree::Punct(p) if p.as_char() == ',' && angle == 0 => {
                    pos += 1;
                    break;
                }
                _ => ty.push(tokens[pos].clone()),
            }
            pos += 1;
        }
        let has_cfg = f_attrs.iter().any(|a| a.name == "cfg");
        let meta = parse_serde_meta(&f_attrs);
        let ty_str = ts_to_string(&ty);
        out.push(ParsedField {
            name: f_name.to_string(),
            ty: ty_str,
            meta,
            has_cfg,
        });
    }
    Ok(out)
}

fn parse_tuple_fields(body: TokenStream) -> Result<Vec<(String, SerdeMeta, bool)>, String> {
    let tokens = flatten_invisible(body);
    let mut pos = 0;
    let mut out = Vec::new();
    while pos < tokens.len() {
        let f_attrs = parse_attrs(&tokens, &mut pos);
        if pos >= tokens.len() {
            break;
        }
        skip_visibility(&tokens, &mut pos);
        let mut ty = Vec::new();
        let mut angle = 0usize;
        while pos < tokens.len() {
            match &tokens[pos] {
                TokenTree::Punct(p) if p.as_char() == '<' => {
                    angle += 1;
                    ty.push(tokens[pos].clone());
                }
                TokenTree::Punct(p) if p.as_char() == '>' => {
                    angle = angle.saturating_sub(1);
                    ty.push(tokens[pos].clone());
                }
                TokenTree::Punct(p) if p.as_char() == ',' && angle == 0 => {
                    pos += 1;
                    break;
                }
                _ => ty.push(tokens[pos].clone()),
            }
            pos += 1;
        }
        let has_cfg = f_attrs.iter().any(|a| a.name == "cfg");
        let meta = parse_serde_meta(&f_attrs);
        out.push((ts_to_string(&ty), meta, has_cfg));
    }
    Ok(out)
}

fn expand_remote_struct(
    name: &Ident,
    serde_meta: &SerdeMeta,
    rest: &[TokenTree],
    sv_path: &str,
) -> Result<TokenStream, String> {
    let empty_g = generics_strings(
        &GenericsInfo {
            impl_params: Vec::new(),
            type_args: Vec::new(),
            where_clause: Vec::new(),
        },
        serde_meta,
    );
    match rest.first() {
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
            let fields = parse_struct_fields(g.stream())?;
            validate_named_fields(&name.to_string(), &fields)?;
            if serde_meta.transparent {
                if fields.len() != 1 {
                    return Err(format!(
                        "via_value({name}): `transparent` requires exactly 1 field"
                    ));
                }
                let f = &fields[0];
                if let Some(attr) = f.meta.first_de_attr() {
                    return Err(format!(
                        "via_value({name}.{}): field attribute `{attr}` is not supported on a `transparent` struct",
                        f.name
                    ));
                }
                let body = format!(
                    "let __0 = <{} as ::serde::Deserialize>::deserialize({sv_path}::VerifiedValue(value))?;\n\
                    ::core::result::Result::Ok({name} {{ {}: __0 }})",
                    f.ty, f.name
                );
                return wrap_impl(name, &empty_g, sv_path, &body);
            }
            let body = emit_direct_map_body(
                "__map",
                &name.to_string(),
                &fields,
                serde_meta.deny_unknown_fields,
                serde_meta.has_default,
                sv_path,
                "",
                "",
            )?;
            let full = format!("let mut __map = {sv_path}::expect_object(value)?;\n{body}");
            wrap_impl(name, &empty_g, sv_path, &full)
        }
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis => {
            if serde_meta.has_default {
                return Err(format!(
                    "via_value({name}): container-level `default` is not supported on tuple structs"
                ));
            }
            if serde_meta.deny_unknown_fields {
                return Err(format!(
                    "via_value({name}): `deny_unknown_fields` is not supported on tuple structs"
                ));
            }
            let fields = parse_tuple_fields(g.stream())?;
            validate_tuple_fields(&name.to_string(), &fields, false)?;
            if serde_meta.transparent && fields.len() != 1 {
                return Err(format!(
                    "via_value({name}): `transparent` requires exactly 1 field"
                ));
            }
            if fields.len() == 1 {
                let f_ty = &fields[0].0;
                let body = format!(
                    "let __0 = <{f_ty} as ::serde::Deserialize>::deserialize({sv_path}::VerifiedValue(value))?;\n\
                    ::core::result::Result::Ok({name}(__0))"
                );
                return wrap_impl(name, &empty_g, sv_path, &body);
            }
            let n = fields.len();
            let mut stmts = format!("let mut __it = {sv_path}::expect_array(value, {n})?;\n");
            let mut vars = Vec::with_capacity(n);
            for (i, (f_ty, _, _)) in fields.iter().enumerate() {
                stmts.push_str(&format!(
                    "let __{i} = <{f_ty} as ::serde::Deserialize>::deserialize({sv_path}::VerifiedValue(__it.next().unwrap()))?;\n"
                ));
                vars.push(format!("__{i}"));
            }
            stmts.push_str(&format!(
                "::core::result::Result::Ok({name}({}))",
                vars.join(", ")
            ));
            wrap_impl(name, &empty_g, sv_path, &stmts)
        }
        _ => Err(format!("via_value: unsupported struct body for {name}")),
    }
}

fn expand_remote_enum(
    name: &Ident,
    serde_meta: &SerdeMeta,
    rest: &[TokenTree],
    sv_path: &str,
) -> Result<TokenStream, String> {
    let Some(TokenTree::Group(g)) = rest.first() else {
        return Err(format!("via_value: expected enum body for {name}"));
    };
    let variants = parse_variants(name, g.stream())?;
    if variants.is_empty() {
        return Err(format!("via_value({name}): empty enum is not supported"));
    }
    let rename_all = serde_meta.rename_all.as_deref();
    let deny_unknown = serde_meta.deny_unknown_fields;
    let empty_g = generics_strings(
        &GenericsInfo {
            impl_params: Vec::new(),
            type_args: Vec::new(),
            where_clause: Vec::new(),
        },
        serde_meta,
    );
    let mut match_arms = String::new();
    let mut expected_variants = Vec::with_capacity(variants.len());
    for v in &variants {
        validate_variant_meta(name, v, EnumMode::External)?;
        let primary_tag = if let Some(r) = &v.meta.rename {
            r.clone()
        } else {
            apply_variant_rename_all(&v.name.to_string(), rename_all)?
        };
        expected_variants.push(format!("{primary_tag:?}"));
        let mut pat = format!("{primary_tag:?}");
        for alias in &v.meta.aliases {
            pat.push_str(&format!(" | {alias:?}"));
        }
        let cfg_prefix = &v.cfg_prefix;
        match &v.body {
            VariantBody::Unit => {
                let v_name = &v.name;
                match_arms.push_str(&format!(
                    "{cfg_prefix} {pat} => {{\n\
                        if __payload.is_some() {{\n\
                            return ::core::result::Result::Err(::serde::de::Error::custom(\"unexpected payload for unit variant\"));\n\
                        }}\n\
                        ::core::result::Result::Ok({name}::{v_name})\n\
                    }}\n"
                ));
            }
            VariantBody::Struct { fields } => {
                let arm = deserialize_struct_variant_code(
                    name,
                    v,
                    fields,
                    deny_unknown,
                    &empty_g,
                    sv_path,
                    Err("__content"),
                )?;
                match_arms.push_str(&format!(
                    "{cfg_prefix} {pat} => {{\n\
                        let __content = __payload.ok_or_else(|| ::serde::de::Error::custom(\"expected struct variant payload\"))?;\n\
                        {arm}\n\
                    }}\n"
                ));
            }
            VariantBody::Tuple(fields) => {
                let arm = deserialize_tuple_variant_code(
                    name,
                    v,
                    fields,
                    &empty_g,
                    sv_path,
                    "__content",
                )?;
                match_arms.push_str(&format!(
                    "{cfg_prefix} {pat} => {{\n\
                        let __content = __payload.ok_or_else(|| ::serde::de::Error::custom(\"expected tuple variant payload\"))?;\n\
                        {arm}\n\
                    }}\n"
                ));
            }
        }
    }
    let expected_arr = expected_variants.join(", ");
    let body_code = format!(
        "let (__tag, __payload) = {sv_path}::extract_external_enum(value)?;\n\
        match __tag.as_str() {{\n\
            {match_arms}\n\
            other => ::core::result::Result::Err(::serde::de::Error::unknown_variant(other, &[{expected_arr}])),\n\
        }}"
    );
    wrap_impl(name, &empty_g, sv_path, &body_code)
}

#[derive(Clone, Copy)]
struct OutlineFlags {
    partial_eq: bool,
    clone: bool,
    debug: bool,
    serialize: bool,
}

impl OutlineFlags {
    fn any(self) -> bool {
        self.partial_eq || self.clone || self.debug || self.serialize
    }
}

fn emit_outline_traits(
    kind: &str,
    name: &Ident,
    container_meta: &SerdeMeta,
    rest: &[TokenTree],
    flags: OutlineFlags,
) -> Result<TokenStream, String> {
    let mut code = String::new();
    let name_str = name.to_string();
    let name_disp = name_str.trim_start_matches("r#");
    match kind {
        "struct" => match rest.first() {
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                let fields = parse_struct_fields(g.stream())?;
                if flags.partial_eq {
                    let expr = if fields.is_empty() {
                        "true".to_owned()
                    } else {
                        fields
                            .iter()
                            .map(|f| format!("self.{} == other.{}", f.name, f.name))
                            .collect::<Vec<_>>()
                            .join(" && ")
                    };
                    code.push_str(&format!(
                        "#[automatically_derived]\n\
                        impl ::core::cmp::PartialEq for {name} {{\n\
                            #[inline(never)]\n\
                            fn eq(&self, other: &Self) -> bool {{\n\
                                {expr}\n\
                            }}\n\
                        }}\n"
                    ));
                }
                if flags.clone {
                    let inits = fields
                        .iter()
                        .map(|f| {
                            format!("{}: ::core::clone::Clone::clone(&self.{})", f.name, f.name)
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    code.push_str(&format!(
                        "#[automatically_derived]\n\
                        impl ::core::clone::Clone for {name} {{\n\
                            #[inline(never)]\n\
                            fn clone(&self) -> Self {{\n\
                                Self {{ {inits} }}\n\
                            }}\n\
                        }}\n"
                    ));
                }
                if flags.debug {
                    let body = if fields.is_empty() {
                        format!("f.debug_struct({name_disp:?}).finish()")
                    } else {
                        let calls = fields
                            .iter()
                            .map(|f| {
                                let label = f.name.trim_start_matches("r#");
                                format!("__s.field({label:?}, &self.{});", f.name)
                            })
                            .collect::<Vec<_>>()
                            .join("\n        ");
                        format!(
                            "let mut __s = f.debug_struct({name_disp:?});\n        \
                            {calls}\n        \
                            __s.finish()"
                        )
                    };
                    code.push_str(&format!(
                        "#[automatically_derived]\n\
                        impl ::core::fmt::Debug for {name} {{\n\
                            #[inline(never)]\n\
                            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {{\n\
                                {body}\n\
                            }}\n\
                        }}\n"
                    ));
                }
                if flags.serialize {
                    if let Some(attr) = &container_meta.unsupported {
                        return Err(format!(
                            "outline(serialize)({name}): unsupported container serde attribute `{attr}`"
                        ));
                    }
                    if container_meta.tag.is_some()
                        || container_meta.content.is_some()
                        || container_meta.untagged
                        || container_meta.transparent
                        || container_meta.rename.is_some()
                        || container_meta.rename_all.is_some()
                        || container_meta.serialize_with.is_some()
                    {
                        return Err(format!(
                            "outline(serialize)({name}): unsupported container serde serialize attribute"
                        ));
                    }
                    let mut stmts = String::new();
                    for f in &fields {
                        if let Some(attr) = &f.meta.unsupported {
                            return Err(format!(
                                "outline(serialize)({name}.{}): unsupported serde attribute `{attr}`",
                                f.name
                            ));
                        }
                        if f.meta.serialize_with.is_some() || f.meta.skip_serializing {
                            return Err(format!(
                                "outline(serialize)({name}.{}): unsupported serialize_with/skip_serializing",
                                f.name
                            ));
                        }
                        let key = f
                            .meta
                            .rename
                            .as_deref()
                            .unwrap_or_else(|| f.name.trim_start_matches("r#"));
                        match f.meta.skip_serializing_if.as_deref() {
                            None => {
                                stmts.push_str(&format!(
                                    "__map.insert(::std::string::String::from({key:?}), ::serde_json::to_value(&self.{})?);\n",
                                    f.name
                                ));
                            }
                            Some("Option::is_none") => {
                                stmts.push_str(&format!(
                                    "if let ::core::option::Option::Some(__v) = &self.{} {{\n\
                                        __map.insert(::std::string::String::from({key:?}), ::serde_json::to_value(__v)?);\n\
                                    }}\n",
                                    f.name
                                ));
                            }
                            Some(other) => {
                                return Err(format!(
                                    "outline(serialize)({name}.{}): unsupported skip_serializing_if `{other}`",
                                    f.name
                                ));
                            }
                        }
                    }
                    let map_binding = if fields.is_empty() {
                        "let __map = ::serde_json::Map::new();"
                    } else {
                        "let mut __map = ::serde_json::Map::new();"
                    };
                    code.push_str(&format!(
                        "impl {name} {{\n\
                            #[inline(never)]\n\
                            fn __mtg_outline_to_value(&self) -> ::core::result::Result<::serde_json::Value, ::serde_json::Error> {{\n\
                                {map_binding}\n\
                                {stmts}\
                                ::core::result::Result::Ok(::serde_json::Value::Object(__map))\n\
                            }}\n\
                        }}\n\
                        #[automatically_derived]\n\
                        impl ::serde::Serialize for {name} {{\n\
                            fn serialize<__S: ::serde::Serializer>(&self, serializer: __S) -> ::core::result::Result<__S::Ok, __S::Error> {{\n\
                                self.__mtg_outline_to_value()\n\
                                    .map_err(::serde::ser::Error::custom)?\n\
                                    .serialize(serializer)\n\
                            }}\n\
                        }}\n"
                    ));
                }
            }
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis => {
                let fields = parse_tuple_fields(g.stream())?;
                if flags.serialize {
                    return Err(format!(
                        "outline(serialize)({name}): only braced structs are supported"
                    ));
                }
                if flags.partial_eq {
                    let expr = if fields.is_empty() {
                        "true".to_owned()
                    } else {
                        (0..fields.len())
                            .map(|i| format!("self.{i} == other.{i}"))
                            .collect::<Vec<_>>()
                            .join(" && ")
                    };
                    code.push_str(&format!(
                        "#[automatically_derived]\n\
                        impl ::core::cmp::PartialEq for {name} {{\n\
                            #[inline(never)]\n\
                            fn eq(&self, other: &Self) -> bool {{\n\
                                {expr}\n\
                            }}\n\
                        }}\n"
                    ));
                }
                if flags.clone {
                    let inits = (0..fields.len())
                        .map(|i| format!("::core::clone::Clone::clone(&self.{i})"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    code.push_str(&format!(
                        "#[automatically_derived]\n\
                        impl ::core::clone::Clone for {name} {{\n\
                            #[inline(never)]\n\
                            fn clone(&self) -> Self {{\n\
                                Self({inits})\n\
                            }}\n\
                        }}\n"
                    ));
                }
                if flags.debug {
                    let body = if fields.is_empty() {
                        format!("f.debug_tuple({name_disp:?}).finish()")
                    } else {
                        let calls = (0..fields.len())
                            .map(|i| format!("__s.field(&self.{i});"))
                            .collect::<Vec<_>>()
                            .join("\n        ");
                        format!(
                            "let mut __s = f.debug_tuple({name_disp:?});\n        \
                            {calls}\n        \
                            __s.finish()"
                        )
                    };
                    code.push_str(&format!(
                        "#[automatically_derived]\n\
                        impl ::core::fmt::Debug for {name} {{\n\
                            #[inline(never)]\n\
                            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {{\n\
                                {body}\n\
                            }}\n\
                        }}\n"
                    ));
                }
            }
            _ => {
                if flags.serialize {
                    return Err(format!(
                        "outline(serialize)({name}): only braced structs are supported"
                    ));
                }
                if flags.partial_eq {
                    code.push_str(&format!(
                        "#[automatically_derived]\n\
                        impl ::core::cmp::PartialEq for {name} {{\n\
                            #[inline(never)]\n\
                            fn eq(&self, _other: &Self) -> bool {{ true }}\n\
                        }}\n"
                    ));
                }
                if flags.clone {
                    code.push_str(&format!(
                        "#[automatically_derived]\n\
                        impl ::core::clone::Clone for {name} {{\n\
                            #[inline(never)]\n\
                            fn clone(&self) -> Self {{ Self }}\n\
                        }}\n"
                    ));
                }
                if flags.debug {
                    code.push_str(&format!(
                        "#[automatically_derived]\n\
                        impl ::core::fmt::Debug for {name} {{\n\
                            #[inline(never)]\n\
                            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {{\n\
                                f.write_str({name_disp:?})\n\
                            }}\n\
                        }}\n"
                    ));
                }
            }
        },
        "enum" => {
            let Some(TokenTree::Group(g)) = rest.first() else {
                return Err(format!("via_value({name}): expected enum body"));
            };
            let variants = parse_variants(name, g.stream())?;
            if flags.partial_eq {
                let mut arms = String::new();
                for v in &variants {
                    let vn = &v.name;
                    match &v.body {
                        VariantBody::Unit => {}
                        VariantBody::Struct { fields } if fields.is_empty() => {}
                        VariantBody::Struct { fields } => {
                            let lp = fields
                                .iter()
                                .map(|f| {
                                    format!("{}: __l_{}", f.name, f.name.trim_start_matches("r#"))
                                })
                                .collect::<Vec<_>>()
                                .join(", ");
                            let rp = fields
                                .iter()
                                .map(|f| {
                                    format!("{}: __r_{}", f.name, f.name.trim_start_matches("r#"))
                                })
                                .collect::<Vec<_>>()
                                .join(", ");
                            let cmp = fields
                                .iter()
                                .map(|f| {
                                    let s = f.name.trim_start_matches("r#");
                                    format!("__l_{s} == __r_{s}")
                                })
                                .collect::<Vec<_>>()
                                .join(" && ");
                            arms.push_str(&format!(
                                "(Self::{vn} {{ {lp} }}, Self::{vn} {{ {rp} }}) => {cmp},\n"
                            ));
                        }
                        VariantBody::Tuple(fields) if fields.is_empty() => {}
                        VariantBody::Tuple(fields) => {
                            let lp = (0..fields.len())
                                .map(|i| format!("__l{i}"))
                                .collect::<Vec<_>>()
                                .join(", ");
                            let rp = (0..fields.len())
                                .map(|i| format!("__r{i}"))
                                .collect::<Vec<_>>()
                                .join(", ");
                            let cmp = (0..fields.len())
                                .map(|i| format!("__l{i} == __r{i}"))
                                .collect::<Vec<_>>()
                                .join(" && ");
                            arms.push_str(&format!(
                                "(Self::{vn}({lp}), Self::{vn}({rp})) => {cmp},\n"
                            ));
                        }
                    }
                }
                let body = if arms.is_empty() {
                    "::core::mem::discriminant(self) == ::core::mem::discriminant(other)".to_owned()
                } else if variants.len() == 1 {
                    format!("match (self, other) {{\n{arms}\n}}")
                } else {
                    format!(
                        "if ::core::mem::discriminant(self) != ::core::mem::discriminant(other) {{\n\
                            return false;\n\
                        }}\n\
                        match (self, other) {{\n\
                            {arms}\n\
                            _ => true,\n\
                        }}"
                    )
                };
                code.push_str(&format!(
                    "#[automatically_derived]\n\
                    impl ::core::cmp::PartialEq for {name} {{\n\
                        #[inline(never)]\n\
                        fn eq(&self, other: &Self) -> bool {{\n\
                            {body}\n\
                        }}\n\
                    }}\n"
                ));
            }
            if flags.clone {
                let mut arms = String::new();
                for v in &variants {
                    let vn = &v.name;
                    match &v.body {
                        VariantBody::Unit => {
                            arms.push_str(&format!("Self::{vn} => Self::{vn},\n"));
                        }
                        VariantBody::Struct { fields } => {
                            let pat = fields
                                .iter()
                                .map(|f| {
                                    format!("{}: __f_{}", f.name, f.name.trim_start_matches("r#"))
                                })
                                .collect::<Vec<_>>()
                                .join(", ");
                            let init = fields
                                .iter()
                                .map(|f| {
                                    format!(
                                        "{}: ::core::clone::Clone::clone(__f_{})",
                                        f.name,
                                        f.name.trim_start_matches("r#")
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(", ");
                            arms.push_str(&format!(
                                "Self::{vn} {{ {pat} }} => Self::{vn} {{ {init} }},\n"
                            ));
                        }
                        VariantBody::Tuple(fields) => {
                            let pat = (0..fields.len())
                                .map(|i| format!("__f{i}"))
                                .collect::<Vec<_>>()
                                .join(", ");
                            let init = (0..fields.len())
                                .map(|i| format!("::core::clone::Clone::clone(__f{i})"))
                                .collect::<Vec<_>>()
                                .join(", ");
                            arms.push_str(&format!("Self::{vn}({pat}) => Self::{vn}({init}),\n"));
                        }
                    }
                }
                code.push_str(&format!(
                    "#[automatically_derived]\n\
                    impl ::core::clone::Clone for {name} {{\n\
                        #[inline(never)]\n\
                        fn clone(&self) -> Self {{\n\
                            match self {{\n\
                                {arms}\n\
                            }}\n\
                        }}\n\
                    }}\n"
                ));
            }
            if flags.debug {
                let mut arms = String::new();
                for v in &variants {
                    let vn = &v.name;
                    let vn_str = vn.to_string();
                    let vn_disp = vn_str.trim_start_matches("r#");
                    match &v.body {
                        VariantBody::Unit => {
                            arms.push_str(&format!("Self::{vn} => f.write_str({vn_disp:?}),\n"));
                        }
                        VariantBody::Struct { fields } if fields.is_empty() => {
                            arms.push_str(&format!(
                                "Self::{vn} {{}} => f.debug_struct({vn_disp:?}).finish(),\n"
                            ));
                        }
                        VariantBody::Struct { fields } => {
                            let pat = fields
                                .iter()
                                .map(|f| {
                                    format!("{}: __f_{}", f.name, f.name.trim_start_matches("r#"))
                                })
                                .collect::<Vec<_>>()
                                .join(", ");
                            let calls = fields
                                .iter()
                                .map(|f| {
                                    let label = f.name.trim_start_matches("r#");
                                    format!("__s.field({label:?}, __f_{label});")
                                })
                                .collect::<Vec<_>>()
                                .join(" ");
                            arms.push_str(&format!(
                                "Self::{vn} {{ {pat} }} => {{ let mut __s = f.debug_struct({vn_disp:?}); {calls} __s.finish() }}\n"
                            ));
                        }
                        VariantBody::Tuple(fields) if fields.is_empty() => {
                            arms.push_str(&format!(
                                "Self::{vn}() => f.debug_tuple({vn_disp:?}).finish(),\n"
                            ));
                        }
                        VariantBody::Tuple(fields) => {
                            let pat = (0..fields.len())
                                .map(|i| format!("__f{i}"))
                                .collect::<Vec<_>>()
                                .join(", ");
                            let calls = (0..fields.len())
                                .map(|i| format!("__s.field(__f{i});"))
                                .collect::<Vec<_>>()
                                .join(" ");
                            arms.push_str(&format!(
                                "Self::{vn}({pat}) => {{ let mut __s = f.debug_tuple({vn_disp:?}); {calls} __s.finish() }}\n"
                            ));
                        }
                    }
                }
                code.push_str(&format!(
                    "#[automatically_derived]\n\
                    impl ::core::fmt::Debug for {name} {{\n\
                        #[inline(never)]\n\
                        fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {{\n\
                            match self {{\n\
                                {arms}\n\
                            }}\n\
                        }}\n\
                    }}\n"
                ));
            }
        }
        _ => {}
    }
    code.parse()
        .map_err(|e| format!("via_value({name}): parse outlined traits failed: {e}"))
}
