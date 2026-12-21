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
use proc_macro::{Delimiter, Group, Ident, Literal, Punct, Spacing, Span, TokenStream, TokenTree};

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

fn apply_rename_all(variant: &str, rule: Option<&str>) -> Result<String, String> {
    match rule {
        None | Some("PascalCase") => Ok(variant.to_owned()),
        Some("snake_case") => Ok(to_snake_case(variant)),
        Some("kebab-case") => Ok(to_snake_case(variant).replace('_', "-")),
        Some("SCREAMING_SNAKE_CASE") => Ok(to_snake_case(variant).to_ascii_uppercase()),
        Some("lowercase") => Ok(variant.to_ascii_lowercase()),
        Some("UPPERCASE") => Ok(variant.to_ascii_uppercase()),
        Some("camelCase") => {
            let mut chars = variant.chars();
            match chars.next() {
                Some(first) => Ok(first.to_ascii_lowercase().to_string() + chars.as_str()),
                None => Ok(String::new()),
            }
        }
        Some(other) => Err(format!("via_value: unsupported rename_all `{other}`")),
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

fn strip_deserialize_from_derive(attr: &Attr) -> Option<TokenStream> {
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
        if joined == "Deserialize"
            || joined == "serde::Deserialize"
            || joined == "::serde::Deserialize"
        {
            continue;
        }
        kept.push(part);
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
    Some(out)
}

#[derive(Default)]
struct SerdeMeta {
    tag: Option<String>,
    content: Option<String>,
    untagged: bool,
    has_default: bool,
    rename_all: Option<String>,
    rename: Option<String>,
    aliases: Vec<String>,
    deserialize_with: Option<String>,
    deny_unknown_fields: bool,
    bound_empty: bool,
    deserialize_bound: Option<String>,
}

fn unquote_string_literal(tt: &TokenTree) -> Option<String> {
    let s = tt.to_string();
    if s.starts_with('"') && s.ends_with('"') && s.len() >= 2 {
        let mut out = String::new();
        let mut chars = s[1..s.len() - 1].chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('\\') => out.push('\\'),
                    Some('"') => out.push('"'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => break,
                }
            } else {
                out.push(c);
            }
        }
        Some(out)
    } else {
        None
    }
}

fn parse_serde_meta(attrs: &[Attr]) -> SerdeMeta {
    let mut meta = SerdeMeta::default();
    for attr in attrs {
        if attr.name != "serde" {
            continue;
        }
        let inner: Vec<TokenTree> = attr.inner.clone().into_iter().collect();
        if inner.len() != 2 {
            continue;
        }
        let TokenTree::Group(g) = &inner[1] else {
            continue;
        };
        for item in split_top_level_commas(g.stream()) {
            if item.is_empty() {
                continue;
            }
            let key = item[0].to_string();
            if item.len() == 1 {
                if key == "deny_unknown_fields" {
                    meta.deny_unknown_fields = true;
                } else if key == "untagged" {
                    meta.untagged = true;
                } else if key == "default" {
                    meta.has_default = true;
                }
            } else if item.len() == 3 && item[1].to_string() == "=" {
                if let Some(val) = unquote_string_literal(&item[2]) {
                    match key.as_str() {
                        "tag" => meta.tag = Some(val),
                        "content" => meta.content = Some(val),
                        "rename_all" => meta.rename_all = Some(val),
                        "rename" => meta.rename = Some(val),
                        "alias" => meta.aliases.push(val),
                        "deserialize_with" => meta.deserialize_with = Some(val),
                        "bound" => {
                            if val.trim().is_empty() {
                                meta.bound_empty = true;
                            } else {
                                meta.deserialize_bound = Some(val);
                            }
                        }
                        _ => {}
                    }
                }
            } else if item.len() == 2
                && key == "bound"
                && let TokenTree::Group(bg) = &item[1]
            {
                for sub in split_top_level_commas(bg.stream()) {
                    if sub.len() == 3
                        && sub[0].to_string() == "deserialize"
                        && sub[1].to_string() == "="
                        && let Some(val) = unquote_string_literal(&sub[2])
                    {
                        if val.trim().is_empty() {
                            meta.bound_empty = true;
                        } else {
                            meta.deserialize_bound = Some(val);
                        }
                    }
                }
            }
        }
    }
    meta
}

fn keep_serde_and_cfg_attrs(attrs: &[Attr]) -> TokenStream {
    let mut out = TokenStream::new();
    for attr in attrs {
        if attr.name == "serde" || attr.name == "cfg" {
            out.extend(attr.tokens.clone());
        }
    }
    out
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

fn derive_list_has_serde_consumer(stream: TokenStream) -> bool {
    for part in split_top_level_commas(stream) {
        let joined: String = part
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("");
        if joined.ends_with("Serialize") || joined.ends_with("JsonSchema") {
            return true;
        }
    }
    false
}

fn has_serde_consumer_derive(outer_attrs: &[Attr]) -> bool {
    for attr in outer_attrs {
        if attr.name != "derive" {
            continue;
        }
        let inner = flatten_invisible(attr.inner.clone());
        if inner.len() == 2
            && let TokenTree::Group(g) = &inner[1]
            && derive_list_has_serde_consumer(g.stream())
        {
            return true;
        }
    }
    false
}

fn serde_consumer_cfg_cond(outer_attrs: &[Attr]) -> Option<Vec<TokenTree>> {
    for attr in outer_attrs {
        if attr.name != "cfg_attr" {
            continue;
        }
        let inner = flatten_invisible(attr.inner.clone());
        if inner.len() != 2 {
            continue;
        }
        let TokenTree::Group(g) = &inner[1] else {
            continue;
        };
        let parts = split_top_level_commas(g.stream());
        if parts.len() < 2 {
            continue;
        }
        for item in &parts[1..] {
            if item.len() == 2
                && matches!(&item[0], TokenTree::Ident(id) if id.to_string() == "derive")
                && let TokenTree::Group(dg) = &item[1]
                && derive_list_has_serde_consumer(dg.stream())
            {
                return Some(parts[0].clone());
            }
        }
    }
    None
}

fn wrap_cfg_attr(cond: &[TokenTree], inner: Vec<TokenTree>) -> TokenStream {
    let mut args = TokenStream::new();
    args.extend(cond.iter().cloned());
    args.extend(std::iter::once(TokenTree::Punct(Punct::new(
        ',',
        Spacing::Alone,
    ))));
    args.extend(inner);
    let mut bracket_inner = TokenStream::new();
    bracket_inner.extend(std::iter::once(TokenTree::Ident(Ident::new(
        "cfg_attr",
        Span::call_site(),
    ))));
    bracket_inner.extend(std::iter::once(TokenTree::Group(Group::new(
        Delimiter::Parenthesis,
        args,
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
    out
}

fn transform_serde_attrs_deep(tokens: &[TokenTree], cond: Option<&[TokenTree]>) -> TokenStream {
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
                if let Some(cond) = cond {
                    out.extend(wrap_cfg_attr(cond, inner));
                }
                i += 2;
                continue;
            }
        }
        match &tokens[i] {
            TokenTree::Group(g) => {
                let sub = flatten_invisible(g.stream());
                let mut ng = Group::new(g.delimiter(), transform_serde_attrs_deep(&sub, cond));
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
    let serde_cfg = (!keep_serde)
        .then(|| serde_consumer_cfg_cond(&outer_attrs))
        .flatten();

    let mut orig_out = TokenStream::new();
    for attr in &outer_attrs {
        if let Some(rewritten) = strip_deserialize_from_derive(attr) {
            orig_out.extend(rewritten);
        } else if keep_serde || attr.name != "serde" {
            orig_out.extend(attr.tokens.clone());
        } else if let Some(cond) = &serde_cfg {
            orig_out.extend(wrap_cfg_attr(cond, flatten_invisible(attr.inner.clone())));
        }
    }
    if keep_serde {
        orig_out.extend(tokens[pos..].iter().cloned());
    } else {
        orig_out.extend(transform_serde_attrs_deep(
            &tokens[pos..],
            serde_cfg.as_deref(),
        ));
    }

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
            expand_remote_struct(&name, &outer_attrs, &serde_meta, &tokens[pos..], sv_path)?
        }
        "enum" => {
            if !generics.type_args.is_empty() {
                return Err(format!(
                    "via_value: generic externally-tagged enum {name} is not supported"
                ));
            }
            expand_remote_enum(&name, &outer_attrs, &tokens[pos..], sv_path)?
        }
        other => return Err(format!("via_value: unsupported item kind `{other}`")),
    };

    orig_out.extend(generated);
    Ok(orig_out)
}

struct GenericsStrings {
    is_generic: bool,
    fn_generics: String,
    struct_generics: String,
    impl_generics: String,
    type_args: String,
    where_str: String,
    struct_where: String,
    struct_bound: String,
    phantom_decl: String,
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
    let struct_generics = if is_generic {
        format!("<{impl_params_str}>")
    } else {
        String::new()
    };
    let impl_generics = if is_generic {
        format!("<'__de, {impl_params_str}>")
    } else {
        "<'__de>".to_owned()
    };
    let where_str = build_where_bounds(generics, serde_meta, "'__de");
    let raw_where = if !generics.where_clause.is_empty() {
        let w = ts_to_string(&generics.where_clause);
        let w = w.trim().trim_end_matches(',');
        if !w.is_empty() {
            format!(" where {w}")
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    let struct_bound = if is_generic {
        let de_bounds = build_de_bound_list(generics, serde_meta, "'de");
        format!("#[serde(bound(deserialize = {de_bounds:?}))]")
    } else {
        String::new()
    };
    let phantom_decl = if is_generic {
        format!("#[serde(skip)] __phantom: ::core::marker::PhantomData<fn() -> ({raw_args},)>,")
    } else {
        String::new()
    };
    GenericsStrings {
        is_generic,
        fn_generics,
        struct_generics,
        impl_generics,
        type_args,
        where_str,
        struct_where: raw_where,
        struct_bound,
        phantom_decl,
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

enum VariantBody {
    Unit,
    Struct {
        fields_decl: String,
        field_names: Vec<String>,
    },
    Tuple(Vec<(String, String)>),
}

struct ParsedVariant {
    name: Ident,
    meta: SerdeMeta,
    cfg_prefix: String,
    body: VariantBody,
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
            let (fields_decl, field_names) = parse_struct_fields(g.stream(), false)?;
            VariantBody::Struct {
                fields_decl,
                field_names,
            }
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
    fields_decl: &str,
    field_names: &[String],
    deny_unknown: bool,
    g: &GenericsStrings,
    value_expr: &str,
) -> String {
    let v_name = &v.name;
    let deny_attr = if deny_unknown || v.meta.deny_unknown_fields {
        "#[serde(deny_unknown_fields)]"
    } else {
        ""
    };
    let v_rename_all = v
        .meta
        .rename_all
        .as_ref()
        .map(|r| format!("#[serde(rename_all = {r:?})]"))
        .unwrap_or_default();
    let pat_fields = field_names.join(", ");
    let destruct_fields = if g.is_generic {
        if field_names.is_empty() {
            "__phantom: _".to_owned()
        } else {
            format!("{pat_fields}, __phantom: _")
        }
    } else {
        pat_fields.clone()
    };
    let phantom_decl = &g.phantom_decl;
    let struct_generics = &g.struct_generics;
    let type_args = &g.type_args;
    let struct_where = &g.struct_where;
    let struct_bound = &g.struct_bound;
    let de_lt = if g.is_generic { "<'__de>" } else { "" };
    format!(
        "{{\n\
            #[derive(::serde::Deserialize)]\n\
            {deny_attr}\n\
            {v_rename_all}\n\
            {struct_bound}\n\
            struct __V{struct_generics}{struct_where} {{\n\
                {fields_decl}\n\
                {phantom_decl}\n\
            }}\n\
            let __V {{ {destruct_fields} }} = <__V{type_args} as ::serde::Deserialize{de_lt}>::deserialize({value_expr})?;\n\
            ::core::result::Result::Ok({name}::{v_name} {{ {pat_fields} }})\n\
        }}"
    )
}

fn deserialize_tuple_variant_code(
    name: &Ident,
    v: &ParsedVariant,
    fields: &[(String, String)],
    g: &GenericsStrings,
    value_expr: &str,
) -> String {
    let v_name = &v.name;
    if fields.len() == 1 && fields[0].0.trim().is_empty() {
        let f_ty = &fields[0].1;
        let de_lt = if g.is_generic { "<'__de>" } else { "" };
        return format!(
            "{{\n\
                let __0 = <{f_ty} as ::serde::Deserialize{de_lt}>::deserialize({value_expr})?;\n\
                ::core::result::Result::Ok({name}::{v_name}(__0))\n\
            }}"
        );
    }
    let struct_generics = &g.struct_generics;
    let struct_where = &g.struct_where;
    let struct_bound = &g.struct_bound;
    let inner: Vec<String> = fields.iter().map(|(a, t)| format!("{a} {t}")).collect();
    let vars: Vec<String> = (0..fields.len()).map(|i| format!("__{i}")).collect();
    let extra_phantom = if g.is_generic {
        let mut list = inner.join(", ");
        if !list.is_empty() {
            list.push_str(", ");
        }
        list.push_str(&format!(
            "#[serde(skip)] ::core::marker::PhantomData<fn() -> ({},)>",
            g.type_args.trim_matches(|c| c == '<' || c == '>')
        ));
        (list, format!("{}, _", vars.join(", ")))
    } else {
        (inner.join(", "), vars.join(", "))
    };
    let transparent = if fields.len() == 1 {
        "#[serde(transparent)]"
    } else {
        ""
    };
    let type_args = &g.type_args;
    let de_lt = if g.is_generic { "<'__de>" } else { "" };
    format!(
        "{{\n\
            #[derive(::serde::Deserialize)]\n\
            {transparent}\n\
            {struct_bound}\n\
            struct __V{struct_generics}({}){struct_where};\n\
            let __V({}) = <__V{type_args} as ::serde::Deserialize{de_lt}>::deserialize({value_expr})?;\n\
            ::core::result::Result::Ok({name}::{v_name}({}))\n\
        }}",
        extra_phantom.0,
        extra_phantom.1,
        vars.join(", ")
    )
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
            fn __from_value{fn_generics}(value: {sv_path}::JsonValue) -> ::core::result::Result<{name}{type_args}, {sv_path}::JsonError> {where_str} {{\n\
                {from_value_body}\n\
            }}\n\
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

    let mut match_arms = String::new();
    let mut expected_variants: Vec<String> = Vec::new();
    let mut untagged_variants: Vec<&ParsedVariant> = Vec::new();

    for v in &variants {
        if v.meta.untagged {
            untagged_variants.push(v);
            continue;
        }
        let primary_tag = if let Some(r) = &v.meta.rename {
            r.clone()
        } else {
            apply_rename_all(&v.name.to_string(), rename_all)?
        };
        expected_variants.push(primary_tag.clone());
        let mut pat = format!("{primary_tag:?}");
        for alias in &v.meta.aliases {
            pat.push_str(&format!(" | {alias:?}"));
        }
        let cfg_prefix = &v.cfg_prefix;
        let val_expr = format!("{sv_path}::VerifiedValue({sv_path}::JsonValue::Object(map))");
        match &v.body {
            VariantBody::Struct {
                fields_decl,
                field_names,
            } => {
                let arm = deserialize_struct_variant_code(
                    name,
                    v,
                    fields_decl,
                    field_names,
                    deny_unknown,
                    &g,
                    &val_expr,
                );
                match_arms.push_str(&format!("{cfg_prefix} {pat} => {arm}\n"));
            }
            VariantBody::Tuple(fields) => {
                if fields.len() != 1 {
                    return Err(format!(
                        "via_value({name}::{}): internally-tagged tuple variant must have 1 field",
                        v.name
                    ));
                }
                let arm = deserialize_tuple_variant_code(name, v, fields, &g, &val_expr);
                match_arms.push_str(&format!("{cfg_prefix} {pat} => {arm}\n"));
            }
            VariantBody::Unit => {
                let v_name = &v.name;
                let check = if let Some(de_fn) = &v.meta.deserialize_with {
                    format!("{de_fn}({val_expr})?;")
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
            "let (tag, map) = {sv_path}::extract_tag(value, {tag_key:?})?;\n\
            match tag.as_str() {{\n\
                {match_arms}\n\
                other => ::core::result::Result::Err(::serde::de::Error::unknown_variant(other, &[{expected_arr}])),\n\
            }}"
        )
    } else {
        let mut try_untagged = String::new();
        for (i, uv) in untagged_variants.iter().enumerate() {
            let is_last = i + 1 == untagged_variants.len();
            let v_expr = if is_last {
                format!("{sv_path}::VerifiedValue(__fallback)")
            } else {
                format!("{sv_path}::VerifiedValue(__fallback.clone())")
            };
            let attempt = match &uv.body {
                VariantBody::Struct {
                    fields_decl,
                    field_names,
                } => deserialize_struct_variant_code(
                    name,
                    uv,
                    fields_decl,
                    field_names,
                    deny_unknown,
                    &g,
                    &v_expr,
                ),
                VariantBody::Tuple(fields) => {
                    deserialize_tuple_variant_code(name, uv, fields, &g, &v_expr)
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

    let mut match_arms = String::new();
    let mut expected_variants: Vec<String> = Vec::new();
    for v in &variants {
        let primary_tag = if let Some(r) = &v.meta.rename {
            r.clone()
        } else {
            apply_rename_all(&v.name.to_string(), rename_all)?
        };
        expected_variants.push(primary_tag.clone());
        let mut pat = format!("{primary_tag:?}");
        for alias in &v.meta.aliases {
            pat.push_str(&format!(" | {alias:?}"));
        }
        let cfg_prefix = &v.cfg_prefix;
        let val_expr = format!("{sv_path}::VerifiedValue(__content)");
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
            VariantBody::Struct {
                fields_decl,
                field_names,
            } => {
                let arm = deserialize_struct_variant_code(
                    name,
                    v,
                    fields_decl,
                    field_names,
                    deny_unknown,
                    &g,
                    &val_expr,
                );
                match_arms.push_str(&format!(
                    "{cfg_prefix} {pat} => {{\n\
                        let __content = __content_opt.ok_or_else(|| ::serde::de::Error::missing_field({content_key:?}))?;\n\
                        {arm}\n\
                    }}\n"
                ));
            }
            VariantBody::Tuple(fields) => {
                let arm = deserialize_tuple_variant_code(name, v, fields, &g, &val_expr);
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

    let mut attempts = String::new();
    for (i, v) in variants.iter().enumerate() {
        let is_last = i + 1 == variants.len();
        let v_expr = if is_last {
            format!("{sv_path}::VerifiedValue(value)")
        } else {
            format!("{sv_path}::VerifiedValue(value.clone())")
        };
        let attempt = match &v.body {
            VariantBody::Struct {
                fields_decl,
                field_names,
            } => deserialize_struct_variant_code(
                name,
                v,
                fields_decl,
                field_names,
                deny_unknown,
                &g,
                &v_expr,
            ),
            VariantBody::Tuple(fields) => {
                deserialize_tuple_variant_code(name, v, fields, &g, &v_expr)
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

fn parse_struct_fields(
    body: TokenStream,
    strip_vis: bool,
) -> Result<(String, Vec<String>), String> {
    let tokens = flatten_invisible(body);
    let mut pos = 0;
    let mut decls = String::new();
    let mut names = Vec::new();
    while pos < tokens.len() {
        let f_attrs = parse_attrs(&tokens, &mut pos);
        if pos >= tokens.len() {
            break;
        }
        let vis_start = pos;
        skip_visibility(&tokens, &mut pos);
        let vis_str = if strip_vis {
            String::new()
        } else {
            ts_to_string(&tokens[vis_start..pos])
        };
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
        let attrs_str = keep_serde_and_cfg_attrs(&f_attrs).to_string();
        let ty_str = ts_to_string(&ty);
        decls.push_str(&format!("{attrs_str} {vis_str} {f_name}: {ty_str},\n"));
        names.push(f_name.to_string());
    }
    Ok((decls, names))
}

fn parse_tuple_fields(body: TokenStream) -> Result<Vec<(String, String)>, String> {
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
        out.push((
            keep_serde_and_cfg_attrs(&f_attrs).to_string(),
            ts_to_string(&ty),
        ));
    }
    Ok(out)
}

fn expand_remote_struct(
    name: &Ident,
    outer_attrs: &[Attr],
    serde_meta: &SerdeMeta,
    rest: &[TokenTree],
    sv_path: &str,
) -> Result<TokenStream, String> {
    let serde_attrs = keep_serde_and_cfg_attrs(outer_attrs).to_string();
    let derive_extra = if serde_meta.has_default {
        ", ::core::default::Default"
    } else {
        ""
    };
    let body_str = match rest.first() {
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
            let (fields_decl, _) = parse_struct_fields(g.stream(), true)?;
            format!("{{ {fields_decl} }}")
        }
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis => {
            let fields = parse_tuple_fields(g.stream())?;
            let inner = fields
                .into_iter()
                .map(|(a, t)| format!("{a} {t}"))
                .collect::<Vec<_>>()
                .join(", ");
            format!("({inner});")
        }
        _ => return Err(format!("via_value: unsupported struct body for {name}")),
    };
    let remote_lit = Literal::string(&name.to_string()).to_string();
    let code = format!(
        "const _: () = {{\n\
            #[derive(::serde::Deserialize{derive_extra})]\n\
            #[serde(remote = {remote_lit})]\n\
            {serde_attrs}\n\
            struct __De {body_str}\n\
            #[inline(never)]\n\
            fn __from_value(value: {sv_path}::JsonValue) -> ::core::result::Result<{name}, {sv_path}::JsonError> {{\n\
                __De::deserialize({sv_path}::VerifiedValue(value))\n\
            }}\n\
            impl<'__de> ::serde::Deserialize<'__de> for {name} {{\n\
                fn deserialize<__D: ::serde::Deserializer<'__de>>(deserializer: __D) -> ::core::result::Result<Self, __D::Error> {{\n\
                    let value = <{sv_path}::StrictValue as ::serde::Deserialize>::deserialize(deserializer)?.0;\n\
                    __from_value(value).map_err(::serde::de::Error::custom)\n\
                }}\n\
            }}\n\
        }};"
    );
    code.parse()
        .map_err(|e| format!("via_value({name}): parse generated struct code failed: {e}"))
}

fn expand_remote_enum(
    name: &Ident,
    outer_attrs: &[Attr],
    rest: &[TokenTree],
    sv_path: &str,
) -> Result<TokenStream, String> {
    let serde_attrs = keep_serde_and_cfg_attrs(outer_attrs).to_string();
    let Some(TokenTree::Group(g)) = rest.first() else {
        return Err(format!("via_value: expected enum body for {name}"));
    };
    let tokens: Vec<TokenTree> = g.stream().into_iter().collect();
    let mut pos = 0;
    let mut body = String::new();
    while pos < tokens.len() {
        let v_attrs = parse_attrs(&tokens, &mut pos);
        if pos >= tokens.len() {
            break;
        }
        let v_name = match &tokens[pos] {
            TokenTree::Ident(id) => id.clone(),
            other => return Err(format!("via_value({name}): expected variant, got {other}")),
        };
        pos += 1;
        let attrs_str = keep_serde_and_cfg_attrs(&v_attrs).to_string();
        if pos < tokens.len()
            && let TokenTree::Group(vg) = &tokens[pos]
            && vg.delimiter() == Delimiter::Brace
        {
            pos += 1;
            let (fields_decl, _) = parse_struct_fields(vg.stream(), true)?;
            body.push_str(&format!("{attrs_str} {v_name} {{ {fields_decl} }},\n"));
        } else if pos < tokens.len()
            && let TokenTree::Group(vg) = &tokens[pos]
            && vg.delimiter() == Delimiter::Parenthesis
        {
            pos += 1;
            let fields = parse_tuple_fields(vg.stream())?;
            let inner = fields
                .into_iter()
                .map(|(a, t)| format!("{a} {t}"))
                .collect::<Vec<_>>()
                .join(", ");
            body.push_str(&format!("{attrs_str} {v_name}({inner}),\n"));
        } else {
            body.push_str(&format!("{attrs_str} {v_name},\n"));
        }
        if pos < tokens.len()
            && let TokenTree::Punct(p) = &tokens[pos]
            && p.as_char() == ','
        {
            pos += 1;
        }
    }
    let remote_lit = Literal::string(&name.to_string()).to_string();
    let code = format!(
        "const _: () = {{\n\
            #[derive(::serde::Deserialize)]\n\
            #[serde(remote = {remote_lit})]\n\
            {serde_attrs}\n\
            enum __De {{\n\
                {body}\n\
            }}\n\
            #[inline(never)]\n\
            fn __from_value(value: {sv_path}::JsonValue) -> ::core::result::Result<{name}, {sv_path}::JsonError> {{\n\
                __De::deserialize({sv_path}::VerifiedValue(value))\n\
            }}\n\
            impl<'__de> ::serde::Deserialize<'__de> for {name} {{\n\
                fn deserialize<__D: ::serde::Deserializer<'__de>>(deserializer: __D) -> ::core::result::Result<Self, __D::Error> {{\n\
                    let value = <{sv_path}::StrictValue as ::serde::Deserialize>::deserialize(deserializer)?.0;\n\
                    __from_value(value).map_err(::serde::de::Error::custom)\n\
                }}\n\
            }}\n\
        }};"
    );
    code.parse()
        .map_err(|e| format!("via_value({name}): parse generated enum code failed: {e}"))
}
