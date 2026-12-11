// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

(function (page, define, stringify, string) {
    "use strict";
    const path = page.location.pathname;
    const sampleLimit = 8;
    const messageLimit = 300;
    const failures = [];
    const absentExtensions = [];
    const absentExtension = /^No ((?:ANGLE|EXT|KHR|NV|OES|OVR|WEBGL)_[A-Za-z0-9_]+) support -- this is legal\.?$/;
    let pass = 0;
    let fail = 0;
    let skip = 0;
    let finishCalls = 0;
    let wrongPathCalls = 0;
    let wptStarted = false;
    let lastName = null;
    let lastStatus = 0;

    function sample(name, status) {
        return { name, status, message: null };
    }

    const harness = {
        reportResults(pagePath, success, message, skipped) {
            if (pagePath !== path) {
                ++wrongPathCalls;
                return;
            }
            const name = string(message);
            lastName = name.length > messageLimit ? name.slice(0, messageLimit) : name;
            if (skipped) {
                ++skip;
                lastStatus = 4;
            } else if (success) {
                ++pass;
                lastStatus = 0;
                if (absentExtensions.length < sampleLimit && name.startsWith("No ")) {
                    const absent = absentExtension.exec(name);
                    if (absent && !absentExtensions.includes(absent[1])) absentExtensions.push(absent[1]);
                }
            } else {
                ++fail;
                lastStatus = 1;
                if (failures.length < sampleLimit) failures.push(sample(lastName, lastStatus));
            }
        },
        notifyFinished(pagePath) {
            if (pagePath === path) ++finishCalls;
            else ++wrongPathCalls;
        },
    };
    page.parent.webglTestHarness = harness;
    if (page.parent.webglTestHarness !== harness) {
        throw new Error("Khronos reporter is not visible on window.parent");
    }

    // Register before the page can start a WPT test or its adapter wrapper.
    add_start_callback(() => { wptStarted = true; });
    define(globalThis, "__genetReadKhronosReport", {
        value: () => stringify({
            pass, fail, skip, finish_calls: finishCalls, wrong_path_calls: wrongPathCalls,
            wpt_started: wptStarted,
            last_subtest: lastName === null ? null : sample(lastName, lastStatus),
            failures, absent_extensions: absentExtensions,
        }),
    });
})(window, Object.defineProperty, JSON.stringify, String);
