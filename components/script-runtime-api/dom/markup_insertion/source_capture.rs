use super::*;

pub(crate) fn open_stream_begin(host: &mut HostState) {
    let document = host.dom.document();
    let children: Vec<NodeId> = host.dom.dom_children(document).collect();
    for child in children {
        host.dom.remove_child(child);
    }
    let cell = Rc::new(RefCell::new(std::mem::replace(
        &mut host.dom,
        ScriptedDom::new(),
    )));
    let parser = DocumentParser::new(ParkedDom(Rc::clone(&cell)), Rc::new(ParserPolicy::new()));
    let parser = if let Some(capture) = host.markup.next_source_capture.take() {
        capture.attach(parser)
    } else {
        parser
    };
    host.dom = std::mem::replace(&mut *cell.borrow_mut(), ScriptedDom::new());
    host.dom.set_parsing(true);
    host.markup.open_stream = Some(OpenStream { cell, parser });
    host.markup.ready_state = ReadyState::Loading;
    host.markup.parsed_body_load = None;
}
