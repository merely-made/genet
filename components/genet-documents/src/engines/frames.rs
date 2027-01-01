use genet_document_resources::ResourceResponseSnapshot;
use genet_document_resources::{
    FrameSource, ResolvedDocumentResources, ResolvedFrame, ResolvedStylesheet, ResourceKind,
    ResourceLimits, StylesheetOwner,
};
use genet_host_api::{PageFetcher, ResourceFetcher};
use genet_scripted_dom::html_encoding::{
    DecodedHtmlDocument, DocumentEncoding, HtmlDecodeOptions, decode_html_document,
};

use crate::browsing_context::{
    ActiveDocument, BrowsingContextId, BrowsingContextTree, FrameAttributes,
};

pub(crate) const MAX_FRAME_DEPTH: usize = 8;

pub(crate) struct ChildFrame {
    pub(crate) owner_node: u64,
    pub(crate) context: BrowsingContextId,
    pub(crate) document: Option<genet_livery::LiveryDocument<genet_scripted_dom::ScriptedDom>>,
    pub(crate) children: Vec<ChildFrame>,
    pub(crate) last_size: (u32, u32),
    pub(crate) outcome: FrameOutcome,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrameLoadReport {
    pub owner_node: u64,
    pub context: BrowsingContextId,
    pub outcome: FrameOutcome,
    pub url: String,
    pub sandbox: crate::browsing_context::SandboxFlags,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameOutcome {
    Load,
    Error,
    Deferred,
}

pub(crate) struct FrameBuild<'a> {
    pub(crate) snapshot: &'a ResourceResponseSnapshot,
    pub(crate) parent_encoding: DocumentEncoding,
    pub(crate) decode_options: HtmlDecodeOptions,
    pub(crate) fetcher: Option<&'a PageFetcher<'a, dyn ResourceFetcher + 'a>>,
    pub(crate) limits: ResourceLimits,
    pub(crate) author_css: &'a [String],
}

pub(crate) fn build_child_frames(
    tree: &mut BrowsingContextTree,
    parent_context: BrowsingContextId,
    parent_url: Option<&str>,
    frames: &[ResolvedFrame],
    build: &FrameBuild<'_>,
    ancestor_urls: &mut Vec<String>,
    depth: usize,
) -> Vec<ChildFrame> {
    frames
        .iter()
        .filter_map(|frame| {
            build_child_frame(
                tree,
                parent_context,
                parent_url,
                frame,
                build,
                ancestor_urls,
                depth,
            )
        })
        .collect()
}

fn build_child_frame(
    tree: &mut BrowsingContextTree,
    parent_context: BrowsingContextId,
    parent_url: Option<&str>,
    frame: &ResolvedFrame,
    build: &FrameBuild<'_>,
    ancestor_urls: &mut Vec<String>,
    depth: usize,
) -> Option<ChildFrame> {
    let context = tree.create_child(
        parent_context,
        frame.owner_node,
        &FrameAttributes {
            name: frame.name.clone(),
            sandbox: frame.sandbox.clone(),
            allow: frame.allow.clone(),
            loading: frame.loading.clone(),
        },
    )?;

    let lazy = frame
        .loading
        .as_deref()
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("lazy"));
    if lazy {
        return Some(ChildFrame {
            owner_node: frame.owner_node,
            context,
            document: None,
            children: Vec::new(),
            last_size: (0, 0),
            outcome: FrameOutcome::Deferred,
        });
    }
    if frame.failed {
        return Some(ChildFrame {
            owner_node: frame.owner_node,
            context,
            document: None,
            children: Vec::new(),
            last_size: (0, 0),
            outcome: FrameOutcome::Error,
        });
    }

    let recursive = frame.source_kind == FrameSource::Src
        && ancestor_urls
            .iter()
            .any(|ancestor| ancestor == &frame.resolved_url);
    let response = build.snapshot.frame_response(frame, parent_url);
    if recursive || depth >= MAX_FRAME_DEPTH || (frame.source.is_empty() && response.is_none()) {
        return Some(ChildFrame {
            owner_node: frame.owner_node,
            context,
            document: None,
            children: Vec::new(),
            last_size: (0, 0),
            outcome: FrameOutcome::Load,
        });
    }

    let base_url = match frame.source_kind {
        FrameSource::SrcDoc => parent_url.map(str::to_owned),
        _ => Some(frame.resolved_url.clone()),
    };

    let mut options = build.decode_options;
    let frame_origin = tree.mint_origin(&frame.resolved_url);
    let sandboxed = tree
        .get(context)?
        .sandbox()
        .contains(crate::browsing_context::SandboxFlags::ORIGIN);
    options.same_origin_parent_encoding = (!sandboxed
        && tree
            .get(parent_context)?
            .document()
            .origin
            .is_same_origin(&frame_origin))
    .then_some(build.parent_encoding.encoding);
    let decoded = if let Some(response) = response {
        decode_html_document(&response.bytes, response.content_type.as_deref(), options)
    } else {
        DecodedHtmlDocument::from_text(frame.source.as_str(), None)
    };
    let dom =
        genet_scripted_dom::ScriptedDom::from_decoded_document(&decoded, build.decode_options);
    let fetcher = build.fetcher.map(|fetcher| {
        let embedder = fetcher.page();
        let page = embedder.frame(base_url.as_deref().unwrap_or(&frame.resolved_url));
        let page = page.with_referrer_policy(
            match super::livery::document_referrer_policy(&[], &decoded.source) {
                "" if frame.source_kind == FrameSource::SrcDoc => embedder.referrer_policy(),
                own => own,
            },
        );
        fetcher.for_page(if sandboxed { page.sandboxed() } else { page })
    });
    let (resources, snapshot) = match &fetcher {
        Some(fetcher) => ResolvedDocumentResources::resolve_with_limits_and_snapshot(
            &dom,
            base_url.as_deref(),
            fetcher,
            build.limits,
        ),
        None => (
            ResolvedDocumentResources::discover(&dom, base_url.as_deref()),
            ResourceResponseSnapshot::default(),
        ),
    };

    let origin = tree.mint_origin(&frame.resolved_url);
    if let Some(child) = tree.get_mut(context) {
        let sandboxed = child
            .sandbox()
            .contains(crate::browsing_context::SandboxFlags::ORIGIN);
        let origin = if sandboxed {
            child.document().origin.clone()
        } else {
            origin
        };
        child.navigate(ActiveDocument {
            url: frame.resolved_url.clone(),
            origin,
            initial_about_blank: false,
            asker: Default::default(),
        });
    }

    let document = build_document(&resources, dom, build.author_css);
    ancestor_urls.push(frame.resolved_url.clone());
    let children = build_child_frames(
        tree,
        context,
        base_url.as_deref(),
        &resources.frames,
        &FrameBuild {
            snapshot: &snapshot,
            parent_encoding: decoded.encoding,
            fetcher: fetcher.as_ref(),
            ..*build
        },
        ancestor_urls,
        depth + 1,
    );
    ancestor_urls.pop();
    Some(ChildFrame {
        owner_node: frame.owner_node,
        context,
        document: Some(document),
        children,
        last_size: (0, 0),
        outcome: FrameOutcome::Load,
    })
}

fn build_document(
    resources: &ResolvedDocumentResources,
    dom: genet_scripted_dom::ScriptedDom,
    author_css: &[String],
) -> genet_livery::LiveryDocument<genet_scripted_dom::ScriptedDom> {
    let mut sheets = author_css
        .iter()
        .enumerate()
        .map(|(document_order, text)| ResolvedStylesheet {
            sheet_id: u64::MAX.saturating_sub(document_order as u64),
            owner: StylesheetOwner::Inline,
            owner_node: None,
            owner_version: 0,
            source_url: None,
            requested_url: None,
            content_type: None,
            media: None,
            imports: Vec::new(),
            import_parent: None,
            text: text.clone(),
            document_order: document_order as u64,
        })
        .collect::<Vec<_>>();
    sheets.extend(resources.stylesheets.iter().cloned());
    let mut styles = genet_livery::StyleSet::page_resources(&sheets);
    styles.set_document_base_url(resources.document_url.as_deref());
    let mut document = genet_livery::LiveryDocument::new(
        dom,
        styles,
        genet_livery::Device::screen(300.0, 150.0).without_scripts(),
    );
    for (url, bytes) in resources.files(ResourceKind::Image) {
        document.set_image_resource(url, bytes);
    }
    document.replace_font_resources(resources.files(ResourceKind::Font));
    document
}

impl ChildFrame {
    pub(crate) fn find(frames: &[ChildFrame], owner_node: u64) -> Option<&ChildFrame> {
        frames.iter().find_map(|frame| {
            (frame.owner_node == owner_node)
                .then_some(frame)
                .or_else(|| ChildFrame::find(&frame.children, owner_node))
        })
    }

    pub(crate) fn reports(
        frames: &[ChildFrame],
        tree: &BrowsingContextTree,
        out: &mut Vec<FrameLoadReport>,
    ) {
        for frame in frames {
            if let Some(context) = tree.get(frame.context) {
                out.push(FrameLoadReport {
                    owner_node: frame.owner_node,
                    context: frame.context,
                    outcome: frame.outcome,
                    url: context.document().url.clone(),
                    sandbox: context.sandbox(),
                });
            }
            ChildFrame::reports(&frame.children, tree, out);
        }
    }
}
