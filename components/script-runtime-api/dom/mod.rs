use crate::OwnerResolvedCx as _;
use std::cell::RefCell;
use std::rc::Rc;

use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{
    LayoutDom, LayoutDomMut, LocalName, Namespace, NodeKind, QualName, QuirksMode,
};
use markup5ever::Prefix;
use script_engine_api::{CallCx, NativeFn, ScriptEngine};

use crate::HostState;
mod form_controls;

trait DomKeyCx: CallCx {
    fn key_from_value(&mut self, value: &Self::Value) -> Result<String, Self::Error> {
        Ok(genet_scripted_dom::fragment_strings::units_key(
            &self.value_to_dom_string(value)?,
        ))
    }
    fn key_to_value(&mut self, key: &str) -> Result<Self::Value, Self::Error> {
        self.make_dom_string(&genet_scripted_dom::fragment_strings::key_units(key))
    }
}
impl<T: CallCx> DomKeyCx for T {}

pub(crate) const XHTML_NS: &str = "http://www.w3.org/1999/xhtml";

fn qualified_of(name: &QualName) -> String {
    match name.prefix.as_ref() {
        Some(p) => format!("{}:{}", p.as_str(), name.local.as_str()),
        None => name.local.as_str().to_string(),
    }
}

pub(crate) fn clone_into<D: LayoutDom>(
    src: &D,
    src_node: D::NodeId,
    dst: &mut ScriptedDom,
    dst_parent: NodeId,
) {
    if src.kind(src_node) == NodeKind::Document && dst.kind(dst_parent) == NodeKind::Document {
        dst.set_quirks_mode(dst_parent, src.quirks_mode());
    }
    for child in src.dom_children(src_node) {
        match src.kind(child) {
            NodeKind::Element => {
                let Some(name) = src.element_name(child) else {
                    continue;
                };
                let el = dst.create_element(name.clone());
                for attr in src.attributes(child) {
                    dst.set_attribute(el, attr.name.clone(), attr.value);
                }
                dst.append_child(dst_parent, el);
                clone_into(src, child, dst, el);
                if let Some(state) = src.form_control_state(child) {
                    form_controls::copy_state(dst, el, state);
                }
                if let Some(state) = src.option_selected_state(child) {
                    dst.set_option_selected_state(el, state);
                }
                if let Some(contents) = src.template_contents(child) {
                    let dst_contents = dst.ensure_template_contents(el);
                    clone_into(src, contents, dst, dst_contents);
                }
                if let Some(root) = src.shadow_root(child) {
                    let init = src.shadow_init(child).unwrap_or_default();
                    let dst_root = dst.attach_shadow_unchecked(el, init, true);
                    clone_into(src, root, dst, dst_root);
                }
            },
            NodeKind::Text => {
                let t = dst.create_text(src.text(child).unwrap_or(""));
                dst.append_child(dst_parent, t);
            },
            NodeKind::CdataSection => {
                let t = dst.create_cdata_section(src.text(child).unwrap_or(""));
                dst.append_child(dst_parent, t);
            },
            NodeKind::Comment => {
                let c = dst.create_comment(src.text(child).unwrap_or(""));
                dst.append_child(dst_parent, c);
            },
            NodeKind::ProcessingInstruction => {
                let target = src.processing_instruction_target(child).unwrap_or_default();
                let pi = dst.create_processing_instruction(target, src.text(child).unwrap_or(""));
                dst.append_child(dst_parent, pi);
            },
            NodeKind::Doctype => {
                let d = match src.doctype_data(child) {
                    Some(d) => dst.create_doctype(d.name, d.public_id, d.system_id),
                    None => dst.create_doctype("html", "", ""),
                };
                dst.append_child(dst_parent, d);
            },
            NodeKind::Document
            | NodeKind::DocumentFragment
            | NodeKind::ShadowRoot
            | NodeKind::Attribute => {},
        }
    }
}

fn first_element_child(dom: &ScriptedDom, node: NodeId) -> Option<NodeId> {
    dom.dom_children(node)
        .find(|&c| matches!(dom.kind(c), NodeKind::Element))
}

pub(crate) fn install_dom_surface<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    shadow::install(engine)?;
    custom_elements::install(engine)?;
    event_handlers::install(engine)?;
    markup_insertion::install(engine)?;
    engine.set_function::<MakeHtmlDdaProxy>("__domMakeHtmlDdaProxy", 2)?;
    engine.set_function::<MakeNodeListLengthGetter>("__domMakeNodeListLengthGetter", 2)?;
    engine.set_function::<DocumentRoot>("__documentRoot", 0)?;
    engine.set_function::<DocumentContentType>("__documentContentType", 1)?;
    engine.set_function::<DocumentSyntax>("__documentSyntax", 1)?;
    engine.set_function::<body_load::BodyLoadState>("__bodyLoadState", 3)?;
    engine.set_function::<form_controls::FormControlOwner>("__formControlOwner", 1)?;
    engine.set_function::<form_controls::PublishFocus>("__publishFocus", 1)?;
    engine.set_function::<form_controls::FormControlGet>("__formControlGet", 2)?;
    engine.set_function::<form_controls::FormControlSet>("__formControlSet", 3)?;
    engine.set_function::<form_controls::FormControlSelect>("__formControlSelect", 4)?;
    engine.set_function::<form_controls::CopyFormControlState>("__copyFormControlState", 2)?;
    engine.set_function::<form_controls::ResetFormControl>("__resetFormControl", 1)?;
    engine.set_function::<form_controls::FormControlValidityGet>("__formControlValidityGet", 2)?;
    engine.set_function::<form_controls::QueueValidationReport>("__queueValidationReport", 2)?;
    engine.set_function::<form_controls::SetCustomValidity>("__setCustomValidity", 2)?;
    engine.set_function::<form_controls::FormControlListCount>("__formControlListCount", 2)?;
    engine.set_function::<form_controls::FormControlListItem>("__formControlListItem", 3)?;
    engine.set_function::<NodeRealmState>("__nodeRealmState", 1)?;
    engine.set_function::<ReflectNode>("__reflectNode", 1)?;
    engine.set_function::<CreateElement>("__createElement", 1)?;
    engine.set_function::<CreateTextNode>("__createTextNode", 1)?;
    engine.set_function::<AppendChild>("__appendChild", 2)?;
    engine.set_function::<SetAttribute<true>>("__setAttribute", 3)?;
    engine.set_function::<SetAttribute<false>>("__setContentAttribute", 3)?;
    engine.set_function::<SetTextContent>("__setTextContent", 2)?;
    engine.set_function::<GetInnerHtml>("__getInnerHtml", 1)?;
    engine.set_function::<SetInnerHtml>("__setInnerHtml", 2)?;
    engine.set_function::<GetElementById>("__getElementById", 2)?;
    engine.set_function::<GetAttribute>("__getAttribute", 2)?;
    engine.set_function::<QualifiedName>("__qualifiedName", 1)?;
    engine.set_function::<GetTextContent>("__getTextContent", 1)?;
    engine.set_function::<CookieGet>("__cookieGet", 0)?;
    engine.set_function::<CookieSet>("__cookieSet", 1)?;
    engine.set_function::<ParentNode>("__parentNode", 1)?;
    engine.set_function::<ElementsByTagName>("__elementsByTagName", 4)?;
    engine.set_function::<ElementsByClassName>("__elementsByClassName", 4)?;
    engine.set_function::<ChildElements>("__childElements", 3)?;
    engine.set_function::<ElementListVersion>("__elementListVersion", 2)?;
    engine.set_function::<ElementsByTagNameNs>("__elementsByTagNameNS", 4)?;
    engine.set_function::<DocumentElement>("__documentElement", 1)?;
    engine.set_function::<DocumentBody>("__documentBody", 1)?;
    engine.set_function::<DocumentHead>("__documentHead", 1)?;
    engine.set_function::<CreateDocument>("__createDocument", 2)?;
    engine.set_function::<CreateComment>("__createComment", 1)?;
    engine.set_function::<CreateFragment>("__createFragment", 0)?;
    engine.set_function::<CreateProcessingInstruction>("__createProcessingInstruction", 2)?;
    engine.set_function::<CreateCdataSection>("__createCDATASection", 1)?;
    engine.set_function::<CreateDoctype>("__createDoctype", 3)?;
    engine.set_function::<DoctypeField>("__doctypeField", 2)?;
    engine.set_function::<DocumentDoctype>("__documentDoctype", 1)?;
    engine.set_function::<DocumentCompatMode>("__documentCompatMode", 1)?;
    engine.set_function::<DocumentEncodingName>("__documentEncodingName", 1)?;
    engine.set_function::<CopyDocumentEncoding>("__copyDocumentEncoding", 2)?;
    engine.set_function::<GetOuterHtml>("__getOuterHtml", 1)?;
    engine.set_function::<ParseDocument>("__parseDocument", 2)?;
    engine.set_function::<AttributeRecords<false>>("__attributeRecords", 2)?;
    engine.set_function::<AttributeRecords<true>>("__hasAttributes", 1)?;
    engine.set_function::<AttributeNode>("__attributeNode", 3)?;
    engine.set_function::<MaterializedAttributes>("__materializedAttributes", 2)?;
    engine.set_function::<CreateAttribute>("__createAttribute", 5)?;
    engine.set_function::<AttributeOwner>("__attributeOwner", 1)?;
    engine.set_function::<SetAttributeNode>("__setAttributeNode", 2)?;
    engine.set_function::<SetAttributeNodeValue>("__setAttributeNodeValue", 2)?;
    engine.set_function::<SetAttributeNS>("__setAttributeNS", 4)?;
    engine.set_function::<GetAttributeNS>("__getAttributeNS", 3)?;
    engine.set_function::<RemoveAttributeNS>("__removeAttributeNS", 3)?;
    engine.set_function::<NodeType>("__nodeType", 1)?;
    engine.set_function::<NodeRawId>("__nodeRawId", 1)?;
    engine.set_function::<adoption::NoteCanvasContext>("__noteCanvasContext", 1)?;
    engine.set_function::<RemoveAttribute>("__removeAttribute", 2)?;
    engine.set_function::<Matches>("__matches", 3)?;
    engine.set_function::<QuerySelector>("__querySelector", 3)?;
    engine.set_function::<QuerySelectorAll>("__querySelectorAll", 4)?;
    engine.set_function::<FirstChild>("__firstChild", 1)?;
    engine.set_function::<LastChild>("__lastChild", 1)?;
    engine.set_function::<NextSibling>("__nextSibling", 1)?;
    engine.set_function::<PrevSibling>("__prevSibling", 1)?;
    engine.set_function::<ChildNodesCount>("__childNodesCount", 1)?;
    engine.set_function::<ChildNodesItem>("__childNodesItem", 2)?;
    engine.set_function::<NodeName>("__nodeName", 1)?;
    engine.set_function::<NodeValue>("__nodeValue", 1)?;
    engine.set_function::<RemoveChild>("__removeChild", 2)?;
    engine.set_function::<InsertBefore>("__insertBefore", 3)?;
    engine.set_function::<MoveBefore>("__moveBefore", 3)?;
    engine.set_function::<LocalNameOf>("__localName", 1)?;
    engine.set_function::<NamespaceUri>("__namespaceURI", 1)?;
    engine.set_function::<PrefixOf>("__prefix", 1)?;
    engine.set_function::<CreateElementNS>("__createElementNS", 2)?;
    engine.set_function::<AttributeNames>("__attributeNames", 1)?;
    engine.set_function::<InlineStyleValue>("__inlineStyleValue", 2)?;
    engine.set_function::<InlineStyleDeclarations>("__inlineStyleDeclarations", 1)?;
    engine.set_function::<InlineStyleShorthands>("__inlineStyleShorthands", 0)?;
    engine.set_function::<StyleProperties>("__styleProperties", 0)?;
    engine.set_function::<InlineStyleShorthandValue>("__inlineStyleShorthandValue", 2)?;
    engine.set_function::<SupportsDeclaration>("__supportsDeclaration", 2)?;
    engine.set_function::<SupportsCondition>("__supportsCondition", 1)?;
    engine.set_function::<ComputedStyleValue>("__computedStyleValue", 2)?;
    engine.set_function::<ComputedStyleValueInContext>("__computedStyleValueInContext", 3)?;
    engine.set_function::<StyleSheetCount>("__styleSheetCount", 0)?;
    engine.set_function::<StyleSheetKey>("__styleSheetKey", 1)?;
    engine.set_function::<StyleSheetRuleCount>("__styleSheetRuleCount", 2)?;
    engine.set_function::<StyleSheetRuleKindNative>("__styleSheetRuleKind", 2)?;
    engine.set_function::<StyleSheetRuleText>("__styleSheetRuleText", 2)?;
    engine.set_function::<StyleSheetRuleSelectorText>("__styleSheetRuleSelectorText", 2)?;
    engine.set_function::<StyleSheetRuleStyleText>("__styleSheetRuleStyleText", 2)?;
    engine.set_function::<StyleSheetRuleConditionText>("__styleSheetRuleConditionText", 2)?;
    engine.set_function::<StyleSheetRuleName>("__styleSheetRuleName", 2)?;
    engine.set_function::<StyleSheetRuleKeyText>("__styleSheetRuleKeyText", 2)?;
    engine.set_function::<StyleSheetRuleChildCount>("__styleSheetRuleChildCount", 2)?;
    engine.set_function::<StyleSheetOwnerNode>("__styleSheetOwnerNode", 1)?;
    engine.set_function::<StyleSheetLocation>("__styleSheetLocation", 1)?;
    engine.set_function::<StyleSheetImportHref>("__styleSheetImportHref", 2)?;
    engine.set_function::<StyleSheetImportMedia>("__styleSheetImportMedia", 2)?;
    engine.set_function::<StyleSheetImportChildKey>("__styleSheetImportChildKey", 2)?;
    engine.set_function::<StyleSheetOwnerImportParentKey>("__styleSheetOwnerImportParentKey", 1)?;
    engine.set_function::<StyleSheetOwnerImportIndex>("__styleSheetOwnerImportIndex", 1)?;
    engine.set_function::<InsertRule>("__insertRule", 4)?;
    engine.set_function::<SetRuleSelectorText>("__setRuleSelectorText", 3)?;
    engine.set_function::<SetRuleStyleText>("__setRuleStyleText", 3)?;
    engine.set_function::<SetRuleMediaText>("__setRuleMediaText", 3)?;
    engine.set_function::<StyleSheetMedia>("__styleSheetMedia", 1)?;
    engine.set_function::<StyleSheetRuleConditions>("__styleSheetRuleConditions", 2)?;
    engine.set_function::<MediaQueries>("__mediaQueries", 1)?;
    engine.set_function::<DeleteRule>("__deleteRule", 3)?;
    engine.set_function::<MatchMedia>("__matchMedia", 1)?;
    engine.set_function::<EvaluateXPath>("__xpathEvaluate", 4)?;
    engine.set_function::<xpath_eval::XPathMutationCursor>("__xpathMutationCursor", 1)?;
    engine.set_function::<xpath_eval::XPathIteratorInvalidated>("__xpathIteratorInvalidated", 2)?;
    engine.set_function::<adoption::RegisterHooks>("__domRegisterHooks", 1)?;
    engine.set_function::<adoption::AgentDispatch>("__domAgentDispatch", 5)?;
    engine.set_function::<mutation_observer::SetObserving>("__moObserving", 1)?;
    engine.set_function::<mutation_observer::TakeRecords>("__moTake", 0)?;
    engine.set_function::<mutation_observer::SetGroup>("__moGroup", 1)?;
    engine.set_function::<geometry::FromPoint<false>>("__geomElementFromPoint", 3)?;
    engine.set_function::<geometry::FromPoint<true>>("__geomElementsFromPoint", 4)?;
    engine.set_function::<geometry::Rects>("__geomRects", 1)?;
    engine.set_function::<geometry::Metrics>("__geomMetrics", 1)?;
    engine.set_function::<geometry::ContentBoxSize>("__geomContentBoxSize", 1)?;
    engine.set_function::<geometry::SetScroll>("__geomScroll", 3)?;
    engine.set_function::<geometry::OffsetParent>("__geomOffsetParent", 1)?;
    engine.set_function::<geometry::Intersection>("__geomIntersection", 4)?;
    engine.set_function::<selection::RangeRects>("__rangeRects", 4)?;
    engine.set_function::<selection::VisualSelection>("__selectionVisual", 4)?;
    let html_interfaces = html_interfaces::bootstrap_script();
    engine.eval(&html_interfaces)?;
    engine.eval(DOM_BOOTSTRAP)?;
    Ok(())
}

struct MakeHtmlDdaProxy;

impl<E: ScriptEngine> NativeFn<E> for MakeHtmlDdaProxy {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let target = cx.arg(0);
        let handler = cx.arg(1);
        cx.make_html_dda_proxy(&target, &handler)
    }
}

struct MakeNodeListLengthGetter;

impl<E: ScriptEngine> NativeFn<E> for MakeNodeListLengthGetter {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let backing = cx.arg(0);
        let live_length = cx.arg(1);
        cx.make_node_list_length_getter(&backing, &live_length)
    }
}

fn html_qual(local: &str) -> QualName {
    QualName::new(
        None,
        Namespace::from("http://www.w3.org/1999/xhtml"),
        LocalName::from(local),
    )
}

fn attr_qual(local: &str) -> QualName {
    QualName::new(None, Namespace::from(""), LocalName::from(local))
}

fn ns_attr_qual(ns: &str, qname: &str) -> QualName {
    let (prefix, local) = match qname.split_once(':') {
        Some((p, l)) => (Some(Prefix::from(p)), l),
        None => (None, qname),
    };
    QualName::new(prefix, Namespace::from(ns), LocalName::from(local))
}

fn with_host_state<E: ScriptEngine, R>(
    cx: &mut E::CallCx<'_>,
    f: impl FnOnce(&mut HostState) -> R,
) -> Option<R> {
    let host = adoption::host_for_call::<E>(cx)?;
    let mut host = host.borrow_mut();
    host.document_base_url();
    let result = f(&mut host);
    host.document_base_url();
    Some(result)
}

fn with_dom<E: ScriptEngine, R>(
    cx: &mut E::CallCx<'_>,
    f: impl FnOnce(&mut ScriptedDom) -> R,
) -> Option<R> {
    with_host_state::<E, R>(cx, |host| f(&mut host.dom))
}

pub trait ComputedStyleHandler {
    fn computed_value(&self, node: u64, property: &str) -> Option<String>;

    fn computed_value_in_context(
        &self,
        _context: u64,
        node: u64,
        property: &str,
    ) -> Option<String> {
        self.computed_value(node, property)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InlineStyleValueResult {
    PassThrough,
    Invalid,
    Canonical(String),
    SupportedDeferred,
    Expanded(Vec<(String, String)>),
}

pub trait InlineStyleHandler {
    fn canonicalize(&self, property: &str, value: &str) -> InlineStyleValueResult;

    fn supports_declaration(&self, _property: &str, _value: &str) -> bool {
        false
    }

    fn supports_condition(&self, _condition: &str) -> bool {
        false
    }

    fn shorthands(&self) -> Vec<(String, Vec<String>)> {
        Vec::new()
    }

    fn reconstruct_shorthand(
        &self,
        _property: &str,
        _components: &[(String, String)],
    ) -> Option<String> {
        None
    }
}

fn host_inline_style<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
) -> Option<Rc<dyn InlineStyleHandler>> {
    let host = adoption::host_for_call::<E>(cx)?;
    let handler = host.borrow().inline_style.clone();
    handler
}

fn escape_inline_style_field(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            _ => escaped.push(character),
        }
    }
    escaped
}

fn unescape_inline_style_field(value: &str) -> Option<String> {
    let mut unescaped = String::with_capacity(value.len());
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if matches!(character, '\n' | '\r' | '\t') {
            return None;
        }
        if character != '\\' {
            unescaped.push(character);
            continue;
        }
        match characters.next()? {
            '\\' => unescaped.push('\\'),
            'n' => unescaped.push('\n'),
            'r' => unescaped.push('\r'),
            't' => unescaped.push('\t'),
            _ => return None,
        }
    }
    Some(unescaped)
}

fn encode_inline_style_rows(rows: impl IntoIterator<Item = Vec<String>>) -> String {
    rows
        .into_iter()
        .map(|row| {
            row.iter()
                .map(|field| escape_inline_style_field(field))
                .collect::<Vec<_>>()
                .join("\t")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn decode_inline_style_rows(record: &str, width: usize) -> Option<Vec<Vec<String>>> {
    if record.is_empty() {
        return Some(Vec::new());
    }
    record
        .split('\n')
        .map(|line| {
            let fields = line
                .split('\t')
                .map(unescape_inline_style_field)
                .collect::<Option<Vec<_>>>()?;
            (fields.len() == width).then_some(fields)
        })
        .collect()
}

struct InlineStyleDeclarations;
impl<E: ScriptEngine> NativeFn<E> for InlineStyleDeclarations {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let source = cx.arg(0);
        let text = cx.value_to_string(&source)?;
        let rows = livery::cascade::parse_cssom_declarations(&text)
            .into_iter()
            .map(|declaration| {
                vec![
                    declaration.name,
                    declaration.value,
                    if declaration.important {
                        "important".to_string()
                    } else {
                        String::new()
                    },
                ]
            });
        cx.make_string(&encode_inline_style_rows(rows))
    }
}

struct InlineStyleValue;
impl<E: ScriptEngine> NativeFn<E> for InlineStyleValue {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let property_value = cx.arg(0);
        let property = cx.value_to_string(&property_value)?;
        let input_value = cx.arg(1);
        let value = cx.value_to_string(&input_value)?;
        let result = host_inline_style::<E>(cx)
            .map_or(InlineStyleValueResult::PassThrough, |handler| {
                handler.canonicalize(&property, &value)
            });
        let record = match result {
            InlineStyleValueResult::PassThrough => "pass\n".to_string(),
            InlineStyleValueResult::Invalid => "invalid\n".to_string(),
            InlineStyleValueResult::Canonical(value) => {
                format!("canonical\n{}", escape_inline_style_field(&value))
            },
            InlineStyleValueResult::SupportedDeferred => "deferred\n".to_string(),
            InlineStyleValueResult::Expanded(components) => {
                let rows = components
                    .into_iter()
                    .map(|(name, value)| vec![name, value]);
                format!("expanded\n{}", encode_inline_style_rows(rows))
            },
        };
        cx.make_string(&record)
    }
}

struct InlineStyleShorthands;
impl<E: ScriptEngine> NativeFn<E> for InlineStyleShorthands {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let shorthands = host_inline_style::<E>(cx)
            .map(|handler| handler.shorthands())
            .unwrap_or_default();
        let rows = shorthands.into_iter().flat_map(|(shorthand, longhands)| {
            let row = move |longhand| vec![shorthand.clone(), longhand];
            longhands.into_iter().map(row)
        });
        cx.make_string(&encode_inline_style_rows(rows))
    }
}

struct StyleProperties;
impl<E: ScriptEngine> NativeFn<E> for StyleProperties {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        cx.make_string(&encode_inline_style_rows(style_properties()))
    }
}

fn style_properties() -> impl Iterator<Item = Vec<String>> {
    let row = |name: &str, kind: &str, of: &str| [name, kind, of].map(str::to_owned).to_vec();
    let longhands = livery::PropertyId::ALL.iter().map(move |property| {
        let kind = match property.is_logical() {
            true => "logical",
            false => "physical",
        };
        let property = property.metadata();
        row(
            property.name,
            kind,
            property.logical_group.unwrap_or_default(),
        )
    });
    let shorthands = livery::ShorthandId::ALL.iter();
    let shorthands =
        shorthands.map(move |shorthand| row(shorthand.metadata().name, "shorthand", ""));
    let aliases = livery::PROPERTY_ALIASES.iter();
    let aliases = aliases.map(move |(alias, of)| row(alias, "alias", of));
    let missing = livery::UNIMPLEMENTED_LONGHANDS
        .iter()
        .map(|property| property.name);
    let missing = missing.chain(
        livery::UNIMPLEMENTED_SHORTHANDS
            .iter()
            .map(|property| property.name),
    );
    let missing = missing.map(move |name| row(name, "missing", ""));
    longhands.chain(shorthands).chain(aliases).chain(missing)
}

struct InlineStyleShorthandValue;
impl<E: ScriptEngine> NativeFn<E> for InlineStyleShorthandValue {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let property_value = cx.arg(0);
        let property = cx.value_to_string(&property_value)?;
        let record_value = cx.arg(1);
        let record = cx.value_to_string(&record_value)?;
        let value = decode_inline_style_rows(&record, 2)
            .filter(|rows| rows.iter().all(|row| !row[0].is_empty()))
            .and_then(|rows| {
                let components = rows
                    .into_iter()
                    .map(|row| (row[0].clone(), row[1].clone()))
                    .collect::<Vec<_>>();
                host_inline_style::<E>(cx)
                    .and_then(|handler| handler.reconstruct_shorthand(&property, &components))
            })
            .unwrap_or_default();
        cx.make_string(&escape_inline_style_field(&value))
    }
}

struct SupportsDeclaration;
impl<E: ScriptEngine> NativeFn<E> for SupportsDeclaration {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let property = cx.arg(0);
        let property = cx.value_to_string(&property)?;
        let value = cx.arg(1);
        let value = cx.value_to_string(&value)?;
        let supported = host_inline_style::<E>(cx)
            .is_some_and(|handler| handler.supports_declaration(&property, &value));
        cx.make_string(if supported { "true" } else { "false" })
    }
}

struct SupportsCondition;
impl<E: ScriptEngine> NativeFn<E> for SupportsCondition {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let condition = cx.arg(0);
        let condition = cx.value_to_string(&condition)?;
        let holds = host_inline_style::<E>(cx)
            .is_some_and(|handler| handler.supports_condition(&condition));
        cx.make_string(if holds { "true" } else { "false" })
    }
}

fn host_computed_style<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
) -> Option<Rc<dyn ComputedStyleHandler>> {
    let host = adoption::host_for_call::<E>(cx)?;
    let handler = host.borrow().computed_style.clone();
    handler
}

struct ComputedStyleValue;
impl<E: ScriptEngine> NativeFn<E> for ComputedStyleValue {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let el = cx.arg(0);
        let Some(node) = cx.owned_node(&el)? else {
            return Ok(cx.make_null());
        };
        let a1 = cx.arg(1);
        let property = cx.value_to_string(&a1)?;
        let value =
            host_computed_style::<E>(cx).and_then(|h| h.computed_value(node.raw(), &property));
        match value {
            Some(v) => cx.make_string(&v),
            None => Ok(cx.make_null()),
        }
    }
}

struct ComputedStyleValueInContext;
impl<E: ScriptEngine> NativeFn<E> for ComputedStyleValueInContext {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let context_value = cx.arg(0);
        let node_value = cx.arg(1);
        let (Some(context), Some(node)) =
            (cx.owned_node(&context_value)?, cx.owned_node(&node_value)?)
        else {
            return Ok(cx.make_null());
        };
        let property_value = cx.arg(2);
        let property = cx.value_to_string(&property_value)?;
        let value = host_computed_style::<E>(cx).and_then(|handler| {
            handler.computed_value_in_context(context.raw(), node.raw(), &property)
        });
        match value {
            Some(value) => cx.make_string(&value),
            None => Ok(cx.make_null()),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StyleSheetMutationError {
    IndexSize,
    Syntax(String),
    Hierarchy,
    InvalidState,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StyleSheetRulePart {
    Selector,
    Declarations,
    Media,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StyleSheetImportRule {
    pub href: String,
    pub media: Option<String>,
    pub child_sheet_key: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StyleSheetImportOwner {
    pub parent_sheet_key: String,
    pub import_index: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StyleSheetRuleKind {
    Style,
    NestedDeclarations,
    Import,
    FontFace,
    Media,
    Container,
    Supports,
    Keyframes,
    Keyframe,
    CounterStyle,
    Namespace,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StyleSheetRule {
    pub kind: StyleSheetRuleKind,
    pub css_text: String,
    pub selector_text: Option<String>,
    pub style_text: Option<String>,
    pub condition_text: Option<String>,
    pub conditions: Vec<(String, String)>,
    pub name: Option<String>,
    pub key_text: Option<String>,
    pub child_count: usize,
}

pub trait StyleSheetHandler {
    fn sheet_count(&self) -> usize;
    fn rule_count(&self, sheet: usize) -> Option<usize>;
    fn insert_rule(
        &self,
        sheet: usize,
        rule: &str,
        index: usize,
    ) -> Result<usize, StyleSheetMutationError>;
    fn delete_rule(&self, sheet: usize, index: usize) -> Result<(), StyleSheetMutationError>;

    fn sheet_key(&self, sheet: usize) -> Option<String> {
        (sheet < self.sheet_count()).then(|| sheet.to_string())
    }

    fn rule_count_by_key(&self, key: &str) -> Option<usize> {
        key.parse().ok().and_then(|sheet| self.rule_count(sheet))
    }

    fn insert_rule_by_key(
        &self,
        key: &str,
        group: &[usize],
        rule: &str,
        index: usize,
    ) -> Result<usize, StyleSheetMutationError> {
        match key.parse() {
            Ok(sheet) if group.is_empty() => self.insert_rule(sheet, rule, index),
            _ => Err(StyleSheetMutationError::IndexSize),
        }
    }

    fn delete_rule_by_key(
        &self,
        key: &str,
        group: &[usize],
        index: usize,
    ) -> Result<(), StyleSheetMutationError> {
        match key.parse() {
            Ok(sheet) if group.is_empty() => self.delete_rule(sheet, index),
            _ => Err(StyleSheetMutationError::IndexSize),
        }
    }

    fn set_rule_text_by_key(
        &self,
        _key: &str,
        _path: &[usize],
        _part: StyleSheetRulePart,
        _text: &str,
    ) -> bool {
        false
    }

    fn media_by_key(&self, _key: &str) -> Option<String> {
        None
    }

    fn owner_node_by_key(&self, _key: &str) -> Option<u64> {
        None
    }

    fn location_by_key(&self, _key: &str) -> Option<String> {
        None
    }

    fn import_rule_by_key(&self, _key: &str, _index: usize) -> Option<StyleSheetImportRule> {
        None
    }

    fn import_owner_by_key(&self, _key: &str) -> Option<StyleSheetImportOwner> {
        None
    }

    fn rule_by_key(&self, key: &str, path: &[usize]) -> Option<StyleSheetRule> {
        let [index] = path else {
            return None;
        };
        self.import_rule_by_key(key, *index).map(|import| {
            let media = import.media.filter(|media| !media.trim().is_empty());
            let escaped_href = import.href.replace('"', "\\\"");
            StyleSheetRule {
                kind: StyleSheetRuleKind::Import,
                css_text: format!(
                    "@import url(\"{escaped_href}\"){};",
                    media
                        .as_deref()
                        .map_or_else(String::new, |media| format!(" {media}"))
                ),
                selector_text: None,
                style_text: None,
                condition_text: media,
                conditions: Vec::new(),
                name: None,
                key_text: None,
                child_count: 0,
            }
        })
    }
}

fn host_stylesheets<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Option<Rc<dyn StyleSheetHandler>> {
    let data = cx.host_data()?;
    let cell = data.downcast_ref::<RefCell<HostState>>()?;
    let handler = cell.borrow().stylesheets.clone();
    handler
}

fn index_arg<E: ScriptEngine>(cx: &mut E::CallCx<'_>, argument: usize) -> Option<usize> {
    let value = cx.arg(argument);
    cx.value_to_string(&value).ok()?.parse().ok()
}

fn sheet_key_arg<E: ScriptEngine>(cx: &mut E::CallCx<'_>, argument: usize) -> Option<String> {
    let value = cx.arg(argument);
    cx.value_to_string(&value).ok()
}

fn rule_path_arg<E: ScriptEngine>(cx: &mut E::CallCx<'_>, argument: usize) -> Option<Vec<usize>> {
    let value = cx.arg(argument);
    let value = cx.value_to_string(&value).ok()?;
    if value.is_empty() {
        return Some(Vec::new());
    }
    value
        .split('/')
        .map(str::parse)
        .collect::<Result<Vec<_>, _>>()
        .ok()
}

fn stylesheet_rule_arg<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Option<StyleSheetRule> {
    let key = sheet_key_arg::<E>(cx, 0)?;
    let path = rule_path_arg::<E>(cx, 1)?;
    host_stylesheets::<E>(cx)?.rule_by_key(&key, &path)
}

fn mutation_record(result: Result<usize, StyleSheetMutationError>) -> String {
    match result {
        Ok(index) => format!("ok\n{index}"),
        Err(StyleSheetMutationError::IndexSize) => "index\nrule index out of range".to_string(),
        Err(StyleSheetMutationError::Syntax(message)) => format!("syntax\n{message}"),
        Err(StyleSheetMutationError::Hierarchy) => {
            "hierarchy\nrule is not allowed at this position".to_string()
        },
        Err(StyleSheetMutationError::InvalidState) => {
            "state\nnamespaces can only change while the sheet has no other rules".to_string()
        },
    }
}

struct StyleSheetCount;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetCount {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let count = host_stylesheets::<E>(cx).map_or(0, |handler| handler.sheet_count());
        cx.make_string(&count.to_string())
    }
}

struct StyleSheetKey;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetKey {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let key = index_arg::<E>(cx, 0)
            .and_then(|sheet| host_stylesheets::<E>(cx)?.sheet_key(sheet))
            .map_or_else(|| "-1".to_string(), |key| key.to_string());
        cx.make_string(&key)
    }
}

struct StyleSheetRuleCount;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetRuleCount {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let count = match (sheet_key_arg::<E>(cx, 0), rule_path_arg::<E>(cx, 1)) {
            (Some(key), Some(path)) if path.is_empty() => {
                host_stylesheets::<E>(cx).and_then(|handler| handler.rule_count_by_key(&key))
            },
            (Some(key), Some(path)) => host_stylesheets::<E>(cx)
                .and_then(|handler| handler.rule_by_key(&key, &path))
                .map(|rule| rule.child_count),
            _ => None,
        }
        .map_or_else(|| "-1".to_string(), |count| count.to_string());
        cx.make_string(&count)
    }
}

fn rule_kind_name(kind: StyleSheetRuleKind) -> &'static str {
    match kind {
        StyleSheetRuleKind::Style => "style",
        StyleSheetRuleKind::NestedDeclarations => "nested-declarations",
        StyleSheetRuleKind::Import => "import",
        StyleSheetRuleKind::FontFace => "font-face",
        StyleSheetRuleKind::Media => "media",
        StyleSheetRuleKind::Container => "container",
        StyleSheetRuleKind::Supports => "supports",
        StyleSheetRuleKind::Keyframes => "keyframes",
        StyleSheetRuleKind::Keyframe => "keyframe",
        StyleSheetRuleKind::CounterStyle => "counter-style",
        StyleSheetRuleKind::Namespace => "namespace",
    }
}

struct StyleSheetRuleKindNative;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetRuleKindNative {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        match stylesheet_rule_arg::<E>(cx) {
            Some(rule) => cx.make_string(rule_kind_name(rule.kind)),
            None => Ok(cx.make_null()),
        }
    }
}

struct StyleSheetRuleText;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetRuleText {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        match stylesheet_rule_arg::<E>(cx) {
            Some(rule) => cx.make_string(&rule.css_text),
            None => Ok(cx.make_null()),
        }
    }
}

fn optional_rule_string<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    value: Option<String>,
) -> Result<E::Value, E::Error> {
    match value {
        Some(value) => cx.make_string(&value),
        None => Ok(cx.make_null()),
    }
}

struct StyleSheetRuleSelectorText;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetRuleSelectorText {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = stylesheet_rule_arg::<E>(cx).and_then(|rule| rule.selector_text);
        optional_rule_string::<E>(cx, value)
    }
}

struct StyleSheetRuleStyleText;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetRuleStyleText {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = stylesheet_rule_arg::<E>(cx).and_then(|rule| rule.style_text);
        optional_rule_string::<E>(cx, value)
    }
}

struct StyleSheetRuleConditionText;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetRuleConditionText {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = stylesheet_rule_arg::<E>(cx).and_then(|rule| rule.condition_text);
        optional_rule_string::<E>(cx, value)
    }
}

struct StyleSheetRuleConditions;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetRuleConditions {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let conditions = stylesheet_rule_arg::<E>(cx).map_or_else(Vec::new, |rule| rule.conditions);
        let rows = conditions
            .iter()
            .map(|(name, query)| {
                let [name, query] = [name, query].map(|field| escape_inline_style_field(field));
                format!("condition\t{name}\t{query}")
            })
            .collect::<Vec<_>>();
        cx.make_string(&rows.join("\n"))
    }
}

struct StyleSheetRuleName;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetRuleName {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = stylesheet_rule_arg::<E>(cx).and_then(|rule| rule.name);
        optional_rule_string::<E>(cx, value)
    }
}

struct StyleSheetRuleKeyText;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetRuleKeyText {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = stylesheet_rule_arg::<E>(cx).and_then(|rule| rule.key_text);
        optional_rule_string::<E>(cx, value)
    }
}

struct StyleSheetRuleChildCount;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetRuleChildCount {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let count = stylesheet_rule_arg::<E>(cx)
            .map(|rule| rule.child_count.to_string())
            .unwrap_or_else(|| "-1".to_owned());
        cx.make_string(&count)
    }
}

struct StyleSheetOwnerNode;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetOwnerNode {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let owner = sheet_key_arg::<E>(cx, 0)
            .and_then(|key| host_stylesheets::<E>(cx)?.owner_node_by_key(&key));
        match owner {
            Some(owner) => reflect_pinned::<E>(cx, owner),
            None => Ok(cx.make_null()),
        }
    }
}

struct StyleSheetMedia;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetMedia {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let media =
            sheet_key_arg::<E>(cx, 0).and_then(|key| host_stylesheets::<E>(cx)?.media_by_key(&key));
        cx.make_string(media.as_deref().unwrap_or_default())
    }
}

struct StyleSheetLocation;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetLocation {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let location = sheet_key_arg::<E>(cx, 0)
            .and_then(|key| host_stylesheets::<E>(cx)?.location_by_key(&key));
        optional_rule_string::<E>(cx, location)
    }
}

fn import_rule_arg<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Option<StyleSheetImportRule> {
    let key = sheet_key_arg::<E>(cx, 0)?;
    let index = index_arg::<E>(cx, 1)?;
    host_stylesheets::<E>(cx)?.import_rule_by_key(&key, index)
}

struct StyleSheetImportHref;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetImportHref {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        match import_rule_arg::<E>(cx) {
            Some(rule) => cx.make_string(&rule.href),
            None => Ok(cx.make_null()),
        }
    }
}

struct StyleSheetImportMedia;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetImportMedia {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        match import_rule_arg::<E>(cx) {
            Some(rule) => cx.make_string(rule.media.as_deref().unwrap_or("")),
            None => Ok(cx.make_null()),
        }
    }
}

struct StyleSheetImportChildKey;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetImportChildKey {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        match import_rule_arg::<E>(cx).and_then(|rule| rule.child_sheet_key) {
            Some(key) => cx.make_string(&key),
            None => Ok(cx.make_null()),
        }
    }
}

struct StyleSheetOwnerImportParentKey;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetOwnerImportParentKey {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let owner = sheet_key_arg::<E>(cx, 0)
            .and_then(|key| host_stylesheets::<E>(cx)?.import_owner_by_key(&key));
        match owner {
            Some(owner) => cx.make_string(&owner.parent_sheet_key),
            None => Ok(cx.make_null()),
        }
    }
}

struct StyleSheetOwnerImportIndex;
impl<E: ScriptEngine> NativeFn<E> for StyleSheetOwnerImportIndex {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let index = sheet_key_arg::<E>(cx, 0)
            .and_then(|key| host_stylesheets::<E>(cx)?.import_owner_by_key(&key))
            .map_or_else(|| "-1".to_owned(), |owner| owner.import_index.to_string());
        cx.make_string(&index)
    }
}

struct InsertRule;
impl<E: ScriptEngine> NativeFn<E> for InsertRule {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let sheet = sheet_key_arg::<E>(cx, 0);
        let rule_value = cx.arg(1);
        let rule = cx.value_to_string(&rule_value)?;
        let index = index_arg::<E>(cx, 2);
        let group = rule_path_arg::<E>(cx, 3);
        let result = match (host_stylesheets::<E>(cx), sheet, index, group) {
            (Some(handler), Some(sheet), Some(index), Some(group)) => {
                handler.insert_rule_by_key(&sheet, &group, &rule, index)
            },
            _ => Err(StyleSheetMutationError::IndexSize),
        };
        cx.make_string(&mutation_record(result))
    }
}

struct DeleteRule;
impl<E: ScriptEngine> NativeFn<E> for DeleteRule {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let sheet = sheet_key_arg::<E>(cx, 0);
        let index = index_arg::<E>(cx, 1);
        let group = rule_path_arg::<E>(cx, 2);
        let result = match (host_stylesheets::<E>(cx), sheet, index, group) {
            (Some(handler), Some(sheet), Some(index), Some(group)) => handler
                .delete_rule_by_key(&sheet, &group, index)
                .map(|()| index),
            _ => Err(StyleSheetMutationError::IndexSize),
        };
        cx.make_string(&mutation_record(result))
    }
}

fn set_rule_text<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    part: StyleSheetRulePart,
) -> Result<E::Value, E::Error> {
    let sheet = sheet_key_arg::<E>(cx, 0);
    let path = rule_path_arg::<E>(cx, 1);
    let text = cx.arg(2);
    let text = cx.value_to_string(&text)?;
    if let (Some(handler), Some(sheet), Some(path)) = (host_stylesheets::<E>(cx), sheet, path) {
        handler.set_rule_text_by_key(&sheet, &path, part, &text);
    }
    Ok(cx.make_null())
}

struct SetRuleSelectorText;
impl<E: ScriptEngine> NativeFn<E> for SetRuleSelectorText {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        set_rule_text::<E>(cx, StyleSheetRulePart::Selector)
    }
}

struct SetRuleStyleText;
impl<E: ScriptEngine> NativeFn<E> for SetRuleStyleText {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        set_rule_text::<E>(cx, StyleSheetRulePart::Declarations)
    }
}

struct SetRuleMediaText;
impl<E: ScriptEngine> NativeFn<E> for SetRuleMediaText {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        set_rule_text::<E>(cx, StyleSheetRulePart::Media)
    }
}

pub trait MediaQueryHandler {
    fn evaluate(&self, query: &str) -> (String, bool);

    fn queries(&self, text: &str) -> Vec<String> {
        let (query, _) = self.evaluate(text);
        Some(query)
            .filter(|query| !query.is_empty())
            .into_iter()
            .collect()
    }
}

fn host_media_query<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Option<Rc<dyn MediaQueryHandler>> {
    let data = cx.host_data()?;
    let cell = data.downcast_ref::<RefCell<HostState>>()?;
    let handler = cell.borrow().media_query.clone();
    handler
}

struct MediaQueries;
impl<E: ScriptEngine> NativeFn<E> for MediaQueries {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let text = cx.arg(0);
        let text = cx.value_to_string(&text)?;
        let queries = host_media_query::<E>(cx).map_or_else(Vec::new, |host| host.queries(&text));
        let rows = queries
            .iter()
            .map(|query| escape_inline_style_field(query))
            .collect::<Vec<_>>();
        cx.make_string(&rows.join("\n"))
    }
}

struct MatchMedia;
impl<E: ScriptEngine> NativeFn<E> for MatchMedia {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let a0 = cx.arg(0);
        let query = cx.value_to_string(&a0)?;
        let (media, matches) = match host_media_query::<E>(cx) {
            Some(h) => h.evaluate(&query),
            None => (query.clone(), false),
        };
        cx.make_string(&format!("{}\n{}", u8::from(matches), media))
    }
}

pub trait CookieProvider {
    fn get_cookies(&self) -> String;
    fn set_cookie(&self, cookie: &str);
}

fn host_cookies<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Option<Rc<dyn CookieProvider>> {
    let data = cx.host_data()?;
    let cell = data.downcast_ref::<RefCell<HostState>>()?;
    let provider = cell.borrow().cookies.clone();
    provider
}

struct CookieGet;
impl<E: ScriptEngine> NativeFn<E> for CookieGet {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let cookies = host_cookies::<E>(cx)
            .map(|h| h.get_cookies())
            .unwrap_or_default();
        cx.make_string(&cookies)
    }
}

struct CookieSet;
impl<E: ScriptEngine> NativeFn<E> for CookieSet {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let a0 = cx.arg(0);
        let cookie = cx.value_to_string(&a0)?;
        if let Some(provider) = host_cookies::<E>(cx) {
            provider.set_cookie(&cookie);
        }
        Ok(cx.undefined())
    }
}

pub(crate) fn root_connected_subtree<E: ScriptEngine>(cx: &mut E::CallCx<'_>, node: NodeId) {
    let Some(start) = adoption::current_host(cx) else {
        return;
    };
    let Some((owner_realm, owner)) = adoption::owner_host(&start, node) else {
        return;
    };
    if retained::is_retired(&start, owner_realm) {
        return;
    }
    let ids: Vec<u64> = {
        let mut host = owner.borrow_mut();
        if !host.is_connected_node(node) {
            return;
        }
        let mut out = Vec::new();
        let mut stack = vec![node];
        while let Some(id) = stack.pop() {
            if host.pins.is_pinned(id) {
                out.push(id.raw() as u64);
            }
            let kids: Vec<NodeId> = host.dom.dom_children(id).collect();
            stack.extend(kids);
            stack.extend(host.dom.materialized_attributes(id));
            if let Some(root) = host.dom.shadow_root_of(id) {
                stack.push(root);
            }
        }
        out
    };
    for d in ids {
        if let Some(realm) = adoption::reflector_realm(&start, NodeId::from_raw(d)) {
            let _ = cx.root_reflector_in_realm(realm, d);
        }
    }
}

pub(crate) fn reflect_pinned<E: ScriptEngine>(cx: &mut E::CallCx<'_>, raw: u64) -> Result<E::Value, E::Error> {
    let id = NodeId::from_raw(raw);
    let Some(start) = adoption::current_host(cx) else {
        return cx.reflector_for(raw);
    };
    let Some((owner_realm, owner)) = adoption::owner_host(&start, id) else {
        return Ok(cx.make_null());
    };
    let realm = adoption::reflector_realm(&start, id).unwrap_or_else(|| cx.current_realm());
    let connected = owner.borrow_mut().is_connected_node(id)
        && !retained::is_retired(&start, owner_realm);
    let value = cx
        .reflector_for_in_realm(realm, raw)
        .map_err(|e| cx.error(&format!("{e:?}")))?;
    if connected {
        cx.root_reflector_in_realm(realm, raw)
            .map_err(|e| cx.error(&format!("{e:?}")))?;
    }
    if retained::is_retired(&start, owner_realm) {
        if let Some(agent) = start.borrow().agent.upgrade() {
            agent.borrow_mut().dom_adoption.note_custody(raw, realm);
        }
    }
    owner.borrow_mut().pins.pin(id);
    Ok(value)
}

fn find_by_id(dom: &ScriptedDom, root: NodeId, target: &str) -> Option<NodeId> {
    fn walk(dom: &ScriptedDom, node: NodeId, target: &str) -> Option<NodeId> {
        if dom.attribute_key(node, &Namespace::from(""), &LocalName::from("id")) == Some(target) {
            return Some(node);
        }
        for child in dom.dom_children(node).collect::<Vec<_>>() {
            if let Some(found) = walk(dom, child, target) {
                return Some(found);
            }
        }
        None
    }
    walk(dom, root, target)
}

pub(crate) mod adoption;
pub(crate) mod body_load;
pub(crate) mod retained;
mod attributes;
mod custom_elements;
mod geometry;
pub use geometry::{ElementMetrics, GeometryHandler, IntersectionReport, IntersectionRequest};
mod event_handlers;
mod html_interfaces;
mod html_interfaces_generated;
pub(crate) mod markup_insertion;
mod mutation_observer;
mod query_traverse;
mod selection;
mod shadow;
pub use selection::SelectionHandler;
mod tree;
mod xpath_eval;

#[cfg(test)]
mod tests;

use attributes::*;
use query_traverse::*;
use tree::*;
use xpath_eval::*;

const DOM_BOOTSTRAP: &str = include_str!("bootstrap.js");

struct DocumentEncodingName;
impl<E: ScriptEngine> NativeFn<E> for DocumentEncodingName {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let Some(node) = cx.owned_node(&value)? else {
            return Err(cx.error("Document receiver required"));
        };
        let Some(encoding) = node.with_dom(|dom| dom.document_encoding(node.id())) else {
            return Err(cx.error("Document receiver required"));
        };
        cx.make_string(encoding.encoding.name())
    }
}
struct CopyDocumentEncoding;
impl<E: ScriptEngine> NativeFn<E> for CopyDocumentEncoding {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let source = cx.arg(0);
        let destination = cx.arg(1);
        if let (Some(source), Some(destination)) =
            (cx.owned_node(&source)?, cx.owned_node(&destination)?)
        {
            if let Some(mut encoding) = source.with_dom(|dom| dom.document_encoding(source.id())) {
                encoding.confidence = crate::EncodingConfidence::Irrelevant;
                destination.with_dom(|dom| dom.set_document_encoding(destination.id(), encoding));
            }
        }
        Ok(cx.undefined())
    }
}
