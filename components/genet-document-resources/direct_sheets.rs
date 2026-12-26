use genet_host_api::Destination;
use layout_dom_api::LayoutDom;

use crate::sheet_owner::SheetOwners;
use crate::sheet_type::SheetTypes;
use crate::stylesheet_owner::{StylesheetLink, inline_stylesheet, stylesheet_link};
use crate::{
    ResolvedDocumentResources, ResolvedStylesheet, ResourceDiagnostic, ResourceLimits,
    ResponseFetcher, StylesheetOwner, resolve_url,
};

/// Reads the sheets that elements bring in themselves, in tree order with the shadow trees.
pub(crate) struct DirectSheets<'a, 'b, 'c> {
    pub(crate) document_url: Option<&'a str>,
    pub(crate) fetch: &'a mut Option<&'b mut ResponseFetcher<'c>>,
    pub(crate) limits: ResourceLimits,
    pub(crate) types: SheetTypes<'a>,
    pub(crate) owners: &'a SheetOwners,
    pub(crate) result: &'a mut ResolvedDocumentResources,
    pub(crate) sheets: Vec<ResolvedStylesheet>,
}

impl DirectSheets<'_, '_, '_> {
    pub(crate) fn read<D: LayoutDom>(&mut self, dom: &D, node: D::NodeId) {
        if let Some(inline) = inline_stylesheet(dom, node) {
            let mut sheet = self.sheet_of(StylesheetOwner::Inline, dom.opaque_id(node));
            sheet.media = inline.media;
            sheet.text = inline.text;
            self.sheets.push(sheet);
        }
        if let Some(link) = stylesheet_link(dom, node) {
            let owner = dom.opaque_id(node);
            match self.load(owner, link) {
                Ok(sheet) => self.sheets.push(sheet),
                Err(diagnostic) => {
                    if diagnostic.is_failed_sheet() {
                        self.result.note_failed_sheet(Some(owner));
                    }
                    self.result.diagnostics.push(diagnostic);
                },
            }
        }
        for child in dom.dom_children(node) {
            self.read(dom, child);
        }
        if let Some(root) = dom.shadow_root(node) {
            self.read(dom, root);
        }
    }

    fn sheet_of(&self, kind: StylesheetOwner, owner: u64) -> ResolvedStylesheet {
        let base = self.owners.base(owner, self.document_url);
        ResolvedStylesheet {
            sheet_id: 0,
            owner: kind,
            owner_node: Some(owner),
            owner_version: self.owners.version(owner),
            source_url: base.map(str::to_owned),
            requested_url: None,
            content_type: None,
            media: None,
            imports: Vec::new(),
            import_parent: None,
            text: String::new(),
            document_order: 0,
        }
    }

    fn load(
        &mut self,
        owner: u64,
        link: StylesheetLink,
    ) -> Result<ResolvedStylesheet, ResourceDiagnostic> {
        let authored_url = link.href;
        let base = self.owners.base(owner, self.document_url);
        let resolved_url = resolve_url(base, &authored_url);
        let Some(fetch) = self.fetch.as_deref_mut() else {
            return Err(ResourceDiagnostic::LinkedStylesheetNoByteAuthority {
                authored_url,
                resolved_url,
            });
        };
        let Some(response) = fetch(&resolved_url, Destination::Style) else {
            return Err(ResourceDiagnostic::LinkedStylesheetUnavailable {
                authored_url,
                resolved_url,
            });
        };
        if !self.types.accept(&response) {
            return Err(ResourceDiagnostic::LinkedStylesheetUnsupportedContentType {
                authored_url,
                resolved_url,
                content_type: response.content_type.unwrap_or_default(),
            });
        }
        if response.bytes.len() > self.limits.max_stylesheet_bytes {
            return Err(ResourceDiagnostic::LinkedStylesheetBodyLimit {
                authored_url,
                resolved_url,
                max_bytes: self.limits.max_stylesheet_bytes,
            });
        }
        let Ok(text) = String::from_utf8(response.bytes) else {
            return Err(ResourceDiagnostic::LinkedStylesheetInvalidUtf8 {
                authored_url,
                resolved_url,
            });
        };
        Ok(ResolvedStylesheet {
            source_url: Some(response.final_url),
            requested_url: Some(resolved_url),
            content_type: response.content_type,
            media: link.media,
            text,
            ..self.sheet_of(StylesheetOwner::Linked, owner)
        })
    }
}
