use super::*;

pub(crate) struct Take;
impl<E: ScriptEngine> NativeFn<E> for Take {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let encoded = with_dom::<E, _>(cx, |dom| {
            if !dom.has_handler_attribute_changes() {
                return String::new();
            }
            let mut out = String::new();
            for change in dom.take_handler_attribute_changes() {
                if !dom.is_live(change.element) {
                    continue;
                }
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&format!(
                    "{}\t{}\t{}",
                    change.element.raw(),
                    change.local,
                    u8::from(change.present)
                ));
            }
            out
        })
        .unwrap_or_default();
        cx.make_string(&encoded)
    }
}

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<Take>("__ehTake", 0)?;
    Ok(())
}
