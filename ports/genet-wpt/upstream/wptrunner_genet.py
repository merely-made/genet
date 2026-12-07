# SPDX-License-Identifier: MPL-2.0
"""Launch an Ortet WebDriver process. WPT supplies the test executors."""

from http.client import HTTPException
import json
import time
from urllib.request import urlopen

from wptrunner.browsers.base import BrowserError, WebDriverBrowser, get_timeout_multiplier, require_arg
from wptrunner.executors import executor_kwargs
from wptrunner.executors.base import PytestExecutor
from wptrunner.executors.executorwebdriver import (
    WebDriverCrashtestExecutor,
    WebDriverRefTestExecutor,
    WebDriverTestharnessExecutor,
)
from wptrunner.products import Product


class OrtetBrowser(WebDriverBrowser):
    def __init__(self, *args, timeout_multiplier=1, **kwargs):
        super().__init__(*args, **kwargs)
        self.init_timeout *= timeout_multiplier

    def make_command(self):
        return [self.webdriver_binary, "--webdriver", str(self.port), *self.webdriver_args]

    def start(self, group_metadata, **kwargs):
        super().start(group_metadata, **kwargs)
        # A transport may already accept TCP connections while the native
        # event loop is still booting. Wait for WebDriver session admission.
        while self.is_alive() and time.time() < self.init_deadline:
            try:
                with urlopen(self.url.rstrip("/") + "/status", timeout=1) as response:
                    if json.load(response).get("value", {}).get("ready") is True:
                        return
            except (OSError, HTTPException, ValueError):
                pass
            time.sleep(0.1)
        self.stop(force=True)
        raise BrowserError("Ortet did not report WebDriver readiness")


def check_args(**kwargs):
    require_arg(kwargs, "binary")


def browser_kwargs(logger, test_type, run_info_data, config, subsuite, **kwargs):
    args = [*kwargs.get("webdriver_args", []), *kwargs.get("binary_args", []),
            *subsuite.config.get("binary_args", [])]
    # wptserve signs its https origins with the corpus's own CA. Ortet trusts
    # it for this run only, alongside its usual roots.
    ca_cert_path = config.ssl_config.get("ca_cert_path")
    if ca_cert_path:
        args += ["--trust-ca", ca_cert_path]
    return {
        "binary": kwargs["binary"],
        "webdriver_binary": kwargs.get("webdriver_binary") or kwargs["binary"],
        "webdriver_args": args,
        "timeout_multiplier": get_timeout_multiplier(test_type, run_info_data, **kwargs),
        "supports_pac": False,
    }


def executor_config(logger, test_type, test_environment, run_info_data, subsuite, **kwargs):
    config = executor_kwargs(test_type, test_environment, run_info_data, subsuite, **kwargs)
    config["capabilities"] = {"browserName": "genet"}
    if test_type in ("wdspec", "aamtest"):
        config["webdriver_binary"] = kwargs.get("webdriver_binary") or kwargs["binary"]
    return config


def get_product():
    return Product(
        name="genet",
        browser_classes={None: OrtetBrowser},
        check_args=check_args,
        get_browser_kwargs=browser_kwargs,
        get_executor_kwargs=executor_config,
        env_options={"server_host": "127.0.0.1", "supports_debugger": False},
        get_env_extras=lambda **kwargs: [],
        get_timeout_multiplier=get_timeout_multiplier,
        executor_classes={
            "reftest": WebDriverRefTestExecutor,
            "testharness": WebDriverTestharnessExecutor,
            "test262": WebDriverTestharnessExecutor,
            "crashtest": WebDriverCrashtestExecutor,
            "wdspec": PytestExecutor,
            "aamtest": PytestExecutor,
        },
    )
