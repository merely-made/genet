use std::collections::HashMap;

use genet_host_api::{Destination, ResourceResponse};
use livery::stylesheet::{ImportRule, leading_imports};

use crate::{
    ResolvedDocumentResources, ResolvedImportRule, ResolvedStylesheet, ResourceDiagnostic,
    ResourceLimits, ResponseFetcher, StylesheetImportParent, StylesheetOwner, is_css_response,
    resolve_url,
};

/// The sheets around the one that is read, by their addresses.
#[derive(Default)]
pub(crate) struct ImportTrail {
    active: Vec<String>,
    depth: usize,
}

#[derive(Default)]
pub(crate) struct StylesheetOrder {
    document_order: u64,
    next_sheet_id: u64,
}

impl StylesheetOrder {
    pub(crate) fn allocate_sheet_id(&mut self) -> u64 {
        let id = self.next_sheet_id;
        self.next_sheet_id = self.next_sheet_id.saturating_add(1);
        id
    }
}

/// Adds the sheet to the result, behind the sheets that it imports.
pub(crate) fn expand_stylesheet(
    mut sheet: ResolvedStylesheet,
    fetch: &mut Option<&mut ResponseFetcher<'_>>,
    cached: &mut HashMap<String, Option<ResourceResponse>>,
    trail: &mut ImportTrail,
    limits: ResourceLimits,
    order: &mut StylesheetOrder,
    result: &mut ResolvedDocumentResources,
) {
    let source_url = sheet.source_url.clone();
    let entered = source_url
        .clone()
        .filter(|source| !trail.active.contains(source));
    let left_at = trail.active.len();
    trail.active.extend(entered);

    let (imports, some_are_late) = leading_imports(&sheet.text);
    let resolved = |import: &ImportRule| ResolvedImportRule {
        authored_url: import.url().to_owned(),
        resolved_url: resolve_url(source_url.as_deref(), import.url()),
        child_sheet_id: None,
    };
    sheet.imports = imports.iter().map(resolved).collect();
    if some_are_late {
        result
            .diagnostics
            .push(ResourceDiagnostic::ImportRuleOutOfOrder {
                source_url: source_url.clone(),
            });
    }
    for (import_index, import) in imports.iter().enumerate() {
        if !import.is_supported() || import.url().is_empty() {
            continue;
        }
        if !import.request_options().is_empty() {
            result
                .diagnostics
                .push(ResourceDiagnostic::ImportRuleUnsupportedCondition {
                    source_url: source_url.clone(),
                    authored_url: import.url().to_owned(),
                    condition: import.request_options().to_owned(),
                });
            continue;
        }
        let request = SheetRequest {
            source_url: &source_url,
            rule: &sheet.imports[import_index],
            limits,
        };
        let (response, text) = match request.answer(fetch, cached, trail) {
            Ok(answer) => answer,
            Err(diagnostic) => {
                result.diagnostics.push(diagnostic);
                continue;
            },
        };
        let sheet_id = order.allocate_sheet_id();
        let import_parent = StylesheetImportParent {
            sheet_id: sheet.sheet_id,
            import_index,
        };
        let media = import.media().to_string();
        let child = ResolvedStylesheet {
            sheet_id,
            owner: StylesheetOwner::Imported,
            owner_node: sheet.owner_node,
            source_url: Some(response.final_url),
            requested_url: Some(sheet.imports[import_index].resolved_url.clone()),
            content_type: response.content_type,
            media: (!media.is_empty()).then_some(media),
            imports: Vec::new(),
            import_parent: Some(import_parent),
            text,
            document_order: 0,
        };
        sheet.imports[import_index].child_sheet_id = Some(sheet_id);
        trail.depth += 1;
        expand_stylesheet(child, fetch, cached, trail, limits, order, result);
        trail.depth -= 1;
    }
    sheet.document_order = order.document_order;
    order.document_order = order.document_order.saturating_add(1);
    result.stylesheets.push(sheet);
    trail.active.truncate(left_at);
}

struct SheetRequest<'a> {
    source_url: &'a Option<String>,
    rule: &'a ResolvedImportRule,
    limits: ResourceLimits,
}

impl SheetRequest<'_> {
    fn answer(
        &self,
        fetch: &mut Option<&mut ResponseFetcher<'_>>,
        cached: &mut HashMap<String, Option<ResourceResponse>>,
        trail: &ImportTrail,
    ) -> Result<(ResourceResponse, String), ResourceDiagnostic> {
        let source_url = || self.source_url.clone();
        let authored_url = || self.rule.authored_url.clone();
        let resolved_url = || self.rule.resolved_url.clone();
        if trail.depth >= self.limits.max_import_depth {
            return Err(ResourceDiagnostic::ImportRuleDepthLimit {
                source_url: source_url(),
                resolved_url: resolved_url(),
                max_depth: self.limits.max_import_depth,
            });
        }
        let response = fetch.as_deref_mut().and_then(|fetch| {
            cached
                .entry(resolved_url())
                .or_insert_with(|| fetch(&self.rule.resolved_url, Destination::Style))
                .clone()
        });
        let Some(mut response) = response else {
            return Err(ResourceDiagnostic::ImportRuleUnavailable {
                source_url: source_url(),
                authored_url: authored_url(),
                resolved_url: resolved_url(),
            });
        };
        if !is_css_response(response.content_type.as_deref()) {
            return Err(ResourceDiagnostic::ImportRuleUnsupportedContentType {
                source_url: source_url(),
                authored_url: authored_url(),
                resolved_url: resolved_url(),
                content_type: response.content_type.unwrap_or_default(),
            });
        }
        if response.bytes.len() > self.limits.max_stylesheet_bytes {
            return Err(ResourceDiagnostic::ImportRuleBodyLimit {
                source_url: source_url(),
                authored_url: authored_url(),
                resolved_url: resolved_url(),
                max_bytes: self.limits.max_stylesheet_bytes,
            });
        }
        if trail.active.contains(&response.final_url) {
            return Err(ResourceDiagnostic::ImportRuleCycle {
                source_url: source_url(),
                resolved_url: resolved_url(),
            });
        }
        match String::from_utf8(std::mem::take(&mut response.bytes)) {
            Ok(text) => Ok((response, text)),
            Err(_) => Err(ResourceDiagnostic::ImportRuleInvalidUtf8 {
                source_url: source_url(),
                authored_url: authored_url(),
                resolved_url: resolved_url(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use genet_static_dom::StaticDocument;

    use super::*;
    use crate::resolve_responses_with_limits;

    #[test]
    fn imports_that_never_count_are_not_asked_for() {
        let document = StaticDocument::parse(
            r#"<style>
                @layer base;
                @import "a.css" layer(base) supports(display: grid) screen and (width > 10px);
                @import "b.css" supports(display: nonsense);
                @import "";
                @import "c.css" not all;
                p { color: red }
            </style>"#,
        );
        let mut asked = Vec::new();
        let mut fetch = |url: &str, destination| {
            asked.push((url.to_owned(), destination));
            Some(ResourceResponse::new(url, b"p { color: green }".to_vec()))
        };
        let page = Some("https://example.test/dir/page.html");
        let limits = ResourceLimits::default();
        let resources = resolve_responses_with_limits(&document, page, &mut fetch, limits);
        assert!(resources.diagnostics.is_empty(), "{resources:#?}");
        assert_eq!(
            asked,
            ["a", "c"].map(|name| {
                let url = format!("https://example.test/dir/{name}.css");
                (url, Destination::Style)
            })
        );
        let [first, second, root] = &resources.stylesheets[..] else {
            panic!("{resources:#?}");
        };
        assert_eq!(first.media.as_deref(), Some("screen and (width > 10px)"));
        assert_eq!(second.media.as_deref(), Some("not all"));
        let children = root.imports.iter().map(|import| import.child_sheet_id);
        assert_eq!(
            children.collect::<Vec<_>>(),
            [Some(first.sheet_id), None, None, Some(second.sheet_id)]
        );
    }
}
