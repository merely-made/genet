pub mod idl;
pub mod tags;

use idl::{Attribute, Idl};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const OUTPUT_PATH: &str = "components/script-runtime-api/dom/html_interfaces_generated.rs";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reflected {
    pub idl: String,
    pub kind: &'static str,
    pub attr: Option<String>,
    pub keywords: Vec<&'static str>,
    pub missing: Option<String>,
    pub invalid: Option<String>,
    pub range: Option<(u32, u32)>,
    pub readonly: bool,
}

fn s(idl: &str) -> Reflected {
    r(idl, "s")
}

fn r(idl: &str, kind: &'static str) -> Reflected {
    Reflected {
        idl: idl.to_string(),
        kind,
        attr: None,
        keywords: Vec::new(),
        missing: None,
        invalid: None,
        range: None,
        readonly: false,
    }
}

impl Reflected {
    fn attr(mut self, a: &str) -> Self {
        self.attr = Some(a.to_string());
        self
    }
    fn missing(mut self, m: &str) -> Self {
        self.missing = Some(m.to_string());
        self
    }
    fn invalid(mut self, value: &str) -> Self {
        self.invalid = Some(value.to_string());
        self
    }
    fn keywords(mut self, k: &[&'static str]) -> Self {
        self.kind = "e";
        self.keywords = k.to_vec();
        self
    }
}

const REFERRER_POLICY: &[&str] = &[
    "",
    "no-referrer",
    "no-referrer-when-downgrade",
    "same-origin",
    "origin",
    "strict-origin",
    "origin-when-cross-origin",
    "strict-origin-when-cross-origin",
    "unsafe-url",
];
const CROSS_ORIGIN: &[&str] = &["anonymous", "use-credentials"];
const FORM_METHOD: &[&str] = &["get", "post", "dialog"];
const URLENCODED: &str = "application/x-www-form-urlencoded";
const ENCTYPE: &[&str] = &[
    URLENCODED,
    "multipart/form-data",
    "text/plain",
];
const ON_OFF: &[&str] = &["on", "off"];

pub enum Op {
    Set(fn() -> Reflected),
    Drop,
}

pub struct Override {
    pub iface: &'static str,
    pub idl: &'static str,
    pub op: Op,
    pub reason: &'static str,
}

macro_rules! set {
    ($iface:literal, $idl:literal, $reason:literal, $build:expr) => {
        Override {
            iface: $iface,
            idl: $idl,
            op: Op::Set(|| $build),
            reason: $reason,
        }
    };
}

pub const OVERRIDES: &[Override] = &[
    set!("HTMLFormElement", "action", "prose", r("action", "form-action")),
    set!("HTMLInputElement", "formAction", "prose", r("formAction", "form-action").attr("formaction")),
    set!("HTMLButtonElement", "formAction", "prose", r("formAction", "form-action").attr("formaction")),
    set!(
        "HTMLElement",
        "dir",
        "enum",
        r("dir", "s").keywords(&["ltr", "rtl", "auto"])
    ),
    set!(
        "HTMLLinkElement",
        "crossOrigin",
        "enum",
        s("crossOrigin").attr("crossorigin").keywords(CROSS_ORIGIN)
    ),
    set!(
        "HTMLLinkElement",
        "referrerPolicy",
        "enum",
        s("referrerPolicy")
            .attr("referrerpolicy")
            .keywords(REFERRER_POLICY)
    ),
    set!(
        "HTMLImageElement",
        "crossOrigin",
        "enum",
        s("crossOrigin").attr("crossorigin").keywords(CROSS_ORIGIN)
    ),
    set!(
        "HTMLImageElement",
        "referrerPolicy",
        "enum",
        s("referrerPolicy")
            .attr("referrerpolicy")
            .keywords(REFERRER_POLICY)
    ),
    set!(
        "HTMLImageElement",
        "decoding",
        "enum",
        s("decoding").keywords(&["async", "sync", "auto"])
    ),
    set!(
        "HTMLImageElement",
        "loading",
        "enum",
        s("loading").keywords(&["lazy", "eager"])
    ),
    set!(
        "HTMLAnchorElement",
        "referrerPolicy",
        "enum",
        s("referrerPolicy")
            .attr("referrerpolicy")
            .keywords(REFERRER_POLICY)
    ),
    set!(
        "HTMLAreaElement",
        "referrerPolicy",
        "enum",
        s("referrerPolicy")
            .attr("referrerpolicy")
            .keywords(REFERRER_POLICY)
    ),
    set!(
        "HTMLIFrameElement",
        "referrerPolicy",
        "enum",
        s("referrerPolicy")
            .attr("referrerpolicy")
            .keywords(REFERRER_POLICY)
    ),
    set!(
        "HTMLIFrameElement",
        "loading",
        "enum",
        s("loading").keywords(&["lazy", "eager"])
    ),
    set!(
        "HTMLScriptElement",
        "crossOrigin",
        "enum",
        s("crossOrigin").attr("crossorigin").keywords(CROSS_ORIGIN)
    ),
    set!(
        "HTMLScriptElement",
        "referrerPolicy",
        "enum",
        s("referrerPolicy")
            .attr("referrerpolicy")
            .keywords(REFERRER_POLICY)
    ),
    set!(
        "HTMLMediaElement",
        "crossOrigin",
        "enum",
        s("crossOrigin").attr("crossorigin").keywords(CROSS_ORIGIN)
    ),
    set!(
        "HTMLMediaElement",
        "preload",
        "enum",
        s("preload").keywords(&["none", "metadata", "auto"])
    ),
    set!(
        "HTMLTrackElement",
        "kind",
        "enum",
        s("kind").keywords(&[
            "subtitles",
            "captions",
            "descriptions",
            "chapters",
            "metadata"
        ])
    ),
    set!(
        "HTMLTableCellElement",
        "scope",
        "enum",
        s("scope").keywords(&["row", "col", "rowgroup", "colgroup"])
    ),
    set!(
        "HTMLFormElement",
        "autocomplete",
        "enum",
        s("autocomplete").keywords(ON_OFF).missing("on").invalid("on")
    ),
    set!(
        "HTMLFormElement",
        "enctype",
        "enum",
        s("enctype").keywords(ENCTYPE).missing(URLENCODED).invalid(URLENCODED)
    ),
    set!(
        "HTMLFormElement",
        "encoding",
        "enum",
        s("encoding").attr("enctype").keywords(ENCTYPE).missing(URLENCODED).invalid(URLENCODED)
    ),
    set!(
        "HTMLFormElement",
        "method",
        "enum",
        s("method").keywords(FORM_METHOD).missing("get").invalid("get")
    ),
    set!(
        "HTMLInputElement",
        "autocomplete",
        "enum",
        s("autocomplete").keywords(ON_OFF)
    ),
    set!(
        "HTMLInputElement",
        "formMethod",
        "enum",
        s("formMethod").attr("formmethod").keywords(FORM_METHOD).invalid("get")
    ),
    set!(
        "HTMLButtonElement",
        "formMethod",
        "enum",
        s("formMethod").attr("formmethod").keywords(FORM_METHOD).invalid("get")
    ),
    set!(
        "HTMLInputElement",
        "formEnctype",
        "enum",
        s("formEnctype").attr("formenctype").keywords(ENCTYPE).invalid(URLENCODED)
    ),
    set!(
        "HTMLButtonElement",
        "formEnctype",
        "enum",
        s("formEnctype").attr("formenctype").keywords(ENCTYPE).invalid(URLENCODED)
    ),
    set!(
        "HTMLButtonElement",
        "type",
        "enum",
        s("type")
            .keywords(&["submit", "reset", "button"])
            .missing("submit")
    ),
    set!(
        "HTMLSelectElement",
        "autocomplete",
        "enum",
        s("autocomplete").keywords(ON_OFF)
    ),
    set!(
        "HTMLTextAreaElement",
        "autocomplete",
        "enum",
        s("autocomplete").keywords(ON_OFF)
    ),
    set!("HTMLTitleElement", "text", "prose", r("text", "tc")),
    set!("HTMLAnchorElement", "text", "prose", r("text", "tc")),
    set!("HTMLOptionElement", "text", "prose", r("text", "tc")),
    set!("HTMLScriptElement", "text", "prose", r("text", "tc")),
    set!("HTMLElement", "nonce", "prose", s("nonce")),
    set!(
        "HTMLElement",
        "tabIndex",
        "prose",
        r("tabIndex", "l").missing("-1")
    ),
    set!("HTMLInputElement", "type", "prose", r("type", "it")),
    set!("HTMLInputElement", "value", "prose", r("value", "fv")),
    set!("HTMLInputElement", "checked", "prose", r("checked", "fc")),
    set!("HTMLInputElement", "width", "prose", r("width", "input-dimension")),
    set!("HTMLInputElement", "height", "prose", r("height", "input-dimension")),
    set!("HTMLTextAreaElement", "value", "prose", r("value", "fv")),
    set!("HTMLTextAreaElement", "defaultValue", "prose", r("defaultValue", "td")),
    set!("HTMLOptionElement", "value", "prose", s("value")),
    set!(
        "HTMLCanvasElement",
        "width",
        "prose",
        r("width", "ul").missing("300")
    ),
    set!(
        "HTMLCanvasElement",
        "height",
        "prose",
        r("height", "ul").missing("150")
    ),
    set!("HTMLElement", "hidden", "union", r("hidden", "b")),
    set!(
        "HTMLInputElement",
        "size",
        "prose",
        r("size", "ul-positive").missing("20")
    ),
];

const MEMBERS: &[(&str, &[&str])] = &[("HTMLCanvasElement", &["canvas_context"])];

const SHAPE_ONLY_DENY: &[&str] = &["AbortController", "AbortSignal", "XSLTProcessor"];

#[derive(Debug, Clone)]
pub struct GenInterface {
    pub name: String,
    pub parent: String,
    pub tags: Vec<String>,
    pub reflected: Vec<Reflected>,
    pub members: Vec<String>,
    pub exposed: Vec<String>,
    pub html_constructor: bool,
    pub named_constructors: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct GenShape {
    pub name: String,
    pub parent: String,
    pub exposed: Vec<String>,
    pub constructible: bool,
}

fn classify(a: &Attribute, interface: &str) -> Option<Reflected> {
    if a.name == "href" && matches!(interface, "HTMLAnchorElement" | "HTMLAreaElement") {
        return None;
    }
    let name = |e: Option<&str>| e.map(str::to_string);
    let explicit = name(a.ext.value("Reflect"))
        .or_else(|| name(a.ext.value("ReflectURL")))
        .or_else(|| name(a.ext.value("ReflectPositiveWithFallback")))
        .or_else(|| name(a.ext.value("ReflectNonNegative")))
        .or_else(|| name(a.ext.value("ReflectPositive")))
        .or_else(|| name(a.ext.value("ReflectSetter")));
    let default = a.ext.value("ReflectDefault").map(str::to_string);
    let kind: &'static str = if a.ext.has("ReflectURL") {
        "u"
    } else if a.ext.has("ReflectPositiveWithFallback") && a.ty == "unsigned long" && !a.nullable {
        "ul-positive-fallback"
    } else if a.ext.has("ReflectPositive") && a.ty == "double" && !a.nullable {
        "d-positive"
    } else if a.ext.has("ReflectNonNegative") && a.ty == "long" && !a.nullable {
        "l-nonnegative"
    } else if a.ext.has("Reflect") {
        if a.nullable {
            return None;
        }
        match a.ty.as_str() {
            "DOMString" if a.type_ext.has("LegacyNullToEmptyString") => "s-null-empty",
            "DOMString" | "USVString" => "s",
            "boolean" => "b",
            "long" => "l",
            "unsigned long" if interface == "HTMLSelectElement" && a.name == "size" => "ul-bounded",
            "unsigned long" => "ul",
            "DOMTokenList" => "t",
            _ => return None,
        }
    } else if interface == "HTMLMeterElement"
        && a.ext.has("ReflectSetter")
        && a.ty == "double"
        && !a.nullable
    {
        "meter-double"
    } else if a.ext.has("ReflectSetter") && a.ty == "USVString" {
        "u"
    } else {
        return None;
    };
    let attr = match explicit {
        Some(e) => Some(e),
        None if a.name.to_ascii_lowercase() != a.name => Some(a.name.to_ascii_lowercase()),
        None => None,
    };
    let missing = match kind {
        "ul" if a.ext.has("ReflectRange") => default,
        "ul-positive-fallback" => Some(default.unwrap_or_else(|| "1".to_string())),
        "l" | "ul" | "ul-bounded" => Some(default.unwrap_or_else(|| "0".to_string())),
        "l-nonnegative" => Some(default.unwrap_or_else(|| "-1".to_string())),
        "d-positive" => Some(default.unwrap_or_else(|| "0".to_string())),
        _ => default,
    };
    let range = a.ext.value("ReflectRange").map(|v| {
        let (min, max) = v.split_once(',').expect("ReflectRange requires two bounds");
        let min = min.parse::<u32>().expect("invalid ReflectRange minimum");
        let max = max.parse::<u32>().expect("invalid ReflectRange maximum");
        assert!(kind == "ul" && min <= max, "invalid ReflectRange attribute");
        (min, max)
    });
    Some(Reflected {
        idl: a.name.clone(),
        kind,
        attr,
        keywords: Vec::new(),
        missing,
        invalid: None,
        range,
        readonly: a.readonly,
    })
}

fn parse_idl(wpt: &Path, files: &[&str]) -> Result<Idl, String> {
    let mut parsed = Idl::default();
    for f in files {
        let path = wpt.join("interfaces").join(f);
        let src = std::fs::read_to_string(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .replace("\r\n", "\n");
        idl::parse_into(&src, &mut parsed);
    }
    idl::expand_includes(&mut parsed);
    Ok(parsed)
}

fn exposed_of(i: &idl::Interface) -> Vec<String> {
    match i.ext.value("Exposed") {
        Some(v) => v.split(',').map(|s| s.trim().to_string()).collect(),
        None => Vec::new(),
    }
}

pub const TAG_ADDITIONS: &[(&str, &str)] = &[("template", "HTMLTemplateElement")];

pub fn build(wpt: &Path) -> Result<(Vec<GenInterface>, Vec<GenShape>), String> {
    let html = parse_idl(wpt, &["html.idl"])?;
    let tag_src = std::fs::read_to_string(wpt.join("html/semantics/interfaces.js"))
        .map_err(|e| format!("interfaces.js: {e}"))?;
    let tag_pairs = tags::parse(&tag_src);

    let mut tags_by_iface: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (tag, iface) in TAG_ADDITIONS {
        tags_by_iface
            .entry((*iface).to_owned())
            .or_default()
            .push((*tag).to_owned());
    }
    for (tag, iface) in &tag_pairs {
        if tag
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        {
            tags_by_iface
                .entry(iface.clone())
                .or_default()
                .push(tag.clone());
        }
    }

    let mut html_elements: Vec<&idl::Interface> = html
        .interfaces
        .values()
        .filter(|i| {
            let mut cur = Some(*i);
            let mut hops = 0;
            while let Some(c) = cur {
                if c.name == "HTMLElement" {
                    return true;
                }
                hops += 1;
                if hops > 16 {
                    return false;
                }
                cur = c.parent.as_ref().and_then(|p| html.interfaces.get(p));
            }
            false
        })
        .collect();
    html_elements.sort_by_key(|i| i.order);

    let mut out: Vec<GenInterface> = Vec::new();
    for i in html_elements {
        let mut reflected: Vec<Reflected> = Vec::new();
        let mut seen = BTreeSet::new();
        for a in &i.attributes {
            if !seen.insert(a.name.clone()) {
                continue;
            }
            if let Some(refl) = classify(a, &i.name) {
                reflected.push(refl);
            }
        }
        for ov in OVERRIDES {
            if ov.iface != i.name {
                continue;
            }
            let at = reflected.iter().position(|r| r.idl == ov.idl);
            match (&ov.op, at) {
                (Op::Drop, Some(k)) => {
                    reflected.remove(k);
                },
                (Op::Drop, None) => {},
                (Op::Set(build), Some(k)) => reflected[k] = build(),
                (Op::Set(build), None) => reflected.push(build()),
            }
        }
        let named_constructors = i.ext.values("LegacyFactoryFunction");
        out.push(GenInterface {
            name: i.name.clone(),
            parent: i.parent.clone().unwrap_or_else(|| "Element".to_string()),
            tags: tags_by_iface.get(&i.name).cloned().unwrap_or_default(),
            reflected,
            members: MEMBERS
                .iter()
                .find(|(n, _)| *n == i.name)
                .map(|(_, m)| m.iter().map(|s| s.to_string()).collect())
                .unwrap_or_default(),
            exposed: exposed_of(i),
            html_constructor: i.html_constructor,
            named_constructors,
        });
    }

    let known: BTreeSet<String> = out.iter().map(|i| i.name.clone()).collect();
    let mut ordered: Vec<GenInterface> = Vec::new();
    let mut placed: BTreeSet<String> = BTreeSet::new();
    while ordered.len() < out.len() {
        let before = ordered.len();
        for i in &out {
            if placed.contains(&i.name) {
                continue;
            }
            if known.contains(&i.parent) && !placed.contains(&i.parent) {
                continue;
            }
            placed.insert(i.name.clone());
            ordered.push(i.clone());
        }
        if ordered.len() == before {
            return Err("cyclic interface inheritance".to_string());
        }
    }

    let other = parse_idl(wpt, &["dom.idl", "cssom.idl", "selection-api.idl"])?;
    let mut shapes: Vec<&idl::Interface> = other
        .interfaces
        .values()
        .filter(|i| {
            exposed_of(i).iter().any(|e| e == "Window")
                && !SHAPE_ONLY_DENY.contains(&i.name.as_str())
                && !known.contains(&i.name)
        })
        .collect();
    shapes.sort_by_key(|i| i.order);
    let shape_names: BTreeSet<String> = shapes.iter().map(|i| i.name.clone()).collect();
    let mut shape_out: Vec<GenShape> = shapes
        .iter()
        .map(|i| GenShape {
            name: i.name.clone(),
            parent: i.parent.clone().unwrap_or_default(),
            exposed: exposed_of(i),
            constructible: i.has_constructor,
        })
        .collect();
    let mut sorted: Vec<GenShape> = Vec::new();
    let mut done: BTreeSet<String> = BTreeSet::new();
    while sorted.len() < shape_out.len() {
        let before = sorted.len();
        for i in &shape_out {
            if done.contains(&i.name) {
                continue;
            }
            if shape_names.contains(&i.parent) && !done.contains(&i.parent) {
                continue;
            }
            done.insert(i.name.clone());
            sorted.push(i.clone());
        }
        if sorted.len() == before {
            break;
        }
    }
    if sorted.len() == shape_out.len() {
        shape_out = sorted;
    }

    Ok((ordered, shape_out))
}

pub fn ce_reactions(wpt: &Path) -> Result<Vec<(String, String)>, String> {
    let all = parse_idl(wpt, &["dom.idl", "html.idl", "cssom.idl", "wai-aria.idl"])?;
    let mut out = BTreeSet::new();
    for i in all.interfaces.values() {
        for m in &i.ce_reactions {
            out.insert((i.name.clone(), m.clone()));
        }
    }
    Ok(out.into_iter().collect())
}

fn rust_str(v: &str) -> String {
    format!("{:?}", v)
}

fn rust_strs(v: &[String]) -> String {
    let inner: Vec<String> = v.iter().map(|s| rust_str(s)).collect();
    format!("&[{}]", inner.join(", "))
}

fn rust_static_strs(v: &[&str]) -> String {
    let inner: Vec<String> = v.iter().map(|s| rust_str(s)).collect();
    format!("&[{}]", inner.join(", "))
}

fn rust_opt(v: Option<&String>) -> String {
    match v {
        Some(v) => format!("Some({})", rust_str(v)),
        None => "None".to_string(),
    }
}

pub fn emit(
    interfaces: &[GenInterface],
    shapes: &[GenShape],
    ce_reactions: &[(String, String)],
) -> String {
    let mut o = String::new();
    o.push_str(
        "use super::html_interfaces::{HtmlInterface, ReflectedAttribute, ShapeInterface};\n\n",
    );
    o.push_str("#[rustfmt::skip]\npub(crate) const HTML_INTERFACES: &[HtmlInterface] = &[\n");
    for i in interfaces {
        o.push_str("    HtmlInterface {\n");
        o.push_str(&format!("        name: {},\n", rust_str(&i.name)));
        o.push_str(&format!("        parent: {},\n", rust_str(&i.parent)));
        o.push_str(&format!("        tags: {},\n", rust_strs(&i.tags)));
        if i.reflected.is_empty() {
            o.push_str("        reflected: &[],\n");
        } else {
            o.push_str("        reflected: &[\n");
            for a in &i.reflected {
                o.push_str("            ReflectedAttribute {\n");
                o.push_str(&format!("                idl: {},\n", rust_str(&a.idl)));
                o.push_str(&format!("                kind: {},\n", rust_str(a.kind)));
                o.push_str(&format!(
                    "                attr: {},\n",
                    rust_opt(a.attr.as_ref())
                ));
                o.push_str(&format!(
                    "                keywords: {},\n",
                    rust_static_strs(&a.keywords)
                ));
                o.push_str(&format!(
                    "                missing: {},\n",
                    rust_opt(a.missing.as_ref())
                ));
                o.push_str(&format!(
                    "                invalid: {},\n",
                    rust_opt(a.invalid.as_ref())
                ));
                o.push_str(&format!(
                    "                range: {},\n",
                    match a.range {
                        Some((min, max)) => format!("Some(({min}, {max}))"),
                        None => "None".to_string(),
                    }
                ));
                o.push_str(&format!("                readonly: {},\n", a.readonly));
                o.push_str("            },\n");
            }
            o.push_str("        ],\n");
        }
        o.push_str(&format!("        members: {},\n", rust_strs(&i.members)));
        o.push_str(&format!("        exposed: {},\n", rust_strs(&i.exposed)));
        o.push_str(&format!(
            "        html_constructor: {},\n",
            i.html_constructor
        ));
        o.push_str(&format!(
            "        named_constructors: {},\n",
            rust_strs(&i.named_constructors)
        ));
        o.push_str("    },\n");
    }
    o.push_str("];\n\n");

    o.push_str("#[rustfmt::skip]\npub(crate) const SHAPE_INTERFACES: &[ShapeInterface] = &[\n");
    for i in shapes {
        o.push_str(&format!(
            "    ShapeInterface {{ name: {}, parent: {}, exposed: {}, constructible: {} }},\n",
            rust_str(&i.name),
            rust_str(&i.parent),
            rust_strs(&i.exposed),
            i.constructible
        ));
    }
    o.push_str("];\n\n");

    o.push_str("#[rustfmt::skip]\npub(crate) const CE_REACTIONS: &[(&str, &str)] = &[\n");
    for (iface, member) in ce_reactions {
        o.push_str(&format!("    ({}, {}),\n", rust_str(iface), rust_str(member)));
    }
    o.push_str("];\n");
    o
}

pub fn generate(wpt: &Path) -> Result<String, String> {
    let (interfaces, shapes) = build(wpt)?;
    let ce = ce_reactions(wpt)?;
    Ok(emit(&interfaces, &shapes, &ce))
}
