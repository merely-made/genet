use super::*;

pub(crate) fn open_stream_begin(host: &mut HostState) {
    let document = host.dom.document();
    let syntax = host.dom.document_format(document).syntax;
    let children: Vec<NodeId> = host.dom.dom_children(document).collect();
    for child in children {
        host.dom.remove_child(child);
    }
    let cell = Rc::new(RefCell::new(std::mem::replace(
        &mut host.dom,
        ScriptedDom::new(),
    )));
    let parser = DocumentParser::new(
        ParkedDom(Rc::clone(&cell)),
        Rc::new(ParserPolicy::new()),
        syntax,
    );
    let parser = match (parser, host.markup.next_source_capture.take()) {
        (DocumentParser::Html(parser), Some(capture)) => {
            DocumentParser::Html(capture.attach(parser))
        },
        (parser, _) => parser,
    };
    host.dom = std::mem::replace(&mut *cell.borrow_mut(), ScriptedDom::new());
    host.dom.set_parsing(true);
    host.markup.open_stream = Some(OpenStream { cell, parser });
    host.markup.ready_state = ReadyState::Loading;
}
