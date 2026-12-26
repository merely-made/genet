use genet_page_storage::{PageStorage, WindowId};
use script_runtime_api::{ValidationMessageCatalog, WebGlFactory, WorkerPolicy};

#[derive(Default)]
pub struct ScriptedDocumentOptions {
    pub content_type: Option<String>,
    pub asker: genet_host_api::Asker,
    pub page_storage: PageStorage,
    pub window: WindowId,
    pub source_capture: Option<genet_scripted_dom::html_authoring::LiveHtmlSourceCapture>,
    pub viewport: Option<(u32, u32)>,
    pub window_metrics: Option<script_runtime_api::SharedWindowMetrics>,
    pub webgl: Option<WebGlFactory>,
    pub canvas_gpu: Option<std::sync::Arc<dyn script_runtime_api::SurfaceFactory>>,
    pub webrtc: Option<std::rc::Rc<dyn script_runtime_api::WebRtcFactory>>,
    pub validation_message_catalog: ValidationMessageCatalog,
    pub worker_policy: WorkerPolicy,
    #[cfg(not(target_arch = "wasm32"))]
    pub worker_process_launcher: Option<script_runtime_api::WorkerProcessLauncher>,
}
