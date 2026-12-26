use boa_engine::{
    Context, JsError, JsNativeError, JsResult, JsString, JsValue, NativeFunction, Source, js_string,
};

use super::clock::{Clock, dates, hours, weekdays};
use super::helpers::{self, Names};

const MOST_LOOPS: u64 = 1_000_000;

pub(super) struct Script {
    context: Context,
}

type Helper = fn(&[Given], &Context) -> Result<Answer, String>;

pub(super) enum Given {
    Number(f64),
    Text(String),
}

pub(super) enum Answer {
    Yes(bool),
    Text(String),
    Number(f64),
    Nothing,
}

const HELPERS: [(&str, usize, Helper); 20] = [
    ("alert", 1, |_, _| Ok(Answer::Nothing)),
    ("isPlainHostName", 1, |given, _| {
        Ok(Answer::Yes(!text(given, 0).contains(['.', ':'])))
    }),
    ("dnsDomainIs", 2, |given, _| {
        Ok(Answer::Yes(helpers::is_in_domain(
            &text(given, 0),
            &text(given, 1),
        )))
    }),
    ("localHostOrDomainIs", 2, |given, _| {
        Ok(Answer::Yes(helpers::is_host_or_plain(
            &text(given, 0),
            &text(given, 1),
        )))
    }),
    ("isResolvable", 1, |given, context| {
        Ok(Answer::Yes(
            names(context)?.first(&text(given, 0)).is_some(),
        ))
    }),
    ("isResolvableEx", 1, |given, context| {
        Ok(Answer::Yes(
            !names(context)?.all(&text(given, 0)).is_empty(),
        ))
    }),
    ("dnsResolve", 1, |given, context| {
        let found = names(context)?.first(&text(given, 0));
        Ok(found.map_or(Answer::Nothing, |address| Answer::Text(address.to_string())))
    }),
    ("dnsResolveEx", 1, |given, context| {
        Ok(Answer::Text(helpers::list(
            &names(context)?.all(&text(given, 0)),
        )))
    }),
    ("isInNet", 3, |given, context| {
        let address = names(context)?.first(&text(given, 0));
        let is_in = helpers::is_in_net(address, &text(given, 1), &text(given, 2));
        Ok(Answer::Yes(is_in))
    }),
    ("isInNetEx", 2, |given, context| {
        let addresses = names(context)?.all(&text(given, 0));
        Ok(Answer::Yes(helpers::is_in_prefix(
            &addresses,
            &text(given, 1),
        )))
    }),
    ("myIpAddress", 0, |_, _| {
        Ok(Answer::Text(helpers::own_address(true)))
    }),
    ("myIpAddressEx", 0, |_, _| {
        Ok(Answer::Text(helpers::own_address(false)))
    }),
    ("sortIpAddressList", 1, |given, _| {
        Ok(Answer::Text(helpers::sorted(&text(given, 0))))
    }),
    ("getClientVersion", 0, |_, _| {
        Ok(Answer::Text("1.0".to_owned()))
    }),
    ("convert_addr", 1, |given, _| {
        Ok(Answer::Number(helpers::as_number(&text(given, 0))))
    }),
    ("dnsDomainLevels", 1, |given, _| {
        let dots = text(given, 0).matches('.').count();
        Ok(Answer::Number(f64::from(
            u32::try_from(dots).unwrap_or(u32::MAX),
        )))
    }),
    ("shExpMatch", 2, |given, _| {
        Ok(Answer::Yes(crate::glob::matches(
            &text(given, 1),
            &text(given, 0),
        )))
    }),
    ("weekdayRange", 3, |given, _| {
        weekdays(given, &Clock::now()).map(Answer::Yes)
    }),
    ("dateRange", 7, |given, _| {
        dates(given, &Clock::now()).map(Answer::Yes)
    }),
    ("timeRange", 7, |given, _| {
        hours(given, &Clock::now()).map(Answer::Yes)
    }),
];

fn text(given: &[Given], place: usize) -> String {
    match given.get(place) {
        Some(Given::Text(text)) => text.clone(),
        Some(Given::Number(number)) => number.to_string(),
        None => String::new(),
    }
}

fn names(context: &Context) -> Result<&Names, String> {
    context
        .get_data::<Names>()
        .ok_or_else(|| "no names can be looked up".to_owned())
}

fn call<const PLACE: usize>(
    _this: &JsValue,
    given: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let mut read = Vec::with_capacity(given.len());
    for value in given {
        read.push(match value.as_number() {
            Some(number) => Given::Number(number),
            None => Given::Text(value.to_string(context)?.to_std_string_lossy()),
        });
    }
    let (_, _, helper) = HELPERS[PLACE];
    match helper(&read, context) {
        Ok(Answer::Yes(yes)) => Ok(yes.into()),
        Ok(Answer::Number(number)) => Ok(number.into()),
        Ok(Answer::Text(text)) => Ok(JsString::from(text).into()),
        Ok(Answer::Nothing) => Ok(JsValue::null()),
        Err(why) => Err(JsNativeError::typ().with_message(why).into()),
    }
}

macro_rules! install {
    ($context:ident: $($place:literal)*) => {
        $({
            let (name, length, _) = HELPERS[$place];
            let function = NativeFunction::from_fn_ptr(call::<$place>);
            $context.register_global_builtin_callable(JsString::from(name), length, function)
        }?;)*
    };
}

impl Script {
    pub(super) fn new(text: &str, names: Names) -> Result<Self, String> {
        let mut context = Context::default();
        context
            .runtime_limits_mut()
            .set_loop_iteration_limit(MOST_LOOPS);
        context.insert_data(names);
        prepare(&mut context, text).map_err(|error| first_line(&error))?;
        Ok(Self { context })
    }

    pub(super) fn find(&mut self, url: &str, host: &str) -> Result<String, String> {
        ask(&mut self.context, url, host).map_err(|error| first_line(&error))
    }
}

fn first_line(error: &JsError) -> String {
    let text = error.to_string();
    text.lines().next().unwrap_or_default().to_owned()
}

fn prepare(context: &mut Context, text: &str) -> JsResult<()> {
    install!(context: 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19);
    context
        .eval(Source::from_bytes(text.as_bytes()))
        .map(|_| ())
}

fn ask(context: &mut Context, url: &str, host: &str) -> JsResult<String> {
    let global = context.global_object();
    let find = global.get(js_string!("FindProxyForURL"), context)?;
    let Some(find) = find.as_callable() else {
        let why = "it has no function FindProxyForURL";
        return Err(JsNativeError::typ().with_message(why).into());
    };
    let given = [url, host].map(|text| JsValue::from(JsString::from(text)));
    let answer = find.call(&JsValue::undefined(), &given, context)?;
    match answer.is_null_or_undefined() {
        true => Ok(String::new()),
        false => Ok(answer.to_string(context)?.to_std_string_lossy()),
    }
}
