use script_engine_api::ScriptEngine;

use super::walk::Walk;

const MEMBERS: &str = concat!(
    include_str!("members/kit.js"),
    include_str!("members/nodes.js"),
    include_str!("members/documents.js"),
    include_str!("members/token_lists.js"),
    include_str!("members/traversal.js"),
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

pub(super) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<Walk>("__walk", 4)?;
    engine.eval(MEMBERS)?;
    Ok(())
}
