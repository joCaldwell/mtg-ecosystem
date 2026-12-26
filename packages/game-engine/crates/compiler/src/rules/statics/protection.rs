use super::*;

/// CR 702.16a,g: None denotes the existing per-member own-color rule.
pub(super) fn granted_protection(
    grant: &ast::GainedAbility,
    what: &ast::ObjectRef,
) -> Result<Option<Vec<Change>>, Failure> {
    let ast::GainedAbility::Keyword(g) = grant else {
        return Err(gap(&format!("modifier:grant:{}", variant(grant))));
    };
    let ast::GainedAbilityKeyword {
        keyword: k,
        protection_attachment_exception,
        cost_definition,
        variants_among,
    } = &**g;
    use ast::ProtectionAttachmentException as Exception;
    let keeps = match protection_attachment_exception.as_deref() {
        None => kir::Keeps::Nothing,
        Some(Exception::SourceAura(a)) if matches!(&*a.aura, ast::ObjectRef::This(_)) => {
            kir::Keeps::ThisAura
        }
        Some(Exception::Auras(_)) => kir::Keeps::Auras,
        _ => return Err(gap("modifier:protection:attachment-exception")),
    };
    if cost_definition.is_some() || variants_among.is_some() {
        return Err(gap("modifier:grant:cost-definition"));
    }
    let k = &**k;
    let (true, Some(from)) = (k.keyword == "protection", k.from.as_deref()) else {
        return Err(gap("modifier:parameterized-keyword"));
    };
    if crate::compose::keywords::parameters(k) != ["from"] {
        return Err(gap("modifier:parameterized-keyword"));
    }
    use ast::ProtectionScope as P;
    match from {
        [P::ColorsOf(of)] if keeps == kir::Keeps::Nothing => {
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
        scopes => crate::compose::keywords::protection(scopes, true)
            .map(|p| {
                let mut grants = p.changes();
                for change in &mut grants {
                    if let Change::Protection {
                        keeps: exception, ..
                    } = change
                    {
                        *exception = keeps;
                    }
                }
                Some(grants)
            })
            .map_err(|reason| gap(&format!("modifier:protection:{reason}"))),
    }
}
