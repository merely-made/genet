use std::rc::Rc;

use genet_scripted_dom::ScriptedDom;
use genet_scripted_dom::parser::{ParsePause, ParserPolicy};
use layout_dom_api::LayoutDom;
use script_engine_api::ScriptEngine;

use super::{
    open_stream_abort, open_stream_begin, open_stream_close, stream_policy, stream_push_source,
    stream_step,
};
use crate::modules::Loader;
use crate::{NodeId, SharedHost, checkpoint, document_load, scripts};

const REFRESH: &str = "globalThis.__refreshNamedProperties && __refreshNamedProperties()";
const REBIND: &str = "globalThis.__rebindDocument && __rebindDocument()";
const POLICY: &str = "(globalThis.__ceDefinedCount ? __ceDefinedCount() : 0) + ',' + \
                      (globalThis.__ceShadowDisabledNames ? __ceShadowDisabledNames() : '')";

pub(crate) struct ParserScript(SharedHost);

impl ParserScript {
    pub(crate) fn enter(host: &SharedHost) -> Self {
        {
            let mut host = host.borrow_mut();
            host.markup.nesting += 1;
            if let Some(stream) = &host.markup.open_stream {
                stream.parser.enter_script();
            }
        }
        Self(host.clone())
    }
}

impl Drop for ParserScript {
    fn drop(&mut self) {
        let mut host = self.0.borrow_mut();
        host.markup.nesting = host.markup.nesting.saturating_sub(1);
        if let Some(stream) = &host.markup.open_stream {
            stream.parser.leave_script();
        }
    }
}

pub(crate) enum Pumped {
    Script(NodeId),
    Waits(NodeId),
    Dry,
    Parsed,
}

pub(crate) fn refresh_names<'cx, E: ScriptEngine + 'cx>(loader: &mut Loader<'_, 'cx, E>) {
    let _ = E::eval_from_call(loader.cx, REFRESH);
}

fn refresh_policy<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    policy: &ParserPolicy,
) {
    let Some(state) = loader.eval_text(POLICY) else {
        return;
    };
    let mut parts = state.split(',').filter(|part| !part.is_empty());
    policy.set_upgrade_at_creation(parts.next().is_some_and(|count| count != "0"));
    policy.set_shadow_disabled(parts.map(str::to_owned));
}

fn upgrade_created<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    policy: &ParserPolicy,
) {
    let created = policy.take_custom_candidates();
    let live = {
        let host = loader.page.host.borrow();
        created
            .into_iter()
            .filter(|&id| host.dom.is_live(id))
            .map(|id| id.raw().to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    if live.is_empty() {
        return;
    }
    let source = format!("globalThis.__ceUpgradeParsed && __ceUpgradeParsed('{live}')");
    loader.page.host.borrow_mut().markup.writes_refused += 1;
    let _ = E::eval_from_call(loader.cx, &source);
    loader.page.host.borrow_mut().markup.writes_refused -= 1;
}

pub(crate) fn pump<'cx, E: ScriptEngine + 'cx>(loader: &mut Loader<'_, 'cx, E>) -> Pumped {
    let page = loader.page.clone();
    if page.agent.borrow().frames.document_is_detached(page.realm) {
        open_stream_abort(&mut page.host.borrow_mut());
        return Pumped::Dry;
    }
    let policy: Option<Rc<ParserPolicy>> = stream_policy(&page.host.borrow());
    if let Some(policy) = &policy {
        refresh_policy(loader, policy);
    }
    loop {
        let pause = {
            let mut host = page.host.borrow_mut();
            if let Some(node) = host.markup.blocking {
                return Pumped::Waits(node);
            }
            if let Some(node) = host.markup.paused.pop_front() {
                return Pumped::Script(node);
            }
            match stream_step(&mut host) {
                Some(pause) => pause,
                None if host.load.is_parsing() => return Pumped::Parsed,
                None => return Pumped::Dry,
            }
        };
        let Some(policy) = &policy else {
            return Pumped::Dry;
        };
        upgrade_created(loader, policy);
        let ends = {
            let mut host = page.host.borrow_mut();
            host.markup.paused.extend(policy.take_foreign_scripts());
            match pause {
                ParsePause::Created => continue,
                ParsePause::Script(node) => {
                    host.markup.paused.push_back(node);
                    continue;
                },
                ParsePause::Done if !host.markup.paused.is_empty() => continue,
                ParsePause::Done => host.markup.can_end(),
            }
        };
        if !ends {
            return Pumped::Dry;
        }
        open_stream_close(&mut page.host.borrow_mut());
        upgrade_created(loader, policy);
        let foreign = policy.take_foreign_scripts();
        page.host.borrow_mut().markup.paused.extend(foreign);
    }
}

pub(crate) fn run_parser<'cx, E: ScriptEngine + 'cx>(loader: &mut Loader<'_, 'cx, E>) {
    loop {
        match pump(loader) {
            Pumped::Script(node) => {
                checkpoint::clean_up_after_script::<E>(loader.cx, &loader.page.agent);
                scripts::prepare_parsed(loader, node);
            },
            Pumped::Parsed => {
                document_load::end_parsing(loader);
                document_load::advance(loader);
                return;
            },
            Pumped::Waits(_) | Pumped::Dry => return,
        }
    }
}

pub(crate) fn run_blocking<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    node: NodeId,
) {
    let host = loader.page.host.clone();
    let blocked = {
        let mut host = host.borrow_mut();
        host.markup.blocking.take_if(|known| *known == node)
    };
    if blocked.is_some() {
        let _nested = ParserScript::enter(&host);
        scripts::execute(loader, node);
    }
}

pub(crate) fn load_source<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    source: &str,
    with_scripts: bool,
) {
    let parses = with_scripts && !source.is_empty();
    {
        let mut host = loader.page.host.borrow_mut();
        if parses {
            open_stream_begin(&mut host, true);
            stream_push_source(&mut host, source);
        } else if !source.is_empty() {
            let root = host.dom.document();
            let parsed = ScriptedDom::from_document_source(source, host.dom.document_format(root));
            let children: Vec<_> = host.dom.dom_children(root).collect();
            for child in children {
                host.dom.remove_child(child);
            }
            crate::dom::clone_into(&parsed, parsed.document(), &mut host.dom, root);
        }
    }
    let _ = E::eval_from_call(loader.cx, REBIND);
    if parses {
        run_parser(loader);
    } else {
        document_load::end_parsing(loader);
        document_load::advance(loader);
    }
}
