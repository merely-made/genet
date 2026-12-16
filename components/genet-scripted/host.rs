/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Per-document capabilities installed before authored scripts execute.

use script_runtime_api::{ValidationMessageCatalog, WebGlFactory, WorkerPolicy};

/// Host capabilities for one live scripted document.
///
/// Each navigation receives a fresh value. Fetching and realm routing remain
/// owned by the document's `ScriptResourceBridge`.
#[derive(Default)]
pub struct ScriptedDocumentOptions {
    /// Observe the actual parser only for an opted-in source-backed mount.
    pub source_capture: Option<genet_scripted_dom::html_authoring::LiveHtmlSourceCapture>,
    /// Initial CSS-pixel viewport, installed before the first authored script.
    pub viewport: Option<(u32, u32)>,
    /// Shared native outer size and scale for this top-level window and its child realms.
    pub window_metrics: Option<script_runtime_api::SharedWindowMetrics>,
    pub webgl: Option<WebGlFactory>,
    /// GPU 2D canvas surfaces; present means the document's element
    /// canvases prefer them (R1).
    pub canvas_gpu: Option<std::sync::Arc<dyn script_runtime_api::SurfaceFactory>>,
    /// Native peer factory installed before parser scripts; each realm owns its peers.
    pub webrtc: Option<std::rc::Rc<dyn script_runtime_api::WebRtcFactory>>,
    /// Built-in constraint-validation wording installed before any authored
    /// scripts run. Custom validity text remains exact and bypasses this.
    pub validation_message_catalog: ValidationMessageCatalog,
    /// Explicit worker lifetime contract, installed before parser scripts.
    pub worker_policy: WorkerPolicy,
    /// Native helper for killable worker trees. Absent means required
    /// cancellation refuses Worker creation before executing authored script.
    #[cfg(not(target_arch = "wasm32"))]
    pub worker_process_launcher: Option<script_runtime_api::WorkerProcessLauncher>,
}
