//! Typed archive paths that can own a range of printed ability text.
use crate::ast::{self, PrintedBlock, PrintedCarrier, PrintedSymbol};
use std::collections::BTreeSet;

fn within(path: &str, parent: &str) -> bool {
    path == parent
        || path
            .strip_prefix(parent)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

fn is_step(path: &str) -> bool {
    path.rsplit_once('/')
        .is_some_and(|(list, _)| list.ends_with("/steps"))
}

pub(crate) struct SpanFields<'a> {
    pub block: PrintedBlock<'a>,
    fields: BTreeSet<String>,
    options: Vec<(String, usize)>,
    replacements: BTreeSet<String>,
    pub symbols: Vec<(String, PrintedSymbol<'a>)>,
}

impl<'a> SpanFields<'a> {
    pub fn new(ability: &'a ast::Ability) -> Self {
        let block = ability.printed_block();
        let fields = std::iter::once(String::new())
            .chain(block.fields.iter().map(|key| format!("/{key}")))
            .collect();
        let mut result = Self {
            block,
            fields,
            options: Vec::new(),
            replacements: BTreeSet::new(),
            symbols: Vec::new(),
        };
        ability.visit_printed(|path, carrier| match carrier {
            PrintedCarrier::Symbol(symbol) => {
                result.symbols.push((path.to_owned(), symbol));
            }
            PrintedCarrier::Replacement => {
                result.fields.insert(path.to_owned());
                result.replacements.insert(path.to_owned());
            }
            PrintedCarrier::Options(count) => {
                result.options.push((path.to_owned(), count));
                result
                    .fields
                    .extend((0..count).map(|index| format!("{path}/{index}")));
            }
            PrintedCarrier::Field | PrintedCarrier::Sentence => {
                result.fields.insert(path.to_owned());
            }
            PrintedCarrier::Number(_) | PrintedCarrier::Clause(_) => {}
        });
        result
    }

    pub fn contains(&self, path: &str) -> bool {
        self.fields.contains(path)
    }

    /// Whether a sentence of its own can print the field at `path`. A whole
    /// step is its sentence's, except a replacement of another (CR 614.15).
    pub fn completes(&self, path: &str) -> bool {
        self.contains(path) && (self.replacements.contains(path) || !is_step(path))
    }

    /// The one outermost options array with the printed number of bullets.
    pub fn options(&self, count: usize) -> Option<&str> {
        let mut matches = self.options.iter().filter_map(|(path, size)| {
            (*size == count
                && !self
                    .options
                    .iter()
                    .any(|(other, size)| *size == count && other != path && within(path, other)))
            .then_some(path.as_str())
        });
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    }

    /// Whether the clause for `field` reads the symbol at `path`.
    pub fn owns_symbol(&self, field: &str, path: &str, nested: &[&str]) -> bool {
        if !within(path, field) {
            return false;
        }
        if self.replacements.contains(field)
            && !path
                .strip_prefix(field)
                .is_some_and(|part| within(part, "/condition") || within(part, "/instead"))
        {
            return false;
        }
        nested.iter().all(|other| {
            !within(path, other)
                || (self.replacements.contains(*other)
                    && path
                        .strip_prefix(other)
                        .is_some_and(|part| within(part, "/original")))
        })
    }
}
