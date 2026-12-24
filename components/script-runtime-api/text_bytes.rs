use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use script_engine_api::{CallCx, NativeFn, ScriptEngine};

fn binary_text(bytes: Vec<u8>) -> String {
    bytes.into_iter().map(char::from).collect()
}

struct DecodeUtf8;
impl<E: ScriptEngine> NativeFn<E> for DecodeUtf8 {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let bytes = cx.arg(0);
        let bytes = cx.copy_byte_array(&bytes)?;
        let keeps_mark = cx.arg(1);
        let keeps_mark = cx.value_to_string(&keeps_mark)? == "true";
        let (text, _) = if keeps_mark {
            encoding_rs::UTF_8.decode_without_bom_handling(&bytes)
        } else {
            encoding_rs::UTF_8.decode_with_bom_removal(&bytes)
        };
        cx.make_string(&text)
    }
}

struct BinaryText;
impl<E: ScriptEngine> NativeFn<E> for BinaryText {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let bytes = cx.arg(0);
        let bytes = cx.copy_byte_array(&bytes)?;
        cx.make_string(&binary_text(bytes))
    }
}

struct Utf8Length;
impl<E: ScriptEngine> NativeFn<E> for Utf8Length {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let text = cx.arg(0);
        let text = cx.value_to_string(&text)?;
        cx.make_string(&text.len().to_string())
    }
}

struct WriteUtf8;
impl<E: ScriptEngine> NativeFn<E> for WriteUtf8 {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (text, target) = (cx.arg(0), cx.arg(1));
        let text = cx.value_to_string(&text)?;
        cx.write_byte_array(&target, text.as_bytes())?;
        Ok(cx.undefined())
    }
}

struct EncodeBase64;
impl<E: ScriptEngine> NativeFn<E> for EncodeBase64 {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let text = cx.arg(0);
        let units = cx.value_to_dom_string(&text)?;
        let bytes: Result<Vec<u8>, _> = units.into_iter().map(u8::try_from).collect();
        match bytes {
            Ok(bytes) => cx.make_string(&STANDARD.encode(bytes)),
            Err(_) => Ok(cx.make_null()),
        }
    }
}

struct DecodeBase64;
impl<E: ScriptEngine> NativeFn<E> for DecodeBase64 {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let text = cx.arg(0);
        let text = cx.value_to_string(&text)?;
        match data_url::forgiving_base64::decode_to_vec(text.as_bytes()) {
            Ok(bytes) => cx.make_string(&binary_text(bytes)),
            Err(_) => Ok(cx.make_null()),
        }
    }
}

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<DecodeUtf8>("__decode_utf8", 2)?;
    engine.set_function::<BinaryText>("__binary_text", 1)?;
    engine.set_function::<Utf8Length>("__utf8_length", 1)?;
    engine.set_function::<WriteUtf8>("__write_utf8", 2)?;
    engine.set_function::<EncodeBase64>("__encode_base64", 1)?;
    engine.set_function::<DecodeBase64>("__decode_base64", 1)?;
    engine.eval(include_str!("text_bytes.js"))?;
    Ok(())
}
