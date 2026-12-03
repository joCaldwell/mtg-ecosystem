//! Mechanical `RulesTxn` codegen-unit split; run it through `scripts/rulestxn-split.sh`.
//!
//! Every inherent `impl RulesTxn` method under the engine directory, except in
//! the defining module (`api/game.rs`), becomes an `#[inline]` wrapper that
//! tail-calls a private free function in the same module holding the original
//! body. Methods listed in the split map (`splits.txt`) move from their root
//! module into a generated child module. Rewrites are textual over syn spans,
//! so comments and layout survive; rustfmt runs afterwards. Methods that are
//! already wrappers are left alone, so a second run changes nothing.

use proc_macro2::{Delimiter, LineColumn, Spacing, Span, TokenStream, TokenTree};
use quote::ToTokens;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use syn::visit::Visit;
use syn::{
    Expr, FnArg, ImplItem, ImplItemFn, Item, ItemImpl, Pat, ReturnType, Stmt, Type, UseTree,
    Visibility,
};

/// The module that defines `RulesTxn`; its methods stay as they are.
const DEFINING: &str = "api/game.rs";
/// Module path of the engine directory.
const ENGINE_PATH: &str = "crate::engine";

type Result<T> = std::result::Result<T, String>;

// ---------------------------------------------------------------------------
// Source positions and edits

struct Source {
    text: String,
    lines: Vec<usize>,
}

impl Source {
    fn new(text: String) -> Self {
        let mut lines = vec![0];
        lines.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        Source { text, lines }
    }
    /// proc-macro2 columns count characters, not bytes.
    fn pos(&self, at: LineColumn) -> usize {
        let start = self.lines[at.line - 1];
        self.text[start..]
            .char_indices()
            .nth(at.column)
            .map_or(self.text.len(), |(i, _)| start + i)
    }
    fn start(&self, span: Span) -> usize {
        self.pos(span.start())
    }
    fn end(&self, span: Span) -> usize {
        self.pos(span.end())
    }
    fn range<T: ToTokens>(&self, node: &T) -> (usize, usize) {
        let mut first = None;
        let mut last = 0;
        for tree in node.to_token_stream() {
            first.get_or_insert(self.start(tree.span()));
            last = self.end(tree.span());
        }
        (first.expect("node without tokens"), last)
    }
    fn slice(&self, (start, end): (usize, usize)) -> &str {
        &self.text[start..end]
    }
}

#[derive(Clone, PartialEq)]
enum Leaf {
    Ident(String),
    Punct(char, Spacing),
    Literal,
    Open,
    Close,
}

struct Tok {
    leaf: Leaf,
    start: usize,
    end: usize,
}

fn flatten(src: &Source, stream: TokenStream, out: &mut Vec<Tok>) {
    for tree in stream {
        let (start, end) = (src.start(tree.span()), src.end(tree.span()));
        match tree {
            TokenTree::Group(group) => {
                let delimited = group.delimiter() != Delimiter::None;
                if delimited {
                    let open = group.span_open();
                    out.push(Tok {
                        leaf: Leaf::Open,
                        start: src.start(open),
                        end: src.end(open),
                    });
                }
                flatten(src, group.stream(), out);
                if delimited {
                    let close = group.span_close();
                    out.push(Tok {
                        leaf: Leaf::Close,
                        start: src.start(close),
                        end: src.end(close),
                    });
                }
            }
            TokenTree::Ident(ident) => out.push(Tok {
                leaf: Leaf::Ident(ident.to_string()),
                start,
                end,
            }),
            TokenTree::Punct(punct) => out.push(Tok {
                leaf: Leaf::Punct(punct.as_char(), punct.spacing()),
                start,
                end,
            }),
            TokenTree::Literal(_) => out.push(Tok {
                leaf: Leaf::Literal,
                start,
                end,
            }),
        }
    }
}

fn tokens<T: ToTokens>(src: &Source, node: &T) -> Vec<Tok> {
    let mut out = Vec::new();
    flatten(src, node.to_token_stream(), &mut out);
    out
}

/// Replace `start..end` with `text`; an empty range inserts.
struct Edit(usize, usize, String);

fn render(src: &Source, (start, end): (usize, usize), mut edits: Vec<Edit>) -> Result<String> {
    edits.sort_by_key(|e| (e.0, e.1));
    let mut out = String::new();
    let mut at = start;
    for Edit(from, to, text) in edits {
        if from < at || to > end {
            return Err(format!("overlapping rewrite at byte {from}"));
        }
        out.push_str(&src.text[at..from]);
        out.push_str(&text);
        at = to;
    }
    out.push_str(&src.text[at..end]);
    Ok(out)
}

/// `self` receivers become `receiver` and `Self` becomes `RulesTxn`;
/// `self::` module paths are left alone.
fn self_edits(toks: &[Tok], receiver: &str, edits: &mut Vec<Edit>) {
    for (i, tok) in toks.iter().enumerate() {
        let Leaf::Ident(name) = &tok.leaf else {
            continue;
        };
        if name == "Self" {
            edits.push(Edit(tok.start, tok.end, "RulesTxn".into()));
        } else if name == "self" && !path_prefix(toks, i) {
            edits.push(Edit(tok.start, tok.end, receiver.into()));
        }
    }
}

fn path_prefix(toks: &[Tok], i: usize) -> bool {
    matches!(
        toks.get(i + 1).map(|t| &t.leaf),
        Some(Leaf::Punct(':', Spacing::Joint))
    ) && matches!(toks.get(i + 2).map(|t| &t.leaf), Some(Leaf::Punct(':', _)))
}

// ---------------------------------------------------------------------------
// Method analysis

fn is_rulestxn_impl(item: &ItemImpl) -> bool {
    item.trait_.is_none()
        && item.generics.params.is_empty()
        && matches!(&*item.self_ty, Type::Path(p) if p.qself.is_none() && p.path.is_ident("RulesTxn"))
}

fn has_attr(attrs: &[syn::Attribute], name: &str) -> bool {
    attrs.iter().any(|a| a.path().is_ident(name))
}

/// The free function an already-converted wrapper calls: `#[inline]` and a
/// body that is one tail call `name[::<..>](self, ..)` (`name(..)` for an
/// associated function without a receiver).
fn wrapper_callee(method: &ImplItemFn) -> Option<String> {
    if !has_attr(&method.attrs, "inline") {
        return None;
    }
    let [Stmt::Expr(Expr::Call(call), None)] = method.block.stmts.as_slice() else {
        return None;
    };
    let Expr::Path(func) = &*call.func else {
        return None;
    };
    if func.qself.is_some() || func.path.leading_colon.is_some() || func.path.segments.len() != 1 {
        return None;
    }
    let callee = func.path.segments[0].ident.to_string();
    if !matches!(method.sig.inputs.first(), Some(FnArg::Receiver(_))) {
        return Some(callee);
    }
    let Some(Expr::Path(first)) = call.args.first() else {
        return None;
    };
    first.path.is_ident("self").then_some(callee)
}

/// Elided lifetimes outside `Fn(..)` sugar and fn pointers, which elide on their own.
#[derive(Default)]
struct Lifetimes {
    elided_refs: Vec<syn::token::And>,
    underscores: Vec<syn::Lifetime>,
    named: usize,
}

impl<'ast> Visit<'ast> for Lifetimes {
    fn visit_type_reference(&mut self, node: &'ast syn::TypeReference) {
        if node.lifetime.is_none() {
            self.elided_refs.push(node.and_token);
        }
        syn::visit::visit_type_reference(self, node);
    }
    fn visit_lifetime(&mut self, node: &'ast syn::Lifetime) {
        if node.ident == "_" {
            self.underscores.push(node.clone());
        } else {
            self.named += 1;
        }
    }
    fn visit_parenthesized_generic_arguments(
        &mut self,
        _: &'ast syn::ParenthesizedGenericArguments,
    ) {
    }
    fn visit_type_bare_fn(&mut self, _: &'ast syn::TypeBareFn) {}
}

fn lifetimes_of(ty: &Type) -> Lifetimes {
    let mut found = Lifetimes::default();
    found.visit_type(ty);
    found
}

struct Converted {
    /// Wrapper with its leading comments and attributes, indented for an impl block.
    wrapper: String,
    /// Free function at column zero.
    free_fn: String,
}

struct MethodContext<'a> {
    src: &'a Source,
    /// Names the free function must not take (existing value items).
    taken: &'a BTreeSet<String>,
    /// Replacement visibility when the method moves to a child module.
    visibility: Option<String>,
    file: &'a str,
}

fn convert(cx: &MethodContext, method: &ImplItemFn, lead: &str) -> Result<Converted> {
    let src = cx.src;
    let sig = &method.sig;
    let name = sig.ident.to_string();
    let here = || format!("{}: {name}", cx.file);
    let receiver = match sig.inputs.first() {
        Some(FnArg::Receiver(receiver)) => Some(receiver),
        _ => None,
    };
    let inputs = sig.inputs.iter().skip(usize::from(receiver.is_some()));
    let sig_toks = tokens(src, sig);
    let body_toks = tokens(src, &method.block);
    let mentions_txn = sig_toks
        .iter()
        .chain(&body_toks)
        .any(|t| t.leaf == Leaf::Ident("txn".into()));
    // An unused receiver keeps the free function free of unused-variable warnings.
    // A body with `#[cfg]`-gated code may not use it in every configuration.
    let gated = body_toks.windows(3).any(|w| {
        w[0].leaf == Leaf::Punct('#', Spacing::Alone)
            && w[1].leaf == Leaf::Open
            && w[2].leaf == Leaf::Ident("cfg".into())
    });
    let uses_receiver = !gated
        && body_toks
            .iter()
            .enumerate()
            .any(|(i, t)| t.leaf == Leaf::Ident("self".into()) && !path_prefix(&body_toks, i));
    let receiver_name = match (mentions_txn, uses_receiver) {
        (false, true) => "txn",
        (true, true) => "rules_txn",
        (false, false) => "_txn",
        (true, false) => "_rules_txn",
    };
    let mut free_name = name.clone();
    if cx.taken.contains(&free_name) {
        free_name = format!("{name}_impl");
        if cx.taken.contains(&free_name) {
            return Err(format!("{}: both {name} and {free_name} are taken", here()));
        }
    }

    // ----- wrapper
    let vis_start = if matches!(method.vis, Visibility::Inherited) {
        None
    } else {
        Some(src.range(&method.vis))
    };
    let head_start = vis_start.map_or(src.range(sig).0, |r| r.0);
    let sig_end = src.range(sig).1;
    let mut edits = Vec::new();
    match (&cx.visibility, vis_start) {
        (Some(vis), Some(range)) => edits.push(Edit(range.0, range.1, vis.clone())),
        (Some(vis), None) => edits.push(Edit(head_start, head_start, format!("{vis} "))),
        (None, _) => {}
    }
    let mut args = Vec::new();
    let mut patterns = Vec::new();
    for (index, input) in inputs.enumerate() {
        let FnArg::Typed(typed) = input else {
            unreachable!()
        };
        match &*typed.pat {
            Pat::Ident(p) if p.by_ref.is_none() && p.subpat.is_none() && typed.attrs.is_empty() => {
                // `mut name` binds mutably in the free function only.
                if p.mutability.is_some() {
                    let range = src.range(p);
                    patterns.push(range);
                    edits.push(Edit(range.0, range.1, p.ident.to_string()));
                }
                args.push(p.ident.to_string());
            }
            pat => {
                let arg = format!("arg{index}");
                let range = src.range(pat);
                patterns.push(range);
                edits.push(Edit(range.0, range.1, arg.clone()));
                args.push(arg);
            }
        }
    }
    // Comments inside the signature stay with the free function only.
    let head_toks: Vec<Tok> = vis_start
        .map(|_| tokens(src, &method.vis))
        .unwrap_or_default()
        .into_iter()
        .chain(tokens(src, sig))
        .collect();
    for pair in head_toks.windows(2) {
        let (from, to) = (pair[0].end, pair[1].start);
        let gap = &src.text[from..to];
        if (gap.contains("//") || gap.contains("/*"))
            && !patterns.iter().any(|&(s, e)| s <= from && to <= e)
        {
            edits.push(Edit(from, to, " ".into()));
        }
    }
    // Generic arguments are spelled out when a parameter type cannot name them.
    let generics: Vec<String> = sig
        .generics
        .params
        .iter()
        .filter_map(|p| match p {
            syn::GenericParam::Type(t) => Some(t.ident.to_string()),
            syn::GenericParam::Const(c) => Some(c.ident.to_string()),
            syn::GenericParam::Lifetime(_) => None,
        })
        .collect();
    let mut param_idents = BTreeSet::new();
    for input in sig.inputs.iter() {
        if let FnArg::Typed(typed) = input {
            for tok in tokens(src, &*typed.ty) {
                if let Leaf::Ident(ident) = tok.leaf {
                    param_idents.insert(ident);
                }
            }
        }
    }
    let turbofish = if generics.iter().all(|g| param_idents.contains(g)) {
        String::new()
    } else {
        format!("::<{}>", generics.join(", "))
    };
    let call_args: Vec<String> = receiver
        .map(|_| "self".to_string())
        .into_iter()
        .chain(args)
        .collect();
    let call = format!("{free_name}{turbofish}({})", call_args.join(", "));
    let mut wrapper = String::from(lead);
    if let (Some(first), Some(last)) = (method.attrs.first(), method.attrs.last()) {
        wrapper.push_str("    ");
        wrapper.push_str(src.slice((src.range(first).0, src.range(last).1)));
        wrapper.push('\n');
    }
    wrapper.push_str("    #[inline]\n    ");
    wrapper.push_str(&render(src, (head_start, sig_end), edits)?);
    wrapper.push_str(&format!(" {{\n        {call}\n    }}"));

    // ----- free function
    let sig_start = src.range(sig).0;
    let block_end = src.range(&method.block).1;
    let mut edits = Vec::new();
    if free_name != name {
        let range = src.range(&sig.ident);
        edits.push(Edit(range.0, range.1, free_name.clone()));
    }
    // A borrowed receiver whose borrow reaches an elided output lifetime is
    // named `'txn` when other inputs would make elision ambiguous.
    let output = match &sig.output {
        ReturnType::Type(_, ty) => Some(lifetimes_of(ty)),
        ReturnType::Default => None,
    };
    let other_lifetimes = sig
        .inputs
        .iter()
        .skip(usize::from(receiver.is_some()))
        .any(|input| {
            let FnArg::Typed(typed) = input else {
                return false;
            };
            let found = lifetimes_of(&typed.ty);
            !found.elided_refs.is_empty() || !found.underscores.is_empty() || found.named > 0
        })
        || sig.generics.lifetimes().next().is_some();
    let elided_output = output
        .as_ref()
        .is_some_and(|o| !o.elided_refs.is_empty() || !o.underscores.is_empty());
    let mut lifetime = "";
    if let Some((_, receiver_lifetime)) = receiver.and_then(|r| r.reference.as_ref()) {
        let receiver = receiver.unwrap();
        if elided_output && (other_lifetimes || receiver_lifetime.is_some()) {
            if receiver_lifetime.is_some() || receiver.colon_token.is_some() {
                return Err(format!(
                    "{}: elided output with an explicit receiver lifetime is unsupported",
                    here()
                ));
            }
            lifetime = "'txn ";
            let output = output.as_ref().unwrap();
            for and in &output.elided_refs {
                let at = src.range(and).1;
                edits.push(Edit(at, at, "'txn ".into()));
            }
            for underscore in &output.underscores {
                let range = src.range(underscore);
                edits.push(Edit(range.0, range.1, "'txn".into()));
            }
            match &sig.generics.lt_token {
                Some(lt) => {
                    let at = src.range(lt).1;
                    edits.push(Edit(at, at, "'txn, ".into()));
                }
                None => {
                    let at = src.range(&sig.ident).1;
                    edits.push(Edit(at, at, "<'txn>".into()));
                }
            }
        }
    }
    let mut receiver_range = (sig_start, sig_start);
    if let Some(receiver) = receiver {
        let receiver_type = if receiver.colon_token.is_some() {
            let ty = tokens(src, &receiver.ty);
            let mut ty_edits = Vec::new();
            self_edits(&ty, receiver_name, &mut ty_edits);
            render(src, src.range(&*receiver.ty), ty_edits)?
        } else {
            let reference = match &receiver.reference {
                Some((_, Some(l))) => format!("&{} ", l),
                Some((_, None)) => format!("&{lifetime}"),
                None => String::new(),
            };
            let mutability = if receiver.mutability.is_some() {
                "mut "
            } else {
                ""
            };
            if receiver.reference.is_some() {
                format!("{reference}{mutability}RulesTxn")
            } else {
                "RulesTxn".to_string()
            }
        };
        let receiver_binding = if receiver.reference.is_none() && receiver.mutability.is_some() {
            format!("mut {receiver_name}")
        } else {
            receiver_name.to_string()
        };
        receiver_range = src.range(receiver);
        edits.push(Edit(
            receiver_range.0,
            receiver_range.1,
            format!("{receiver_binding}: {receiver_type}"),
        ));
    }
    let all_toks: Vec<Tok> = sig_toks.into_iter().chain(body_toks).collect();
    let outside_receiver: Vec<Tok> = all_toks
        .into_iter()
        .filter(|t| t.end <= receiver_range.0 || t.start >= receiver_range.1)
        .collect();
    self_edits(&outside_receiver, receiver_name, &mut edits);
    let mut free_fn = String::new();
    for attr in method.attrs.iter().filter(|a| !a.path().is_ident("doc")) {
        free_fn.push_str(src.slice(src.range(attr)));
        free_fn.push('\n');
    }
    free_fn.push_str(&render(src, (sig_start, block_end), edits)?);
    Ok(Converted { wrapper, free_fn })
}

// ---------------------------------------------------------------------------
// Files

/// Existing value-namespace names a new free function would collide with.
fn value_items(file: &syn::File) -> BTreeSet<String> {
    fn uses(tree: &UseTree, out: &mut BTreeSet<String>) {
        match tree {
            UseTree::Path(p) => uses(&p.tree, out),
            UseTree::Name(n) if n.ident != "self" => {
                out.insert(n.ident.to_string());
            }
            UseTree::Rename(r) => {
                out.insert(r.rename.to_string());
            }
            UseTree::Group(g) => g.items.iter().for_each(|t| uses(t, out)),
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    for item in &file.items {
        let name = match item {
            Item::Fn(f) => &f.sig.ident,
            Item::Const(c) => &c.ident,
            Item::Static(s) => &s.ident,
            Item::Struct(s) if !matches!(s.fields, syn::Fields::Named(_)) => &s.ident,
            Item::Use(u) => {
                uses(&u.tree, &mut out);
                continue;
            }
            _ => continue,
        };
        out.insert(name.to_string());
    }
    out
}

/// Comment lines between two items, without surrounding blank lines.
fn lead_comments(gap: &str) -> String {
    let lines: Vec<&str> = gap.split('\n').collect();
    let first = lines.iter().position(|l| !l.trim().is_empty());
    let last = lines.iter().rposition(|l| !l.trim().is_empty());
    match (first, last) {
        (Some(first), Some(last)) => {
            let mut out = lines[first..=last].join("\n");
            out.push('\n');
            out
        }
        _ => String::new(),
    }
}

struct Module {
    /// Engine-relative path, `/`-separated.
    rel: String,
    /// `crate::engine::...` path of the module.
    path: String,
}

fn module_of(rel: &str) -> Module {
    let stem = rel.strip_suffix(".rs").unwrap();
    let stem = stem.strip_suffix("/mod").unwrap_or(stem);
    Module {
        rel: rel.to_string(),
        path: format!("{ENGINE_PATH}::{}", stem.replace('/', "::")),
    }
}

/// Visibility of a method moved one module down, reaching the same modules.
fn moved_visibility(vis: &Visibility, root: &Module) -> Result<Option<String>> {
    let parent = root
        .path
        .rsplit_once("::")
        .map(|(p, _)| p.to_string())
        .unwrap();
    Ok(match vis {
        Visibility::Inherited => Some("pub(super)".into()),
        Visibility::Public(_) => None,
        Visibility::Restricted(r) if r.in_token.is_none() && r.path.is_ident("crate") => None,
        Visibility::Restricted(r) if r.in_token.is_none() && r.path.is_ident("self") => {
            Some("pub(super)".into())
        }
        Visibility::Restricted(r) if r.in_token.is_none() && r.path.is_ident("super") => {
            Some(format!("pub(in {parent})"))
        }
        Visibility::Restricted(r)
            if r.path.leading_colon.is_none()
                && r.path.segments.first().is_some_and(|s| s.ident == "crate") =>
        {
            None
        }
        _ => {
            return Err(format!(
                "{}: unsupported visibility on a moved method",
                root.rel
            ));
        }
    })
}

/// A child module the tool wrote: `use super::*;`, wrappers and their free functions only.
fn generated_child(file: &syn::File) -> Option<BTreeSet<String>> {
    let mut methods = BTreeSet::new();
    let mut callees = BTreeSet::new();
    let mut free = BTreeSet::new();
    for item in &file.items {
        match item {
            Item::Use(u) if matches!(&u.tree, UseTree::Path(p) if p.ident == "super" && matches!(*p.tree, UseTree::Glob(_))) =>
                {}
            Item::Impl(i) if is_rulestxn_impl(i) => {
                for member in &i.items {
                    let ImplItem::Fn(f) = member else { return None };
                    callees.insert(wrapper_callee(f)?);
                    methods.insert(f.sig.ident.to_string());
                }
            }
            Item::Fn(f) => drop(free.insert(f.sig.ident.to_string())),
            _ => return None,
        }
    }
    (callees == free).then_some(methods)
}

struct Plan {
    /// method name -> child module name, for a split root.
    moves: BTreeMap<String, String>,
}

struct FileOutput {
    text: String,
    /// child module name -> (wrappers, free functions).
    children: BTreeMap<String, Child>,
}

/// A generated child module: wrappers tagged with their source impl block, and free functions.
#[derive(Default)]
struct Child {
    wrappers: Vec<(usize, String)>,
    free_fns: Vec<String>,
}

fn convert_file(module: &Module, text: String, plan: Option<&Plan>) -> Result<FileOutput> {
    let src = Source::new(text);
    let file = syn::parse_file(&src.text).map_err(|e| format!("{}: {e}", module.rel))?;
    let taken = value_items(&file);
    let no_names = BTreeSet::new();
    let mut out = String::new();
    let mut at = 0;
    let mut children: BTreeMap<String, Child> = BTreeMap::new();
    for (block_index, item) in file.items.iter().enumerate() {
        let Item::Impl(block) = item else { continue };
        if !is_rulestxn_impl(block) {
            continue;
        }
        if !block.attrs.is_empty() {
            return Err(format!(
                "{}: attributes on impl RulesTxn are unsupported",
                module.rel
            ));
        }
        let (start, end) = src.range(block);
        let open = src.end(block.brace_token.span.open());
        let close = src.start(block.brace_token.span.close());
        let mut members = Vec::new();
        let mut free_fns = Vec::new();
        let mut changed = false;
        let mut previous = open;
        for member in &block.items {
            let range = src.range(member);
            let lead = lead_comments(&src.text[previous..range.0]);
            previous = range.1;
            let ImplItem::Fn(method) = member else {
                members.push(format!("{lead}    {}", src.slice(range)));
                continue;
            };
            let name = method.sig.ident.to_string();
            let child = plan.and_then(|p| p.moves.get(&name));
            if let Some(callee) = wrapper_callee(method) {
                if child.is_some() {
                    return Err(format!(
                        "{}: {name} is already a wrapper (over {callee}) but the split map moves it; restore the pre-split file",
                        module.rel
                    ));
                }
                members.push(format!("{lead}    {}", src.slice(range)));
                continue;
            }
            changed = true;
            match child {
                Some(child) => {
                    let cx = MethodContext {
                        src: &src,
                        taken: &no_names,
                        visibility: moved_visibility(&method.vis, module)?,
                        file: &module.rel,
                    };
                    let converted = convert(&cx, method, &lead)?;
                    let entry = children.entry(child.clone()).or_default();
                    entry.wrappers.push((block_index, converted.wrapper));
                    entry.free_fns.push(converted.free_fn);
                }
                None => {
                    let cx = MethodContext {
                        src: &src,
                        taken: &taken,
                        visibility: None,
                        file: &module.rel,
                    };
                    let converted = convert(&cx, method, &lead)?;
                    members.push(converted.wrapper);
                    free_fns.push(converted.free_fn);
                }
            }
        }
        if !changed {
            continue;
        }
        out.push_str(&src.text[at..start]);
        let trailing = lead_comments(&src.text[previous..close]);
        if members.is_empty() && trailing.is_empty() {
            // Every method moved: the block goes, and the following blank lines with it.
            at = end;
            continue;
        }
        out.push_str(&src.text[start..open]);
        for (i, member) in members.iter().enumerate() {
            out.push_str(if i == 0 { "\n" } else { "\n\n" });
            out.push_str(member);
        }
        if !trailing.is_empty() {
            out.push('\n');
            out.push_str(trailing.trim_end());
        }
        out.push_str("\n}");
        if !free_fns.is_empty() {
            out.push_str("\n\n");
            out.push_str(&free_fns.join("\n"));
            out.push('\n');
        }
        at = end;
    }
    out.push_str(&src.text[at..]);
    if !children.is_empty() {
        out = declare_children(&module.rel, out, children.keys())?;
    }
    Ok(FileOutput {
        text: out,
        children,
    })
}

/// Declares new child modules right after the root's `use super::*;`.
fn declare_children<'a>(
    rel: &str,
    text: String,
    children: impl Iterator<Item = &'a String>,
) -> Result<String> {
    let src = Source::new(text);
    let file = syn::parse_file(&src.text).map_err(|e| format!("{rel}: {e}"))?;
    let declared: BTreeSet<String> = file
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Mod(m) => Some(m.ident.to_string()),
            _ => None,
        })
        .collect();
    let anchor = file
        .items
        .iter()
        .find_map(|i| match i {
            Item::Use(u) if matches!(&u.tree, UseTree::Path(p) if p.ident == "super" && matches!(*p.tree, UseTree::Glob(_))) => {
                Some(src.range(u).1)
            }
            _ => None,
        })
        .ok_or(format!("{rel}: a split root needs `use super::*;`"))?;
    let new: String = children
        .filter(|c| !declared.contains(*c))
        .map(|c| format!("\nmod {c};"))
        .collect();
    let mut out = src.text.clone();
    out.insert_str(anchor, &new);
    Ok(out)
}

/// Wrappers from one source impl block are blank-line separated; the first
/// wrapper from a later block follows directly (the layout #552 shipped).
fn child_text(child: &Child) -> String {
    let mut wrappers = String::new();
    for (i, (block, wrapper)) in child.wrappers.iter().enumerate() {
        if i > 0 {
            wrappers.push_str(if child.wrappers[i - 1].0 == *block {
                "\n\n"
            } else {
                "\n"
            });
        }
        wrappers.push_str(wrapper);
    }
    format!(
        "use super::*;\n\nimpl RulesTxn {{\n{wrappers}\n}}\n\n{}\n",
        child.free_fns.join("\n\n")
    )
}

// ---------------------------------------------------------------------------
// Split map

/// `[root/child]` headers, each followed by the method names that move from
/// `root.rs` into `root/child.rs`.
fn read_splits(path: &Path) -> Result<BTreeMap<String, Plan>> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut plans: BTreeMap<String, Plan> = BTreeMap::new();
    let mut current: Option<(String, String)> = None;
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let (root, child) = section
                .rsplit_once('/')
                .map_or(("", section), |(r, c)| (r, c));
            if root.is_empty() {
                return Err(format!(
                    "{}:{}: section needs root/child",
                    path.display(),
                    n + 1
                ));
            }
            current = Some((format!("{root}.rs"), child.to_string()));
            continue;
        }
        let Some((root, child)) = &current else {
            return Err(format!(
                "{}:{}: method before any [root/child] section",
                path.display(),
                n + 1
            ));
        };
        let plan = plans.entry(root.clone()).or_insert_with(|| Plan {
            moves: BTreeMap::new(),
        });
        if let Some(previous) = plan.moves.insert(line.to_string(), child.clone()) {
            return Err(format!(
                "{}:{}: {line} already maps to {previous}",
                path.display(),
                n + 1
            ));
        }
    }
    Ok(plans)
}

// ---------------------------------------------------------------------------

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            rust_files(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn run(engine: &Path, splits: &Path, check: bool) -> Result<Vec<String>> {
    let plans = read_splits(splits)?;
    let mut files = Vec::new();
    rust_files(engine, &mut files)?;
    let rel_of = |p: &Path| {
        p.strip_prefix(engine)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/")
    };
    let mut outputs: BTreeMap<String, String> = BTreeMap::new();
    let mut originals: BTreeMap<String, String> = BTreeMap::new();
    for path in &files {
        originals.insert(
            rel_of(path),
            fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?,
        );
    }
    // Split roots first: their children are written whole.
    let mut regenerated = BTreeSet::new();
    for (root, plan) in &plans {
        let Some(text) = originals.get(root) else {
            return Err(format!("split root {root} does not exist"));
        };
        let module = module_of(root);
        let output = convert_file(&module, text.clone(), Some(plan))?;
        let stem = root.strip_suffix(".rs").unwrap();
        for (child, generated) in &output.children {
            let rel = format!("{stem}/{child}.rs");
            if let Some(existing) = originals.get(&rel) {
                let parsed = syn::parse_file(existing).map_err(|e| format!("{rel}: {e}"))?;
                let Some(methods) = generated_child(&parsed) else {
                    return Err(format!(
                        "{rel} holds more than generated wrappers, but {root} still holds methods the split map moves there; port them by hand"
                    ));
                };
                let moving: BTreeSet<&String> = plan
                    .moves
                    .iter()
                    .filter(|(_, c)| *c == child)
                    .map(|(m, _)| m)
                    .collect();
                for dropped in methods.iter().filter(|m| !moving.contains(m)) {
                    eprintln!(
                        "note: regenerating {rel} drops {dropped}, which {root} no longer defines"
                    );
                }
            }
            outputs.insert(rel.clone(), child_text(generated));
            regenerated.insert(rel);
        }
        outputs.insert(root.clone(), output.text);
    }
    for (rel, text) in &originals {
        if rel == DEFINING || outputs.contains_key(rel) {
            continue;
        }
        let output = convert_file(&module_of(rel), text.clone(), None)?;
        outputs.insert(rel.clone(), output.text);
    }
    let mut changed = Vec::new();
    for (rel, text) in &outputs {
        if originals.get(rel) == Some(text) {
            continue;
        }
        changed.push(rel.clone());
        if !check {
            let path = engine.join(rel);
            fs::create_dir_all(path.parent().unwrap()).map_err(|e| format!("{rel}: {e}"))?;
            fs::write(path, text).map_err(|e| format!("{rel}: {e}"))?;
        }
    }
    Ok(changed)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let check = args.iter().any(|a| a == "--check");
    let positional: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let [engine, splits] = positional.as_slice() else {
        eprintln!("usage: rulestxn-split [--check] ENGINE_DIR SPLITS_FILE");
        return ExitCode::from(2);
    };
    match run(Path::new(engine), Path::new(splits), check) {
        Ok(changed) => {
            for rel in &changed {
                println!("{rel}");
            }
            if check && !changed.is_empty() {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(error) => {
            eprintln!("rulestxn-split: {error}");
            ExitCode::FAILURE
        }
    }
}
