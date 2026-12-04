// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::manifest::{RefMatch, Reference};

/// Diagnostic directory walking uses the same XHTML link and metadata
/// elements as WPT manifest discovery. Each linked document is scored directly.
pub(crate) fn source_references(doc_url: &str, html: &str) -> Vec<Reference> {
    let doc = StaticDocument::parse_auto(html);
    let no_ns = layout_dom_api::Namespace::default();
    let mut stack = vec![doc.document()];
    let mut refs = Vec::new();
    let mut default_range = None;
    let mut keyed = HashMap::new();
    let resolve = |href: &str| genet_document_resources::resolve_url(Some(doc_url), href);
    while let Some(id) = stack.pop() {
        let attr = |name: &str| doc.attribute(id, &no_ns, &LocalName::from(name));
        match doc
            .element_name(id)
            .filter(|q| q.ns.as_str() == "http://www.w3.org/1999/xhtml")
            .map(|q| q.local.as_str())
        {
            Some("link") => {
                if let (Some(rel), Some(href)) = (attr("rel"), attr("href")) {
                    let relation = match rel {
                        "match" => Some(RefMatch::Equal),
                        "mismatch" => Some(RefMatch::NotEqual),
                        _ => None,
                    };
                    if let Some(relation) = relation {
                        refs.push(Reference {
                            url: href.trim().into(),
                            relation,
                            fuzzy: None,
                        });
                    }
                }
            },
            Some("meta") if attr("name") == Some("fuzzy") => {
                if let Some(content) = attr("content")
                    && let Some(range) = parse_fuzzy_content(content)
                {
                    if let Some((key, _)) = content.rsplit_once(':') {
                        keyed.insert(resolve(key.trim()), range);
                    } else {
                        default_range = Some(range);
                    }
                }
            },
            _ => {},
        }
        let start = stack.len();
        stack.extend(doc.dom_children(id));
        stack[start..].reverse();
    }
    for reference in &mut refs {
        reference.fuzzy = keyed
            .get(&resolve(&reference.url))
            .copied()
            .or(default_range);
    }
    refs
}

pub(crate) fn resolve_reftest_reference(
    test_path: &Path,
    href: &str,
    tests_root: &Path,
) -> Result<Option<(PathBuf, String)>, ()> {
    if let Some(reference) = about_blank_reference(href, tests_root) {
        return Ok(Some(reference));
    }
    let path = resolve_ref(test_path, href, tests_root).ok_or(())?;
    Ok(fs::read(&path)
        .ok()
        .map(|bytes| (path, String::from_utf8_lossy(&bytes).into_owned())))
}

#[derive(Clone, Debug)]
pub(super) enum RefIssue {
    Skip(&'static str),
    Error(&'static str),
    Render(String),
}

#[derive(Clone, Debug)]
pub(super) enum Verdict {
    Pass,
    Fail {
        label: &'static str,
        url: String,
        stats: DiffStats,
    },
    Incomplete(RefIssue),
}

impl Verdict {
    pub(super) fn pass(&self) -> Option<bool> {
        match self {
            Self::Pass => Some(true),
            Self::Fail { .. } => Some(false),
            Self::Incomplete(_) => None,
        }
    }
}

pub(super) struct Edge {
    pub reference: Reference,
    pub pixels: Result<DiffStats, RefIssue>,
    upstream: Option<ExecutorEdge>,
}

/// A matched positive alternative resolves the positive group even if another
/// alternative could not be rendered. Every negative comparison must succeed.
pub(super) fn verdict(edges: &[Edge], gpu_floor: Option<render::RenderViewport>) -> Verdict {
    let mut positive_pass = false;
    let mut positive_failure = None;
    let mut positive_issue = None;
    let mut negative_issue = None;
    for edge in edges {
        let positive = edge.reference.relation == RefMatch::Equal;
        let stats = match &edge.pixels {
            Ok(stats) => stats,
            Err(issue) => {
                let slot = if positive {
                    &mut positive_issue
                } else {
                    &mut negative_issue
                };
                slot.get_or_insert(issue.clone());
                continue;
            },
        };
        let authored = edge.reference.fuzzy;
        let tolerance = gpu_floor
            .map(|v| widen_fuzzy_for_gpu(authored, v))
            .or(authored);
        let matches = stats.matches(tolerance);
        if matches == positive {
            positive_pass |= positive;
        } else {
            let fail = Verdict::Fail {
                label: if positive {
                    diff_label(stats)
                } else {
                    "mismatch-eq"
                },
                url: edge.reference.url.clone(),
                stats: stats.clone(),
            };
            if !positive {
                return fail;
            }
            positive_failure.get_or_insert(fail);
        }
    }
    if !positive_pass {
        if let Some(issue) = positive_issue {
            return Verdict::Incomplete(issue);
        }
        if let Some(failure) = positive_failure {
            return failure;
        }
    }
    negative_issue.map_or(Verdict::Pass, Verdict::Incomplete)
}

pub(super) fn compare_test(
    test: &TestCase,
    html: &str,
    renderer: &render::Renderer,
    tests_root: &Path,
    viewport: render::RenderViewport,
    ledger: &mut Option<TableLedgerSummary>,
) -> Result<Vec<Edge>, RefIssue> {
    let refs = &test.refs;
    if refs.is_empty() {
        return Err(RefIssue::Skip("no-ref"));
    }
    let mut render = |source: &str, path: &Path| {
        if needs_script(source) {
            return Err(RefIssue::Skip("needs-script"));
        }
        let rendered = panic::catch_unwind(AssertUnwindSafe(|| {
            renderer.render_html(
                source,
                path.parent().unwrap_or(tests_root),
                tests_root,
                viewport,
                is_xml_path(path),
            )
        }))
        .map_err(|_| RefIssue::Render("crash".into()))?
        .map_err(RefIssue::Render)?;
        if let Some(summary) = ledger.as_mut() {
            summary.record(&rendered.table_ledger);
        }
        Ok(rendered.image)
    };
    let image = render(html, &test.path)?;
    let render_reference =
        |reference: &Reference,
         render: &mut dyn FnMut(&str, &Path) -> Result<render::Image, RefIssue>| {
            match resolve_reftest_reference(&test.path, &reference.url, tests_root) {
                Ok(Some((path, source))) => render(&source, &path),
                Ok(None) => Err(RefIssue::Error("ref-missing")),
                Err(()) => Err(RefIssue::Skip("ref-unresolved")),
            }
        };
    // The upstream executor links each positive to the first negative. Keeping
    // that screenshot allows us to compare its synthetic edge with the same
    // captured images without holding every alternative in GPU or CPU memory.
    let first_negative = refs.iter().position(|r| r.relation == RefMatch::NotEqual);
    let saved_negative = first_negative.map(|i| render_reference(&refs[i], &mut render));
    let mut edges = Vec::with_capacity(refs.len());
    for (i, reference) in refs.iter().enumerate() {
        let rendered;
        let result = if Some(i) == first_negative {
            saved_negative.as_ref().unwrap()
        } else {
            rendered = render_reference(reference, &mut render);
            &rendered
        };
        let mut upstream = None;
        let pixels = match result {
            Ok(expected) => {
                let (stats, upstream_stats) = comparison_stats(&image, expected);
                let differs_from_first_negative = if reference.relation == RefMatch::Equal {
                    saved_negative
                        .as_ref()
                        .and_then(|r| r.as_ref().ok())
                        .map(|negative| !comparison_stats(expected, negative).1.matches(None))
                } else {
                    None
                };
                upstream = Some(ExecutorEdge {
                    authored_equal: upstream_stats.matches(reference.fuzzy),
                    exact_equal: upstream_stats.matches(None),
                    differs_from_first_negative,
                });
                Ok(stats)
            },
            Err(issue) => Err(issue.clone()),
        };
        edges.push(Edge {
            reference: reference.clone(),
            pixels,
            upstream,
        });
    }
    Ok(edges)
}

pub(super) struct ExecutorEdge {
    authored_equal: bool,
    exact_equal: bool,
    differs_from_first_negative: Option<bool>,
}

/// Replays the comparison graph synthesized by wptrunner's
/// ReftestTest.from_manifest on these screenshots, without product .ini
/// overrides. This is a diagnostic projection, not a separate browser run.
pub(super) fn executor_pass(edges: &[Edge]) -> Option<bool> {
    if edges.iter().any(|edge| edge.upstream.is_none()) {
        return None;
    }
    let mut negatives = edges
        .iter()
        .filter(|e| e.reference.relation == RefMatch::NotEqual);
    let first_negative = negatives.next().and_then(|e| e.upstream.as_ref());
    let mut positives = edges
        .iter()
        .filter(|e| e.reference.relation == RefMatch::Equal)
        .peekable();
    let first_passes = if positives.peek().is_some() {
        positives.any(|edge| {
            let result = edge.upstream.as_ref().unwrap();
            result.authored_equal && result.differs_from_first_negative.unwrap_or(true)
        })
    } else {
        first_negative.is_none_or(|e| !e.authored_equal)
    };
    // When more negatives follow, upstream compares the first negative
    // exactly back to the root before the remaining exact root comparisons.
    let mut negatives = negatives.peekable();
    let tail_passes = negatives.peek().is_none()
        || (first_negative.is_some_and(|e| !e.exact_equal)
            && negatives.all(|edge| !edge.upstream.as_ref().unwrap().exact_equal));
    Some(first_passes && tail_passes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walked_links_keep_their_order_polarity_and_keyed_tolerances() {
        let refs = source_references(
            "http://web-platform.test/tests/a.html",
            r#"
            <link rel='match' href='first.html'>
            <meta name='fuzzy' content='0-1;0-5'>
            <link rel='mismatch' href='../refs/other.html'>
            <meta name='fuzzy' content='/refs/other.html:2;9'>
            <svg><link rel='match' href='ignored.html'/></svg>
            <link rel='match' href='last.html'>
        "#,
        );
        let ranges: Vec<_> = refs
            .iter()
            .map(|r| (r.url.as_str(), r.relation, r.fuzzy))
            .collect();
        assert_eq!(
            ranges,
            vec![
                ("first.html", RefMatch::Equal, Some(((0, 1), (0, 5)))),
                (
                    "../refs/other.html",
                    RefMatch::NotEqual,
                    Some(((2, 2), (9, 9)))
                ),
                ("last.html", RefMatch::Equal, Some(((0, 1), (0, 5)))),
            ]
        );
    }

    #[test]
    fn upstream_luminance_mask_can_hide_a_small_blue_difference() {
        let a = image::RgbaImage::from_pixel(1, 1, image::Rgba([0, 0, 0, 255]));
        let b = image::RgbaImage::from_pixel(1, 1, image::Rgba([0, 0, 1, 255]));
        let (authored, upstream) = comparison_stats(&a, &b);
        assert!(!authored.matches(None));
        assert!(upstream.matches(None));
    }
}
