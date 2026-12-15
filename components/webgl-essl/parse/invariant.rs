// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::collections::BTreeMap;

use super::{Error, ExternalDecl, Keyword, Parser, Punct, Span, TokenKind};

impl Parser {
    /// ESSL §4.6.1. The standalone form can name built-ins or previously
    /// declared globals; it is not a new declaration or a static access.
    pub(super) fn invariant_decl(
        &mut self,
        decls: &mut Vec<ExternalDecl>,
        invariants: &mut BTreeMap<String, Span>,
    ) -> Result<(), Error> {
        if matches!(
            self.peek_kind(),
            Some(TokenKind::Keyword(
                Keyword::Varying
                    | Keyword::Out
                    | Keyword::Flat
                    | Keyword::Smooth
                    | Keyword::Centroid
            ))
        ) {
            let start = decls.len();
            self.external_decl(decls)?;
            for decl in &decls[start..] {
                let ExternalDecl::Global(g) = decl else {
                    unreachable!("storage qualifier starts a global declaration");
                };
                invariants.insert(g.name.clone(), g.name_span);
            }
        } else {
            loop {
                let (name, span) = self.expect_ident("invariant variable")?;
                invariants.insert(name, span);
                if self.eat_punct(Punct::Comma).is_none() {
                    break;
                }
            }
            self.expect_punct(Punct::Semi, "`;` after invariant declaration")?;
        }
        Ok(())
    }
}
