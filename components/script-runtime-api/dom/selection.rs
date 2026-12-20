use super::*;

pub trait SelectionHandler {
    fn range_rects(
        &self,
        start: u64,
        start_offset: u32,
        end: u64,
        end_offset: u32,
    ) -> Vec<[f32; 4]>;

    fn set_visual_selection(&self, range: Option<(u64, u32, u64, u32)>);
}

fn handler<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Option<Rc<dyn SelectionHandler>> {
    let host = adoption::host_for_call::<E>(cx)?;
    let handler = host.borrow().selection.clone();
    handler
}

fn same_boundary_owner(start: &adoption::OwnedNode, end: &adoption::OwnedNode) -> bool {
    Rc::ptr_eq(start.host(), end.host())
}

fn offset_arg<E: ScriptEngine>(cx: &mut E::CallCx<'_>, index: usize) -> Result<u32, E::Error> {
    let value = cx.arg(index);
    let text = cx.value_to_string(&value)?;
    Ok(text.parse::<f64>().unwrap_or(0.0).max(0.0) as u32)
}

pub(crate) struct RangeRects;
impl<E: ScriptEngine> NativeFn<E> for RangeRects {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let start_value = cx.arg(0);
        let end_value = cx.arg(2);
        let (Some(start), Some(end)) = (cx.owned_node(&start_value)?, cx.owned_node(&end_value)?)
        else {
            return cx.make_string("");
        };
        if !same_boundary_owner(&start, &end) {
            return cx.make_string("");
        }
        let start_offset = offset_arg::<E>(cx, 1)?;
        let end_offset = offset_arg::<E>(cx, 3)?;
        let rects = handler::<E>(cx)
            .map(|h| h.range_rects(start.raw(), start_offset, end.raw(), end_offset))
            .unwrap_or_default();
        let encoded = rects
            .iter()
            .map(|r| format!("{},{},{},{}", r[0], r[1], r[2], r[3]))
            .collect::<Vec<_>>()
            .join("\n");
        cx.make_string(&encoded)
    }
}

pub(crate) struct VisualSelection;
impl<E: ScriptEngine> NativeFn<E> for VisualSelection {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let start_value = cx.arg(0);
        let end_value = cx.arg(2);
        let points = match (cx.owned_node(&start_value)?, cx.owned_node(&end_value)?) {
            (Some(start), Some(end)) if same_boundary_owner(&start, &end) => {
                let start_offset = offset_arg::<E>(cx, 1)?;
                let end_offset = offset_arg::<E>(cx, 3)?;
                Some((start.raw(), start_offset, end.raw(), end_offset))
            },
            _ => None,
        };
        if let Some(handler) = handler::<E>(cx) {
            handler.set_visual_selection(points);
        }
        Ok(cx.undefined())
    }
}
