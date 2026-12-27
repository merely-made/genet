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
                dst.take_is_value_from_attributes(el);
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
    registries::install(engine)?;
    event_handlers::install(engine)?;
    markup_insertion::install(engine)?;
    engine.set_function::<MakeHtmlDdaProxy>("__domMakeHtmlDdaProxy", 2)?;
    engine.set_function::<MakeNodeListLengthGetter>("__domMakeNodeListLengthGetter", 2)?;
    engine.set_function::<DocumentRoot>("__documentRoot", 0)?;
    engine.set_function::<DocumentContentType>("__documentContentType", 1)?;
    engine.set_function::<DocumentSyntax>("__documentSyntax", 1)?;
    engine.set_function::<body_load::BodyLoadState>("__bodyLoadState", 3)?;
    engine.set_function::<form_controls::FormControlOwner>("__formControlOwner", 1)?;
    engine.set_function::<form_controls::PublishFocus>("__publishFocus", 3)?;
    engine.set_function::<crate::focus::FocusFact>("__focusFact", 2)?;
    engine.set_function::<form_controls::FormControlGet>("__formControlGet", 2)?;
    engine.set_function::<form_controls::FormControlSet>("__formControlSet", 3)?;
    engine.set_function::<form_controls::FormControlSelect>("__formControlSelect", 4)?;
    engine.set_function::<form_controls::CopyFormControlState>("__copyFormControlState", 2)?;
    engine.set_function::<form_controls::ResetFormControl>("__resetFormControl", 1)?;
    engine.set_function::<form_controls::FormControlValidityGet>("__formControlValidityGet", 2)?;
    engine.set_function::<form_controls::QueueValidationReport>("__queueValidationReport", 2)?;
    engine.set_function::<internals::Internals>("__internals", 4)?;
    engine.set_function::<form_controls::SetCustomValidity>("__setCustomValidity", 2)?;
    engine.set_function::<crate::window_members::PageHidden>("__pageHidden", 0)?;
    engine.set_function::<members::Closest>("__closest", 3)?;
    engine.set_function::<members::TableParts>("__tableParts", 3)?;
    engine.set_function::<members::FormControlEach>("__formControlEach", 3)?;
    engine.set_function::<members::InputNumber>("__inputNumber", 3)?;
    engine.set_function::<top_layer::Layers>("__layers", 3)?;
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
    engine.set_function::<GetInnerHtml>("__getInnerHtml", 2)?;
    engine.set_function::<SetInnerHtml>("__setInnerHtml", 2)?;
    engine.set_function::<GetElementById>("__getElementById", 2)?;
    engine.set_function::<NamedElement>("__namedElement", 2)?;
    engine.set_function::<NamedElements>("__namedElements", 3)?;
    engine.set_function::<HasFrameElements>("__hasFrameElements", 1)?;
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
    engine.set_function::<GetOuterHtml>("__getOuterHtml", 2)?;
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
    engine.set_function::<plain_moves::PlainInsert>("__plainInsert", 4)?;
    engine.set_function::<plain_moves::PlainRemove>("__plainRemove", 2)?;
    engine.set_function::<plain_content::PlainText>("__plainText", 3)?;
    engine.set_function::<plain_content::PlainMarkup>("__plainMarkup", 3)?;
    engine.set_function::<plain_moves::MutationDue>("__mutationDue", 1)?;
    engine.set_function::<plain_moves::ComposedRoot>("__composedRoot", 1)?;
    engine.set_function::<plain_moves::FrameInside>("__frameInside", 1)?;
    engine.set_function::<plain_moves::NodeFacts>("__nodeFacts", 1)?;
    engine.set_function::<MoveBefore>("__moveBefore", 3)?;
    engine.set_function::<LocalNameOf>("__localName", 1)?;
    engine.set_function::<NamespaceUri>("__namespaceURI", 1)?;
    engine.set_function::<PrefixOf>("__prefix", 1)?;
    engine.set_function::<CreateElementNS>("__createElementNS", 2)?;
    engine.set_function::<AttributeNames>("__attributeNames", 1)?;
    engine.set_function::<InlineStyleDeclarations>("__inlineStyleDeclarations", 1)?;
    engine.set_function::<StyleProperties>("__styleProperties", 0)?;
    style_block::install::<E>(engine)?;
    engine.set_function::<SupportsDeclaration>("__supportsDeclaration", 2)?;
    engine.set_function::<SupportsCondition>("__supportsCondition", 1)?;
    engine.set_function::<ComputedStyleValue>("__computedStyleValue", 2)?;
    engine.set_function::<ComputedStyleValueInContext>("__computedStyleValueInContext", 3)?;
    engine.set_function::<RenderedText>("__renderedText", 1)?;
    engine.set_function::<MediaQueries>("__mediaQueries", 1)?;
    engine.set_function::<MatchMedia>("__matchMedia", 1)?;
    style_sheets::install::<E>(engine)?;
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
    engine.set_function::<geometry::PlacesOfPoint>("__geomPlaces", 3)?;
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
    engine.eval(MEMBERS)?;
    engine.eval(style_sheets::BOOTSTRAP)?;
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
    host.settle_document_base();
    let result = f(&mut host);
    host.settle_document_base();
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

    fn rendered_text(&self, _node: u64) -> Option<String> {
        None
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

struct StyleProperties;
impl<E: ScriptEngine> NativeFn<E> for StyleProperties {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        cx.make_string(&encode_inline_style_rows(style_properties()))
    }
}

fn style_properties() -> impl Iterator<Item = Vec<String>> {
    let row = |name: &str, kind: &str, of: &str| [name, kind, of].map(str::to_owned).to_vec();
    let longhands = livery::PropertyId::ALL.iter();
    let longhands = longhands.map(move |property| row(property.metadata().name, "longhand", ""));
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

struct RenderedText;
impl<E: ScriptEngine> NativeFn<E> for RenderedText {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let element = cx.arg(0);
        let Some(node) = cx.owned_node(&element)? else {
            return Ok(cx.make_null());
        };
        match host_computed_style::<E>(cx).and_then(|styles| styles.rendered_text(node.raw())) {
            Some(text) => cx.make_string(&text),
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

pub(crate) mod adoption;
pub(crate) mod body_load;
pub(crate) mod retained;
mod attributes;
mod custom_elements;
pub(crate) mod geometry;
pub use geometry::{
    ElementMetrics, GeometryHandler, IntersectionReport, IntersectionRequest, PointPlaces,
    ResizeBox,
};
mod event_handlers;
mod html_interfaces;
mod html_interfaces_generated;
pub(crate) mod markup_insertion;
mod members;
mod mutation_observer;
mod internals;
mod plain_content;
mod plain_moves;
mod query_traverse;
pub(crate) mod registries;
mod selection;
mod shadow;
pub(crate) mod style_block;
mod style_sheets;
pub use selection::SelectionHandler;
pub(crate) mod top_layer;
pub use style_sheets::{StyleSheetFacts, StyleSheetHandler, StyleSheetKey, StyleSheetOutcome};
mod tree;
mod xpath_eval;

#[cfg(test)]
mod tests;

use attributes::*;
use query_traverse::*;
use tree::*;
use xpath_eval::*;

const DOM_BOOTSTRAP: &str = include_str!("bootstrap.js");
const MEMBERS: &str = concat!(
    include_str!("members/kit.js"),
    include_str!("members/nodes.js"),
    include_str!("members/tables.js"),
    include_str!("members/forms.js"),
    include_str!("members/values.js"),
    include_str!("members/texts.js"),
    include_str!("members/hints.js"),
    include_str!("members/datasets.js"),
    include_str!("members/close_watchers.js"),
    include_str!("members/popovers.js"),
    include_str!("members/dialogs.js"),
    include_str!("members/commands.js"),
    include_str!("members/internals.js"),
    include_str!("members/aria.js"),
    include_str!("members/end.js"),
);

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
