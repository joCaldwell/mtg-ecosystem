use super::*;

/// CR 702.16a,g: None denotes the existing per-member own-color rule.
pub(super) fn granted_keywords(
    grant: &ast::GainedAbility,
    what: &ast::ObjectRef,
) -> Result<Option<Vec<Change>>, Failure> {
    let one = |k| Change::AddKeywords { keywords: vec![k] };
    let ast::GainedAbility::Keyword(g) = grant else {
        return keyword(grant).map(|k| Some(vec![one(k)]));
    };
    let ast::GainedAbilityKeyword {
        keyword: k,
        protection_attachment_exception,
        cost_definition,
    } = &**g;
    // CR 702.16c-d: "This effect doesn't remove <this Aura>" exempts an
    // attachment from the protection's SBA, which the printed keyword's
    // runtime has no exception for; a defined cost is a cost no keyword
    // here reads.
    if protection_attachment_exception.is_some() {
        return Err(gap("modifier:protection:attachment-exception"));
    }
    if cost_definition.is_some() {
        return Err(gap("modifier:grant:cost-definition"));
    }
    let k = &**k;
    let (true, Some(from)) = (k.keyword == "protection", k.from.as_deref()) else {
        return keyword(grant).map(|k| Some(vec![one(k)]));
    };
    let mut bare = k.clone();
    bare.from = None;
    if !bare_keyword(&bare, "protection") {
        return Err(gap("modifier:parameterized-keyword"));
    }
    use ast::ProtectionScope as P;
    match from {
        [P::ColorsOf(of)] => {
            let Some(crate::references::Resolved {
                entry: crate::resolution::RefEntry::Ref(entry),
            }) = crate::references::object(&of.what)
            else {
                return Err(gap("modifier:protection:colors-of"));
            };
            match &*entry.r#ref {
                crate::resolution::ResolvedRef::BoundVar(bound)
                    if crate::references::path(what).as_deref() == Some(bound.id.as_str()) =>
                {
                    Ok(None)
                }
                _ => Err(gap("modifier:protection:colors-of")),
            }
        }
        scopes => crate::compose::keywords::protection(scopes)
            .map(|p| Some(p.changes()))
            .map_err(|reason| gap(&format!("modifier:protection:{reason}"))),
    }
}
