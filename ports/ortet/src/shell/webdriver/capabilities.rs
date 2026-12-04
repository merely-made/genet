// SPDX-License-Identifier: MPL-2.0
use serde_json::{Map, Value};
use webdriver::capabilities::{BrowserCapabilities, Capabilities};
use webdriver::error::WebDriverResult;

pub(super) struct OrtetCapabilities;

impl BrowserCapabilities for OrtetCapabilities {
    fn init(&mut self, _: &Capabilities) {}
    fn browser_name(&mut self, _: &Capabilities) -> WebDriverResult<Option<String>> {
        Ok(Some("genet".into()))
    }
    fn browser_version(&mut self, _: &Capabilities) -> WebDriverResult<Option<String>> {
        Ok(Some(env!("CARGO_PKG_VERSION").into()))
    }
    fn compare_browser_version(&mut self, version: &str, required: &str) -> WebDriverResult<bool> {
        Ok(version == required)
    }
    fn platform_name(&mut self, _: &Capabilities) -> WebDriverResult<Option<String>> {
        Ok(Some(std::env::consts::OS.into()))
    }
    fn accept_insecure_certs(&mut self, _: &Capabilities) -> WebDriverResult<bool> {
        Ok(false)
    }
    fn set_window_rect(&mut self, _: &Capabilities) -> WebDriverResult<bool> {
        Ok(true)
    }
    fn strict_file_interactability(&mut self, _: &Capabilities) -> WebDriverResult<bool> {
        Ok(false)
    }
    fn web_socket_url(&mut self, _: &Capabilities) -> WebDriverResult<bool> {
        Ok(false)
    }
    fn webauthn_virtual_authenticators(&mut self, _: &Capabilities) -> WebDriverResult<bool> {
        Ok(false)
    }
    fn webauthn_extension_uvm(&mut self, _: &Capabilities) -> WebDriverResult<bool> {
        Ok(false)
    }
    fn webauthn_extension_prf(&mut self, _: &Capabilities) -> WebDriverResult<bool> {
        Ok(false)
    }
    fn webauthn_extension_large_blob(&mut self, _: &Capabilities) -> WebDriverResult<bool> {
        Ok(false)
    }
    fn webauthn_extension_cred_blob(&mut self, _: &Capabilities) -> WebDriverResult<bool> {
        Ok(false)
    }
    fn accept_proxy(
        &mut self,
        proxy: &Map<String, Value>,
        _: &Capabilities,
    ) -> WebDriverResult<bool> {
        Ok(proxy.is_empty() || proxy.get("proxyType").and_then(Value::as_str) == Some("direct"))
    }
    fn validate_custom(&mut self, _: &str, _: &Value) -> WebDriverResult<()> {
        Ok(())
    }
    fn accept_custom(&mut self, _: &str, _: &Value, _: &Capabilities) -> WebDriverResult<bool> {
        Ok(false)
    }
}
